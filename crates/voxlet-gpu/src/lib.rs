//! Cross-platform `wgpu` hybrid pixel/voxel renderer (`voxlet-gpu`).
//!
//! Submodules:
//! - [`camera_uniform`] — Texel-snapped oblique handscroll orthographic camera & frustum math.
//! - [`gbuffer`]        — Virtual pixel-art G-Buffer render targets & bind groups.
//! - [`mesher`]         — Cross-chunk Greedy Quad Mesher with 4-level Voxel Corner AO.
//! - [`overlay`]        — Pixel-native virtual-grid speech bubbles & animated emotion bursts.
//! - [`pipelines`]      — Multi-stage `wgpu` BindGroupLayouts & RenderPipelines (`shaders/*.wgsl`).
//! - [`readback`]       — Aligned headless RGBA8 frame readback for CLI QA & video encoding.
//! - [`types`]          — Pod GPU buffer layouts, error types, and render statistics.

mod camera_uniform;
mod gbuffer;
#[cfg(not(target_arch = "wasm32"))]
pub mod media;
pub mod mesher;
pub mod morph;
pub(crate) mod overlay;
mod pipelines;
mod readback;
pub mod surfel_rt;
pub mod types;

use std::borrow::Cow;
use std::collections::HashMap;

use bytemuck::Zeroable;
use glam::{Mat4, Vec3};
use voxlet_format::card_codec::IndexedDeltaFrames;
use voxlet_format::{
    CardFacing, IndexedDeltaAccessor, PixelCardAsset, VoxletWorldBundle, CHUNK_SIDE,
};
use voxlet_sim::SimFrameSnapshot;
use wgpu::util::DeviceExt;

use crate::camera_uniform::compute_camera_frustum;
use crate::gbuffer::PixelGbufferTargets;
use crate::mesher::greedy_mesh_chunk;
use crate::morph::{
    build_pixel_morph_table, build_world_morph_particles, build_world_shatter_particles,
    extract_brick_morph_points, extract_snapshot_morph_points,
    project_morph_table_to_world_particles, MorphParticle3DGpu, MorphPixelGpu, WorldMorphPoint,
};
use crate::pipelines::{create_voxlet_pipelines, VoxletPipelines};
use crate::readback::readback_texture_rgba8;
pub use crate::surfel_rt::CapturedSurfelEndpoint;
use crate::surfel_rt::SurfelRendererState;
pub use crate::types::{GpuError, RenderStats};
use crate::types::{
    pack_snorm_i16, pack_unorm_u16, rgba8_to_f32, BrickFramePoolMeta,
    BrickInstanceGpu, CameraUniformGpu, CardInstanceGpu, CardPoolMeta, GpuChunkMesh,
    GpuMaterialSlot, GpuPointLight,
};

const CARD_GRID_SUBDIV: usize = 8;
const CARD_GRID_INDEX_COUNT: u32 = (CARD_GRID_SUBDIV * CARD_GRID_SUBDIV * 6) as u32;

struct CrossFormMorphRuntime {
    particles_len: u32,
    elapsed_ms: f32,
    duration_ms: f32,
    style: u8,
    blend: f32,
    arc_strength: f32,
}

fn resolve_card_frame_rgba8<'a>(
    bundle: &VoxletWorldBundle,
    card: &'a PixelCardAsset,
    indexed: Option<&'a mut IndexedDeltaFrames<'_>>,
    [fa, fb]: [usize; 2],
) -> Option<[Cow<'a, [u8]>; 2]> {
    let total = (card.width as usize).saturating_mul(card.height as usize);
    if total == 0 {
        return None;
    }
    if card.is_indexed_palette() {
        let (a, b) = indexed?.decode_rgba_pair(fa, fb)?;
        return Some([Cow::Borrowed(a), Cow::Borrowed(b)]);
    }
    let resolve = |frame_idx: usize| {
        if !card.rgba_frames.is_empty() {
            let fi = frame_idx.min(card.rgba_frames.len() - 1);
            let f = &card.rgba_frames[fi];
            if f.len() < total * 4 {
                return None;
            }
            Some(Cow::Borrowed(&f[..total * 4]))
        } else {
            if card.frames.is_empty() {
                return None;
            }
            let fi = frame_idx.min(card.frames.len() - 1);
            let f = &card.frames[fi];
            if f.len() < total {
                return None;
            }
            let mut out = Vec::with_capacity(total * 4);
            for &mat in &f[..total] {
                if mat == 0 {
                    out.extend_from_slice(&[0, 0, 0, 0]);
                } else {
                    out.extend_from_slice(&bundle.palette.slot(mat).albedo_rgba);
                }
            }
            Some(Cow::Owned(out))
        }
    };
    Some([resolve(fa)?, resolve(fb)?])
}

// Single-card and multi-card draws must use the same checkpoint and morph cache policy.
fn cached_card_morph<'a>(
    bundle: &VoxletWorldBundle,
    meta: &mut CardPoolMeta,
    key: (usize, usize, usize),
    cache: &'a mut HashMap<(usize, usize, usize), Vec<MorphPixelGpu>>,
    uploaded_key: &mut Option<(usize, usize, usize)>,
) -> Option<&'a [MorphPixelGpu]> {
    if !cache.contains_key(&key) {
        let (card_idx, fa, fb) = key;
        let card = bundle.cards.get(card_idx)?;
        let mut indexed = meta.accessor.as_mut().map(|state| state.frames(card));
        let [a, b] = resolve_card_frame_rgba8(bundle, card, indexed.as_mut(), [fa, fb])?;
        if cache.len() >= 32 {
            cache.clear();
            *uploaded_key = None;
        }
        let table = build_pixel_morph_table(card.width as usize, card.height as usize, &a, &b);
        cache.insert(key, table);
    }
    cache.get(&key).map(Vec::as_slice)
}

/// CPU staging data. A failed preparation leaves all live offsets, caches and GPU bindings intact.
struct VoxelPoolUpload {
    pool_bytes: Vec<u8>,
    brick_frame_offsets: Vec<Vec<BrickFramePoolMeta>>,
    card_frame_offsets: Vec<CardPoolMeta>,
}

pub struct VoxletGpuRenderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    surface_format: wgpu::TextureFormat,
    pixel_upscale: u32,

    scene_bgl: wgpu::BindGroupLayout,
    gbuf_read_bgl: wgpu::BindGroupLayout,
    ewa_resolve_bgl: wgpu::BindGroupLayout,
    blit_bgl: wgpu::BindGroupLayout,
    surfel_draw_bgl: wgpu::BindGroupLayout,
    surfel_compute_bgl: wgpu::BindGroupLayout,
    surfel_pre_bgl: wgpu::BindGroupLayout,
    surfel_morph_bgl: wgpu::BindGroupLayout,

    chunk_pipeline: wgpu::RenderPipeline,
    brick_pipeline: wgpu::RenderPipeline,
    card_pipeline: wgpu::RenderPipeline,
    shatter_pipeline: wgpu::RenderPipeline,
    morph_pipeline: wgpu::RenderPipeline,
    particle_morph_pipeline: wgpu::RenderPipeline,
    surfel_quad_pipeline: wgpu::RenderPipeline,
    surfel_point_pipeline: wgpu::RenderPipeline,
    surfel_ewa_depth_pipeline: wgpu::RenderPipeline,
    surfel_ewa_accum_pipeline: wgpu::RenderPipeline,
    surfel_compute_pipeline: wgpu::ComputePipeline,
    surfel_pre_pipeline: wgpu::RenderPipeline,
    surfel_pre_ewa_depth_pipeline: wgpu::RenderPipeline,
    surfel_pre_ewa_accum_pipeline: wgpu::RenderPipeline,
    surfel_ewa_resolve_pipeline: wgpu::RenderPipeline,
    surfel_morph_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,

    cube_vbuf: wgpu::Buffer,
    cube_ibuf: wgpu::Buffer,
    quad_vbuf: wgpu::Buffer,
    quad_ibuf: wgpu::Buffer,
    nearest_sampler: wgpu::Sampler,

    cam_ubuf: wgpu::Buffer,
    palette_sbuf: wgpu::Buffer,
    voxel_pool_sbuf: wgpu::Buffer,
    lights_sbuf: wgpu::Buffer,
    scene_bg: wgpu::BindGroup,
    surfel_cam_bg: wgpu::BindGroup,
    surfel_state: SurfelRendererState,

    brick_inst_buf: wgpu::Buffer,
    brick_inst_cap: usize,
    card_inst_buf: wgpu::Buffer,
    card_inst_cap: usize,
    morph_inst_buf: wgpu::Buffer,
    morph_inst_cap: usize,
    morph_uploaded_key: Option<(usize, usize, usize)>,
    morph_cache: HashMap<(usize, usize, usize), Vec<MorphPixelGpu>>,
    particle_morph_buf: wgpu::Buffer,
    particle_morph_cap: usize,
    cross_form_morph: Option<CrossFormMorphRuntime>,
    brick_shatter_cache: Option<(u8, u32)>,

    chunk_meshes: Vec<GpuChunkMesh>,
    brick_frame_offsets: Vec<Vec<BrickFramePoolMeta>>,
    card_frame_offsets: Vec<CardPoolMeta>,
    light_count: u32,
    overlay_rgba_buf: Vec<u8>,
    overlay_dirty_rect: Option<[u32; 4]>,

    targets: Option<PixelGbufferTargets>,
}

