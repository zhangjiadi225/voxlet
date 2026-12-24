//! Cross-platform `wgpu` hybrid pixel/voxel renderer (`voxlet-gpu`).
//!
//! Submodules:
//! - [`camera_uniform`] — Texel-snapped oblique handscroll orthographic camera & frustum math.
//! - [`gbuffer`]        — Virtual pixel-art G-Buffer render targets & bind groups.
//! - [`mesher`]         — Cross-chunk Greedy Quad Mesher with 4-level Voxel Corner AO.
//! - [`pipelines`]      — Multi-stage `wgpu` BindGroupLayouts & RenderPipelines (`shaders/*.wgsl`).
//! - [`readback`]       — Aligned headless RGBA8 frame readback for CLI QA & video encoding.
//! - [`types`]          — Pod GPU buffer layouts, error types, and render statistics.

mod camera_uniform;
mod gbuffer;
pub mod mesher;
pub mod morph;
mod pipelines;
mod readback;
pub mod types;

use std::collections::HashMap;

use bytemuck::Zeroable;
use voxlet_format::{CardFacing, VoxletWorldBundle, CHUNK_SIDE};
use voxlet_sim::SimFrameSnapshot;
use wgpu::util::DeviceExt;

use crate::camera_uniform::compute_camera_frustum;
use crate::gbuffer::PixelGbufferTargets;
use crate::mesher::greedy_mesh_chunk;
use crate::morph::{build_pixel_morph_table, MorphPixelGpu};
use crate::pipelines::{create_voxlet_pipelines, VoxletPipelines};
use crate::readback::readback_texture_rgba8;
pub use crate::types::{GpuError, RenderStats};
use crate::types::{
    pack_u8_slice_to_u32_words, rgba8_to_f32, BrickFramePoolMeta, BrickInstanceGpu,
    CameraUniformGpu, CardInstanceGpu, CardPoolMeta, GpuChunkMesh, GpuMaterialSlot, GpuPointLight,
};

pub struct VoxletGpuRenderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    surface_format: wgpu::TextureFormat,
    pixel_upscale: u32,

    scene_bgl: wgpu::BindGroupLayout,
    gbuf_read_bgl: wgpu::BindGroupLayout,
    blit_bgl: wgpu::BindGroupLayout,

    chunk_pipeline: wgpu::RenderPipeline,
    brick_pipeline: wgpu::RenderPipeline,
    card_pipeline: wgpu::RenderPipeline,
    shatter_pipeline: wgpu::RenderPipeline,
    morph_pipeline: wgpu::RenderPipeline,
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

    brick_inst_buf: wgpu::Buffer,
    brick_inst_cap: usize,
    card_inst_buf: wgpu::Buffer,
    card_inst_cap: usize,
    morph_inst_buf: wgpu::Buffer,
    morph_inst_cap: usize,
    morph_uploaded_key: Option<(usize, usize, usize)>,
    morph_cache: HashMap<(usize, usize, usize), Vec<MorphPixelGpu>>,

    chunk_meshes: Vec<GpuChunkMesh>,
    brick_frame_offsets: Vec<Vec<BrickFramePoolMeta>>,
    card_frame_offsets: Vec<CardPoolMeta>,
    light_count: u32,

    targets: Option<PixelGbufferTargets>,
}

