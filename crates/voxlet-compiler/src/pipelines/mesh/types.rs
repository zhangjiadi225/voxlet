use std::path::PathBuf;

use glam::{Mat4, Vec2, Vec3};
use image::RgbaImage;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlbAnimInterpolation {
    Linear,
    Step,
    CubicSpline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlbAnimProperty {
    Translation,
    Rotation,
    Scale,
}

#[derive(Debug, Clone)]
pub struct GlbAnimChannel {
    pub joint_node_idx: usize,
    pub property: GlbAnimProperty,
    pub interpolation: GlbAnimInterpolation,
    pub times: Vec<f32>,
    /// Translation/scale use `[x, y, z, 0.0]`; rotation uses `[x, y, z, w]`.
    pub values: Vec<[f32; 4]>,
}

#[derive(Debug, Clone)]
pub struct GlbAnimationClip {
    pub name: String,
    pub duration_sec: f32,
    pub channels: Vec<GlbAnimChannel>,
}

#[derive(Debug, Clone)]
pub struct GlbJointSpec {
    pub node_idx: usize,
    pub name: String,
    pub parent_joint_idx: Option<usize>,
    pub rest_translation: [f32; 3],
    pub rest_rotation: [f32; 4],
    pub rest_scale: [f32; 3],
    pub inverse_bind_matrix: Mat4,
}

#[derive(Debug, Clone)]
pub struct SkinnedBakedTriangle {
    pub tri: BakedTriangle,
    pub joints: [[u16; 4]; 3],
    pub weights: [[f32; 4]; 3],
}

#[derive(Debug, Clone)]
pub struct LoadedAnimatedGlb {
    pub base_mesh: LoadedMesh,
    /// Bind-pose triangles in Voxlet Z-up space with remapped topologically sorted joint indices.
    pub skinned_tris: Vec<SkinnedBakedTriangle>,
    /// Strictly topologically sorted joint hierarchy (`parent_joint_idx < joint_idx`) in Voxlet Z-up space.
    pub joints: Vec<GlbJointSpec>,
    pub animations: Vec<GlbAnimationClip>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum BakeAnimMode {
    #[default]
    Auto,
    Static,
    Parts,
    Frames,
}

#[derive(Debug, Clone)]
pub struct BakeAnimOptions {
    pub mode: BakeAnimMode,
    pub bake_fps: f32,
    pub retarget_presets: bool,
    pub retarget_clip_paths: Vec<PathBuf>,
    /// Opt-in procedural modular attachment sockets (`head_top`, `hand_r`, `back`) for humanoid rigs.
    pub attach_modular_sockets: bool,
}

impl Default for BakeAnimOptions {
    fn default() -> Self {
        Self {
            mode: BakeAnimMode::Auto,
            bake_fps: 12.0,
            retarget_presets: false,
            retarget_clip_paths: Vec::new(),
            attach_modular_sockets: false,
        }
    }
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

