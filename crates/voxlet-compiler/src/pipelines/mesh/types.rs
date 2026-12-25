use glam::{Vec2, Vec3};
use image::RgbaImage;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

#[derive(Debug, Clone)]
pub struct BakedTriangle {
    pub pos: [Vec3; 3],
    pub norm: [Vec3; 3],
    pub uv: [Vec2; 3],
    /// Linear-space base color multiplier + alpha.
    pub base_color: [f32; 4],
    pub texture_idx: Option<usize>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub mr_texture_idx: Option<usize>,
    /// Linear-space emissive factor (already scaled by emissiveStrength).
    pub emissive_factor: [f32; 3],
    pub emissive_texture_idx: Option<usize>,
    pub uv_scale: Vec2,
    pub uv_offset: Vec2,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub is_glass: bool,
}

#[derive(Debug, Clone)]
pub struct LoadedMesh {
    pub triangles: Vec<BakedTriangle>,
    pub textures: Vec<RgbaImage>,
}

#[derive(Debug, Clone)]
pub struct BakeMeshReport {
    pub brick_dims: [u16; 3],
    pub macro_grid_dims: [u16; 3],
    pub occupied_blocks: usize,
    pub total_blocks: usize,
    pub active_voxels: usize,
    pub occupancy_ratio: f32,
}

#[derive(Default)]
pub(crate) struct VoxelAccum {
    pub(crate) r: f32,
    pub(crate) g: f32,
    pub(crate) b: f32,
    pub(crate) nx: f32,
    pub(crate) ny: f32,
    pub(crate) nz: f32,
    pub(crate) rough: f32,
    pub(crate) metallic: f32,
    pub(crate) emissive: f32,
    pub(crate) count: f32,
}

#[inline]
pub(crate) fn srgb_to_linear(c: f32) -> f32 {
    c.clamp(0.0, 1.0).powf(2.2)
}

#[inline]
pub(crate) fn linear_to_srgb(c: f32) -> f32 {
    c.clamp(0.0, 1.0).powf(1.0 / 2.2)
}

pub(crate) fn sample_tex_rgba(tex: &RgbaImage, uv: Vec2) -> [f32; 4] {
    let w = tex.width().max(1) as f32;
    let h = tex.height().max(1) as f32;
    let u = uv.x.rem_euclid(1.0);
    let v = (1.0 - uv.y).rem_euclid(1.0);
    let x = (u * (w - 1.0)).round().clamp(0.0, w - 1.0) as u32;
    let y = (v * (h - 1.0)).round().clamp(0.0, h - 1.0) as u32;
    let p = tex.get_pixel(x, y);
    [
        p[0] as f32 / 255.0,
        p[1] as f32 / 255.0,
        p[2] as f32 / 255.0,
        p[3] as f32 / 255.0,
    ]
}