impl VoxletGpuRenderer {
    pub fn new_headless(pixel_upscale: u32) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_headless_async(pixel_upscale))
    }

    pub async fn new_headless_async(pixel_upscale: u32) -> Result<Self, GpuError> {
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
            blit_bgl,
            chunk_pipeline,
            brick_pipeline,
            card_pipeline,
            shatter_pipeline,
            morph_pipeline,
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

        let quad_verts: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let quad_indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let quad_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-quad-vbuf"),
            contents: bytemuck::cast_slice(&quad_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-quad-ibuf"),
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

        Self {
            device,
            queue,
            surface_format,
            pixel_upscale: pixel_upscale.max(1),
            scene_bgl,
            gbuf_read_bgl,
            blit_bgl,
            chunk_pipeline,
            brick_pipeline,
            card_pipeline,
            shatter_pipeline,
            morph_pipeline,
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
            brick_inst_buf,
            brick_inst_cap,
            card_inst_buf,
            card_inst_cap,
            morph_inst_buf,
            morph_inst_cap,
            morph_uploaded_key: None,
            morph_cache: HashMap::new(),
            chunk_meshes: Vec::new(),
            brick_frame_offsets: Vec::new(),
            card_frame_offsets: Vec::new(),
            light_count: 0,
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

    pub fn upload_bundle(&mut self, bundle: &VoxletWorldBundle) {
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
                pos_radius: [l.position[0], l.position[1], l.position[2], l.radius.max(1.0)],
                color_intensity: [l.color_rgb[0], l.color_rgb[1], l.color_rgb[2], l.intensity],
            };
        }
        self.light_count = l_cnt as u32;
        self.queue
            .write_buffer(&self.lights_sbuf, 0, bytemuck::cast_slice(&gpu_lights));

        let mut pool_bytes: Vec<u8> = Vec::new();
        let align_pool_u32 = |buf: &mut Vec<u8>| -> u32 {
            let rem = buf.len() & 3;
            if rem != 0 {
                buf.resize(buf.len() + (4 - rem), 0);
            }
            (buf.len() >> 2) as u32
        };

        self.brick_frame_offsets.clear();
        for brick in &bundle.bricks {
            let expected = brick.voxel_len();
            let mut metas = Vec::with_capacity(brick.frames.len());
            for frame in &brick.frames {
                if let Some(sparse) = &frame.sparse_surface {
                    let word_off = align_pool_u32(&mut pool_bytes);
                    let total_words =
                        sparse.macro_cells.len() + sparse.blocks.iter().map(|b| b.len()).sum::<usize>();
                    pool_bytes.reserve(total_words * 4);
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
            self.brick_frame_offsets.push(metas);
        }

        self.card_frame_offsets.clear();
        self.morph_cache.clear();
        self.morph_uploaded_key = None;
        for card in &bundle.cards {
            let facing_base = match card.facing {
                CardFacing::CameraBillboardYaw => 0u32,
                CardFacing::FixedPlane => 1u32,
                CardFacing::HangingBanner => 2u32,
            };
            let (facing_code, offsets) = if card.is_true_color() {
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
                (facing_base | 128u32, offsets)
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
                (facing_base, offsets)
            };
            self.card_frame_offsets.push(CardPoolMeta {
                width: card.width as u32,
                height: card.height as u32,
                pivot_uv: card.pivot_uv,
                facing_code,
                frame_offsets: offsets,
            });
        }

        let packed_words = pack_u8_slice_to_u32_words(&pool_bytes);
        self.voxel_pool_sbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-voxel-pool-sbuf"),
            contents: bytemuck::cast_slice(&packed_words),
            usage: wgpu::BufferUsages::STORAGE,
        });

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
            &self.gbuf_read_bgl,
            &self.blit_bgl,
            &self.nearest_sampler,
            vw,
            vh,
        ));
    }

    pub fn render_to_view(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        output_view: &wgpu::TextureView,
        output_w: u32,
        output_h: u32,
    ) -> RenderStats {
        let vw = (output_w / self.pixel_upscale).max(16);
        let vh = (output_h / self.pixel_upscale).max(16);
        self.ensure_gbuffer(vw, vh);

        let mut frustum = compute_camera_frustum(bundle, snapshot, vw, vh, self.light_count);

        // Prepare optional 1-to-1 GPU pixel morph draw ONLY for explicit cross-clip transitions.
        let mut morph_draw_count: u32 = 0;
        if snapshot.shatter_amount <= 0.001 && snapshot.card_instances.len() == 1 {
            let ci = &snapshot.card_instances[0];
            if ci.is_cross_clip_morph
                && ci.prev_frame_index != ci.frame_index
                && ci.frame_blend.abs() > 0.005
                && (1.0 - ci.frame_blend).abs() > 0.005
            {
                let c_idx = ci.card_index as usize;
                if let (Some(meta), Some(card)) = (
                    self.card_frame_offsets.get(c_idx),
                    bundle.cards.get(c_idx),
                ) {
                    let cw = card.width as usize;
                    let ch = card.height as usize;
                    let raw_frames = &card.rgba_frames;
                    if cw > 0 && ch > 0 && !raw_frames.is_empty() {
                        let fa = (ci.prev_frame_index as usize).min(raw_frames.len() - 1);
                        let fb = (ci.frame_index as usize).min(raw_frames.len() - 1);
                        let key = (c_idx, fa, fb);
                        if !self.morph_cache.contains_key(&key) {
                            if self.morph_cache.len() >= 32 {
                                self.morph_cache.clear();
                                self.morph_uploaded_key = None;
                            }
                            let tbl =
                                build_pixel_morph_table(cw, ch, &raw_frames[fa], &raw_frames[fb]);
                            self.morph_cache.insert(key, tbl);
                        }
                        if let Some(pairs) = self.morph_cache.get(&key) {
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
                                    (meta.facing_code & 127) as f32,
                                ];
                                morph_draw_count = pairs.len() as u32;
                            }
                        }
                    }
                }
            }
        }

        self.queue
            .write_buffer(&self.cam_ubuf, 0, bytemuck::bytes_of(&frustum.uniform));

        let mut gpu_bricks = Vec::with_capacity(snapshot.brick_instances.len());
        for inst in &snapshot.brick_instances {
            let world_center = inst.world_from_local.w_axis.truncate();
            let rel = world_center - frustum.snapped_target;
            let bound_r = (inst.dims[0].max(inst.dims[1]).max(inst.dims[2]) as f32) * 1.2 + 8.0;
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

        let mut gpu_cards = Vec::with_capacity(snapshot.card_instances.len());
        for ci in &snapshot.card_instances {
            let rel = ci.anchor_world - frustum.snapped_target;
            let bound_r = ci.size_voxels.max_element() + 8.0;
            if rel.dot(frustum.cam_right).abs() > frustum.half_w + bound_r
                || rel.dot(frustum.cam_up).abs() > frustum.half_h + bound_r
            {
                continue;
            }
            let Some(meta) = self.card_frame_offsets.get(ci.card_index as usize) else {
                continue;
            };
            if meta.frame_offsets.is_empty() {
                continue;
            }
            let f_off =
                meta.frame_offsets[(ci.frame_index as usize).min(meta.frame_offsets.len() - 1)];
            let prev_f_off =
                meta.frame_offsets[(ci.prev_frame_index as usize).min(meta.frame_offsets.len() - 1)];
            let blend_u16 = (ci.frame_blend.clamp(0.0, 1.0) * 65535.0).round() as u32;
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
                    meta.width,
                    meta.height,
                    f_off,
                    ((ci.outline_group as u32) << 8) | (meta.facing_code & 255),
                ],
                wind_pitch: [ci.wind_phase, ci.wind_amplitude, ci.pitch, ci.roll],
                blend_meta: [prev_f_off, blend_u16, 0, 0],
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

        let targets = self.targets.as_ref().unwrap();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-frame-encoder"),
            });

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

            if !gpu_bricks.is_empty() {
                rpass.set_pipeline(&self.brick_pipeline);
                rpass.set_vertex_buffer(0, self.cube_vbuf.slice(..));
                rpass.set_vertex_buffer(1, self.brick_inst_buf.slice(..));
                rpass.set_index_buffer(self.cube_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                rpass.draw_indexed(0..36, 0, 0..(gpu_bricks.len() as u32));
            }

            if !gpu_cards.is_empty() {
                if snapshot.shatter_amount > 0.001 {
                    rpass.set_pipeline(&self.shatter_pipeline);
                    rpass.set_vertex_buffer(0, self.card_inst_buf.slice(..));
                    for (ci_idx, card) in gpu_cards.iter().enumerate() {
                        let verts = card
                            .tex_meta[0]
                            .saturating_mul(card.tex_meta[1])
                            .saturating_mul(6);
                        if verts > 0 {
                            rpass.draw(0..verts, ci_idx as u32..(ci_idx as u32 + 1));
                        }
                    }
                } else if morph_draw_count > 0 {
                    rpass.set_pipeline(&self.morph_pipeline);
                    rpass.set_vertex_buffer(0, self.morph_inst_buf.slice(..));
                    rpass.draw(0..6, 0..morph_draw_count);
                } else {
                    rpass.set_pipeline(&self.card_pipeline);
                    rpass.set_vertex_buffer(0, self.quad_vbuf.slice(..));
                    rpass.set_vertex_buffer(1, self.card_inst_buf.slice(..));
                    rpass.set_index_buffer(self.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                    rpass.draw_indexed(0..6, 0, 0..(gpu_cards.len() as u32));
                }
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
            card_instances: gpu_cards.len(),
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
