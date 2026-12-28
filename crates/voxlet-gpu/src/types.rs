//! GPU Pod buffer layouts, error types, and render telemetry structures.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GpuError {
    #[error("no compatible wgpu adapter found")]
    NoAdapter,
    #[error("failed to request wgpu device: {0}")]
    RequestDevice(String),
    #[error("voxel pool requires {bytes} bytes, exceeding the device limit of {limit} bytes")]
    PoolTooLarge { bytes: u64, limit: u64 },
    #[error("GPU buffer map error: {0}")]
    BufferMap(String),
    #[error(
        "surface data requires {bytes} bytes, exceeding the device binding limit of {limit} bytes"
    )]
    SurfaceTooLarge { bytes: u64, limit: u64 },
    #[error("render inspection: {0}")]
    Inspection(&'static str),
    #[error("media render error: {0}")]
    Media(String),
}

#[derive(Debug, Clone, Copy)]
pub struct RenderStats {
    /// Elapsed time for an explicit synchronous offscreen draw and pixel readback.
    #[cfg(not(target_arch = "wasm32"))]
    pub render_readback_ms: Option<f64>,
    pub visible_chunks: usize,
    pub total_chunks: usize,
    pub brick_instances: usize,
    pub card_instances: usize,
    pub surfel_instances: usize,
    pub active_surfels: usize,
    /// Zero until the first active emitter or burst. Live counts remain GPU-only.
    pub persistent_particles_capacity: u32,
    /// Compute dispatches can feed an EWA draw, so these counts may overlap.
    #[cfg(not(target_arch = "wasm32"))]
    pub surfel_compute_draws: usize,
    /// Instances, counted once across depth and accumulation, including shared draws.
    #[cfg(not(target_arch = "wasm32"))]
    pub surfel_ewa_draws: usize,
    #[cfg(not(target_arch = "wasm32"))]
    pub surfel_point_draws: usize,
    #[cfg(not(target_arch = "wasm32"))]
    pub voxel_pool_bytes: u64,
    pub virtual_width: u32,
    pub virtual_height: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CameraUniformGpu {
    pub view_proj: [[f32; 4]; 4],
    pub cam_origin: [f32; 4],
    pub cam_right: [f32; 4],
    pub cam_up: [f32; 4],
    pub cam_forward: [f32; 4],
    pub viewport_time: [f32; 4],
    pub wind_params: [f32; 4],
    pub silk_day: [f32; 4],
    pub silk_night: [f32; 4],
    pub water_bounds: [f32; 4],
    pub water_params: [f32; 4],
    pub water_deep: [f32; 4],
    pub water_shallow: [f32; 4],
    pub water_foam: [f32; 4],
    pub effect_params: [f32; 4], // x = shatter_amount, y = shatter_phase, z = floor_z, w = mode
    pub morph_anchor_yaw: [f32; 4], // xyz = world anchor, w = yaw
    pub morph_size_pivot: [f32; 4], // xy = size_voxels, zw = pivot_uv
    pub surface_options: [f32; 4], // x = raw surface albedo, y = staged light intensity
    pub morph_params: [f32; 4], // card morph: [frame_blend, arc_strength, pixel_world_sz, facing_code]; particle morph: [t_eased, arc_strength, style_code, per_particle_blend_flag]
    pub hd2d_params: [f32; 4], // x = transparent_bg, y = parallax_strength, z = dof_strength, w = sprite_lighting
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GpuMaterialSlot {
    pub day_rgba: [f32; 4],
    pub night_rgba: [f32; 4],
    pub params: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GpuPointLight {
    pub pos_radius: [f32; 4],
    pub color_intensity: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct BrickInstanceGpu {
    pub w_col0: [f32; 4],
    pub w_col1: [f32; 4],
    pub w_col2: [f32; 4],
    pub w_col3: [f32; 4],
    pub inv_col0: [f32; 4],
    pub inv_col1: [f32; 4],
    pub inv_col2: [f32; 4],
    pub inv_col3: [f32; 4],
    pub dims_offset: [u32; 4],
    pub pivot_outline: [f32; 4],
    pub deform_params: [f32; 4],
    pub remap_packed: [u32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct CardInstanceGpu {
    pub anchor_yaw: [f32; 4],
    pub size_pivot: [f32; 4],
    /// `[0] = (width & 0xFFFF) | ((height & 0xFFFF) << 16)`,
    /// `[1] = palette_word_offset` (`u32` word offset for per-card indexed palette, `0` otherwise),
    /// `[2] = frame_offset` (`u32` word offset for RGBA8, byte offset for indexed/material-palette),
    /// `[3] = (outline_group << 8) | facing_code` (bits 0..5 = facing, bit 6 = card-indexed, bit 7 = rgba8).
    pub tex_meta: [u32; 4],
    pub wind_pitch: [f32; 4],
    pub blend_meta: [u32; 4], // x = prev_frame_offset, y = blend_u16 (0..65535), z = pack(ffd_bend_i16, ffd_squash_i16), w = pack(ffd_hair_wave_i16, ffd_blink_u16)
    pub uv_projection: [[f32; 4]; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct CardEffectUniformGpu {
    pub anchor_yaw: [f32; 4],
    pub size_pivot: [f32; 4],
    pub tex_meta: [u32; 4],
    pub wind_pitch: [f32; 4],
    pub morph_params: [f32; 4],
}

pub(crate) struct GpuChunkMesh {
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
    pub vertex_buf: wgpu::Buffer,
    pub index_buf: wgpu::Buffer,
    pub index_count: u32,
}

/// Bit i corresponds to (z * 8 + y) * 8 + x in the original sparse leaf.
pub(crate) struct SurfaceMask(pub [u32; 16]);

impl SurfaceMask {
    pub fn new(block: &[u32]) -> Self {
        let mut mask = [0; 16];
        for (i, pair) in block.as_chunks::<2>().0.iter().take(512).enumerate() {
            if pair[0] >> 24 != 0 {
                mask[i / 32] |= 1 << (i % 32);
            }
        }
        Self(mask)
    }

    pub fn indices(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().enumerate().flat_map(|(word, &bits)| {
            let mut remaining = bits;
            std::iter::from_fn(move || {
                if remaining == 0 {
                    return None;
                }
                let bit = remaining.trailing_zeros() as usize;
                remaining &= remaining - 1;
                Some(word * 32 + bit)
            })
        })
    }

    pub fn word_len(&self) -> u32 {
        let count: u32 = self.0.iter().map(|w| w.count_ones()).sum();
        (24 + 2 * count).min(1024)
    }

    pub fn append(&self, block: &[u32], bytes: &mut Vec<u8>) {
        if self.word_len() == 1024 {
            let end = bytes.len() + 4096;
            for word in block.iter().take(1024) {
                bytes.extend_from_slice(&word.to_le_bytes());
            }
            bytes.resize(end, 0);
            return;
        }
        for word in self.0 {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        let mut prefix = 0u16;
        for word in self.0 {
            bytes.extend_from_slice(&prefix.to_le_bytes());
            prefix += word.count_ones() as u16;
        }
        for i in self.indices() {
            bytes.extend_from_slice(&block[i * 2].to_le_bytes());
            bytes.extend_from_slice(&block[i * 2 + 1].to_le_bytes());
        }
    }
}

pub(crate) struct BrickFramePoolMeta {
    pub masks: Vec<SurfaceMask>,
    /// Byte offset for dense `u8` `.vox` bricks, or `u32` word offset for sparse surface volumes.
    pub offset_or_word: u32,
    pub is_sparse_surface: bool,
    pub grid_dims: [u16; 3],
}

pub(crate) const INDEXED_CARD_PAGE_SLOTS: usize = 8;

#[derive(Default)]
pub(crate) struct IndexedCardPages {
    // Oldest first. The stored slot is stable when an entry moves to the back.
    lru: Vec<(usize, u32)>,
    padding: Vec<u8>,
}

pub(crate) const IDENTITY_UV: [[f32; 4]; 2] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0]];

pub(crate) struct CardPoolMeta {
    pub card_id: String,
    pub uv_projection: [[f32; 4]; 2],
    pub pages: Option<IndexedCardPages>,
    /// Shares the lifetime of this card's pool offsets, including across bundle replacement.
    pub accessor: Option<voxlet_format::IndexedDeltaAccessor>,
    pub width: u32,
    pub height: u32,
    pub pivot_uv: [f32; 2],
    /// Low 6 bits (`& 63`) = `CardFacing` code (0/1/2); bit 6 (`64`) = per-card 256-color indexed palette; bit 7 (`128`) = true-color RGBA8 `u32` word pool.
    pub facing_code: u32,
    /// `u32` word offset in `s_voxel_pool` of this card's 256-entry RGBA8 palette (`0` for non-indexed cards).
    pub palette_word_offset: u32,
    /// Byte offsets for material-palette and per-card indexed cards, or `u32` word offsets for RGBA8 true-color cards.
    pub frame_offsets: Vec<u32>,
}

impl CardPoolMeta {
    pub fn resolve_pair(
        &mut self,
        frames: [usize; 2],
        mut miss: impl FnMut(u32, usize),
    ) -> Option<[u32; 2]> {
        let Some(pages) = &mut self.pages else {
            return Some(frames.map(|i| self.frame_offsets[i]));
        };
        let mut offsets = [0; 2];
        for (i, frame) in frames.into_iter().enumerate() {
            let offset = if let Some(hit) = pages.lru.iter().position(|&(f, _)| f == frame) {
                pages.lru.remove(hit).1
            } else {
                let offset = if pages.lru.len() < INDEXED_CARD_PAGE_SLOTS {
                    self.frame_offsets[pages.lru.len()]
                } else {
                    // Never replace a resident endpoint while resolving its partner.
                    let victim = pages.lru.iter().position(|&(f, _)| f != frames[1 - i])?;
                    pages.lru.remove(victim).1
                };
                miss(offset, frame);
                offset
            };
            pages.lru.push((frame, offset));
            offsets[i] = offset;
        }
        Some(offsets)
    }

    pub fn with_page(
        &mut self,
        card: &voxlet_format::PixelCardAsset,
        frame: usize,
        upload: impl FnOnce(&[u8]),
    ) {
        let (Some(pages), Some(accessor)) = (&mut self.pages, &mut self.accessor) else {
            return;
        };
        let mut decoder = accessor.frames(card);
        let Some(plane) = decoder.decode_indices(frame) else {
            return;
        };
        if plane.len().is_multiple_of(4) {
            upload(plane);
        } else {
            pages.padding.clear();
            pages.padding.extend_from_slice(plane);
            pages.padding.resize(plane.len().next_multiple_of(4), 0);
            upload(&pages.padding);
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SurfelDrawUniformGpu {
    pub bounds_min_rscale: [f32; 4],
    pub bounds_max_lodmul: [f32; 4],
    pub centroid_extent: [f32; 4],
    pub meta_counts: [u32; 4],
    pub sample_params: [u32; 4],
    pub weight_ramp: [f32; 4],
    /// `[weights_offset, target_count, point_count, 0]`.
    pub morph_params: [u32; 4],
    /// `[r, g, b, active]` linear/unorm RGB override when bit 256 is set in `meta_counts.w`.
    pub material_override_rgb: [f32; 4],
    /// `[metallic, roughness, emissive, 0.0]` override when bit 256 is set in `meta_counts.w`.
    pub material_override_pbr: [f32; 4],
    pub(crate) staging: crate::staging::StageUniform,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SurfelMorphUniformGpu {
    pub src_bounds_min_rscale: [f32; 4],
    pub src_bounds_max_lodmul: [f32; 4],
    pub dst_bounds_min_rscale: [f32; 4],
    pub dst_bounds_max_lodmul: [f32; 4],
    pub src_centroid_pad: [f32; 4],
    pub dst_centroid_pad: [f32; 4],
    pub matrix_meta: [u32; 4],
    pub morph_meta: [u32; 4],
    pub morph_params: [f32; 4],
    pub src_info: [u32; 4],
    pub dst_info: [u32; 4],
    pub src_rgb: [f32; 4],
    pub src_pbr: [f32; 4],
    pub dst_rgb: [f32; 4],
    pub dst_pbr: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SurfelMorphPairGpu {
    pub src_idx: u32,
    pub dst_idx: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct PretransformedSurfelGpu {
    pub pos_radius: [f32; 4],
    pub packed_meta: [u32; 4],
}

#[inline]
pub fn pack_snorm_i16(v: f32) -> u16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16 as u16
}

#[inline]
pub fn pack_unorm_u16(v: f32) -> u16 {
    (v.clamp(0.0, 1.0) * 65535.0).round() as u16
}

#[inline]
pub fn rgba8_to_f32(c: [u8; 4]) -> [f32; 4] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        c[3] as f32 / 255.0,
    ]
}

pub fn pack_u8_slice_to_u32_words(bytes: &[u8]) -> Vec<u32> {
    if bytes.is_empty() {
        return vec![0u32];
    }
    let word_len = bytes.len().div_ceil(4);
    let mut words = vec![0u32; word_len];
    for (i, &b) in bytes.iter().enumerate() {
        words[i >> 2] |= (b as u32) << ((i & 3) * 8);
    }
    words
}
