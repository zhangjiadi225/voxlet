//! Cross-platform `wgpu` hybrid pixel/voxel renderer (`voxlet-gpu`).
//!
//! Submodules:
//! - [`camera_uniform`] — Texel-snapped oblique handscroll orthographic camera & frustum math.
//! - [`effects`]        — Pose-bound clips and depth-tested screen primitives.
//! - [`gbuffer`]        — Virtual pixel-art G-Buffer render targets & bind groups.
//! - [`mesher`]         — Cross-chunk Greedy Quad Mesher with 4-level Voxel Corner AO.
//! - [`overlay`]        — Pixel-native virtual-grid speech bubbles & animated emotion bursts.
//! - [`pipelines`]      — Multi-stage `wgpu` BindGroupLayouts & RenderPipelines (`shaders/*.wgsl`).
//! - [`readback`]       — Aligned headless RGBA8 frame readback for CLI QA & video encoding.
//! - [`types`]          — Pod GPU buffer layouts, error types, and render statistics.

mod camera_uniform;
pub mod effects;
pub use effects::{EffectCommand, STRIDE as VIEW_EFFECT_STRIDE};
mod gbuffer;
mod hand_drawn;
mod layers;
pub use hand_drawn::HandDrawnProof;
#[cfg(not(target_arch = "wasm32"))]
pub mod media;
pub mod mesher;
pub mod morph;
pub(crate) mod overlay;
mod particle_emitter;
mod pipelines;
mod readback;
mod review;
use review::DrawPass;
pub use review::{InspectedFrame, SurfelAllocation};
pub mod surfel_rt;
pub mod types;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use bytemuck::Zeroable;
use glam::{Mat4, Vec3};
use voxlet_format::card_codec::IndexedDeltaFrames;
use voxlet_format::{
    CardFacing, IndexedDeltaAccessor, PixelCardAsset, VoxletWorldBundle, CHUNK_SIDE,
};
use voxlet_sim::{EvaluatedBrickInstance, SimFrameSnapshot};
use wgpu::util::DeviceExt;

use crate::camera_uniform::compute_camera_frustum;
pub use crate::camera_uniform::project_world_to_screen_uv;
use crate::gbuffer::PixelGbufferTargets;
use crate::mesher::greedy_mesh_chunk;
use crate::morph::{
    build_pixel_morph_table, build_world_morph_particles, build_world_shatter_particles,
    extract_indexed_brick_points, extract_snapshot_morph_points, MorphParticle3DGpu,
    WorldMorphPoint,
};
use crate::pipelines::{create_voxlet_pipelines, VoxletPipelines};
use crate::readback::readback_texture_rgba8;
use crate::surfel_rt::SurfelRendererState;
pub use crate::surfel_rt::{CapturedSurfelEndpoint, DEFAULT_MAX_SURFEL_POINTS_PER_FRAME};
use crate::types::{
    pack_snorm_i16, pack_unorm_u16, rgba8_to_f32, BrickFramePoolMeta, BrickInstanceGpu,
    CameraUniformGpu, CardEffectUniformGpu, CardInstanceGpu, CardPoolMeta, GpuChunkMesh,
    GpuMaterialSlot, GpuPointLight, SurfaceMask, INDEXED_CARD_PAGE_SLOTS,
};
pub use crate::types::{GpuError, RenderStats};

const INDEXED_CARD_RESIDENT_THRESHOLD: u64 = 4 * 1024 * 1024;
const CARD_CACHE_BYTES: u64 = 16 * 1024 * 1024;

fn paged_stride(card: &PixelCardAsset, threshold: u64) -> Option<u64> {
    let pixels = u64::from(card.width) * u64::from(card.height);
    let count = card.frame_count();
    (card.is_indexed_palette()
        && count > INDEXED_CARD_PAGE_SLOTS
        && pixels.saturating_mul(count as u64) > threshold)
        .then(|| pixels.next_multiple_of(4))
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BrickShatterCache {
    mode: u8,
    roster_revision: u64,
    count: u32,
}

impl BrickShatterCache {
    fn matches(&self, snapshot: &SimFrameSnapshot) -> bool {
        self.mode == snapshot.shatter_mode && self.roster_revision == snapshot.roster_revision
    }
}

fn brick_outside_view(clip_from_world: Mat4, inst: &EvaluatedBrickInstance, pad: f32) -> bool {
    // Match vs_brick's padded, pivot-relative box. Transform its half extents
    // with absolute basis columns so scale, rotation and shear all contribute.
    let dims = Vec3::from_array(inst.dims.map(f32::from));
    let center = (Vec3::splat(0.5) - Vec3::from_array(inst.pivot)) * dims;
    let half = dims * 0.5 + Vec3::splat(pad);
    let clip = clip_from_world * inst.world_from_local;
    let center = clip * center.extend(1.0);
    let extent =
        clip.x_axis.abs() * half.x + clip.y_axis.abs() * half.y + clip.z_axis.abs() * half.z;
    // Under parallax, w varies across the box. Reject only if even its
    // largest w cannot reach the viewport from the nearest x or y edge.
    let max_w = center.w + extent.w;
    center.x.abs() > max_w + extent.x || center.y.abs() > max_w + extent.y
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

#[derive(Clone)]
struct CardBuffer {
    buffer: wgpu::Buffer,
    pair_count: u32,
    byte_len: u64,
    last_used: u64,
}

struct CardBufferCache<K> {
    entries: HashMap<K, CardBuffer>,
    bytes: u64,
    budget: u64,
    clock: u64,
}

impl<K: Copy + Eq + std::hash::Hash> CardBufferCache<K> {
    fn new(budget: u64) -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            budget,
            clock: 0,
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }

    fn get_or_upload<T: bytemuck::Pod>(
        &mut self,
        device: &wgpu::Device,
        key: K,
        build: impl FnOnce() -> Option<Vec<T>>,
    ) -> Option<CardBuffer> {
        self.clock += 1;
        if let Some(hit) = self.entries.get_mut(&key) {
            hit.last_used = self.clock;
            return Some(hit.clone());
        }
        let data = build()?;
        if data.is_empty() {
            return None;
        }
        let bytes = bytemuck::cast_slice(&data);
        let byte_len = bytes.len() as u64;
        let entry = CardBuffer {
            buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("voxlet-card-effect-instances"),
                contents: bytes,
                usage: wgpu::BufferUsages::VERTEX,
            }),
            pair_count: data.len() as u32,
            byte_len,
            last_used: self.clock,
        };
        // A draw keeps a cheap handle even if another card evicts its entry this frame.
        if byte_len <= self.budget {
            while self.bytes + byte_len > self.budget {
                let oldest = *self
                    .entries
                    .iter()
                    .min_by_key(|(_, e)| e.last_used)
                    .unwrap()
                    .0;
                self.bytes -= self.entries.remove(&oldest).unwrap().byte_len;
            }
            self.bytes += byte_len;
            self.entries.insert(key, entry.clone());
        }
        Some(entry)
    }
}

