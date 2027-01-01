//! Cross-platform `wgpu` hybrid pixel/voxel renderer (`voxlet-gpu`).
//!
//! Submodules:
//! - [`camera_uniform`] — Texel-snapped oblique handscroll orthographic camera & frustum math.
//! - [`effects`]        — Pose-bound clips and depth-tested screen primitives.
//! - [`gbuffer`]        — Virtual pixel-art G-Buffer render targets & bind groups.
//! - [`mesher`]         — Cross-chunk Greedy Quad Mesher with 4-level Voxel Corner AO.
//! - [`overlay`]        — Pixel-native virtual-grid speech bubbles & animated emotion bursts.
//! - [`particle_rig`]   — Single-pass compute renderer for driven 2D particle rig actors.
//! - [`pipelines`]      — Multi-stage `wgpu` BindGroupLayouts & RenderPipelines (`shaders/*.wgsl`).
//! - [`readback`]       — Aligned headless RGBA8 frame readback for CLI QA & video encoding.
//! - [`types`]          — Pod GPU buffer layouts, error types, and render statistics.

mod camera_uniform;
pub mod composition;
pub mod effects;
use effects::actor_particles;
pub use effects::{EffectCommand, STRIDE as VIEW_EFFECT_STRIDE};
mod gbuffer;
mod hand_drawn;
mod headless;
#[cfg(not(target_arch = "wasm32"))]
pub use headless::HeadlessFramePipeliner;
mod layers;
pub use hand_drawn::HandDrawnProof;
pub use layers::{LiveLayerHit, LiveParticleHit};
#[cfg(all(feature = "native-media", not(target_arch = "wasm32")))]
pub mod media;
pub mod mesher;
pub mod morph;
pub(crate) mod overlay;
mod particle_emitter;
pub mod particle_rig;
mod pipelines;
mod preview;
mod readback;
mod review;
use review::DrawPass;
pub use review::{InspectedFrame, SurfelAllocation};
mod performance;
mod staging;
pub mod surfel_rt;
mod transition;
pub mod types;
mod upload;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use bytemuck::Zeroable;
use glam::{Mat4, Vec3};
use voxlet_format::card_codec::IndexedDeltaFrames;
use voxlet_format::{PixelCardAsset, VoxletWorldBundle};
use voxlet_sim::{EvaluatedBrickInstance, SimFrameSnapshot};
use wgpu::util::DeviceExt;

use crate::camera_uniform::compute_camera_frustum;
pub use crate::camera_uniform::project_world_to_screen_uv;
use crate::gbuffer::PixelGbufferTargets;
use crate::morph::{
    build_pixel_morph_table, build_world_shatter_particles, extract_indexed_brick_points,
    MorphParticle3DGpu,
};
use crate::pipelines::{create_voxlet_pipelines, VoxletPipelines};
use crate::surfel_rt::SurfelRendererState;
pub use crate::surfel_rt::{CapturedSurfelEndpoint, DEFAULT_MAX_SURFEL_POINTS_PER_FRAME};
use crate::types::{
    pack_snorm_i16, pack_unorm_u16, BrickFramePoolMeta, BrickInstanceGpu, CameraUniformGpu,
    CardEffectUniformGpu, CardInstanceGpu, CardPoolMeta, GpuChunkMesh, GpuMaterialSlot,
    GpuPointLight,
};
pub use crate::types::{GpuError, RenderStats};

const INDEXED_CARD_RESIDENT_THRESHOLD: u64 = 4 * 1024 * 1024;
const CARD_CACHE_BYTES: u64 = 16 * 1024 * 1024;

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
        self.get_or_upload_with(device, key, wgpu::BufferUsages::VERTEX, build)
    }

    fn get_or_upload_with<T: bytemuck::Pod>(
        &mut self,
        device: &wgpu::Device,
        key: K,
        usage: wgpu::BufferUsages,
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
                usage,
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
    use voxlet_format::grid::{GridColor, GridFrame};
    let grid = GridFrame::new(card, frame, meta.accessor.as_mut())?;
    Some(
        grid.particles()
            .filter_map(|(id, color)| match color {
                GridColor::Rgba([_, _, _, alpha]) if alpha < 128 => None,
                _ => Some(id),
            })
            .collect(),
    )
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

pub struct VoxletGpuRenderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_info: Option<wgpu::AdapterInfo>,
    surface_format: wgpu::TextureFormat,
    layers: Option<layers::Compositor>,
    submitted_layers: Option<(u64, layers::Batch)>,
    #[cfg(not(target_arch = "wasm32"))]
    pending_frames: std::collections::VecDeque<wgpu::SubmissionIndex>,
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
    actor_particles: Option<actor_particles::Renderer>,
    timeline: effects::EffectTimeline,
    post: Option<Box<effects::post::Processor>>,
    submitted_post: effects::post::PostState,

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
    last_render: Option<RenderStats>,
}

