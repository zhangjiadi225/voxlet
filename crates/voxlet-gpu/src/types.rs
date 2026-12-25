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
    #[error("media render error: {0}")]
    Media(String),
}

#[derive(Debug, Clone, Copy)]
pub struct RenderStats {
    pub visible_chunks: usize,
    pub total_chunks: usize,
    pub brick_instances: usize,
    pub card_instances: usize,
    pub surfel_instances: usize,
    pub active_surfels: usize,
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
    pub effect_params: [f32; 4],    // x = shatter_amount, y = shatter_phase, z = floor_z, w = mode
    pub morph_anchor_yaw: [f32; 4], // xyz = world anchor, w = yaw
    pub morph_size_pivot: [f32; 4], // xy = size_voxels, zw = pivot_uv
    pub morph_wind_pitch: [f32; 4], // x = outline_group, y = wind_amp, z = pitch, w = roll
    pub morph_params: [f32; 4],     // card morph: [frame_blend, arc_strength, pixel_world_sz, facing_code]; particle morph: [t_eased, arc_strength, style_code, per_particle_blend_flag]
    pub hd2d_params: [f32; 4],      // x = transparent_bg, y = parallax_strength, z = dof_strength, w = sprite_lighting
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
}

pub(crate) struct GpuChunkMesh {
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
    pub vertex_buf: wgpu::Buffer,
    pub index_buf: wgpu::Buffer,
    pub index_count: u32,
}

pub(crate) struct BrickFramePoolMeta {
    /// Byte offset for dense `u8` `.vox` bricks, or `u32` word offset for sparse surface volumes.
    pub offset_or_word: u32,
    pub is_sparse_surface: bool,
    pub grid_dims: [u16; 3],
}

pub(crate) struct CardPoolMeta {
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

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SurfelDrawUniformGpu {
    pub bounds_min_rscale: [f32; 4],
    pub bounds_max_lodmul: [f32; 4],
    pub centroid_extent: [f32; 4],
    pub meta_counts: [u32; 4],
    pub active_params: [f32; 4],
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