fn opaque_pixel_indices(
    card: &PixelCardAsset,
    meta: &mut CardPoolMeta,
    frame: usize,
) -> Option<Vec<u32>> {
    let pixels = card.width as usize * card.height as usize;
    let mut indices = Vec::new();
    if card.is_indexed_palette() {
        let mut decoder = meta.accessor.as_mut()?.frames(card);
        for (i, &idx) in decoder.decode_indices(frame)?.iter().enumerate() {
            if card
                .card_palette
                .get(idx as usize)
                .is_some_and(|rgba| rgba[3] >= 128)
            {
                indices.push(i as u32);
            }
        }
    } else if let Some(rgba) = card.rgba_frames.get(frame) {
        for (i, px) in rgba.as_chunks::<4>().0.iter().take(pixels).enumerate() {
            if px[3] >= 128 {
                indices.push(i as u32);
            }
        }
    } else {
        for (i, &mat) in card.frames.get(frame)?.iter().take(pixels).enumerate() {
            if mat != 0 {
                indices.push(i as u32);
            }
        }
    }
    Some(indices)
}

#[derive(Default)]
struct CardBatch {
    // A contiguous run in either the textured instances or the shatter slots.
    draws: std::ops::Range<usize>,
    shatter: bool,
    submit_before: bool,
    // Keep requests, not decoded planes, while earlier actors still need the same slots.
    uploads: Vec<(usize, usize, u32)>, // (card, frame, byte offset)
}

impl CardBatch {
    fn record(&mut self, slot: usize) {
        if self.draws.is_empty() {
            self.draws.start = slot;
        }
        self.draws.end = slot + 1;
    }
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
    pub adapter_info: Option<wgpu::AdapterInfo>,
    surface_format: wgpu::TextureFormat,
    layers: Option<layers::Compositor>,
    pixel_upscale: u32,

    scene_bgl: wgpu::BindGroupLayout,
    card_effect_bgl: wgpu::BindGroupLayout,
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
    indexed_card_resident_threshold: u64,
    lights_sbuf: wgpu::Buffer,
    scene_bg: wgpu::BindGroup,
    surfel_cam_bg: wgpu::BindGroup,
    surfel_state: SurfelRendererState,
    raw_surfel_color: bool,
    persistent: Option<Box<particle_emitter::Emitter>>,
    view_effects: Option<effects::ViewEffects>,
    timeline: effects::EffectTimeline,

    brick_inst_buf: wgpu::Buffer,
    brick_inst_cap: usize,
    card_inst_buf: wgpu::Buffer,
    card_inst_cap: usize,
    card_effect_slots: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    morph_cache: CardBufferCache<(usize, usize, usize)>,
    shatter_cache: CardBufferCache<(usize, usize)>,
    particle_morph_buf: wgpu::Buffer,
    particle_morph_cap: usize,
    cross_form_morph: Option<CrossFormMorphRuntime>,
    brick_shatter_cache: Option<BrickShatterCache>,

    chunk_meshes: Vec<GpuChunkMesh>,
    brick_frame_offsets: Vec<Vec<BrickFramePoolMeta>>,
    card_frame_offsets: Vec<CardPoolMeta>,
    light_count: u32,
    overlay_rgba_buf: Vec<u8>,
    overlay_dirty_rect: Option<[u32; 4]>,

    targets: Option<PixelGbufferTargets>,
}