fn begin_gbuffer_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    targets: &PixelGbufferTargets,
    clear: bool,
) -> wgpu::RenderPass<'a> {
    let color = |view| {
        Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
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
        multiview_mask: None,
    })
}

impl VoxletGpuRenderer {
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
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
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
            submitted_layers: None,
            #[cfg(not(target_arch = "wasm32"))]
            pending_frames: Default::default(),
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
            actor_particles: None,
            timeline: effects::EffectTimeline::default(),
            post: None,
            submitted_post: effects::post::PostState::default(),
            brick_shatter_cache: None,
            chunk_meshes: Vec::new(),
            brick_frame_offsets: Vec::new(),
            card_frame_offsets: Vec::new(),
            light_count: 0,
            overlay_rgba_buf: Vec::new(),
            overlay_dirty_rect: None,
            targets: None,
            last_render: None,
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
        Self::sample_projection(bundle, snapshot, [width, height], self.pixel_upscale)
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
        // Offscreen callers have no swapchain pacing. Wait for just the oldest
        // frame before allocating another frame's uploads. Newer work can run
        // concurrently, including the native video readback ring.
        #[cfg(not(target_arch = "wasm32"))]
        if self.pending_frames.len() == readback::MAX_FRAMES_IN_FLIGHT {
            let oldest = self.pending_frames.pop_front();
            // Some backends cannot wait. Pacing is best-effort on those devices.
            if matches!(
                self.device.poll(wgpu::PollType::Wait {
                    submission_index: oldest,
                    timeout: None,
                }),
                Ok(wgpu::PollStatus::QueueEmpty)
            ) {
                self.pending_frames.clear();
            }
        }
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
        let mut frustum = compute_camera_frustum(bundle, snapshot, vw, vh, self.light_count);
        let cues = match self.view_effects.as_mut() {
            Some(fx) if show_live_effects => fx.actor_cues(
                &pass,
                snapshot,
                &frustum.uniform.view_proj,
                &self.timeline.presets,
            ),
            _ => &snapshot.actor_particles,
        };
        // Whole-scene transitions own the source geometry. Paired measurement
        // passes also need the unmodified draws on both sides of the comparison.
        let actor_fx = if !cues.is_empty()
            && snapshot.shatter_amount <= 0.001
            && self.cross_form_morph.is_none()
            && self.surfel_state.surfel_morph.is_none()
            && !matches!(&pass, DrawPass::Capture(_) | DrawPass::Reference { .. })
        {
            let renderer = self.actor_particles.get_or_insert_with(|| {
                actor_particles::Renderer::new(
                    &self.device,
                    &self.scene_bgl,
                    &self.surfel_compute_pipeline,
                )
            });
            renderer.prepare(
                &self.device,
                actor_particles::Sources {
                    cues,
                    bundle,
                    snapshot,
                    surfaces: &self.surfel_state,
                    bricks: &self.brick_frame_offsets,
                    cards: &mut self.card_frame_offsets,
                    live: show_live_effects,
                    frustum: &frustum,
                },
            )
        } else {
            None
        };
        let hidden = actor_fx.as_ref();
        let playback = matches!(&pass, DrawPass::Playback);
        let layers = layers::Batch::prepare(
            snapshot,
            hidden.map_or(&[][..], |h| h.layers.as_slice()),
            &self.card_frame_offsets,
            [output_w, output_h],
            &pass,
            self.device.limits().max_texture_dimension_2d,
            if playback {
                self.submitted_layers.take().map(|(_, batch)| batch)
            } else {
                None
            },
        );
        self.ensure_gbuffer(vw, vh);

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
                for (i, inst) in snapshot.brick_instances.iter().enumerate() {
                    if hidden.is_some_and(|h| h.bricks[i]) {
                        continue;
                    }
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
                if hidden.is_some_and(|h| h.cards[i]) {
                    continue;
                }
                if matches!(&pass,DrawPass::Reference{actor,part:None,..} if actor.cards.contains(&i))
                {
                    continue;
                }
                let rel = ci.anchor_world - frustum.snapped_target;
                let bound_r = ci.size_voxels.max_element() + 8.0;
                if ci.backdrop.is_none()
                    && (rel.dot(frustum.cam_right).abs() > frustum.half_w + bound_r
                        || rel.dot(frustum.cam_up).abs() > frustum.half_h + bound_r)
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
                if let Some(projection) = ci.backdrop {
                    use voxlet_format::staging::Projection;
                    let facing = match projection {
                        Projection::Screen => 3,
                        Projection::Panorama => 4,
                    };
                    // Retain texture encoding, suppress outline and rig facing.
                    tex_meta[3] = (meta.facing_code & 192) | facing;
                }
                // Particle tables describe source texels. Keep projected planes
                // on the textured path so both endpoints use the same UV map.
                let uv_projection = if show_live_effects {
                    meta.uv_projection
                } else {
                    types::IDENTITY_UV
                };
                let preserve_projection = ci.backdrop.is_some()
                    || ((shattering || ci.is_cross_clip_morph)
                        && uv_projection != types::IDENTITY_UV);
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
                hidden.map_or(&[][..], |h| h.surfels.as_slice()),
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
        if let Some(renderer) = self.actor_particles.as_mut().filter(|_| actor_fx.is_some()) {
            renderer.encode(
                &self.device,
                &self.queue,
                &mut encoder,
                &self.scene_bg,
                &self.surfel_cam_bg,
                &self.surfel_state,
            );
        }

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
                        depth_slice: None,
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
                    multiview_mask: None,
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
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &ewa.ewa_normal_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &ewa.ewa_pbr_view,
                            depth_slice: None,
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
                    multiview_mask: None,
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
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.normal_ao_view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        }),
                        Some(wgpu::RenderPassColorAttachment {
                            view: &targets.id_mat_view,
                            depth_slice: None,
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
                    multiview_mask: None,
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
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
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
                    snapshot,
                    frustum.uniform.view_proj,
                );
            }
        }
        let particles = self.persistent.as_ref().filter(|_| show_particles);
        let view_effects = self
            .view_effects
            .as_ref()
            .filter(|fx| show_live_effects && fx.visible(&frustum.uniform.view_proj));
        if particles.is_some() || view_effects.is_some() || actor_fx.is_some() {
            let mut ppass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-particles-and-effects-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.composite_view,
                    depth_slice: None,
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
                multiview_mask: None,
            });
            if let Some(renderer) = self.actor_particles.as_ref().filter(|_| actor_fx.is_some()) {
                renderer.draw(&mut ppass, &self.scene_bg);
            }
            if let Some(particles) = particles {
                particles.draw(&mut ppass);
            }
            if let Some(effects) = view_effects {
                effects.draw(&mut ppass, &self.scene_bg);
            }
        }

        // A live observation must use the last submitted controls, including
        // during a pending clear. Reference and geometry passes bypass grading.
        if show_live_effects && !observing {
            self.submitted_post.clone_from(&self.timeline.post);
        }
        let post = if show_live_effects {
            effects::post::Processor::prepare(
                &mut self.post,
                &self.device,
                self.surface_format,
                [output_w, output_h],
                &self.submitted_post,
            )
        } else {
            None
        };
        let scene_output = post.as_ref().map_or(output_view, |p| &p.scene);
        if layers.len() > 0 {
            self.layers
                .get_or_insert_with(|| layers::Compositor::new(&self.device, self.surface_format))
                .encode(
                    &self.device,
                    &mut encoder,
                    &self.voxel_pool_sbuf,
                    targets,
                    scene_output,
                    &layers,
                );
        } else {
            let mut bpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-blit-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scene_output,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            bpass.set_pipeline(&self.blit_pipeline);
            bpass.set_bind_group(0, &targets.blit_bind_group, &[]);
            bpass.draw(0..3, 0..1);
        }
        if let Some(post) = post {
            post.encode(
                &self.device,
                &self.queue,
                &mut encoder,
                output_view,
                &self.submitted_post,
                playback || layers.len() == 0,
            );
        }

        let _submission = self.queue.submit(std::iter::once(encoder.finish()));
        #[cfg(not(target_arch = "wasm32"))]
        self.pending_frames.extend(_submission);

        let stats = RenderStats {
            #[cfg(not(target_arch = "wasm32"))]
            render_readback_ms: None,
            visible_chunks,
            total_chunks: self.chunk_meshes.len(),
            brick_instances: gpu_bricks.len(),
            card_instances: gpu_cards.len() + card_effects.len() + layers.len(),
            surfel_instances: surfel_draws.len() + usize::from(surfel_morph_draw.is_some()),
            active_surfels: active_surfels_count,
            persistent_particles_capacity: self
                .persistent
                .as_ref()
                .map_or(0, |emitter| emitter.capacity()),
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
        };
        self.last_render = Some(stats);
        if playback {
            // Multiple views (and renderer replacements) can share a simulation frame ID.
            static NEXT_SUBMISSION: AtomicU64 = AtomicU64::new(1);
            let id = NEXT_SUBMISSION.fetch_add(1, Ordering::Relaxed);
            self.submitted_layers = Some((id, layers));
        }
        stats
    }

    /// Returns `true` while persistent GPU particles have active/unexpired instances.
    pub fn persistent_particles_active(&self) -> bool {
        self.persistent.as_ref().is_some_and(|p| !p.idle())
    }
}

#[cfg(test)]
mod tests;