async fn headless_device() -> Result<(wgpu::Device, wgpu::Queue), GpuError> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..Default::default()
    });
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        })
        .await
        .ok_or(GpuError::NoAdapter)?;

    let (device, queue) = adapter
        .request_device(
            &wgpu::DeviceDescriptor {
                label: Some("voxlet-gpu-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        )
        .await
        .map_err(|e| GpuError::RequestDevice(e.to_string()))?;

    Ok((device, queue))
}

impl VoxletGpuRenderer {
    pub fn new_headless(pixel_upscale: u32) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_headless_async(pixel_upscale))
    }

    pub async fn new_headless_async(pixel_upscale: u32) -> Result<Self, GpuError> {
        let (device, queue) = headless_device().await?;
        Ok(Self::with_device(
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            pixel_upscale,
        ))
    }

    pub fn with_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        pixel_upscale: u32,
    ) -> Self {
        let VoxletPipelines {
            scene_bgl,
            gbuf_read_bgl,
            ewa_resolve_bgl,
            blit_bgl,
            surfel_cam_bgl,
            surfel_draw_bgl,
            surfel_compute_bgl,
            surfel_pre_bgl,
            surfel_morph_bgl,
            chunk_pipeline,
            brick_pipeline,
            card_pipeline,
            shatter_pipeline,
            morph_pipeline,
            particle_morph_pipeline,
            surfel_quad_pipeline,
            surfel_point_pipeline,
            surfel_ewa_depth_pipeline,
            surfel_ewa_accum_pipeline,
            surfel_compute_pipeline,
            surfel_pre_pipeline,
            surfel_pre_ewa_depth_pipeline,
            surfel_pre_ewa_accum_pipeline,
            surfel_ewa_resolve_pipeline,
            surfel_morph_pipeline,
            composite_pipeline,
            blit_pipeline,
        } = create_voxlet_pipelines(&device, surface_format);

        let unit_cube_verts: [[f32; 3]; 8] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let unit_cube_indices: [u16; 36] = [
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 0, 4, 7, 0, 7,
            3, 1, 2, 6, 1, 6, 5,
        ];
        let cube_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-cube-vbuf"),
            contents: bytemuck::cast_slice(&unit_cube_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let cube_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-cube-ibuf"),
            contents: bytemuck::cast_slice(&unit_cube_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let mut quad_verts: Vec<[f32; 2]> =
            Vec::with_capacity((CARD_GRID_SUBDIV + 1) * (CARD_GRID_SUBDIV + 1));
        for gy in 0..=CARD_GRID_SUBDIV {
            let v = gy as f32 / CARD_GRID_SUBDIV as f32;
            for gx in 0..=CARD_GRID_SUBDIV {
                let u = gx as f32 / CARD_GRID_SUBDIV as f32;
                quad_verts.push([u, v]);
            }
        }
        let mut quad_indices: Vec<u16> = Vec::with_capacity(CARD_GRID_INDEX_COUNT as usize);
        let stride = (CARD_GRID_SUBDIV + 1) as u16;
        for gy in 0..(CARD_GRID_SUBDIV as u16) {
            for gx in 0..(CARD_GRID_SUBDIV as u16) {
                let i0 = gy * stride + gx;
                let i1 = i0 + 1;
                let i2 = i0 + stride + 1;
                let i3 = i0 + stride;
                quad_indices.extend_from_slice(&[i0, i1, i2, i0, i2, i3]);
            }
        }
        let quad_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("card-ffd-grid-vbuf"),
            contents: bytemuck::cast_slice(&quad_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("card-ffd-grid-ibuf"),
            contents: bytemuck::cast_slice(&quad_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("voxlet-nearest-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let cam_ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-cam-ubuf"),
            contents: bytemuck::bytes_of(&CameraUniformGpu::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let palette_sbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-palette-sbuf"),
            contents: bytemuck::cast_slice(&vec![GpuMaterialSlot::zeroed(); 256]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let voxel_pool_sbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-empty-pool"),
            contents: bytemuck::cast_slice(&[0u32; 4]),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let lights_sbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-lights-sbuf"),
            contents: bytemuck::cast_slice(&vec![GpuPointLight::zeroed(); 256]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-scene-bg"),
            layout: &scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: cam_ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: palette_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: voxel_pool_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: lights_sbuf.as_entire_binding(),
                },
            ],
        });

        let surfel_cam_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-surfel-cam-bg"),
            layout: &surfel_cam_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: cam_ubuf.as_entire_binding(),
            }],
        });
        let surfel_state = SurfelRendererState::new(&device);

        let brick_inst_cap = 2048usize;
        let brick_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-brick-inst-buf"),
            size: (brick_inst_cap * std::mem::size_of::<BrickInstanceGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let card_inst_cap = 1024usize;
        let card_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-card-inst-buf"),
            size: (card_inst_cap * std::mem::size_of::<CardInstanceGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let morph_inst_cap = 32_768usize;
        let morph_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-morph-inst-buf"),
            size: (morph_inst_cap * std::mem::size_of::<MorphPixelGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let particle_morph_cap = 32_768usize;
        let particle_morph_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-particle-morph-buf"),
            size: (particle_morph_cap * std::mem::size_of::<MorphParticle3DGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            device,
            queue,
            surface_format,
            pixel_upscale: pixel_upscale.max(1),
            scene_bgl,
            gbuf_read_bgl,
            ewa_resolve_bgl,
            blit_bgl,
            surfel_draw_bgl,
            surfel_compute_bgl,
            surfel_pre_bgl,
            surfel_morph_bgl,
            chunk_pipeline,
            brick_pipeline,
            card_pipeline,
            shatter_pipeline,
            morph_pipeline,
            particle_morph_pipeline,
            surfel_quad_pipeline,
            surfel_point_pipeline,
            surfel_ewa_depth_pipeline,
            surfel_ewa_accum_pipeline,
            surfel_compute_pipeline,
            surfel_pre_pipeline,
            surfel_pre_ewa_depth_pipeline,
            surfel_pre_ewa_accum_pipeline,
            surfel_ewa_resolve_pipeline,
            surfel_morph_pipeline,
            composite_pipeline,
            blit_pipeline,
            cube_vbuf,
            cube_ibuf,
            quad_vbuf,
            quad_ibuf,
            nearest_sampler,
            cam_ubuf,
            palette_sbuf,
            voxel_pool_sbuf,
            lights_sbuf,
            scene_bg,
            surfel_cam_bg,
            surfel_state,
            brick_inst_buf,
            brick_inst_cap,
            card_inst_buf,
            card_inst_cap,
            morph_inst_buf,
            morph_inst_cap,
            morph_uploaded_key: None,
            morph_cache: HashMap::new(),
            particle_morph_buf,
            particle_morph_cap,
            cross_form_morph: None,
            brick_shatter_cache: None,
            chunk_meshes: Vec::new(),
            brick_frame_offsets: Vec::new(),
            card_frame_offsets: Vec::new(),
            light_count: 0,
            overlay_rgba_buf: Vec::new(),
            overlay_dirty_rect: None,
            targets: None,
        }
    }

    pub fn set_pixel_upscale(&mut self, upscale: u32) {
        let next = upscale.max(1);
        if next != self.pixel_upscale {
            self.pixel_upscale = next;
            self.targets = None;
        }
    }

    pub fn begin_cross_form_morph(
        &mut self,
        src_points: &[WorldMorphPoint],
        dst_bundle: &VoxletWorldBundle,
        dst_snapshot: &SimFrameSnapshot,
        duration_ms: f32,
        style: u8,
    ) {
        let dst_points = extract_snapshot_morph_points(dst_bundle, dst_snapshot, 24_000);
        let particles = build_world_morph_particles(src_points, &dst_points);
        if particles.is_empty() {
            self.cross_form_morph = None;
            return;
        }
        if particles.len() > self.particle_morph_cap {
            self.particle_morph_cap = particles.len().next_power_of_two();
            self.particle_morph_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-particle-morph-buf"),
                size: (self.particle_morph_cap * std::mem::size_of::<MorphParticle3DGpu>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        self.queue
            .write_buffer(&self.particle_morph_buf, 0, bytemuck::cast_slice(&particles));
        self.cross_form_morph = Some(CrossFormMorphRuntime {
            particles_len: particles.len() as u32,
            elapsed_ms: 0.0,
            duration_ms: duration_ms.clamp(40.0, 5000.0),
            style,
            blend: 0.0,
            arc_strength: 0.65,
        });
    }

    pub fn capture_primary_surfel_endpoint(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> Option<CapturedSurfelEndpoint> {
        self.surfel_state.capture_primary_endpoint(bundle, snapshot)
    }

    pub fn begin_surfel_cross_form_morph(
        &mut self,
        src: CapturedSurfelEndpoint,
        dst_bundle: &VoxletWorldBundle,
        dst_snapshot: &SimFrameSnapshot,
        duration_ms: f32,
        style: u8,
    ) -> bool {
        self.cross_form_morph = None;
        self.surfel_state.begin_surfel_morph(
            &self.device,
            src,
            dst_bundle,
            dst_snapshot,
            duration_ms,
            style,
        )
    }

    pub fn advance_cross_form_morph(
        &mut self,
        dt_ms: f32,
        curve_p1: [f32; 2],
        curve_p2: [f32; 2],
        arc_strength: f32,
    ) -> bool {
        if self.surfel_state.surfel_morph.is_some() {
            return self
                .surfel_state
                .advance_surfel_morph(dt_ms, curve_p1, curve_p2, arc_strength);
        }
        let Some(cf) = self.cross_form_morph.as_mut() else {
            return false;
        };
        cf.elapsed_ms += dt_ms.max(0.0);
        if cf.elapsed_ms >= cf.duration_ms {
            self.cross_form_morph = None;
            return false;
        }
        let u = (cf.elapsed_ms / cf.duration_ms.max(40.0)).clamp(0.0, 1.0);
        cf.blend = voxlet_sim::math::eval_cubic_bezier(
            curve_p1[0],
            curve_p1[1],
            curve_p2[0],
            curve_p2[1],
            u,
        );
        cf.arc_strength = arc_strength.clamp(0.0, 1.5);
        true
    }

    pub fn is_cross_form_morph_active(&self) -> bool {
        self.cross_form_morph.is_some() || self.surfel_state.surfel_morph.is_some()
    }

    pub fn cancel_cross_form_morph(&mut self) {
        self.cross_form_morph = None;
        self.surfel_state.surfel_morph = None;
    }

    fn prepare_voxel_pool(
        bundle: &VoxletWorldBundle,
        limits: &wgpu::Limits,
    ) -> Result<VoxelPoolUpload, GpuError> {
        let limit = limits
            .max_buffer_size
            .min(u64::from(limits.max_storage_buffer_binding_size));
        let check_size = |bytes: u64| {
            if bytes > limit {
                Err(GpuError::PoolTooLarge { bytes, limit })
            } else {
                Ok(())
            }
        };

        // Size the padded pool in u64 before allocating, including on 32-bit WebAssembly.
        // This also avoids reallocating an entire animation to append alignment bytes.
        let mut bytes = 0u64;
        for brick in &bundle.bricks {
            let dense_bytes = brick.dims.map(u64::from).into_iter().product::<u64>();
            for frame in &brick.frames {
                if let Some(sparse) = &frame.sparse_surface {
                    let words = sparse.macro_cells.len()
                        + sparse.blocks.iter().map(Vec::len).sum::<usize>();
                    bytes = bytes.next_multiple_of(4) + words as u64 * 4;
                } else {
                    bytes += dense_bytes;
                }
                check_size(bytes)?;
            }
        }
        for card in &bundle.cards {
            let mut stride = u64::from(card.width) * u64::from(card.height);
            if card.is_true_color() {
                bytes = bytes.next_multiple_of(4);
                if card.is_indexed_palette() {
                    bytes += 256 * 4;
                } else {
                    stride *= 4;
                }
            }
            bytes = bytes.saturating_add(stride.saturating_mul(card.frame_count() as u64));
            check_size(bytes)?;
        }
        let padded = if bytes == 0 {
            16
        } else {
            bytes.next_multiple_of(4)
        };
        check_size(padded)?;
        let pool_size = padded as usize;
        let mut pool_bytes = Vec::with_capacity(pool_size);
        let align_pool_u32 = |buf: &mut Vec<u8>| -> u32 {
            let rem = buf.len() & 3;
            if rem != 0 {
                buf.resize(buf.len() + (4 - rem), 0);
            }
            (buf.len() >> 2) as u32
        };

        let mut brick_frame_offsets = Vec::with_capacity(bundle.bricks.len());
        for brick in &bundle.bricks {
            let mut metas = Vec::with_capacity(brick.frames.len());
            for frame in &brick.frames {
                if let Some(sparse) = &frame.sparse_surface {
                    let word_off = align_pool_u32(&mut pool_bytes);
                    for &w in &sparse.macro_cells {
                        pool_bytes.extend_from_slice(&w.to_le_bytes());
                    }
                    for blk in &sparse.blocks {
                        for &w in blk {
                            pool_bytes.extend_from_slice(&w.to_le_bytes());
                        }
                    }
                    metas.push(BrickFramePoolMeta {
                        offset_or_word: word_off,
                        is_sparse_surface: true,
                        grid_dims: sparse.grid_dims,
                    });
                } else {
                    let expected = brick.voxel_len();
                    let off = pool_bytes.len() as u32;
                    if frame.voxels.len() >= expected {
                        pool_bytes.extend_from_slice(&frame.voxels[..expected]);
                    } else {
                        pool_bytes.extend_from_slice(&frame.voxels);
                        pool_bytes.resize(off as usize + expected, 0);
                    }
                    metas.push(BrickFramePoolMeta {
                        offset_or_word: off,
                        is_sparse_surface: false,
                        grid_dims: [0, 0, 0],
                    });
                }
            }
            brick_frame_offsets.push(metas);
        }

        let mut card_frame_offsets = Vec::with_capacity(bundle.cards.len());
        for card in &bundle.cards {
            let mut accessor = None;
            let facing_base = match card.facing {
                CardFacing::CameraBillboardYaw => 0u32,
                CardFacing::FixedPlane => 1u32,
                CardFacing::HangingBanner => 2u32,
            };
            let (facing_code, palette_word_offset, offsets) = if card.is_indexed_palette() {
                let palette_word_off = align_pool_u32(&mut pool_bytes);
                for i in 0..256usize {
                    let rgba = card.card_palette.get(i).copied().unwrap_or([0, 0, 0, 0]);
                    pool_bytes.extend_from_slice(&rgba);
                }
                let mut offsets = Vec::with_capacity(card.frame_count());
                accessor = IndexedDeltaAccessor::with_frame_sink(card, |plane| {
                    offsets.push(pool_bytes.len() as u32);
                    pool_bytes.extend_from_slice(plane);
                });
                (facing_base | 64u32, palette_word_off, offsets)
            } else if !card.rgba_frames.is_empty() {
                let expected_bytes = (card.width as usize) * (card.height as usize) * 4;
                let mut offsets = Vec::with_capacity(card.rgba_frames.len());
                for frame in &card.rgba_frames {
                    let word_off = align_pool_u32(&mut pool_bytes);
                    offsets.push(word_off);
                    if frame.len() >= expected_bytes {
                        pool_bytes.extend_from_slice(&frame[..expected_bytes]);
                    } else {
                        pool_bytes.extend_from_slice(frame);
                        pool_bytes.resize((word_off as usize * 4) + expected_bytes, 0);
                    }
                }
                (facing_base | 128u32, 0u32, offsets)
            } else {
                let expected = (card.width as usize) * (card.height as usize);
                let mut offsets = Vec::with_capacity(card.frames.len());
                for frame in &card.frames {
                    let off = pool_bytes.len() as u32;
                    offsets.push(off);
                    if frame.len() >= expected {
                        pool_bytes.extend_from_slice(&frame[..expected]);
                    } else {
                        pool_bytes.extend_from_slice(frame);
                        pool_bytes.resize(off as usize + expected, 0);
                    }
                }
                (facing_base, 0u32, offsets)
            };
            card_frame_offsets.push(CardPoolMeta {
                accessor,
                width: card.width as u32,
                height: card.height as u32,
                pivot_uv: card.pivot_uv,
                facing_code,
                palette_word_offset,
                frame_offsets: offsets,
            });
        }

        if pool_bytes.is_empty() {
            pool_bytes.resize(16, 0);
        } else {
            align_pool_u32(&mut pool_bytes);
        }
        check_size(pool_bytes.len() as u64)?;
        debug_assert_eq!(pool_bytes.len(), pool_size);

        Ok(VoxelPoolUpload {
            pool_bytes,
            brick_frame_offsets,
            card_frame_offsets,
        })
    }

    pub fn upload_bundle(&mut self, bundle: &VoxletWorldBundle) {
        if let Err(err) = self.try_upload_bundle(bundle) {
            log::error!("failed to upload Voxlet bundle: {err}");
        }
    }

    /// Validate the padded storage binding before publishing offsets or touching GPU state.
    pub fn try_upload_bundle(&mut self, bundle: &VoxletWorldBundle) -> Result<(), GpuError> {
        let VoxelPoolUpload {
            pool_bytes,
            brick_frame_offsets,
            card_frame_offsets,
        } = Self::prepare_voxel_pool(bundle, &self.device.limits())?;
        self.brick_frame_offsets = brick_frame_offsets;
        self.card_frame_offsets = card_frame_offsets;
        self.morph_cache.clear();
        self.morph_uploaded_key = None;
        let mut gpu_pal = vec![GpuMaterialSlot::zeroed(); 256];
        for (i, slot) in bundle.palette.slots.iter().take(256).enumerate() {
            gpu_pal[i] = GpuMaterialSlot {
                day_rgba: rgba8_to_f32(slot.albedo_rgba),
                night_rgba: rgba8_to_f32(slot.night_rgba),
                params: [
                    slot.emissive as f32 / 255.0,
                    slot.roughness as f32 / 255.0,
                    slot.wind_weight as f32 / 255.0,
                    slot.kind as u8 as f32,
                ],
            };
        }
        self.queue
            .write_buffer(&self.palette_sbuf, 0, bytemuck::cast_slice(&gpu_pal));

        let mut gpu_lights = vec![GpuPointLight::zeroed(); 256];
        let l_cnt = bundle.environment.lights.len().min(256);
        for (i, l) in bundle.environment.lights.iter().take(256).enumerate() {
            gpu_lights[i] = GpuPointLight {
                pos_radius: [
                    l.position[0],
                    l.position[1],
                    l.position[2],
                    l.radius.max(1.0),
                ],
                color_intensity: [l.color_rgb[0], l.color_rgb[1], l.color_rgb[2], l.intensity],
            };
        }
        self.light_count = l_cnt as u32;
        self.queue
            .write_buffer(&self.lights_sbuf, 0, bytemuck::cast_slice(&gpu_lights));
        self.voxel_pool_sbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-voxel-pool-sbuf"),
            contents: &pool_bytes,
            usage: wgpu::BufferUsages::STORAGE,
        });

        drop(pool_bytes);
        self.scene_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-scene-bg"),
            layout: &self.scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.cam_ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.palette_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.voxel_pool_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.lights_sbuf.as_entire_binding(),
                },
            ],
        });

        let mut unpacked_map: HashMap<[i32; 3], Vec<u8>> =
            HashMap::with_capacity(bundle.chunks.len());
        for ch in &bundle.chunks {
            if ch.occupancy_mask != 0 {
                unpacked_map.insert(ch.coord, ch.unpack_dense());
            }
        }

        self.chunk_meshes.clear();
        for ch in &bundle.chunks {
            let meshed = greedy_mesh_chunk(ch, &bundle.palette, |wx, wy, wz| {
                let cx = wx.div_euclid(CHUNK_SIDE as i32);
                let cy = wy.div_euclid(CHUNK_SIDE as i32);
                let cz = wz.div_euclid(CHUNK_SIDE as i32);
                let Some(dense) = unpacked_map.get(&[cx, cy, cz]) else {
                    return 0;
                };
                let lx = wx.rem_euclid(CHUNK_SIDE as i32) as usize;
                let ly = wy.rem_euclid(CHUNK_SIDE as i32) as usize;
                let lz = wz.rem_euclid(CHUNK_SIDE as i32) as usize;
                dense[(lz * CHUNK_SIDE + ly) * CHUNK_SIDE + lx]
            });

            if let Some(m) = meshed {
                let vbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-chunk-vbuf"),
                    contents: bytemuck::cast_slice(&m.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-chunk-ibuf"),
                    contents: bytemuck::cast_slice(&m.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                self.chunk_meshes.push(GpuChunkMesh {
                    aabb_min: m.aabb_min,
                    aabb_max: m.aabb_max,
                    vertex_buf: vbuf,
                    index_buf: ibuf,
                    index_count: m.indices.len() as u32,
                });
            }
        }
        self.brick_shatter_cache = None;
        self.surfel_state.upload_surfels(&self.device, bundle);
        Ok(())
    }

    fn ensure_gbuffer(&mut self, virtual_w: u32, virtual_h: u32) {
        let vw = virtual_w.max(16);
        let vh = virtual_h.max(16);
        if let Some(t) = &self.targets {
            if t.width == vw && t.height == vh {
                return;
            }
        }
        self.targets = Some(PixelGbufferTargets::create(
            &self.device,
            &self.queue,
            &self.gbuf_read_bgl,
            &self.ewa_resolve_bgl,
            &self.blit_bgl,
            &self.nearest_sampler,
            vw,
            vh,
        ));
        self.overlay_rgba_buf.clear();
        self.overlay_dirty_rect = None;
    }

    pub fn render_to_view(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        output_view: &wgpu::TextureView,
        output_w: u32,
        output_h: u32,
    ) -> RenderStats {
        if let Some(u) = snapshot.pixel_upscale_override {
            self.set_pixel_upscale(u);
        }
        let vw = (output_w / self.pixel_upscale).max(16);
        let vh = (output_h / self.pixel_upscale).max(16);
        self.ensure_gbuffer(vw, vh);

        let mut frustum = compute_camera_frustum(bundle, snapshot, vw, vh, self.light_count);
        let cam_forward = Vec3::new(
            frustum.uniform.cam_forward[0],
            frustum.uniform.cam_forward[1],
            frustum.uniform.cam_forward[2],
        );

        let mut cross_form_draw_count: u32 = 0;
        let mut brick_shatter_draw_count: u32 = 0;
        let mut morph_draw_count: u32 = 0;
        let mut multi_morph_particles: Vec<MorphParticle3DGpu> = Vec::new();
        let mut multi_morph_max_arc: f32 = 0.0;
        let mut morphing_card_count: usize = 0;
        let mut gpu_bricks = Vec::new();
        let mut gpu_cards = Vec::new();
        let mut surfel_draws = Vec::new();
        let mut active_surfels_count: usize = 0;
        let mut surfel_morph_draw: Option<(wgpu::BindGroup, u32)> = None;

        if self.surfel_state.surfel_morph.is_some() {
            self.brick_shatter_cache = None;
            let wpp = frustum.uniform.cam_forward[3].max(1e-4);
            surfel_morph_draw = self.surfel_state.prepare_surfel_morph_bind_group(
                &self.device,
                &self.queue,
                &self.surfel_morph_bgl,
                snapshot,
                wpp,
            );
            if let Some((_, cnt)) = &surfel_morph_draw {
                active_surfels_count = *cnt as usize;
            }
        } else if let Some(cf) = &self.cross_form_morph {
            // Case A: Cross-form 3D world-space particle morph replaces bricks & cards.
            self.brick_shatter_cache = None;
            frustum.uniform.morph_params = [cf.blend, cf.arc_strength, cf.style as f32, 0.0];
            cross_form_draw_count = cf.particles_len;
        } else {
            // Case B: Normal frame (bricks + cards / universal shatter & implode / card morph).
            if snapshot.shatter_amount > 0.001 && !snapshot.brick_instances.is_empty() {
                let mode = snapshot.shatter_mode;
                let need_rebuild = match self.brick_shatter_cache {
                    Some((cached_mode, count)) => cached_mode != mode || count == 0,
                    None => true,
                };
                if need_rebuild {
                    let pts = extract_brick_morph_points(bundle, &snapshot.brick_instances, 18_000);
                    let particles = build_world_shatter_particles(&pts, mode);
                    if !particles.is_empty() {
                        if particles.len() > self.particle_morph_cap {
                            self.particle_morph_cap = particles.len().next_power_of_two();
                            self.particle_morph_buf =
                                self.device.create_buffer(&wgpu::BufferDescriptor {
                                    label: Some("voxlet-particle-morph-buf"),
                                    size: (self.particle_morph_cap
                                        * std::mem::size_of::<MorphParticle3DGpu>())
                                        as u64,
                                    usage: wgpu::BufferUsages::VERTEX
                                        | wgpu::BufferUsages::COPY_DST,
                                    mapped_at_creation: false,
                                });
                        }
                        self.queue.write_buffer(
                            &self.particle_morph_buf,
                            0,
                            bytemuck::cast_slice(&particles),
                        );
                        self.brick_shatter_cache = Some((mode, particles.len() as u32));
                    } else {
                        self.brick_shatter_cache = None;
                    }
                }
                if let Some((cached_mode, count)) = self.brick_shatter_cache {
                    let style = if cached_mode == 1 { 1.0 } else { 2.0 };
                    let arc = if cached_mode == 1 { 0.85 } else { 0.65 };
                    frustum.uniform.morph_params = [snapshot.shatter_amount, arc, style, 0.0];
                    brick_shatter_draw_count = count;
                }
            } else {
                self.brick_shatter_cache = None;
            }

            if snapshot.shatter_amount <= 0.001 && snapshot.card_instances.len() == 1 {
                let ci = &snapshot.card_instances[0];
                if ci.is_cross_clip_morph
                    && ci.prev_frame_index != ci.frame_index
                    && ci.frame_blend.abs() > 0.005
                    && (1.0 - ci.frame_blend).abs() > 0.005
                {
                    let c_idx = ci.card_index as usize;
                    if let (Some(meta), Some(card)) = (
                        self.card_frame_offsets.get_mut(c_idx),
                        bundle.cards.get(c_idx),
                    ) {
                        let cw = card.width as usize;
                        let ch = card.height as usize;
                        let fc = card.frame_count();
                        if cw > 0 && ch > 0 && fc > 0 {
                            let fa = (ci.prev_frame_index as usize).min(fc - 1);
                            let fb = (ci.frame_index as usize).min(fc - 1);
                            let key = (c_idx, fa, fb);
                            if let Some(pairs) = cached_card_morph(
                                bundle,
                                meta,
                                key,
                                &mut self.morph_cache,
                                &mut self.morph_uploaded_key,
                            ) {
                                if !pairs.is_empty() {
                                    if pairs.len() > self.morph_inst_cap {
                                        self.morph_inst_cap = pairs.len().next_power_of_two();
                                        self.morph_inst_buf =
                                            self.device.create_buffer(&wgpu::BufferDescriptor {
                                                label: Some("voxlet-morph-inst-buf"),
                                                size: (self.morph_inst_cap
                                                    * std::mem::size_of::<MorphPixelGpu>())
                                                    as u64,
                                                usage: wgpu::BufferUsages::VERTEX
                                                    | wgpu::BufferUsages::COPY_DST,
                                                mapped_at_creation: false,
                                            });
                                        self.morph_uploaded_key = None;
                                    }
                                    if self.morph_uploaded_key != Some(key) {
                                        self.queue.write_buffer(
                                            &self.morph_inst_buf,
                                            0,
                                            bytemuck::cast_slice(pairs),
                                        );
                                        self.morph_uploaded_key = Some(key);
                                    }
                                    let px_sz = (ci.size_voxels.x / (cw as f32))
                                        .max(ci.size_voxels.y / (ch as f32));
                                    frustum.uniform.morph_anchor_yaw = [
                                        ci.anchor_world.x,
                                        ci.anchor_world.y,
                                        ci.anchor_world.z,
                                        ci.yaw,
                                    ];
                                    frustum.uniform.morph_size_pivot = [
                                        ci.size_voxels.x,
                                        ci.size_voxels.y,
                                        meta.pivot_uv[0],
                                        meta.pivot_uv[1],
                                    ];
                                    frustum.uniform.morph_wind_pitch = [
                                        ci.outline_group as f32,
                                        ci.wind_amplitude,
                                        ci.pitch,
                                        ci.roll,
                                    ];
                                    frustum.uniform.morph_params = [
                                        ci.frame_blend,
                                        ci.morph_arc_strength,
                                        px_sz,
                                        (meta.facing_code & 63) as f32,
                                    ];
                                    morph_draw_count = pairs.len() as u32;
                                    morphing_card_count = 1;
                                }
                            }
                        }
                    }
                }
            }

            if brick_shatter_draw_count == 0 {
            gpu_bricks.reserve(snapshot.brick_instances.len());
            for inst in &snapshot.brick_instances {
                let world_center = inst.world_from_local.w_axis.truncate();
                let rel = world_center - frustum.snapped_target;
                let bound_r =
                    (inst.dims[0].max(inst.dims[1]).max(inst.dims[2]) as f32) * 1.2 + 8.0;
                if rel.dot(frustum.cam_right).abs() > frustum.half_w + bound_r
                    || rel.dot(frustum.cam_up).abs() > frustum.half_h + bound_r
                {
                    continue;
                }
                let Some(frames) = self.brick_frame_offsets.get(inst.brick_index as usize) else {
                    continue;
                };
                if frames.is_empty() {
                    continue;
                }
                let f_meta = &frames[(inst.frame_index as usize).min(frames.len() - 1)];
                let w_cols = inst.world_from_local.to_cols_array_2d();
                let inv_cols = inst.local_from_world.to_cols_array_2d();
                let pad = if inst.twist_yaw.abs() > 0.01 {
                    (inst.dims[0].max(inst.dims[1]) as f32) * 0.25
                } else {
                    0.25
                };
                let (rp0, rp1, sparse_flag) = if f_meta.is_sparse_surface {
                    let g0 = (f_meta.grid_dims[0] as u32) | ((f_meta.grid_dims[1] as u32) << 16);
                    let g1 = f_meta.grid_dims[2] as u32;
                    (g0, g1, 1.0f32)
                } else {
                    let p0 = (inst.remap_pair0[0] as u32)
                        | ((inst.remap_pair0[1] as u32) << 8)
                        | ((inst.remap_pair0[2] as u32) << 16)
                        | ((inst.remap_pair0[3] as u32) << 24);
                    let p1 = (inst.remap_pair1[0] as u32)
                        | ((inst.remap_pair1[1] as u32) << 8)
                        | ((inst.remap_pair1[2] as u32) << 16)
                        | ((inst.remap_pair1[3] as u32) << 24);
                    (p0, p1, 0.0f32)
                };

                gpu_bricks.push(BrickInstanceGpu {
                    w_col0: w_cols[0],
                    w_col1: w_cols[1],
                    w_col2: w_cols[2],
                    w_col3: w_cols[3],
                    inv_col0: inv_cols[0],
                    inv_col1: inv_cols[1],
                    inv_col2: inv_cols[2],
                    inv_col3: inv_cols[3],
                    dims_offset: [
                        inst.dims[0] as u32,
                        inst.dims[1] as u32,
                        inst.dims[2] as u32,
                        f_meta.offset_or_word,
                    ],
                    pivot_outline: [
                        inst.pivot[0],
                        inst.pivot[1],
                        inst.pivot[2],
                        inst.outline_group as f32,
                    ],
                    deform_params: [inst.twist_yaw, inst.bend, pad, sparse_flag],
                    remap_packed: [rp0, rp1],
                });
            }

            if gpu_bricks.len() > self.brick_inst_cap {
                self.brick_inst_cap = gpu_bricks.len().next_power_of_two();
                self.brick_inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("voxlet-brick-inst-buf"),
                    size: (self.brick_inst_cap * std::mem::size_of::<BrickInstanceGpu>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            if !gpu_bricks.is_empty() {
                self.queue
                    .write_buffer(&self.brick_inst_buf, 0, bytemuck::cast_slice(&gpu_bricks));
            }
            }

            let allow_multi_morph = snapshot.shatter_amount <= 0.001 && morph_draw_count == 0;
            if morph_draw_count == 0 {
                gpu_cards.reserve(snapshot.card_instances.len());
                for ci in &snapshot.card_instances {
                let rel = ci.anchor_world - frustum.snapped_target;
                let bound_r = ci.size_voxels.max_element() + 8.0;
                if rel.dot(frustum.cam_right).abs() > frustum.half_w + bound_r
                    || rel.dot(frustum.cam_up).abs() > frustum.half_h + bound_r
                {
                    continue;
                }
                let c_idx = ci.card_index as usize;
                let Some(meta) = self.card_frame_offsets.get_mut(c_idx) else {
                    continue;
                };
                if meta.frame_offsets.is_empty() {
                    continue;
                }

                if allow_multi_morph
                    && ci.is_cross_clip_morph
                    && ci.prev_frame_index != ci.frame_index
                    && ci.frame_blend > 0.005
                    && ci.frame_blend < 0.995
                {
                    if let Some(card) = bundle.cards.get(c_idx) {
                        let cw = card.width as usize;
                        let ch = card.height as usize;
                        let fc = card.frame_count();
                        if cw > 0 && ch > 0 && fc > 0 {
                            let fa = (ci.prev_frame_index as usize).min(fc - 1);
                            let fb = (ci.frame_index as usize).min(fc - 1);
                            let key = (c_idx, fa, fb);
                            if let Some(pairs) = cached_card_morph(
                                bundle,
                                meta,
                                key,
                                &mut self.morph_cache,
                                &mut self.morph_uploaded_key,
                            ) {
                                if !pairs.is_empty() {
                                    let px_sz = (ci.size_voxels.x / (cw as f32))
                                        .max(ci.size_voxels.y / (ch as f32));
                                    project_morph_table_to_world_particles(
                                        pairs,
                                        ci,
                                        meta.pivot_uv,
                                        px_sz,
                                        frustum.cam_right,
                                        frustum.cam_up,
                                        cam_forward,
                                        &mut multi_morph_particles,
                                    );
                                    multi_morph_max_arc =
                                        multi_morph_max_arc.max(ci.morph_arc_strength);
                                    morphing_card_count += 1;
                                    continue;
                                }
                            }
                        }
                    }
                }

                let f_off = meta.frame_offsets
                    [(ci.frame_index as usize).min(meta.frame_offsets.len() - 1)];
                let prev_f_off = meta.frame_offsets
                    [(ci.prev_frame_index as usize).min(meta.frame_offsets.len() - 1)];
                let blend_u16 = (ci.frame_blend.clamp(0.0, 1.0) * 65535.0).round() as u32;
                let ffd_z = (pack_snorm_i16(ci.ffd_bend) as u32)
                    | ((pack_snorm_i16(ci.ffd_squash) as u32) << 16);
                let ffd_w = (pack_snorm_i16(ci.ffd_hair_wave) as u32)
                    | ((pack_unorm_u16(ci.ffd_blink) as u32) << 16);
                gpu_cards.push(CardInstanceGpu {
                    anchor_yaw: [
                        ci.anchor_world.x,
                        ci.anchor_world.y,
                        ci.anchor_world.z,
                        ci.yaw,
                    ],
                    size_pivot: [
                        ci.size_voxels.x,
                        ci.size_voxels.y,
                        meta.pivot_uv[0],
                        meta.pivot_uv[1],
                    ],
                    tex_meta: [
                        (meta.width & 0xFFFF) | ((meta.height & 0xFFFF) << 16),
                        meta.palette_word_offset,
                        f_off,
                        ((ci.outline_group as u32) << 8) | (meta.facing_code & 255),
                    ],
                    wind_pitch: [ci.wind_phase, ci.wind_amplitude, ci.pitch, ci.roll],
                    blend_meta: [prev_f_off, blend_u16, ffd_z, ffd_w],
                });
            }

            if !multi_morph_particles.is_empty() {
                frustum.uniform.morph_params = [0.0, multi_morph_max_arc, 0.0, 1.0];
                if multi_morph_particles.len() > self.particle_morph_cap {
                    self.particle_morph_cap = multi_morph_particles.len().next_power_of_two();
                    self.particle_morph_buf =
                        self.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("voxlet-particle-morph-buf"),
                            size: (self.particle_morph_cap
                                * std::mem::size_of::<MorphParticle3DGpu>())
                                as u64,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                }
                self.queue.write_buffer(
                    &self.particle_morph_buf,
                    0,
                    bytemuck::cast_slice(&multi_morph_particles),
                );
            }

            if gpu_cards.len() > self.card_inst_cap {
                self.card_inst_cap = gpu_cards.len().next_power_of_two();
                self.card_inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("voxlet-card-inst-buf"),
                    size: (self.card_inst_cap * std::mem::size_of::<CardInstanceGpu>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            if !gpu_cards.is_empty() {
                self.queue
                    .write_buffer(&self.card_inst_buf, 0, bytemuck::cast_slice(&gpu_cards));
            }
            }
        }

        // Prepare hollow 3D surface particle (`SurfelAsset`) draws when not in cross-form morph.
        if surfel_morph_draw.is_none() && cross_form_draw_count == 0 {
            let (draws, active_cnt) = self.surfel_state.prepare_draws(
                &self.device,
                &self.queue,
                &self.surfel_draw_bgl,
                &self.surfel_compute_bgl,
                &self.surfel_pre_bgl,
                snapshot,
                &frustum,
            );
            surfel_draws = draws;
            active_surfels_count = active_cnt;
        }

        // Write camera uniform ONCE per frame before command submission.
        self.queue
            .write_buffer(&self.cam_ubuf, 0, bytemuck::bytes_of(&frustum.uniform));

        let targets = self.targets.as_ref().unwrap();
        if let Some([x0, y0, x1, y1]) = overlay::update_pixel_overlay(
            &mut self.overlay_rgba_buf,
            &mut self.overlay_dirty_rect,
            vw,
            vh,
            Mat4::from_cols_array_2d(&frustum.uniform.view_proj),
            &snapshot.speech_bubbles,
            &snapshot.emotion_bursts,
        ) {
            // Keep the full canvas row stride to avoid repacking the dirty rectangle.
            let start = ((y0 * vw + x0) * 4) as usize;
            let end = (((y1 - 1) * vw + x1) * 4) as usize;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &targets.overlay_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: x0, y: y0, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &self.overlay_rgba_buf[start..end],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(vw * 4),
                    rows_per_image: Some(y1 - y0),
                },
                wgpu::Extent3d {
                    width: x1 - x0,
                    height: y1 - y0,
                    depth_or_array_layers: 1,
                },
            );
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-frame-encoder"),
            });

        // Optional P1 Compute pre-transform + visibility compaction pass (runs before G-Buffer pass).
        if surfel_draws.iter().any(|d| d.use_compute) {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("voxlet-surfel-compute-pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.surfel_compute_pipeline);
            cpass.set_bind_group(0, &self.surfel_cam_bg, &[]);
            for draw in &surfel_draws {
                if draw.use_compute {
                    if let Some(cbg) = &draw.compute_bg {
                        cpass.set_bind_group(1, cbg.as_ref(), &[]);
                        let groups = draw.active_count.div_ceil(128);
                        cpass.dispatch_workgroups(groups.max(1), 1, 1);
                    }
                }
            }
        }

        let mut visible_chunks = 0usize;
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-gbuffer-pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.albedo_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.normal_ao_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.id_mat_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            rpass.set_bind_group(0, &self.scene_bg, &[]);

            rpass.set_pipeline(&self.chunk_pipeline);
            for cm in &self.chunk_meshes {
                let center = (cm.aabb_min + cm.aabb_max) * 0.5;
                let radius = cm.aabb_max.distance(cm.aabb_min) * 0.5;
                if (center - frustum.snapped_target)
                    .dot(frustum.cam_right)
                    .abs()
                    > frustum.half_w + radius + 32.0
                {
                    continue;
                }
                visible_chunks += 1;
                rpass.set_vertex_buffer(0, cm.vertex_buf.slice(..));
                rpass.set_index_buffer(cm.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..cm.index_count, 0, 0..1);
            }

            if let Some((ref morph_bg, pair_cnt)) = surfel_morph_draw {
                rpass.set_pipeline(&self.surfel_morph_pipeline);
                rpass.set_bind_group(0, &self.surfel_cam_bg, &[]);
                rpass.set_bind_group(1, morph_bg, &[]);
                rpass.draw(0..4, 0..pair_cnt);
            } else if cross_form_draw_count > 0 {
                rpass.set_pipeline(&self.particle_morph_pipeline);
                rpass.set_vertex_buffer(0, self.particle_morph_buf.slice(..));
                rpass.draw(0..6, 0..cross_form_draw_count);
            } else {
                if surfel_draws.iter().any(|d| !d.use_ewa) {
                    rpass.set_bind_group(0, &self.surfel_cam_bg, &[]);
                    for draw in &surfel_draws {
                        if draw.use_ewa {
                            continue;
                        }
                        if draw.use_compute {
                            if let Some(pbg) = &draw.pre_bg {
                                rpass.set_pipeline(&self.surfel_pre_pipeline);
                                rpass.set_bind_group(1, pbg.as_ref(), &[]);
                                rpass.draw_indirect(&self.surfel_state.indirect_buf, 0);
                            }
                        } else if draw.use_point_list {
                            if let Some(dbg) = &draw.draw_bg {
                                rpass.set_pipeline(&self.surfel_point_pipeline);
                                rpass.set_bind_group(1, dbg.as_ref(), &[]);
                                rpass.draw(0..draw.active_count, 0..1);
                            }
                        } else if let Some(dbg) = &draw.draw_bg {
                            rpass.set_pipeline(&self.surfel_quad_pipeline);
                            rpass.set_bind_group(1, dbg.as_ref(), &[]);
                            rpass.draw(0..draw.vertex_count, 0..draw.active_count);
                        }
                    }
                    rpass.set_bind_group(0, &self.scene_bg, &[]);
                }
                if brick_shatter_draw_count > 0 {
                    rpass.set_pipeline(&self.particle_morph_pipeline);
                    rpass.set_vertex_buffer(0, self.particle_morph_buf.slice(..));
                    rpass.draw(0..6, 0..brick_shatter_draw_count);
                } else if !gpu_bricks.is_empty() {
                    rpass.set_pipeline(&self.brick_pipeline);
                    rpass.set_vertex_buffer(0, self.cube_vbuf.slice(..));
                    rpass.set_vertex_buffer(1, self.brick_inst_buf.slice(..));
                    rpass.set_index_buffer(self.cube_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rpass.draw_indexed(0..36, 0, 0..(gpu_bricks.len() as u32));
                }

                if snapshot.shatter_amount > 0.001 && !gpu_cards.is_empty() {
                    rpass.set_pipeline(&self.shatter_pipeline);
                    rpass.set_vertex_buffer(0, self.card_inst_buf.slice(..));
                    for (ci_idx, card) in gpu_cards.iter().enumerate() {
                        let w = card.tex_meta[0] & 0xFFFF;
                        let h = card.tex_meta[0] >> 16;
                        let verts = w.saturating_mul(h).saturating_mul(6);
                        if verts > 0 {
                            rpass.draw(0..verts, ci_idx as u32..(ci_idx as u32 + 1));
                        }
                    }
                } else if morph_draw_count > 0 {
                    rpass.set_pipeline(&self.morph_pipeline);
                    rpass.set_vertex_buffer(0, self.morph_inst_buf.slice(..));
                    rpass.draw(0..6, 0..morph_draw_count);
                } else {
                    if !gpu_cards.is_empty() {
                        rpass.set_pipeline(&self.card_pipeline);
                        rpass.set_vertex_buffer(0, self.quad_vbuf.slice(..));
                        rpass.set_vertex_buffer(1, self.card_inst_buf.slice(..));
                        rpass.set_index_buffer(self.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                        rpass.draw_indexed(0..CARD_GRID_INDEX_COUNT, 0, 0..(gpu_cards.len() as u32));
                    }
                    if !multi_morph_particles.is_empty() {
                        rpass.set_pipeline(&self.particle_morph_pipeline);
                        rpass.set_vertex_buffer(0, self.particle_morph_buf.slice(..));
                        rpass.draw(0..6, 0..(multi_morph_particles.len() as u32));
                    }
                }
            }
        }

        // 2-Pass EWA 3D Surface Splatting + G-Buffer Resolve (runs only when intact surfels exist).
        if surfel_draws.iter().any(|d| d.use_ewa) {
            {
                let mut ewa_dpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("voxlet-surfel-ewa-depth-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.ewa_id_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &targets.depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                ewa_dpass.set_bind_group(0, &self.surfel_cam_bg, &[]);
                for draw in &surfel_draws {
                    if !draw.use_ewa {
                        continue;
                    }
                    if draw.use_compute {
                        if let Some(pbg) = &draw.pre_bg {
                            ewa_dpass.set_pipeline(&self.surfel_pre_ewa_depth_pipeline);
                            ewa_dpass.set_bind_group(1, pbg.as_ref(), &[]);
                            ewa_dpass.draw_indirect(&self.surfel_state.indirect_buf, 0);
                        }
                    } else if let Some(dbg) = &draw.draw_bg {
                        ewa_dpass.set_pipeline(&self.surfel_ewa_depth_pipeline);
                        ewa_dpass.set_bind_group(1, dbg.as_ref(), &[]);
                        ewa_dpass.draw(0..draw.vertex_count, 0..draw.active_count);
                    }
                }
            }

            {
                let mut ewa_apass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("voxlet-surfel-ewa-accum-pass"),
                    color_attachments: &[
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.ewa_albedo_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.ewa_normal_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.ewa_pbr_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                    ],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &targets.depth_view,
                        depth_ops: None,
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                ewa_apass.set_bind_group(0, &self.surfel_cam_bg, &[]);
                for draw in &surfel_draws {
                    if !draw.use_ewa {
                        continue;
                    }
                    if draw.use_compute {
                        if let Some(pbg) = &draw.pre_bg {
                            ewa_apass.set_pipeline(&self.surfel_pre_ewa_accum_pipeline);
                            ewa_apass.set_bind_group(1, pbg.as_ref(), &[]);
                            ewa_apass.draw_indirect(&self.surfel_state.indirect_buf, 0);
                        }
                    } else if let Some(dbg) = &draw.draw_bg {
                        ewa_apass.set_pipeline(&self.surfel_ewa_accum_pipeline);
                        ewa_apass.set_bind_group(1, dbg.as_ref(), &[]);
                        ewa_apass.draw(0..draw.vertex_count, 0..draw.active_count);
                    }
                }
            }

            {
                let mut ewa_rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("voxlet-surfel-ewa-resolve-pass"),
                    color_attachments: &[
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.albedo_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.normal_ao_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.id_mat_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                    ],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                ewa_rpass.set_pipeline(&self.surfel_ewa_resolve_pipeline);
                ewa_rpass.set_bind_group(0, &targets.ewa_resolve_bind_group, &[]);
                ewa_rpass.draw(0..3, 0..1);
            }
        }

        {
            let mut cpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-composite-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.composite_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            cpass.set_pipeline(&self.composite_pipeline);
            cpass.set_bind_group(0, &self.scene_bg, &[]);
            cpass.set_bind_group(1, &targets.gbuf_read_bind_group, &[]);
            cpass.draw(0..3, 0..1);
        }

        {
            let mut bpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-blit-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            bpass.set_pipeline(&self.blit_pipeline);
            bpass.set_bind_group(0, &targets.blit_bind_group, &[]);
            bpass.draw(0..3, 0..1);
        }

        self.queue.submit(std::iter::once(encoder.finish()));

        RenderStats {
            visible_chunks,
            total_chunks: self.chunk_meshes.len(),
            brick_instances: gpu_bricks.len(),
            card_instances: gpu_cards.len() + morphing_card_count,
            surfel_instances: surfel_draws.len() + usize::from(surfel_morph_draw.is_some()),
            active_surfels: active_surfels_count,
            virtual_width: vw,
            virtual_height: vh,
        }
    }

    pub fn render_rgba8_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        let out_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-headless-out-tex"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let stats = self.render_to_view(bundle, snapshot, &out_view, width, height);
        let rgba = readback_texture_rgba8(&self.device, &self.queue, &out_tex, width, height)?;
        Ok((rgba, stats))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{
        ActorBehavior, BoneVisual, BundleMetadata, CameraPreset, EnvironmentSpec, LoopMode,
        MaterialPalette, MotionClip3D, RigBoneSpec, RigTemplate, SceneActorSpec, SurfaceMode,
    };
    use voxlet_sim::packet::HostPacket;
    use voxlet_sim::VoxletSimulation;

    fn make_card_test_bundle() -> VoxletWorldBundle {
        let mut rgba = vec![0u8; 16 * 16 * 4];
        for y in 2..14 {
            for x in 3..13 {
                let idx = (y * 16 + x) * 4;
                // Distinct dark eye band around y=4..6 (uv.y ~ 0.25..0.38)
                let col = if (4..=5).contains(&y) && (x == 6 || x == 9) {
                    [20, 20, 30, 255]
                } else {
                    [235, 195, 165, 255]
                };
                rgba[idx..idx + 4].copy_from_slice(&col);
            }
        }
        VoxletWorldBundle {
            meta: BundleMetadata {
                id: "gpu_ffd_overlay_test".into(),
                title: "GPU FFD & Overlay Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette {
                name: "default".into(),
                slots: Vec::new(),
            },
            environment: EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks: Vec::new(),
            cards: vec![PixelCardAsset {
                id: "hero_card".into(),
                width: 16,
                height: 16,
                pivot_uv: [0.5, 0.0],
                facing: CardFacing::CameraBillboardYaw,
                frames: Vec::new(),
                rgba_frames: vec![rgba],
                card_palette: Vec::new(),
                indexed_delta_frames: Vec::new(),
            }],
            placed_cards: Vec::new(),
            rigs: vec![RigTemplate {
                id: "hero_rig".into(),
                bones: vec![RigBoneSpec {
                    id: "root".into(),
                    parent_index: None,
                    rest_offset: [0.0, 0.0, 0.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::PixelCard {
                        card_id: "hero_card".into(),
                        size_voxels: [16.0, 16.0],
                    },
                }],
                clips: vec![MotionClip3D {
                    id: "idle".into(),
                    duration_ms: 1000,
                    mode: LoopMode::Loop,
                    art_tick_hz: 0,
                    tracks: Vec::new(),
                }],
                walk_reference_speed: 12.0,
                sockets: Vec::new(),
            }],
            splines: Vec::new(),
            actors: vec![SceneActorSpec {
                id: "pet_0".into(),
                role_tag: "agent".into(),
                rig_id: "hero_rig".into(),
                initial_position: [0.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 1,
                palette_remap: Vec::new(),
                visual_overrides: Vec::new(),
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: Vec::new(),
            camera_presets: vec![CameraPreset {
                id: "hero".into(),
                name: "Hero".into(),
                target: [0.0, 0.0, 10.0],
                yaw_rad: 0.0,
                pitch_rad: 0.2,
                ortho_height_voxels: 42.0,
            }],
            scroll_tour: Vec::new(),
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        }
    }

    fn new_headless_or_skip(pixel_upscale: u32) -> Option<VoxletGpuRenderer> {
        match VoxletGpuRenderer::new_headless(pixel_upscale) {
            Ok(renderer) => Some(renderer),
            Err(GpuError::NoAdapter) => {
                eprintln!("skipping headless GPU test: no compatible wgpu adapter available");
                None
            }
            Err(err) => panic!(
                "headless wgpu renderer and WGSL shader compilation should succeed: {err:?}"
            ),
        }
    }

    #[test]
    fn surfel_shaders_validate_without_adapter() {
        use wgpu::naga::{front::wgsl, valid::*};

        for shader in [
            include_str!("shaders/surfel.wgsl"),
            include_str!("shaders/surfel_morph.wgsl"),
        ] {
            let source = format!("{}\n{shader}", include_str!("shaders/common.wgsl"));
            let module = wgsl::parse_str(&source)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
            let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
            #[cfg(target_os = "macos")]
            {
                use wgpu::naga::back::msl;
                // Naga's default MSL 1.0 cannot express the vertex instance index.
                let options = msl::Options {
                    lang_version: (2, 0),
                    ..Default::default()
                };
                let (_, translated) =
                    msl::write_string(&module, &info, &options, &Default::default()).unwrap();
                for entry in translated.entry_point_names {
                    entry.unwrap();
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = info;
        }
    }

    #[test]
    fn voxel_pool_streams_indexed_frames_and_checks_both_padded_limits() {
        let mut bundle = make_card_test_bundle();
        let card = &mut bundle.cards[0];
        card.width = 3;
        card.height = 1;
        card.rgba_frames.clear();
        card.card_palette = vec![[0; 4], [42, 22, 11, 128]];
        card.indexed_delta_frames = vec![vec![0, 1, 0], vec![1, 0, 1]];
        let mut limits = wgpu::Limits {
            max_buffer_size: 1032,
            max_storage_buffer_binding_size: 1032,
            ..Default::default()
        };
        let mut upload = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits).unwrap();
        assert_eq!(upload.pool_bytes.len(), 1032);
        assert_eq!(&upload.pool_bytes[4..8], &[42, 22, 11, 128]);
        assert_eq!(&upload.pool_bytes[1024..], &[0, 1, 0, 1, 1, 1, 0, 0]);
        let meta = &mut upload.card_frame_offsets[0];
        assert_eq!(meta.frame_offsets, [1024, 1027]);
        let card = &bundle.cards[0];
        let mut frames = meta.accessor.as_mut().unwrap().frames(card);
        let [a, b] = resolve_card_frame_rgba8(&bundle, card, Some(&mut frames), [1, 0]).unwrap();
        let expected = card.decode_all_true_color_frames_rgba();
        assert_eq!(a.as_ref(), expected[1]);
        assert_eq!(b.as_ref(), expected[0]);

        for (storage, buffer) in [(1031, 1032), (1032, 1031)] {
            limits.max_storage_buffer_binding_size = storage;
            limits.max_buffer_size = buffer;
            assert!(matches!(
                VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits),
                Err(GpuError::PoolTooLarge {
                    bytes: 1032,
                    limit: 1031
                })
            ));
        }
        bundle.cards[0].width = u16::MAX;
        bundle.cards[0].height = u16::MAX;
        assert!(matches!(
            VoxletGpuRenderer::prepare_voxel_pool(&bundle, &wgpu::Limits::default()),
            Err(GpuError::PoolTooLarge { .. })
        ));
        bundle.cards.clear();
        let empty = VoxletGpuRenderer::prepare_voxel_pool(&bundle, &limits).unwrap();
        assert_eq!(empty.pool_bytes, [0; 16]);
    }

    #[test]
    fn headless_gpu_shaders_ffd_card_and_overlay_render_cleanly() {
        let Some(mut renderer) = new_headless_or_skip(2) else {
            return;
        };
        let bundle = make_card_test_bundle();
        renderer.upload_bundle(&bundle);

        let mut sim = VoxletSimulation::new(bundle.clone());
        sim.apply_packet(HostPacket::SetLookAt {
            actor_id: "pet_0".into(),
            x: 0.75,
            y: 0.0,
        });
        sim.apply_packet(HostPacket::SetAudioLevel {
            actor_id: "pet_0".into(),
            level: 0.6,
        });
        let base_snap = sim.step(100.0);
        let (base_rgba, stats) = renderer
            .render_rgba8_frame(&bundle, &base_snap, 320, 240)
            .expect("baseline FFD card render should succeed");
        assert_eq!(stats.card_instances, 1);
        assert_eq!(stats.virtual_width, 160);
        assert_eq!(stats.virtual_height, 120);
        assert!(renderer.overlay_dirty_rect.is_none());

        // Activate speech bubble + emotion burst and render with overlay
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "pet_0".into(),
            text: "Hello Voxlet!".into(),
            emoji: Some("sparkle".into()),
            duration_ms: 500,
        });
        sim.apply_packet(HostPacket::SetEmotion {
            actor_id: "pet_0".into(),
            emotion: "love".into(),
            intensity: 1.0,
        });
        let ov_snap = sim.step(120.0);
        assert!(!ov_snap.speech_bubbles.is_empty());
        assert!(!ov_snap.emotion_bursts.is_empty());
        let (ov_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &ov_snap, 320, 240)
            .expect("overlay render should succeed");
        let [x0, y0, x1, y1] = renderer.overlay_dirty_rect.unwrap();
        assert!(x1 - x0 < 160 && y1 - y0 < 120);
        assert_ne!(
            base_rgba, ov_rgba,
            "overlay bubble/burst must visibly change the blitted output frame"
        );

        // Clear overlay and verify dirty flag resets cleanly
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "*".into(),
            text: String::new(),
            emoji: None,
            duration_ms: 0,
        });
        sim.apply_packet(HostPacket::SetEmotion {
            actor_id: "*".into(),
            emotion: String::new(),
            intensity: 0.0,
        });
        let cleared_snap = sim.step(16.0);
        assert!(cleared_snap.speech_bubbles.is_empty());
        assert!(cleared_snap.emotion_bursts.is_empty());
        let (cleared_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &cleared_snap, 320, 240)
            .expect("post-clear render should succeed");
        assert!(renderer.overlay_dirty_rect.is_none());

        assert!(renderer.overlay_rgba_buf.iter().all(|&byte| byte == 0));
        let (clean_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &base_snap, 320, 240)
            .unwrap();
        assert_eq!(
            clean_rgba, base_rgba,
            "clearing must leave no overlay pixels"
        );
        assert_ne!(cleared_rgba, ov_rgba);

        // Verify blink shader changes rendered output inside the eye band when ffd_blink > 0.15
        let mut open_snap = cleared_snap.clone();
        open_snap.card_instances[0].ffd_bend = 0.0;
        open_snap.card_instances[0].ffd_squash = 0.0;
        open_snap.card_instances[0].ffd_hair_wave = 0.0;
        open_snap.card_instances[0].ffd_blink = 0.0;
        let (open_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &open_snap, 320, 240)
            .expect("open-eye card render should succeed");

        let mut blink_snap = open_snap.clone();
        blink_snap.card_instances[0].ffd_blink = 0.9;
        let (blink_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &blink_snap, 320, 240)
            .expect("blinked card render should succeed");
        assert_ne!(
            open_rgba, blink_rgba,
            "ffd_blink > 0.15 must visibly compress eye-band texels"
        );

        let mut bent_snap = open_snap;
        bent_snap.card_instances[0].ffd_bend = 0.85;
        bent_snap.card_instances[0].ffd_squash = 0.6;
        let (bent_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &bent_snap, 320, 240)
            .expect("FFD deformed card render should succeed");
        assert_ne!(
            open_rgba, bent_rgba,
            "2D FFD bend/squash on 8x8 grid must visibly deform the card"
        );
    }

    #[test]
    fn ffd_pack_helpers_round_trip_signed_and_unsigned_ranges() {
        let unpack_snorm16 = |bits: u32| -> f32 {
            let v = bits & 65535;
            let s = if v >= 32768 { v as i32 - 65536 } else { v as i32 };
            s as f32 / 32767.0
        };
        for &val in &[-1.0f32, -0.5, 0.0, 0.25, 1.0] {
            let packed = pack_snorm_i16(val) as u32;
            assert!((unpack_snorm16(packed) - val).abs() < 1e-4);
        }
        assert_eq!(pack_unorm_u16(-0.5), 0);
        assert_eq!(pack_unorm_u16(0.0), 0);
        assert_eq!(pack_unorm_u16(1.0), 65535);
        assert_eq!(pack_unorm_u16(1.5), 65535);
    }

    #[test]
    fn perspective_parallax_brick_dda_renders_non_empty_pixels() {
        use voxlet_format::{
            encode_octahedral_normal, MaterialKind, MaterialSlot, SparseSurfaceVolume,
            VoxelBrickAsset, VoxelBrickFrame, WaterRegionSpec,
        };

        let mut palette = MaterialPalette::default();
        palette.set_slot(
            1,
            MaterialSlot {
                albedo_rgba: [224, 72, 54, 255],
                night_rgba: [150, 48, 38, 255],
                emissive: 0,
                roughness: 180,
                wind_weight: 0,
                kind: MaterialKind::Solid,
            },
        );

        let dense_brick = VoxelBrickAsset {
            id: "dense_cube".into(),
            dims: [8, 8, 8],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "idle".into(),
                voxels: vec![1u8; 8 * 8 * 8],
                sparse_surface: None,
            }],
        };

        let mut sparse_block = vec![0u32; 1024];
        let oct = encode_octahedral_normal([0.0, -0.6, 0.8]);
        let rgba_word = u32::from_le_bytes([56, 148, 238, 255]);
        let norm_word = (oct[0] as u32) | ((oct[1] as u32) << 8) | (120u32 << 16);
        for z in 1..7usize {
            for y in 1..7usize {
                for x in 1..7usize {
                    let w_idx = ((z * 8 + y) * 8 + x) * 2;
                    sparse_block[w_idx] = rgba_word;
                    sparse_block[w_idx + 1] = norm_word;
                }
            }
        }
        let sparse_brick = VoxelBrickAsset {
            id: "sparse_cube".into(),
            dims: [8, 8, 8],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "idle".into(),
                voxels: Vec::new(),
                sparse_surface: Some(SparseSurfaceVolume {
                    grid_dims: [1, 1, 1],
                    macro_cells: vec![0],
                    blocks: vec![sparse_block],
                }),
            }],
        };

        let make_brick_rig = |rig_id: &str, brick_id: &str| RigTemplate {
            id: rig_id.into(),
            bones: vec![RigBoneSpec {
                id: "body".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::Brick {
                    brick_id: brick_id.into(),
                    default_frame: 0,
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: Vec::new(),
            }],
            walk_reference_speed: 10.0,
            sockets: Vec::new(),
        };

        let mut env = EnvironmentSpec {
            silk_bg_day_rgba: [18, 22, 30, 255],
            silk_bg_night_rgba: [10, 12, 18, 255],
            ..EnvironmentSpec::default()
        };
        env.water = None;

        let mut bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "gpu_persp_brick_test".into(),
                title: "Perspective Brick DDA Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette,
            environment: env,
            chunks: Vec::new(),
            bricks: vec![dense_brick, sparse_brick],
            cards: Vec::new(),
            placed_cards: Vec::new(),
            rigs: vec![
                make_brick_rig("dense_rig", "dense_cube"),
                make_brick_rig("sparse_rig", "sparse_cube"),
            ],
            splines: Vec::new(),
            actors: vec![
                SceneActorSpec {
                    id: "dense_actor".into(),
                    role_tag: "prop".into(),
                    rig_id: "dense_rig".into(),
                    initial_position: [-7.0, -8.0, 2.0],
                    initial_yaw: 0.2,
                    scale: 1.0,
                    surface_mode: SurfaceMode::Free3D,
                    outline_group: 2,
                    palette_remap: Vec::new(),
                    visual_overrides: Vec::new(),
                    behavior: ActorBehavior::Stationary {
                        clip_id: "idle".into(),
                        phase_offset_ms: 0,
                    },
                },
                SceneActorSpec {
                    id: "sparse_actor".into(),
                    role_tag: "prop".into(),
                    rig_id: "sparse_rig".into(),
                    initial_position: [7.0, 8.0, 2.0],
                    initial_yaw: -0.2,
                    scale: 1.0,
                    surface_mode: SurfaceMode::Free3D,
                    outline_group: 3,
                    palette_remap: Vec::new(),
                    visual_overrides: Vec::new(),
                    behavior: ActorBehavior::Stationary {
                        clip_id: "idle".into(),
                        phase_offset_ms: 0,
                    },
                },
            ],
            director_cues: Vec::new(),
            camera_presets: vec![CameraPreset {
                id: "hero".into(),
                name: "Hero".into(),
                target: [0.0, 0.0, 6.0],
                yaw_rad: 0.0,
                pitch_rad: 0.38,
                ortho_height_voxels: 36.0,
            }],
            scroll_tour: Vec::new(),
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        };

        let Some(mut renderer) = new_headless_or_skip(2) else {
            return;
        };
        renderer.upload_bundle(&bundle);

        let mut sim = VoxletSimulation::new(bundle.clone());
        let mut ortho_snap = sim.evaluate_snapshot();
        ortho_snap.parallax_strength = 0.0;
        let (ortho_rgba, ortho_stats) = renderer
            .render_rgba8_frame(&bundle, &ortho_snap, 320, 240)
            .expect("orthographic brick render should succeed");
        assert_eq!(ortho_stats.brick_instances, 2);

        let mut persp_snap = ortho_snap.clone();
        persp_snap.parallax_strength = 0.5;
        let (persp_rgba, persp_stats) = renderer
            .render_rgba8_frame(&bundle, &persp_snap, 320, 240)
            .expect("perspective-parallax brick DDA render should succeed");
        assert_eq!(persp_stats.brick_instances, 2);

        let bg = [18u8, 22, 30];
        let non_bg_pixels = persp_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                px[0].abs_diff(bg[0]) > 4
                    || px[1].abs_diff(bg[1]) > 4
                    || px[2].abs_diff(bg[2]) > 4
            })
            .count();
        assert!(
            non_bg_pixels > 400,
            "expected substantial non-background brick pixels under parallax_strength=0.5, got {non_bg_pixels}"
        );
        assert_ne!(
            ortho_rgba, persp_rgba,
            "perspective parallax rays must visibly shift depth-offset bricks relative to ortho"
        );

        // Also exercise the perspective water intersection path in composite.wgsl.
        bundle.environment.water = Some(WaterRegionSpec {
            x_min: -40.0,
            x_max: 40.0,
            y_min: -40.0,
            y_max: 40.0,
            surface_z: 1.0,
            flow_velocity: [1.0, 0.0],
            deep_color_rgba: [24, 68, 108, 255],
            shallow_color_rgba: [48, 128, 168, 255],
            foam_color_rgba: [230, 240, 245, 255],
            reflection_strength: 0.5,
        });
        let (water_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &persp_snap, 320, 240)
            .expect("perspective-parallax water composite render should succeed");
        assert_ne!(
            persp_rgba, water_rgba,
            "water plane intersection under parallax_strength=0.5 must render visibly"
        );

        // Verify universal 3D brick Shatter (mode=0) & Singularity/Implode (mode=1) dissolve dense + sparse 3D bricks
        bundle.environment.water = None;
        let mut shatter_snap = ortho_snap.clone();
        shatter_snap.shatter_mode = 0;
        shatter_snap.shatter_amount = 0.55;
        let (shatter_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &shatter_snap, 320, 240)
            .expect("3D brick shatter render should succeed");
        assert_ne!(
            ortho_rgba, shatter_rgba,
            "3D brick shatter must visibly explode dense and sparse 3D voxels"
        );

        let mut implode_snap = ortho_snap;
        implode_snap.shatter_mode = 1;
        implode_snap.shatter_amount = 0.65;
        let (implode_rgba, _) = renderer
            .render_rgba8_frame(&bundle, &implode_snap, 320, 240)
            .expect("3D brick implode/singularity render should succeed");
        assert_ne!(
            shatter_rgba, implode_rgba,
            "3D brick singularity implode must visibly differ from outward shatter"
        );
    }

    #[test]
    fn indexed_delta_card_renders_exact_true_color_pixels_blend_shatter_and_morph() {
        let mut rgba_bundle = make_card_test_bundle();
        // Add a second distinct animation frame so XOR-delta decoding, dual-frame blend,
        // cross-clip morph, and shatter are all verified end-to-end.
        let mut frame1 = vec![0u8; 16 * 16 * 4];
        for y in 2..14 {
            for x in 3..13 {
                let idx = (y * 16 + x) * 4;
                let col = if (5..=6).contains(&y) && (x == 6 || x == 9) {
                    [20, 20, 30, 255]
                } else if y >= 10 {
                    [44, 152, 224, 255]
                } else {
                    [235, 195, 165, 255]
                };
                frame1[idx..idx + 4].copy_from_slice(&col);
            }
        }
        rgba_bundle.cards[0].rgba_frames.push(frame1);

        let mut indexed_bundle = rgba_bundle.clone();
        indexed_bundle.cards[0].encode_indexed_delta(255);
        assert!(indexed_bundle.cards[0].is_indexed_palette());
        assert!(indexed_bundle.cards[0].is_true_color());
        assert!(indexed_bundle.cards[0].rgba_frames.is_empty());
        assert_eq!(indexed_bundle.cards[0].frame_count(), 2);

        // Verify CPU morph point extraction parity (used by cross-form morph).
        let mut sim = VoxletSimulation::new(rgba_bundle.clone());
        let mut snap = sim.evaluate_snapshot();
        let (cam_r, cam_u, cam_f) = crate::morph::camera_basis_from_state(snap.camera);
        let pts_rgba = crate::morph::extract_card_world_points(
            &rgba_bundle,
            &snap.card_instances[0],
            1,
            cam_r,
            cam_u,
            cam_f,
        );
        let pts_indexed = crate::morph::extract_card_world_points(
            &indexed_bundle,
            &snap.card_instances[0],
            1,
            cam_r,
            cam_u,
            cam_f,
        );
        assert!(!pts_indexed.is_empty());
        assert_eq!(pts_rgba.len(), pts_indexed.len());
        for (a, b) in pts_rgba.iter().zip(pts_indexed.iter()) {
            assert_eq!(a.rgba, b.rgba);
            assert_eq!(a.pos, b.pos);
        }

        let Some(mut renderer) = new_headless_or_skip(2) else {
            return;
        };

        // 1. Render raw RGBA8 baseline across frame 0, frame 1, blended+lit, and morph.
        renderer.upload_bundle(&rgba_bundle);
        snap.card_instances[0].frame_index = 0;
        snap.card_instances[0].prev_frame_index = 0;
        snap.card_instances[0].frame_blend = 0.0;
        let (rgba_f0, _) = renderer
            .render_rgba8_frame(&rgba_bundle, &snap, 320, 240)
            .expect("rgba frame 0 render should succeed");

        snap.card_instances[0].frame_index = 1;
        snap.card_instances[0].prev_frame_index = 1;
        let (rgba_f1, _) = renderer
            .render_rgba8_frame(&rgba_bundle, &snap, 320, 240)
            .expect("rgba frame 1 render should succeed");

        let mut blend_snap = snap.clone();
        blend_snap.sprite_lighting = 0.8;
        blend_snap.card_instances[0].prev_frame_index = 0;
        blend_snap.card_instances[0].frame_index = 1;
        blend_snap.card_instances[0].frame_blend = 0.5;
        let (rgba_blend, _) = renderer
            .render_rgba8_frame(&rgba_bundle, &blend_snap, 320, 240)
            .expect("rgba dual-frame blend + bevel lighting render should succeed");

        let mut morph_snap = blend_snap.clone();
        morph_snap.card_instances[0].is_cross_clip_morph = true;
        let (rgba_morph, _) = renderer
            .render_rgba8_frame(&rgba_bundle, &morph_snap, 320, 240)
            .expect("rgba cross-clip morph render should succeed");

        // 2. Upload 256-color indexed-delta card and verify 4x-compact pool packing metadata.
        renderer.upload_bundle(&indexed_bundle);
        let meta = &renderer.card_frame_offsets[0];
        assert_ne!(meta.facing_code & 64, 0, "bit 6 must mark is_card_indexed");
        assert_eq!(meta.facing_code & 128, 0, "bit 7 (is_rgba) must be clear");
        assert_eq!(meta.frame_offsets.len(), 2);
        assert_eq!(
            meta.frame_offsets[1] - meta.frame_offsets[0],
            16 * 16,
            "indexed frames must pack 1 byte per pixel (4x smaller than RGBA8)"
        );

        snap.card_instances[0].frame_index = 0;
        snap.card_instances[0].prev_frame_index = 0;
        snap.card_instances[0].frame_blend = 0.0;
        let (idx_f0, stats) = renderer
            .render_rgba8_frame(&indexed_bundle, &snap, 320, 240)
            .expect("indexed frame 0 render should succeed");
        assert_eq!(stats.card_instances, 1);
        assert_eq!(
            rgba_f0, idx_f0,
            "indexed-delta frame 0 must render pixel-exact true colors"
        );

        let bg = rgba_bundle.environment.silk_bg_day_rgba;
        let non_bg_pixels = idx_f0
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                px[0].abs_diff(bg[0]) > 4
                    || px[1].abs_diff(bg[1]) > 4
                    || px[2].abs_diff(bg[2]) > 4
            })
            .count();
        assert!(
            non_bg_pixels > 400,
            "indexed-delta card must render substantial non-background pixels, got {non_bg_pixels}"
        );

        snap.card_instances[0].frame_index = 1;
        snap.card_instances[0].prev_frame_index = 1;
        let (idx_f1, _) = renderer
            .render_rgba8_frame(&indexed_bundle, &snap, 320, 240)
            .expect("indexed frame 1 render should succeed");
        assert_eq!(
            rgba_f1, idx_f1,
            "indexed-delta XOR frame 1 must render pixel-exact true colors"
        );
        assert_ne!(
            idx_f0, idx_f1,
            "frame 0 and frame 1 must visibly differ after XOR delta decode"
        );

        let (idx_blend, _) = renderer
            .render_rgba8_frame(&indexed_bundle, &blend_snap, 320, 240)
            .expect("indexed dual-frame blend + bevel lighting render should succeed");
        assert_eq!(
            rgba_blend, idx_blend,
            "indexed-delta dual-frame blend and bevel normal lighting must match RGBA8"
        );

        let (idx_morph, _) = renderer
            .render_rgba8_frame(&indexed_bundle, &morph_snap, 320, 240)
            .expect("indexed cross-clip morph render should succeed");
        assert_eq!(
            rgba_morph, idx_morph,
            "indexed-delta cross-clip morph must match RGBA8"
        );

        let mut shatter_snap = snap;
        shatter_snap.shatter_amount = 0.45;
        let (idx_shatter, _) = renderer
            .render_rgba8_frame(&indexed_bundle, &shatter_snap, 320, 240)
            .expect("indexed shatter render should succeed");
        let shatter_non_bg = idx_shatter
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                px[0].abs_diff(bg[0]) > 4
                    || px[1].abs_diff(bg[1]) > 4
                    || px[2].abs_diff(bg[2]) > 4
            })
            .count();
        assert!(
            shatter_non_bg > 200,
            "indexed-delta shatter must emit visible shattered pixels, got {shatter_non_bg}"
        );
        assert_ne!(
            idx_f1, idx_shatter,
            "indexed-delta shatter must visibly explode the card"
        );
    }

    fn skinned_sphere(count: usize) -> voxlet_format::SurfelAsset {
        use voxlet_format::{SurfelAsset, SurfelLodLevel, SurfelSkinStream, UnpackedSurfel};

        let bmin = [-10.0, -10.0, 0.0];
        let bmax = [10.0, 10.0, 20.0];
        let r_scale = 2.0;
        let mut points = Vec::with_capacity(count);
        let mut influences = Vec::with_capacity(count);
        for i in 0..count {
            let fi = (i as f32 + 0.5) / (count as f32);
            let phi = (1.0 - 2.0 * fi).acos();
            let theta = (i as f32) * 2.3999632;
            let nx = phi.sin() * theta.cos();
            let ny = phi.sin() * theta.sin();
            let nz = phi.cos();
            let pos = [nx * 8.0, ny * 8.0, 10.0 + nz * 8.0];
            let up = UnpackedSurfel {
                pos,
                radius: 1.05,
                rgb: [220, 64, 48],
                metallic: 0.6,
                normal: [nx, ny, nz],
                roughness: 0.22,
                emissive: 0.0,
            };
            points.push(SurfelAsset::pack_point(bmin, bmax, r_scale, &up));
            let upper_w = ((nz + 1.0) * 0.5).clamp(0.0, 1.0);
            influences.push(SurfelAsset::pack_skin_influence(
                [0, 1, 0, 0],
                [1.0 - upper_w, upper_w, 0.0, 0.0],
            ));
        }

        SurfelAsset {
            id: "sphere_shell".into(),
            bounds_min: bmin,
            bounds_max: bmax,
            radius_scale: r_scale,
            surface_area: 4.0 * std::f32::consts::PI * 64.0,
            points,
            skin: Some(SurfelSkinStream {
                joint_palette: vec![0, 1],
                influences,
                extended_joints: Vec::new(),
                bone_weighted_centroids: vec![
                    [0.0, 0.0, 6.0, count as f32 * 0.5],
                    [0.0, 0.0, 14.0, count as f32 * 0.5],
                ],
                bone_local_bounds: vec![([-8.0, -8.0, 2.0], [8.0, 8.0, 18.0]); 2],
            }),
            lod_levels: vec![SurfelLodLevel {
                count: count as u32,
                radius_multiplier: 1.0,
            }],
            outline_enabled: false,
            double_sided: false,
            unlit_shading: false,
        }
    }

    fn make_surfel_bundle(asset: voxlet_format::SurfelAsset) -> VoxletWorldBundle {
        use voxlet_format::SurfelRigBinding;
        let mut env = EnvironmentSpec {
            silk_bg_day_rgba: [22, 26, 36, 255],
            silk_bg_night_rgba: [10, 12, 18, 255],
            ..EnvironmentSpec::default()
        };
        env.water = None;
        VoxletWorldBundle {
            meta: BundleMetadata {
                id: "surfel_gpu_test".into(),
                title: "Surfel GPU Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: env,
            chunks: Vec::new(),
            bricks: Vec::new(),
            cards: Vec::new(),
            placed_cards: Vec::new(),
            rigs: vec![RigTemplate {
                id: "srig".into(),
                walk_reference_speed: 1.0,
                bones: vec![
                    RigBoneSpec {
                        id: "root".into(),
                        parent_index: None,
                        rest_offset: [0.0; 3],
                        rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                        rest_scale: [1.0; 3],
                        visual: BoneVisual::Empty,
                    },
                    RigBoneSpec {
                        id: "upper".into(),
                        parent_index: Some(0),
                        rest_offset: [0.0, 0.0, 10.0],
                        rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                        rest_scale: [1.0; 3],
                        visual: BoneVisual::Empty,
                    },
                ],
                clips: vec![MotionClip3D {
                    id: "idle".into(),
                    duration_ms: 1000,
                    mode: LoopMode::Loop,
                    art_tick_hz: 0,
                    tracks: Vec::new(),
                }],
                sockets: Vec::new(),
            }],
            splines: Vec::new(),
            actors: vec![SceneActorSpec {
                id: "hero".into(),
                role_tag: "sculpture".into(),
                rig_id: "srig".into(),
                initial_position: [0.0; 3],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 100,
                palette_remap: Vec::new(),
                visual_overrides: Vec::new(),
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: Vec::new(),
            camera_presets: vec![CameraPreset {
                id: "hero".into(),
                name: "Hero".into(),
                target: [0.0, 0.0, 10.0],
                yaw_rad: 0.4,
                pitch_rad: 0.25,
                ortho_height_voxels: 32.0,
            }],
            scroll_tour: Vec::new(),
            surfel_bindings: vec![SurfelRigBinding {
                rig_id: "srig".into(),
                surfel_id: asset.id.clone(),
                root_bone_id: None,
                inverse_bind_matrices: vec![
                    Mat4::IDENTITY.to_cols_array(),
                    Mat4::from_translation(Vec3::new(0.0, 0.0, -10.0)).to_cols_array(),
                ],
            }],
            surfels: vec![asset],
        }
    }

    #[test]
    fn unequal_surfel_pairs_only_address_live_endpoints() {
        for (src_count, dst_count) in [(16, 96), (96, 16)] {
            let src = skinned_sphere(src_count);
            let dst = skinned_sphere(dst_count);
            let pairs = morph::build_surfel_morph_pairs(&src, src_count, &dst, dst_count);
            assert_eq!(pairs.len(), 96);
            let mut live = [0, 0];
            for pair in pairs {
                let has_src = pair.src_idx & 0x8000_0000 == 0;
                let has_dst = pair.dst_idx & 0x8000_0000 == 0;
                assert!(has_src || has_dst);
                if has_src {
                    assert!((pair.src_idx as usize) < src_count);
                    live[0] += 1;
                }
                if has_dst {
                    assert!((pair.dst_idx as usize) < dst_count);
                    live[1] += 1;
                }
            }
            assert_eq!(live, [src_count, dst_count]);
        }
    }

    #[test]
    fn headless_gpu_surfel_morph_handles_unequal_skinned_endpoints_in_both_directions() {
        let Some(mut renderer) = new_headless_or_skip(1) else {
            return;
        };
        for (src_count, dst_count) in [(16, 96), (96, 16)] {
            renderer
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation);
            let mut src = VoxletSimulation::new(make_surfel_bundle(skinned_sphere(src_count)));
            let mut dst = VoxletSimulation::new(make_surfel_bundle(skinned_sphere(dst_count)));
            renderer.try_upload_bundle(&src.bundle).unwrap();
            let src_snap = src.evaluate_snapshot();
            let endpoint = renderer
                .capture_primary_surfel_endpoint(&src.bundle, &src_snap)
                .unwrap();
            renderer.try_upload_bundle(&dst.bundle).unwrap();
            let mut dst_snap = dst.evaluate_snapshot();
            dst_snap.transparent_bg = true;
            assert!(renderer.begin_surfel_cross_form_morph(
                endpoint,
                &dst.bundle,
                &dst_snap,
                500.0,
                0
            ));
            // At 50% both the matched and unmatched surfels contribute to the image.
            assert!(renderer.advance_cross_form_morph(250.0, [0.0; 2], [1.0; 2], 0.0));
            let (rgba, stats) = renderer
                .render_rgba8_frame(&dst.bundle, &dst_snap, 192, 192)
                .unwrap();
            let error = pollster::block_on(renderer.device.pop_error_scope());
            assert!(error.is_none(), "{src_count} -> {dst_count}: {error:?}");
            assert_eq!(stats.surfel_instances, 1);
            assert_eq!(stats.active_surfels, 96);
            let visible = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[3] > 0 && px[0] > px[2])
                .count();
            assert!(
                visible > 100,
                "expected visible surfels for {src_count} -> {dst_count}"
            );
            renderer.cancel_cross_form_morph();
        }
    }

    #[test]
    fn headless_gpu_surfel_static_skinned_compute_outline_shatter_and_morph() {
        let Some(mut renderer) = new_headless_or_skip(1) else {
            return;
        };
        let count = 1024usize;
        let surfel = skinned_sphere(count);

        let bundle_a = make_surfel_bundle(surfel.clone());
        renderer.upload_bundle(&bundle_a);
        let mut sim = VoxletSimulation::new(bundle_a.clone());
        let snap = sim.evaluate_snapshot();
        assert_eq!(snap.surfel_instances.len(), 1);
        assert_eq!(snap.surfel_skin_matrices.len(), 2);

        // 1. Normal vertex-skinned PBR Surfel render
        let (rgba_norm, st_norm) = renderer
            .render_rgba8_frame(&bundle_a, &snap, 256, 256)
            .expect("normal surfel render should succeed");
        assert_eq!(st_norm.surfel_instances, 1);
        assert!(st_norm.active_surfels > 200);
        let bg = [22u8, 26, 36];
        let lit_px = rgba_norm
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                px[0].abs_diff(bg[0]) > 5 || px[1].abs_diff(bg[1]) > 5 || px[2].abs_diff(bg[2]) > 5
            })
            .count();
        assert!(lit_px > 2500, "expected solid rendered surfel sphere, got {lit_px} px");

        // 2. P1 Compute pre-transform path renders visibly matching sphere
        let mut compute_snap = snap.clone();
        compute_snap.surfel_use_compute = true;
        let (rgba_comp, st_comp) = renderer
            .render_rgba8_frame(&bundle_a, &compute_snap, 256, 256)
            .expect("compute pre-transform surfel render should succeed");
        assert_eq!(st_comp.surfel_instances, 1);
        let comp_px = rgba_comp
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                px[0].abs_diff(bg[0]) > 5 || px[1].abs_diff(bg[1]) > 5 || px[2].abs_diff(bg[2]) > 5
            })
            .count();
        assert!(comp_px > 2500, "expected compute surfel sphere, got {comp_px} px");

        // Keep the projected XY position fixed but move the sphere past the near/far planes.
        let (.., forward) = crate::morph::camera_basis_from_state(snap.camera);
        for offset in [-3000.0, 3000.0] {
            let mut outside = compute_snap.clone();
            outside.transparent_bg = true;
            outside.camera.target += forward * offset;
            let (rgba, stats) = renderer
                .render_rgba8_frame(&bundle_a, &outside, 128, 128)
                .unwrap();
            assert_eq!(stats.surfel_instances, 1);
            assert!(rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 0));
        }

        // 3. Optional 1px silhouette outline (`mat_kind = 9`) visibly changes edge pixels
        let mut outline_snap = snap.clone();
        outline_snap.surfel_instances[0].outline_enabled = true;
        let (rgba_out, _) = renderer
            .render_rgba8_frame(&bundle_a, &outline_snap, 256, 256)
            .expect("outlined surfel render should succeed");
        assert_ne!(rgba_norm, rgba_out, "1px silhouette outline must visibly change silhouette");

        // 3b. Double-sided + unlit anime EWA path (`mat_kind = 10`) renders cleanly and differs from PBR studio shading
        let mut anime_surfel = surfel.clone();
        anime_surfel.double_sided = true;
        anime_surfel.unlit_shading = true;
        let bundle_anime = make_surfel_bundle(anime_surfel);
        renderer.upload_bundle(&bundle_anime);
        let (rgba_anime, _) = renderer
            .render_rgba8_frame(&bundle_anime, &snap, 256, 256)
            .expect("double-sided unlit anime EWA surfel render should succeed");
        let anime_px = rgba_anime
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| {
                px[0].abs_diff(bg[0]) > 5 || px[1].abs_diff(bg[1]) > 5 || px[2].abs_diff(bg[2]) > 5
            })
            .count();
        assert!(anime_px > 2500, "expected solid anime EWA surfel sphere, got {anime_px} px");
        assert_ne!(
            rgba_norm, rgba_anime,
            "unlit anime shading must visibly differ from PBR studio shading"
        );
        renderer.upload_bundle(&bundle_a);

        // 4. Unified GPU Shatter & Singularity (zero CPU resampling!)
        let mut shatter_snap = snap.clone();
        shatter_snap.shatter_mode = 0;
        shatter_snap.shatter_amount = 0.55;
        let (rgba_shat, st_shat) = renderer
            .render_rgba8_frame(&bundle_a, &shatter_snap, 256, 256)
            .expect("surfel GPU shatter render should succeed");
        assert_eq!(st_shat.active_surfels, st_norm.active_surfels);
        assert_ne!(rgba_norm, rgba_shat, "GPU surfel shatter must disperse surfels");

        let mut implode_snap = snap.clone();
        implode_snap.shatter_mode = 1;
        implode_snap.shatter_amount = 0.7;
        let (rgba_imp, _) = renderer
            .render_rgba8_frame(&bundle_a, &implode_snap, 256, 256)
            .expect("surfel GPU singularity render should succeed");
        assert_ne!(rgba_shat, rgba_imp, "singularity collapse must differ from shatter");

        // 5. Dual-endpoint Surfel <-> Surfel full-PBR Cross-Form Morph (8B index pairs)
        let captured = renderer
            .capture_primary_surfel_endpoint(&bundle_a, &snap)
            .expect("capture primary surfel endpoint");
        let mut surfel_b = surfel;
        surfel_b.id = "sphere_blue".into();
        for w in &mut surfel_b.points {
            let mut b = w[2].to_le_bytes();
            b[0] = 48;
            b[1] = 140;
            b[2] = 240;
            w[2] = u32::from_le_bytes(b);
        }
        let bundle_b = make_surfel_bundle(surfel_b);
        renderer.upload_bundle(&bundle_b);
        let mut sim_b = VoxletSimulation::new(bundle_b.clone());
        let snap_b = sim_b.evaluate_snapshot();
        assert!(renderer.begin_surfel_cross_form_morph(captured, &bundle_b, &snap_b, 500.0, 1));
        assert!(renderer.advance_cross_form_morph(250.0, [0.22, 1.0], [0.36, 1.0], 0.65));
        let (rgba_morph, st_morph) = renderer
            .render_rgba8_frame(&bundle_b, &snap_b, 256, 256)
            .expect("dual-endpoint surfel morph render should succeed");
        assert_eq!(st_morph.surfel_instances, 1);
        assert_eq!(st_morph.active_surfels, count);
        assert_ne!(rgba_norm, rgba_morph);
    }
}