fn begin_gbuffer_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    targets: &PixelGbufferTargets,
    clear: bool,
) -> wgpu::RenderPass<'a> {
    let color = |view| {
        Some(wgpu::RenderPassColorAttachment {
            view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: if clear {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            },
        })
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("voxlet-gbuffer-pass"),
        color_attachments: &[
            color(&targets.albedo_view),
            color(&targets.normal_ao_view),
            color(&targets.id_mat_view),
        ],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &targets.depth_view,
            depth_ops: Some(wgpu::Operations {
                load: if clear {
                    wgpu::LoadOp::Clear(1.0)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
    })
}

async fn headless_device() -> Result<(wgpu::Device, wgpu::Queue, wgpu::AdapterInfo), GpuError> {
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
    let info = adapter.get_info();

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

    Ok((device, queue, info))
}

impl VoxletGpuRenderer {
    pub fn new_headless(pixel_upscale: u32) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_headless_async(pixel_upscale))
    }

    pub async fn new_headless_async(pixel_upscale: u32) -> Result<Self, GpuError> {
        let (device, queue, info) = headless_device().await?;
        let mut renderer = Self::with_device(
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            pixel_upscale,
        );
        renderer.adapter_info = Some(info);
        Ok(renderer)
    }

    pub fn with_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        pixel_upscale: u32,
    ) -> Self {
        let VoxletPipelines {
            scene_bgl,
            card_effect_bgl,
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
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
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
            adapter_info: None,
            layers: None,
            surface_format,
            pixel_upscale: pixel_upscale.max(1),
            scene_bgl,
            card_effect_bgl,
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
            indexed_card_resident_threshold: INDEXED_CARD_RESIDENT_THRESHOLD,
            lights_sbuf,
            scene_bg,
            surfel_cam_bg,
            surfel_state,
            raw_surfel_color: false,
            brick_inst_buf,
            brick_inst_cap,
            card_inst_buf,
            card_inst_cap,
            card_effect_slots: Vec::new(),
            morph_cache: CardBufferCache::new(CARD_CACHE_BYTES),
            shatter_cache: CardBufferCache::new(CARD_CACHE_BYTES),
            particle_morph_buf,
            particle_morph_cap,
            cross_form_morph: None,
            persistent: None,
            view_effects: None,
            timeline: effects::EffectTimeline::default(),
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

    /// Hard cap on active surfel points across all visible actors. Zero disables surfel draws.
    pub fn set_max_surfel_points_per_frame(&mut self, max_points: u32) {
        self.surfel_state.max_points_per_frame = max_points;
    }

    /// Pin the calibrated tier before allocating the per-frame point budget.
    /// Passing None restores automatic camera-dependent selection.
    pub fn set_surfel_detail(&mut self, detail: Option<voxlet_format::surfel::SurfelDetail>) {
        self.surfel_state.set_fixed_detail(detail);
    }

    /// Show the resolved albedo of surface particles without material lighting.
    pub fn set_raw_surfel_color(&mut self, enabled: bool) {
        self.raw_surfel_color = enabled;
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
        self.queue.write_buffer(
            &self.particle_morph_buf,
            0,
            bytemuck::cast_slice(&particles),
        );
        self.cross_form_morph = Some(CrossFormMorphRuntime {
            particles_len: particles.len() as u32,
            elapsed_ms: 0.0,
            duration_ms: duration_ms.clamp(40.0, 5000.0),
            style,
            blend: 0.0,
            arc_strength: 0.65,
        });
    }

    fn surfel_morph_target(&self) -> u32 {
        // One point per virtual pixel, with a floor for small models and a
        // conservative initial viewport before the first render.
        self.targets
            .as_ref()
            .map_or(512 * 512, |t| t.width.saturating_mul(t.height))
            .max(4096)
            .min(self.surfel_state.max_points_per_frame)
    }

    pub fn capture_primary_surfel_endpoint(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> Option<CapturedSurfelEndpoint> {
        self.surfel_state
            .capture_primary_endpoint(bundle, snapshot, self.surfel_morph_target())
    }

    /// Capture a single visible actor/surface pair from the supplied camera's evaluated frame.
    pub fn capture_surfel_endpoint_for(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        actor_index: u32,
        surface_id: &str,
    ) -> Option<CapturedSurfelEndpoint> {
        self.surfel_state.capture_endpoint_for(
            bundle,
            snapshot,
            actor_index,
            Some(surface_id),
            self.surfel_morph_target(),
        )
    }

    pub fn begin_surfel_cross_form_morph(
        &mut self,
        src: CapturedSurfelEndpoint,
        dst_bundle: &VoxletWorldBundle,
        dst_snapshot: &SimFrameSnapshot,
        duration_ms: f32,
        style: u8,
    ) -> bool {
        let [dst] = dst_snapshot.surfel_instances.as_slice() else {
            return false;
        };
        let Some(surface) = dst_bundle.surfels.get(dst.surfel_index as usize) else {
            return false;
        };
        self.begin_surfel_cross_form_morph_for(
            src,
            dst_bundle,
            dst_snapshot,
            dst.actor_index,
            &surface.id,
            duration_ms,
            style,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn begin_surfel_cross_form_morph_for(
        &mut self,
        src: CapturedSurfelEndpoint,
        dst_bundle: &VoxletWorldBundle,
        dst_snapshot: &SimFrameSnapshot,
        actor_index: u32,
        surface_id: &str,
        duration_ms: f32,
        style: u8,
    ) -> bool {
        let Some(draw) = dst_snapshot.surfel_instances.iter().find(|d| {
            d.actor_index == actor_index
                && dst_bundle
                    .surfels
                    .get(d.surfel_index as usize)
                    .is_some_and(|s| s.id == surface_id)
        }) else {
            return false;
        };
        self.cross_form_morph = None;
        self.surfel_state.begin_surfel_morph(
            &self.device,
            src,
            dst_bundle,
            dst_snapshot,
            draw,
            duration_ms,
            style,
            self.surfel_morph_target(),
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
        indexed_card_resident_threshold: u64,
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
        let mut sparse_masks = Vec::new();
        for brick in &bundle.bricks {
            let dense_bytes = brick.dims.map(u64::from).into_iter().product::<u64>();
            for frame in &brick.frames {
                if let Some(sparse) = &frame.sparse_surface {
                    bytes = bytes.next_multiple_of(4) + sparse.macro_cells.len() as u64 * 4;
                    check_size(bytes)?;
                    let mut masks = Vec::with_capacity(sparse.blocks.len());
                    for block in &sparse.blocks {
                        let mask = SurfaceMask::new(block);
                        bytes += u64::from(mask.word_len()) * 4;
                        check_size(bytes)?;
                        masks.push(mask);
                    }
                    sparse_masks.push(masks);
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
            let frames_size = match paged_stride(card, indexed_card_resident_threshold) {
                Some(slot) => slot * INDEXED_CARD_PAGE_SLOTS as u64,
                None => stride.saturating_mul(card.frame_count() as u64),
            };
            bytes = bytes.saturating_add(frames_size);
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

        let mut sparse_masks = sparse_masks.into_iter();
        let mut brick_frame_offsets = Vec::with_capacity(bundle.bricks.len());
        for brick in &bundle.bricks {
            let mut metas = Vec::with_capacity(brick.frames.len());
            for frame in &brick.frames {
                if let Some(sparse) = &frame.sparse_surface {
                    let word_off = align_pool_u32(&mut pool_bytes);
                    let masks = sparse_masks.next().unwrap();
                    let mut offset = 0;
                    let entries: Vec<_> = masks
                        .iter()
                        .map(|mask| {
                            let len = mask.word_len();
                            let entry = if len == 1024 {
                                offset | 0x8000_0000
                            } else {
                                offset
                            };
                            offset += len;
                            entry
                        })
                        .collect();
                    for &cell in &sparse.macro_cells {
                        let entry = entries.get(cell as usize).copied().unwrap_or(u32::MAX);
                        pool_bytes.extend_from_slice(&entry.to_le_bytes());
                    }
                    for (block, mask) in sparse.blocks.iter().zip(&masks) {
                        mask.append(block, &mut pool_bytes);
                    }
                    metas.push(BrickFramePoolMeta {
                        masks,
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
                        masks: Vec::new(),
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
            let mut pages = None;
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
                let mut offsets = Vec::new();
                if let Some(slot) = paged_stride(card, indexed_card_resident_threshold) {
                    for _ in 0..INDEXED_CARD_PAGE_SLOTS {
                        offsets.push(pool_bytes.len() as u32);
                        pool_bytes.resize(pool_bytes.len() + slot as usize, 0);
                    }
                    pages = Some(Default::default());
                    accessor = IndexedDeltaAccessor::new(card);
                } else {
                    offsets.reserve(card.frame_count());
                    accessor = IndexedDeltaAccessor::with_frame_sink(card, |plane| {
                        offsets.push(pool_bytes.len() as u32);
                        pool_bytes.extend_from_slice(plane);
                    });
                }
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
                card_id: card.id.clone(),
                uv_projection: types::IDENTITY_UV,
                pages,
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
        let limits = self.device.limits();
        let limit = limits
            .max_buffer_size
            .min(u64::from(limits.max_storage_buffer_binding_size));
        for asset in &bundle.surfels {
            let points = asset.points.len() as u64;
            let morph = asset.morph_table.as_ref().map_or(0, |table| {
                points * 8
                    + table
                        .targets
                        .iter()
                        .map(|t| t.deltas.len() as u64 * 32)
                        .sum::<u64>()
            });
            let bytes = (points * 16).max(morph);
            if bytes > limit {
                return Err(GpuError::SurfaceTooLarge { bytes, limit });
            }
        }
        let VoxelPoolUpload {
            pool_bytes,
            brick_frame_offsets,
            card_frame_offsets,
        } = Self::prepare_voxel_pool(
            bundle,
            &self.device.limits(),
            self.indexed_card_resident_threshold,
        )?;
        self.brick_frame_offsets = brick_frame_offsets;
        self.card_frame_offsets = card_frame_offsets;
        self.layers = None;
        self.view_effects = None;
        self.timeline = effects::EffectTimeline::default();
        self.morph_cache.clear();
        self.shatter_cache.clear();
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
        self.voxel_pool_sbuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("voxlet-voxel-pool-sbuf"),
                contents: &pool_bytes,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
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
                let vbuf = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("voxlet-chunk-vbuf"),
                        contents: bytemuck::cast_slice(&m.vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                let ibuf = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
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
        self.persistent = None;
        Ok(())
    }

    fn write_card_effect(&mut self, slot: usize, uniform: &CardEffectUniformGpu) {
        if slot == self.card_effect_slots.len() {
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-card-effect-uniform"),
                size: std::mem::size_of::<CardEffectUniformGpu>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("voxlet-card-effect-bg"),
                layout: &self.card_effect_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 4,
                    resource: buffer.as_entire_binding(),
                }],
            });
            self.card_effect_slots.push((buffer, bg));
        }
        self.queue.write_buffer(
            &self.card_effect_slots[slot].0,
            0,
            bytemuck::bytes_of(uniform),
        );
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
            &self.blit_bgl,
            &self.nearest_sampler,
            vw,
            vh,
        ));
        self.overlay_rgba_buf.clear();
        self.overlay_dirty_rect = None;
    }

    fn view_size(scale: u32, width: u32, height: u32) -> (u32, u32) {
        let scale = scale.max(1);
        ((width / scale).max(16), (height / scale).max(16))
    }

    /// Texel-snapped projection for composing effects on the upcoming draw.
    pub fn view_projection(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        width: u32,
        height: u32,
    ) -> Mat4 {
        let upscale = snapshot
            .pixel_upscale_override
            .unwrap_or(self.pixel_upscale);
        let (vw, vh) = Self::view_size(upscale, width, height);
        let frustum = compute_camera_frustum(bundle, snapshot, vw, vh, self.light_count);
        Mat4::from_cols_array_2d(&frustum.uniform.view_proj)
    }

    pub fn render_to_view(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        output_view: &wgpu::TextureView,
        output_w: u32,
        output_h: u32,
    ) -> RenderStats {
        self.draw_view(
            bundle,
            snapshot,
            output_view,
            output_w,
            output_h,
            DrawPass::Playback,
        )
    }

    fn draw_view(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        output_view: &wgpu::TextureView,
        output_w: u32,
        output_h: u32,
        pass: DrawPass<'_>,
    ) -> RenderStats {
        let observing = matches!(pass, DrawPass::Observation { .. });
        let show_particles = !matches!(pass, DrawPass::Observation { live: false, .. });
        let show_live_effects =
            show_particles && !matches!(pass, DrawPass::Capture(_) | DrawPass::Reference { .. });
        let upscale = if let DrawPass::Observation { upscale, .. } = &pass {
            // Keep the playback setting and reuse render targets of the same size.
            snapshot.pixel_upscale_override.unwrap_or(*upscale).max(1)
        } else {
            if let Some(u) = snapshot.pixel_upscale_override {
                self.set_pixel_upscale(u);
            }
            self.pixel_upscale
        };
        let (vw, vh) = Self::view_size(upscale, output_w, output_h);
        let layers = layers::Batch::prepare(
            snapshot,
            &self.card_frame_offsets,
            [output_w, output_h],
            &pass,
            self.device.limits().max_texture_dimension_2d,
        );
        self.ensure_gbuffer(vw, vh);

        let mut frustum = compute_camera_frustum(bundle, snapshot, vw, vh, self.light_count);
        let mut cross_form_draw_count: u32 = 0;
        let mut brick_shatter_draw_count: u32 = 0;
        let mut card_effects = Vec::new();
        let shattering = snapshot.shatter_amount > 0.001;
        let mut card_batches = Vec::new();
        let mut batch = CardBatch::default();
        let mut pinned_pages = HashSet::new();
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
                if self
                    .brick_shatter_cache
                    .is_none_or(|c| !c.matches(snapshot))
                {
                    let pts = extract_indexed_brick_points(
                        bundle,
                        &snapshot.brick_instances,
                        18_000,
                        &self.brick_frame_offsets,
                    );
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
                        self.brick_shatter_cache = Some(BrickShatterCache {
                            mode,
                            roster_revision: snapshot.roster_revision,
                            count: particles.len() as u32,
                        });
                    } else {
                        self.brick_shatter_cache = None;
                    }
                }
                if let Some(cache) = self.brick_shatter_cache {
                    let style = if mode == 1 { 1.0 } else { 2.0 };
                    let arc = if mode == 1 { 0.85 } else { 0.65 };
                    frustum.uniform.morph_params = [snapshot.shatter_amount, arc, style, 0.0];
                    brick_shatter_draw_count = cache.count;
                }
            } else {
                self.brick_shatter_cache = None;
            }

            if brick_shatter_draw_count == 0 {
                gpu_bricks.reserve(snapshot.brick_instances.len());
                let clip_from_world = Mat4::from_cols_array_2d(&frustum.uniform.view_proj);
                for inst in &snapshot.brick_instances {
                    let pad = if inst.twist_yaw.abs() > 0.01 {
                        (inst.dims[0].max(inst.dims[1]) as f32) * 0.25
                    } else {
                        0.25
                    };
                    if brick_outside_view(clip_from_world, inst, pad) {
                        continue;
                    }
                    let Some(frames) = self.brick_frame_offsets.get(inst.brick_index as usize)
                    else {
                        continue;
                    };
                    if frames.is_empty() {
                        continue;
                    }
                    let f_meta = &frames[(inst.frame_index as usize).min(frames.len() - 1)];
                    let w_cols = inst.world_from_local.to_cols_array_2d();
                    let inv_cols = inst.local_from_world.to_cols_array_2d();
                    let (rp0, rp1, sparse_flag) = if f_meta.is_sparse_surface {
                        let g0 =
                            (f_meta.grid_dims[0] as u32) | ((f_meta.grid_dims[1] as u32) << 16);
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
                        size: (self.brick_inst_cap * std::mem::size_of::<BrickInstanceGpu>())
                            as u64,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                }
                if !gpu_bricks.is_empty() {
                    self.queue.write_buffer(
                        &self.brick_inst_buf,
                        0,
                        bytemuck::cast_slice(&gpu_bricks),
                    );
                }
            }

            gpu_cards.reserve(snapshot.card_instances.len());
            for (i, ci) in snapshot.card_instances.iter().enumerate() {
                if matches!(&pass,DrawPass::Reference{actor,part:None,..} if actor.cards.contains(&i))
                {
                    continue;
                }
                let rel = ci.anchor_world - frustum.snapped_target;
                let bound_r = ci.size_voxels.max_element() + 8.0;
                if rel.dot(frustum.cam_right).abs() > frustum.half_w + bound_r
                    || rel.dot(frustum.cam_up).abs() > frustum.half_h + bound_r
                {
                    continue;
                }
                let c_idx = ci.card_index as usize;
                let (Some(meta), Some(card)) = (
                    self.card_frame_offsets.get_mut(c_idx),
                    bundle.cards.get(c_idx),
                ) else {
                    continue;
                };
                if meta.frame_offsets.is_empty() || card.frame_count() == 0 {
                    continue;
                }
                let fa = (ci.prev_frame_index as usize).min(card.frame_count() - 1);
                let fb = (ci.frame_index as usize).min(card.frame_count() - 1);
                let anchor_yaw = ci.anchor_world.extend(ci.yaw).to_array();
                let size_pivot = [
                    ci.size_voxels.x,
                    ci.size_voxels.y,
                    meta.pivot_uv[0],
                    meta.pivot_uv[1],
                ];
                let wind_pitch = [ci.wind_phase, ci.wind_amplitude, ci.pitch, ci.roll];
                let mut tex_meta = [
                    meta.width | (meta.height << 16),
                    meta.palette_word_offset,
                    0,
                    ((ci.outline_group as u32) << 8) | (meta.facing_code & 255),
                ];
                // Particle tables describe source texels. Keep projected planes
                // on the textured path so both endpoints use the same UV map.
                let uv_projection = if show_live_effects {
                    meta.uv_projection
                } else {
                    types::IDENTITY_UV
                };
                let preserve_projection =
                    (shattering || ci.is_cross_clip_morph) && uv_projection != types::IDENTITY_UV;
                if !shattering
                    && ci.is_cross_clip_morph
                    && !preserve_projection
                    && fa != fb
                    && ci.frame_blend.abs() > 0.005
                    && (1.0 - ci.frame_blend).abs() > 0.005
                {
                    let pairs =
                        self.morph_cache
                            .get_or_upload(&self.device, (c_idx, fa, fb), || {
                                let mut indexed =
                                    meta.accessor.as_mut().map(|state| state.frames(card));
                                let [a, b] = resolve_card_frame_rgba8(
                                    bundle,
                                    card,
                                    indexed.as_mut(),
                                    [fa, fb],
                                )?;
                                Some(build_pixel_morph_table(
                                    card.width as usize,
                                    card.height as usize,
                                    &a,
                                    &b,
                                ))
                            });
                    if let Some(pairs) = pairs {
                        let px_sz = (ci.size_voxels.x / meta.width as f32)
                            .max(ci.size_voxels.y / meta.height as f32);
                        let uniform = CardEffectUniformGpu {
                            anchor_yaw,
                            size_pivot,
                            tex_meta,
                            wind_pitch,
                            morph_params: [
                                ci.frame_blend,
                                ci.morph_arc_strength,
                                px_sz,
                                (meta.facing_code & 63) as f32,
                            ],
                        };
                        self.write_card_effect(card_effects.len(), &uniform);
                        card_effects.push(pairs);
                        continue;
                    }
                }

                let shatter_card = shattering && !preserve_projection;
                if batch.shatter != shatter_card {
                    // Preserve scene order, including coplanar cards. A pipeline
                    // switch alone doesn't require submitting the encoder.
                    if !batch.draws.is_empty() || !batch.uploads.is_empty() {
                        card_batches.push(std::mem::take(&mut batch));
                    }
                    batch.shatter = shatter_card;
                }
                let blend_u16 = if shatter_card {
                    0
                } else {
                    u32::from(pack_unorm_u16(ci.frame_blend))
                };
                // Unprojected shared-material cards select a single frame. Their
                // ordinary cross-clip transitions already use particles above.
                let discrete = !card.is_true_color() && uv_projection == types::IDENTITY_UV;
                let frames = if shatter_card || discrete {
                    [fb, fb]
                } else if preserve_projection
                    && ci.is_cross_clip_morph
                    && blend_u16 as f32 / 65535.0 <= 0.002
                {
                    // fs_card skips blending at the endpoints and samples the destination.
                    [fa, fa]
                } else {
                    [fa, fb]
                };
                let Some([prev_f_off, f_off]) = meta.resolve_pair(frames, |offset, frame| {
                    // Queue writes precede every draw in a submission. Split only if
                    // a miss would overwrite a frame still referenced by an earlier actor.
                    if pinned_pages.contains(&offset) {
                        pinned_pages.clear();
                        card_batches.push(std::mem::take(&mut batch));
                        batch.shatter = shatter_card;
                        batch.submit_before = true;
                    }
                    batch.uploads.push((c_idx, frame, offset));
                }) else {
                    continue;
                };
                if meta.pages.is_some() {
                    pinned_pages.extend([prev_f_off, f_off]);
                }
                tex_meta[2] = f_off;
                if shatter_card {
                    if let Some(pixels) =
                        self.shatter_cache
                            .get_or_upload(&self.device, (c_idx, fb), || {
                                opaque_pixel_indices(card, meta, fb)
                            })
                    {
                        self.write_card_effect(
                            card_effects.len(),
                            &CardEffectUniformGpu {
                                anchor_yaw,
                                size_pivot,
                                tex_meta,
                                wind_pitch,
                                morph_params: [0.0; 4],
                            },
                        );
                        batch.record(card_effects.len());
                        card_effects.push(pixels);
                    }
                    continue;
                }
                let ffd_z = (pack_snorm_i16(ci.ffd_bend) as u32)
                    | ((pack_snorm_i16(ci.ffd_squash) as u32) << 16);
                let ffd_w = (pack_snorm_i16(ci.ffd_hair_wave) as u32)
                    | ((pack_unorm_u16(ci.ffd_blink) as u32) << 16);
                batch.record(gpu_cards.len());
                gpu_cards.push(CardInstanceGpu {
                    uv_projection,
                    anchor_yaw,
                    size_pivot,
                    tex_meta,
                    wind_pitch,
                    blend_meta: [prev_f_off, blend_u16, ffd_z, ffd_w],
                });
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
                pass,
            );
            surfel_draws = draws;
            active_surfels_count = active_cnt;
        }

        // Write camera uniform ONCE per frame before command submission.
        frustum.uniform.surface_options[0] = f32::from(self.raw_surfel_color);
        self.queue
            .write_buffer(&self.cam_ubuf, 0, bytemuck::bytes_of(&frustum.uniform));

        if surfel_draws.iter().any(|d| d.use_ewa) {
            self.targets
                .as_mut()
                .unwrap()
                .ensure_ewa(&self.device, &self.ewa_resolve_bgl);
        }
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

        let new_encoder = || {
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("voxlet-frame-encoder"),
                })
        };
        let mut encoder = new_encoder();

        if !observing {
            particle_emitter::encode_step(
                &mut self.persistent,
                &self.device,
                &self.queue,
                &self.cam_ubuf,
                &mut encoder,
                snapshot,
            );
        }

        // The render-only web bridge doesn't consume native benchmark telemetry.
        #[cfg(not(target_arch = "wasm32"))]
        let (mut surfel_compute_draws, mut surfel_point_draws, mut surfel_ewa_draws) = (0, 0, 0);
        // Optional P1 Compute pre-transform + visibility compaction pass (runs before G-Buffer pass).
        if surfel_draws.iter().any(|d| d.compute_bg.is_some()) {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("voxlet-surfel-compute-pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.surfel_compute_pipeline);
            cpass.set_bind_group(0, &self.surfel_cam_bg, &[]);
            for draw in &surfel_draws {
                if let Some(cbg) = &draw.compute_bg {
                    cpass.set_bind_group(1, cbg.as_ref(), &[]);
                    cpass.dispatch_workgroups(draw.active_count.div_ceil(128), 1, 1);
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        surfel_compute_draws += 1;
                    }
                }
            }
        }

        let mut visible_chunks = 0usize;
        {
            let mut rpass = begin_gbuffer_pass(&mut encoder, targets, true);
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
                        if let Some(pbg) = &draw.pre_bg {
                            rpass.set_pipeline(&self.surfel_pre_pipeline);
                            rpass.set_bind_group(1, pbg.as_ref(), &[]);
                            rpass.draw_indirect(&self.surfel_state.indirect_buf, 0);
                        } else if draw.use_point_list {
                            if let Some(dbg) = &draw.draw_bg {
                                rpass.set_pipeline(&self.surfel_point_pipeline);
                                rpass.set_bind_group(1, dbg.as_ref(), &[]);
                                rpass.draw(0..draw.active_count, 0..1);
                                #[cfg(not(target_arch = "wasm32"))]
                                {
                                    surfel_point_draws += 1;
                                }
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

                let draw_effects =
                    |pass: &mut wgpu::RenderPass<'_>, range: std::ops::Range<usize>| {
                        pass.set_pipeline(if shattering {
                            &self.shatter_pipeline
                        } else {
                            &self.morph_pipeline
                        });
                        let vertices = if shattering { 4 } else { 6 };
                        for slot in range {
                            let effect = &card_effects[slot];
                            pass.set_bind_group(1, &self.card_effect_slots[slot].1, &[]);
                            pass.set_vertex_buffer(0, effect.buffer.slice(..));
                            pass.draw(0..vertices, 0..effect.pair_count);
                        }
                    };
                for batch in card_batches.iter().chain([&batch]) {
                    if batch.submit_before {
                        drop(rpass);
                        self.queue.submit([encoder.finish()]);
                        encoder = new_encoder();
                        rpass = begin_gbuffer_pass(&mut encoder, targets, false);
                        rpass.set_bind_group(0, &self.scene_bg, &[]);
                    }
                    for &(card, frame, offset) in &batch.uploads {
                        self.card_frame_offsets[card].with_page(
                            &bundle.cards[card],
                            frame,
                            |plane| {
                                self.queue.write_buffer(
                                    &self.voxel_pool_sbuf,
                                    u64::from(offset),
                                    plane,
                                );
                            },
                        );
                    }
                    if batch.draws.is_empty() {
                        continue;
                    }
                    if batch.shatter {
                        draw_effects(&mut rpass, batch.draws.clone());
                    } else {
                        rpass.set_pipeline(&self.card_pipeline);
                        rpass.set_vertex_buffer(0, self.quad_vbuf.slice(..));
                        rpass.set_vertex_buffer(1, self.card_inst_buf.slice(..));
                        rpass.set_index_buffer(self.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                        rpass.draw_indexed(
                            0..CARD_GRID_INDEX_COUNT,
                            0,
                            batch.draws.start as u32..batch.draws.end as u32,
                        );
                    }
                }
                if !shattering && !card_effects.is_empty() {
                    draw_effects(&mut rpass, 0..card_effects.len());
                }
            }
        }

        // 2-Pass EWA 3D Surface Splatting + G-Buffer Resolve (runs only when intact surfels exist).
        if surfel_draws.iter().any(|d| d.use_ewa) {
            let ewa = targets.ewa.as_ref().expect("EWA targets lazily allocated");
            {
                let mut ewa_dpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("voxlet-surfel-ewa-depth-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &ewa.ewa_id_view,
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
                    // Compute instances share one indirect draw. Count each contributor once.
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        surfel_ewa_draws += 1;
                    }
                    if let Some(pbg) = &draw.pre_bg {
                        ewa_dpass.set_pipeline(&self.surfel_pre_ewa_depth_pipeline);
                        ewa_dpass.set_bind_group(1, pbg.as_ref(), &[]);
                        ewa_dpass.draw_indirect(&self.surfel_state.indirect_buf, 0);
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
                            view: &ewa.ewa_albedo_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &ewa.ewa_normal_view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &ewa.ewa_pbr_view,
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
                    if let Some(pbg) = &draw.pre_bg {
                        ewa_apass.set_pipeline(&self.surfel_pre_ewa_accum_pipeline);
                        ewa_apass.set_bind_group(1, pbg.as_ref(), &[]);
                        ewa_apass.draw_indirect(&self.surfel_state.indirect_buf, 0);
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
                ewa_rpass.set_bind_group(0, &ewa.ewa_resolve_bind_group, &[]);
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

        if show_live_effects && !observing {
            if let Some(layer) = &mut self.view_effects {
                layer.begin_draw(
                    &self.device,
                    &self.queue,
                    &mut self.timeline,
                    frustum.uniform.view_proj,
                );
            }
        }
        let particles = self.persistent.as_ref().filter(|_| show_particles);
        let view_effects = self
            .view_effects
            .as_ref()
            .filter(|fx| show_live_effects && fx.visible(&frustum.uniform.view_proj));
        if particles.is_some() || view_effects.is_some() {
            let mut ppass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-particles-and-effects-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.composite_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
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
            if let Some(particles) = particles {
                particles.draw(&mut ppass);
            }
            if let Some(effects) = view_effects {
                effects.draw(&mut ppass, &self.scene_bg);
            }
        }

        if layers.len() > 0 {
            self.layers
                .get_or_insert_with(|| layers::Compositor::new(&self.device, self.surface_format))
                .encode(
                    &self.device,
                    &mut encoder,
                    &self.voxel_pool_sbuf,
                    targets,
                    output_view,
                    &layers,
                );
        } else {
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
            card_instances: gpu_cards.len() + card_effects.len() + layers.len(),
            surfel_instances: surfel_draws.len() + usize::from(surfel_morph_draw.is_some()),
            active_surfels: active_surfels_count,
            persistent_particles_capacity: self
                .persistent
                .as_ref()
                .map_or(0, |_| particle_emitter::CAPACITY),
            #[cfg(not(target_arch = "wasm32"))]
            surfel_compute_draws,
            #[cfg(not(target_arch = "wasm32"))]
            surfel_ewa_draws,
            #[cfg(not(target_arch = "wasm32"))]
            surfel_point_draws,
            #[cfg(not(target_arch = "wasm32"))]
            voxel_pool_bytes: self.voxel_pool_sbuf.size(),
            virtual_width: vw,
            virtual_height: vh,
        }
    }

    /// Returns `true` while persistent GPU particles have active/unexpired instances.
    pub fn persistent_particles_active(&self) -> bool {
        self.persistent.as_ref().is_some_and(|p| !p.idle())
    }

    /// Advances GPU state (including persistent compute particles) without a CPU texture readback.
    pub fn advance_headless_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> RenderStats {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-headless-step"),
            size: wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.render_to_view(bundle, snapshot, &view, 32, 32)
    }

    pub fn render_rgba8_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        self.read_frame(bundle, snapshot, width, height, DrawPass::OrderedReadback)
    }

    fn read_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        width: u32,
        height: u32,
        pass: DrawPass<'_>,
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
        let stats = self.draw_view(bundle, snapshot, &out_view, width, height, pass);
        let rgba = readback_texture_rgba8(&self.device, &self.queue, &out_tex, width, height)?;
        Ok((rgba, stats))
    }
}

/// 3-slot pipelined headless RGBA8 readback pool reusing [`readback::AsyncReadbackRing`] so video
/// export overlaps GPU rendering with CPU encoding (GIF / ffmpeg) without per-frame texture stalls.
#[cfg(not(target_arch = "wasm32"))]
pub struct HeadlessFramePipeliner {
    width: u32,
    height: u32,
    textures: Vec<(wgpu::Texture, wgpu::TextureView)>,
    next_slot: usize,
    ring: readback::AsyncReadbackRing<RenderStats>,
}

#[cfg(not(target_arch = "wasm32"))]
impl HeadlessFramePipeliner {
    pub fn new(renderer: &VoxletGpuRenderer, width: u32, height: u32) -> Self {
        let w = width.max(16);
        let h = height.max(16);
        let slot_count = readback::MAX_FRAMES_IN_FLIGHT;
        let textures = (0..slot_count)
            .map(|i| {
                let tex = renderer.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(&format!("voxlet-pipelined-out-{i}")),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: renderer.surface_format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                (tex, view)
            })
            .collect();
        Self {
            width: w,
            height: h,
            textures,
            next_slot: 0,
            ring: readback::AsyncReadbackRing::new(slot_count),
        }
    }

    pub fn is_full(&self) -> bool {
        self.ring.is_full()
    }

    pub fn in_flight(&self) -> usize {
        self.ring.in_flight()
    }

    /// Advance a non-output timeline boundary at the export resolution. Smaller
    /// scratch views would overwrite the main camera's LOD and shatter history.
    /// The previous occupant's texture-to-buffer copy is already queued, so the
    /// same GPU queue may reuse this target even when all readbacks are pending.
    pub fn advance_frame(
        &mut self,
        renderer: &mut VoxletGpuRenderer,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> RenderStats {
        let (_, view) = &self.textures[self.next_slot];
        renderer.draw_view(
            bundle,
            snapshot,
            view,
            self.width,
            self.height,
            DrawPass::Video,
        )
    }

    pub fn submit_frame(
        &mut self,
        renderer: &mut VoxletGpuRenderer,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> Result<(), GpuError> {
        let stats = self.advance_frame(renderer, bundle, snapshot);
        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % self.textures.len();
        let (tex, _) = &self.textures[slot];
        let copy_enc = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-pipelined-copy"),
            });
        self.ring
            .submit(&renderer.device, &renderer.queue, copy_enc, tex, stats)?;
        Ok(())
    }

    pub fn recv_oldest(
        &mut self,
        renderer: &VoxletGpuRenderer,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        self.ring.recv_oldest(&renderer.device)
    }
}

#[cfg(test)]
mod tests;
