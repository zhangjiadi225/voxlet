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
pub enum MeshRepresentation {
    /// Legacy 2-level `8×8×8` sparse micro-voxel shell rendered via GPU 3D-DDA.
    #[default]
    SparseVoxel,
    /// Hollow 3D Surface Particle Shell (`SurfelAsset`) rendered natively as oriented PBR surfels
    /// with progressive prefix LOD, 4-bone GPU skinning, and zero-resampling GPU effects.
    Surfel,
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
    pub representation: MeshRepresentation,
    pub mode: BakeAnimMode,
    pub bake_fps: f32,
    pub retarget_presets: bool,
    pub retarget_clip_paths: Vec<PathBuf>,
    /// Opt-in procedural modular attachment sockets (`head_top`, `hand_r`, `back`) for humanoid rigs.
    pub attach_modular_sockets: bool,
    /// Optional cap on baked surfel count (`None` derives budget automatically from surface area & resolution).
    pub max_surfels: Option<usize>,
    /// When true, sets `SurfelAsset.outline_enabled = true` (studio PBR + 1px silhouette outline).
    pub surfel_outline: bool,
}

impl Default for BakeAnimOptions {
    fn default() -> Self {
        Self {
            representation: MeshRepresentation::SparseVoxel,
            mode: BakeAnimMode::Auto,
            bake_fps: 12.0,
            retarget_presets: false,
            retarget_clip_paths: Vec::new(),
            attach_modular_sockets: false,
            max_surfels: None,
            surfel_outline: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BakedTriangle {
    pub pos: [Vec3; 3],
    pub norm: [Vec3; 3],
    pub uv: [Vec2; 3],
    /// Per-vertex linear-space RGBA multiplier (`COLOR_0`, defaults to white `[1.0; 4]`).
    pub color: [[f32; 4]; 3],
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
    pub double_sided: bool,
    pub is_unlit: bool,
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
    /// Non-zero when baked with `MeshRepresentation::Surfel`.
    pub surfel_count: usize,
    pub surfel_skinned_joints: usize,
    pub surfel_vram_bytes: usize,
    pub surfel_lod_tiers: usize,
    /// Offline verified interior surface coverage ratio (`0.0 ..= 1.0`, `1.0` = zero holes).
    pub surfel_coverage_ratio: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct SampledTriMaterial {
    pub base_lin: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    pub emissive: f32,
}

/// Evaluates glTF/OBJ triangle PBR material at interpolated UV coordinates.
/// Returns `None` when the sample is discarded by alpha mask/blend cutoff.
pub(crate) fn sample_triangle_material(
    tri: &BakedTriangle,
    textures: &[RgbaImage],
    uv: Vec2,
    bary: [f32; 3],
) -> Option<SampledTriMaterial> {
    let v_gltf = 1.0 - uv.y;
    let uv_t = Vec2::new(
        uv.x * tri.uv_scale.x + tri.uv_offset.x,
        1.0 - (v_gltf * tri.uv_scale.y + tri.uv_offset.y),
    );
    let tex = tri.texture_idx.and_then(|ti| textures.get(ti));
    let mr_tex = tri.mr_texture_idx.and_then(|ti| textures.get(ti));
    let em_tex = tri.emissive_texture_idx.and_then(|ti| textures.get(ti));
    let vcol = [
        tri.color[0][0] * bary[0] + tri.color[1][0] * bary[1] + tri.color[2][0] * bary[2],
        tri.color[0][1] * bary[0] + tri.color[1][1] * bary[1] + tri.color[2][1] * bary[2],
        tri.color[0][2] * bary[0] + tri.color[1][2] * bary[1] + tri.color[2][2] * bary[2],
        tri.color[0][3] * bary[0] + tri.color[1][3] * bary[1] + tri.color[2][3] * bary[2],
    ];

    let (mut base_lin, eff_alpha) = if let Some(t) = tex {
        let tc = sample_tex_rgba(t, uv_t);
        (
            [
                srgb_to_linear(tc[0]) * tri.base_color[0] * vcol[0],
                srgb_to_linear(tc[1]) * tri.base_color[1] * vcol[1],
                srgb_to_linear(tc[2]) * tri.base_color[2] * vcol[2],
            ],
            tc[3] * tri.base_color[3] * vcol[3],
        )
    } else {
        (
            [
                tri.base_color[0] * vcol[0],
                tri.base_color[1] * vcol[1],
                tri.base_color[2] * vcol[2],
            ],
            tri.base_color[3] * vcol[3],
        )
    };

    if !tri.is_glass
        && ((tri.alpha_mode == AlphaMode::Mask && eff_alpha < tri.alpha_cutoff)
            || (tri.alpha_mode == AlphaMode::Blend && eff_alpha < 0.25))
    {
        return None;
    }

    let (roughness, metallic) = if tri.is_glass {
        base_lin = [0.015, 0.035, 0.065];
        (0.05f32, 0.28f32)
    } else if let Some(mt) = mr_tex {
        let mc = sample_tex_rgba(mt, uv_t);
        (
            (mc[1] * tri.roughness_factor).clamp(0.04, 1.0),
            (mc[2] * tri.metallic_factor).clamp(0.0, 1.0),
        )
    } else {
        (
            tri.roughness_factor.clamp(0.04, 1.0),
            tri.metallic_factor.clamp(0.0, 1.0),
        )
    };

    let em_lin = if let Some(et) = em_tex {
        let ec = sample_tex_rgba(et, uv_t);
        [
            srgb_to_linear(ec[0]) * tri.emissive_factor[0],
            srgb_to_linear(ec[1]) * tri.emissive_factor[1],
            srgb_to_linear(ec[2]) * tri.emissive_factor[2],
        ]
    } else {
        tri.emissive_factor
    };
    let em_mag = em_lin[0].max(em_lin[1]).max(em_lin[2]);
    let emissive = if em_mag > 0.04 {
        base_lin = [
            base_lin[0].max(em_lin[0]).min(1.0),
            base_lin[1].max(em_lin[1]).min(1.0),
            base_lin[2].max(em_lin[2]).min(1.0),
        ];
        (em_mag / 1.5).clamp(0.0, 1.0)
    } else {
        0.0
    };

    Some(SampledTriMaterial {
        base_lin,
        roughness,
        metallic,
        emissive,
    })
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

