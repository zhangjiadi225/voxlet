//! Quaternion `TRS` skeletal hierarchy & 2-bone IK pose evaluator producing GPU draw instances.

mod direction;
mod drivers;
pub(crate) mod ramp;
mod sampling;
#[cfg(test)]
mod tests;

pub(crate) use direction::resolve_direction_variant;
use direction::{clip_is_single_frame_hold, directional_clip, directional_frame};
pub use direction::{quantize_azimuth_sector, select_directional_clip_or_frame};
use drivers::{eval_scope_drivers, sample_scalar_track, DriverBoneOffset};
pub(crate) use drivers::{resolve_rig_params, sample_driver_value};
pub(crate) use sampling::frame_blend;
use sampling::{blended_local_trs, interval_frames, key_interval, sample_pose};
pub use sampling::{card_keys, clip_time, sample_bone_frame_blend, sample_bone_track, ClipSample};

use std::collections::HashMap;

use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use voxlet_format::{
    BoneKeyframe, BoneVisual, CardFacing, PixelCardAsset, RigDriverSampleValue, RigDriverScope,
    RigTemplate, SceneActorSpec, SurfelAsset, SurfelRigBinding, VoxelBrickAsset, VoxletWorldBundle,
};

use crate::ik::solve_two_bone_ik;
use crate::math::wrap_angle;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvaluatedMaterialOverride {
    pub rgb: [u8; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedSurfelInstance {
    pub surfel_index: u32,
    /// Distinguishes attachment points that reuse the same surface asset.
    pub binding_index: u32,
    pub actor_index: u32,
    /// Offset into `SimFrameSnapshot.surfel_skin_matrices`.
    pub matrix_offset: u32,
    /// `1` for static/rigid single-bone attachment, `> 1` (or `joint_palette.len()`) for 4-bone GPU skinning.
    pub matrix_count: u32,
    pub is_skinned: bool,
    /// Verified smoothstep argument in bind space. Zero keeps the affine disc.
    pub weight_ramp: glam::Vec4,
    /// Offset into `SimFrameSnapshot.surfel_morph_weights`.
    pub morph_weight_offset: u32,
    /// Number of sparse morph targets active in `SimFrameSnapshot.surfel_morph_weights`.
    pub morph_weight_count: u32,
    /// Optional discrete StepHold material override (J3).
    pub material_override: Option<EvaluatedMaterialOverride>,
    pub outline_group: u16,
    pub outline_enabled: bool,
    pub bounds_center: Vec3,
    pub bounds_radius: f32,
    pub world_centroid: Vec3,
    pub uniform_scale: f32,
}

#[inline]
pub fn mat4_to_affine3x4(m: Mat4) -> [[f32; 4]; 3] {
    let c0 = m.x_axis;
    let c1 = m.y_axis;
    let c2 = m.z_axis;
    let c3 = m.w_axis;
    [
        [c0.x, c1.x, c2.x, c3.x],
        [c0.y, c1.y, c2.y, c3.y],
        [c0.z, c1.z, c2.z, c3.z],
    ]
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedBrickInstance {
    pub world_from_local: Mat4,
    pub local_from_world: Mat4,
    pub brick_index: u32,
    pub frame_index: u32,
    pub dims: [u16; 3],
    pub pivot: [f32; 3],
    pub outline_group: u16,
    pub twist_yaw: f32,
    pub bend: f32,
    pub remap_pair0: [u8; 4],
    pub remap_pair1: [u8; 4],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CardDeformContext {
    pub bend: f32,
    pub squash: f32,
    pub hair_wave: f32,
    pub blink: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedCardInstance {
    pub backdrop: Option<voxlet_format::staging::Projection>,
    pub anchor_world: Vec3,
    pub size_voxels: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub card_index: u32,
    pub frame_index: u32,
    pub prev_frame_index: u32,
    pub frame_blend: f32,
    pub morph_arc_strength: f32,
    pub is_cross_clip_morph: bool,
    pub facing: CardFacing,
    pub wind_phase: f32,
    pub wind_amplitude: f32,
    pub outline_group: u16,
    pub ffd_bend: f32,
    pub ffd_squash: f32,
    pub ffd_hair_wave: f32,
    pub ffd_blink: f32,
}

pub(crate) fn finish_cards(cards: &mut [EvaluatedCardInstance], smooth: bool) {
    for c in cards {
        if smooth {
            c.frame_blend = c.frame_blend.clamp(0.0, 1.0);
        } else {
            // At an exact StepHold boundary the next frame already owns the tick.
            if c.frame_blend >= 1.0 {
                c.prev_frame_index = c.frame_index;
            } else {
                c.frame_index = c.prev_frame_index;
            }
            c.frame_blend = 0.0;
        }
        c.morph_arc_strength = 0.0;
        c.is_cross_clip_morph = false;
    }
}

/// Static indices only. The bundle remains the owner of tracks and attachment data.
pub(crate) struct CompiledRig {
    tracks: Vec<Vec<Option<usize>>>,
    holds: Vec<bool>,
    socket_bones: Vec<Option<usize>>,
    pub bindings: Vec<(usize, usize)>, // (binding index, rigid root bone)
}

impl CompiledRig {
    pub fn new(rig: &RigTemplate, bindings: &[SurfelRigBinding]) -> Self {
        let indices: HashMap<_, _> = rig
            .bones
            .iter()
            .enumerate()
            .rev()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        let bone = |id: &str| indices.get(id).copied();
        let tracks = rig
            .clips
            .iter()
            .map(|clip| {
                let mut indices = vec![None; rig.bones.len()];
                for (i, track) in clip.tracks.iter().enumerate() {
                    if let Some(bi) = bone(&track.bone_id) {
                        indices[bi].get_or_insert(i);
                    }
                }
                indices
            })
            .collect();
        Self {
            tracks,
            holds: rig
                .clips
                .iter()
                .map(|c| clip_is_single_frame_hold(Some(c)))
                .collect(),
            socket_bones: rig.sockets.iter().map(|s| bone(&s.bone_id)).collect(),
            bindings: bindings
                .iter()
                .enumerate()
                .filter(|(_, b)| b.rig_id == rig.id)
                .map(|(i, b)| (i, b.root_bone_id.as_deref().and_then(bone).unwrap_or(0)))
                .collect(),
        }
    }

    pub fn overrides(rig: &RigTemplate, spec: &SceneActorSpec) -> Vec<Option<usize>> {
        if spec.visual_overrides.is_empty() {
            return Vec::new();
        }
        rig.bones
            .iter()
            .map(|bone| {
                spec.visual_overrides
                    .iter()
                    .position(|ov| ov.bone_id == bone.id)
            })
            .collect()
    }

    pub fn keys<'a>(&self, rig: &'a RigTemplate, clip: usize, bone: usize) -> &'a [BoneKeyframe] {
        self.tracks[clip][bone].map_or(&[], |ti| &rig.clips[clip].tracks[ti].keyframes)
    }
}

// Conservative distances from the actor origin, independent of rotations and current clip.
// The temporary per-bone bounds are shared by every actor of this rig during construction.
pub(crate) struct RigReach {
    radius: f32,
    bones: Vec<(f32, f32)>, // maximum origin distance and linear scale
}

fn brick_radius(brick: &VoxelBrickAsset) -> f32 {
    let dims = Vec3::from_array(brick.dims.map(f32::from));
    let pivot = Vec3::from_array(brick.pivot);
    (dims * pivot.abs().max((Vec3::ONE - pivot).abs())).length() + dims.max_element() * 0.5
}

impl RigReach {
    pub fn new(
        bundle: &VoxletWorldBundle,
        rig: &RigTemplate,
        compiled: &CompiledRig,
        bricks: &HashMap<String, usize>,
        cards: &HashMap<String, usize>,
        surfels: &HashMap<String, usize>,
    ) -> Self {
        let brick = |id: &str| {
            bricks
                .get(id)
                .map_or(0.0, |&i| brick_radius(&bundle.bricks[i]))
        };
        let visual_radius = |visual: &BoneVisual| match visual {
            BoneVisual::Empty => 0.0,
            BoneVisual::Brick { brick_id, .. } => brick(brick_id),
            BoneVisual::IkLimb(ik) => {
                ik.upper_len.abs()
                    + ik.lower_len.abs()
                    + brick(&ik.upper_brick_id).max(brick(&ik.lower_brick_id))
            }
            BoneVisual::PixelCard {
                card_id,
                size_voxels,
            } => {
                let pivot = cards
                    .get(card_id)
                    .map_or(Vec2::ZERO, |&i| Vec2::from_array(bundle.cards[i].pivot_uv));
                // Include the farthest pivot corner, deformation and pixel expansion.
                let size = Vec2::from_array(*size_voxels);
                (size * pivot.abs().max((Vec2::ONE - pivot).abs())).length() + size.length()
            }
        };
        let mut radius = 0.0f32;
        let mut bones = Vec::with_capacity(rig.bones.len());
        for (bi, bone) in rig.bones.iter().enumerate() {
            let (parent_r, parent_s) = bone
                .parent_index
                .and_then(|p| bones.get(p as usize))
                .copied()
                .unwrap_or((0.0, 1.0));
            let mut translation = 0.0f32;
            let mut scale = 1.0f32;
            for ci in 0..rig.clips.len() {
                for key in compiled.keys(rig, ci, bi) {
                    translation = translation.max(Vec3::from_array(key.translation).length());
                    scale = scale.max(Vec3::from_array(key.scale).abs().max_element());
                }
            }
            let origin =
                parent_r + parent_s * (Vec3::from_array(bone.rest_offset).length() + translation);
            let scale = parent_s * Vec3::from_array(bone.rest_scale).abs().max_element() * scale;
            bones.push((origin, scale));
            // Cards and IK use actor scale directly, even when bone scale is small.
            radius = radius.max(origin + scale.max(1.0) * visual_radius(&bone.visual));
        }
        for (socket, &bi) in rig.sockets.iter().zip(&compiled.socket_bones) {
            let Some((origin, scale)) = bi.map(|i| bones[i]) else {
                continue;
            };
            let part = socket
                .allowed_parts
                .iter()
                .map(|p| visual_radius(&p.visual))
                .fold(0.0, f32::max);
            let reach = Vec3::from_array(socket.local_offset).length()
                + Vec3::from_array(socket.local_scale).abs().max_element() * part;
            radius = radius.max(origin + scale * reach);
        }
        for &(i, root) in &compiled.bindings {
            let binding = &bundle.surfel_bindings[i];
            let Some(&si) = surfels.get(&binding.surfel_id) else {
                continue;
            };
            let asset = &bundle.surfels[si];
            let lod = asset
                .lod_levels
                .iter()
                .map(|l| l.radius_multiplier)
                .fold(6.0, f32::max);
            let pad = Vec3::splat(asset.radius_scale * lod * 2.0);
            let min = Vec3::from_array(asset.bounds_min) - pad;
            let max = Vec3::from_array(asset.bounds_max) + pad;
            let mut extend = |bi, lo: Vec3, hi: Vec3| {
                let (origin, scale) = bones.get(bi).copied().unwrap_or((0.0, 1.0));
                radius = radius.max(origin + scale * lo.abs().max(hi.abs()).length());
            };
            if let Some(skin) = asset.skin.as_ref().filter(|s| !s.joint_palette.is_empty()) {
                for (j, &bi) in skin.joint_palette.iter().enumerate() {
                    let inverse = binding
                        .inverse_bind_matrices
                        .get(j)
                        .map(Mat4::from_cols_array)
                        .unwrap_or(Mat4::IDENTITY);
                    let (lo, hi) = transform_aabb(inverse, min, max);
                    extend(bi as usize, lo, hi);
                }
            } else {
                extend(root, min, max);
            }
        }
        Self { radius, bones }
    }

    pub fn actor_radius(
        &self,
        spec: &SceneActorSpec,
        overrides: &[Option<usize>],
        bundle: &VoxletWorldBundle,
        bricks: &HashMap<String, usize>,
    ) -> f32 {
        let mut radius = self.radius;
        for (&(origin, scale), &index) in self.bones.iter().zip(overrides) {
            if let Some(i) = index {
                if let Some(&bi) = bricks.get(&spec.visual_overrides[i].brick_id) {
                    radius = radius.max(origin + scale * brick_radius(&bundle.bricks[bi]));
                }
            }
        }
        radius
    }
}

fn transform_aabb(m: Mat4, min: Vec3, max: Vec3) -> (Vec3, Vec3) {
    let center = m.transform_point3((min + max) * 0.5);
    let half = (max - min) * 0.5;
    let extent = m.x_axis.truncate().abs() * half.x
        + m.y_axis.truncate().abs() * half.y
        + m.z_axis.truncate().abs() * half.z;
    (center - extent, center + extent)
}

/// Active cross-clip transition parameters driving both 3D skeletal pose blending and
/// per-bone 2D/2.5D pixel card morphing.
pub struct ClipCrossFade<'a> {
    pub prev_clip_id: &'a str,
    pub prev_clock_ms: f64,
    pub weight: f32,
    pub prev_frames: &'a HashMap<String, u32>,
    pub arc_strength: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn evaluate_actor_skeleton(
    actor_idx: usize,
    spec: &SceneActorSpec,
    rig: &RigTemplate,
    world_pos: Vec3,
    effective_yaw: f32,
    pitch: f32,
    roll: f32,
    actor_scale_mul: Vec3,
    clip_id: &str,
    clip_clock_ms: f64,
    camera_yaw: f32,
    deform: CardDeformContext,
    bricks: &[VoxelBrickAsset],
    cards: &[PixelCardAsset],
    surfels: &[SurfelAsset],
    surfel_bindings: &[SurfelRigBinding],
    brick_lookup: &HashMap<String, usize>,
    card_lookup: &HashMap<String, usize>,
    surfel_lookup: &HashMap<String, usize>,
    surfel_outline_override: Option<bool>,
    bone_rot_overrides: &HashMap<(usize, String), (f32, Quat)>,
    cross_fade: Option<ClipCrossFade<'_>>,
    socket_parts: &HashMap<(String, String), Option<String>>,
    out_bricks: &mut Vec<EvaluatedBrickInstance>,
    out_cards: &mut Vec<EvaluatedCardInstance>,
    out_surfels: &mut Vec<EvaluatedSurfelInstance>,
    out_skin_matrices: &mut Vec<[[f32; 4]; 3]>,
) {
    let compiled = CompiledRig::new(rig, surfel_bindings);
    let overrides = CompiledRig::overrides(rig, spec);
    let parts: Vec<_> = rig
        .sockets
        .iter()
        .map(|socket| {
            let id = socket_parts
                .iter()
                .find(|((actor, id), _)| actor == &spec.id && id == &socket.id)
                .map_or(socket.default_part_id.as_deref(), |(_, part)| {
                    part.as_deref()
                })?;
            socket.allowed_parts.iter().position(|part| part.id == id)
        })
        .collect();
    let empty_overrides = HashMap::new();
    let mut discard_morph_weights = Vec::new();
    evaluate_compiled_actor_skeleton(
        actor_idx,
        actor_idx, // Standalone evaluations have no persistent instance seed.
        spec,
        rig,
        &compiled,
        &overrides,
        world_pos,
        effective_yaw,
        pitch,
        roll,
        spec.scale,
        actor_scale_mul,
        clip_id,
        clip_clock_ms,
        None,
        None,
        0,
        camera_yaw,
        deform,
        &empty_overrides,
        None,
        None,
        bricks,
        cards,
        surfels,
        surfel_bindings,
        brick_lookup,
        card_lookup,
        surfel_lookup,
        &[],
        surfel_outline_override,
        &rotation_keys(bone_rot_overrides),
        cross_fade,
        &parts,
        &spec.palette_remap,
        out_bricks,
        out_cards,
        out_surfels,
        out_skin_matrices,
        &mut discard_morph_weights,
        false,
        None,
        None,
        None,
        &mut Vec::new(),
        None,
    );
}

// Re-key only active director overrides once per snapshot, never clone names per bone.
pub(crate) fn rotation_keys(
    rotations: &HashMap<(usize, String), (f32, Quat)>,
) -> HashMap<(usize, &str), (f32, Quat)> {
    rotations
        .iter()
        .map(|((actor, name), &value)| ((*actor, name.as_str()), value))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_compiled_actor_skeleton(
    actor_idx: usize,
    motion_seed: usize,
    spec: &SceneActorSpec,
    rig: &RigTemplate,
    compiled: &CompiledRig,
    visual_overrides: &[Option<usize>],
    world_pos: Vec3,
    effective_yaw: f32,
    pitch: f32,
    roll: f32,
    actor_scale: f32,
    actor_scale_mul: Vec3,
    clip_id: &str,
    clip_clock_ms: f64,
    pose_layers: Option<&std::sync::Arc<crate::animation::BoundPoseLayers>>,
    joint_springs: Option<&std::sync::Arc<crate::animation::BoundJointSprings>>,
    scene_ms: u64,
    camera_yaw: f32,
    deform: CardDeformContext,
    param_overrides: &HashMap<String, f32>,
    interaction_params: Option<&HashMap<String, f32>>,
    probe: Option<&mut crate::interactions::Probe>,
    bricks: &[VoxelBrickAsset],
    cards: &[PixelCardAsset],
    surfels: &[SurfelAsset],
    surfel_bindings: &[SurfelRigBinding],
    brick_lookup: &HashMap<String, usize>,
    card_lookup: &HashMap<String, usize>,
    surfel_lookup: &HashMap<String, usize>,
    weight_ramps: &[glam::Vec4],
    surfel_outline_override: Option<bool>,
    bone_rot_overrides: &HashMap<(usize, &str), (f32, Quat)>,
    cross_fade: Option<ClipCrossFade<'_>>,
    socket_parts: &[Option<usize>],
    palette_remap: &[(u8, u8)],
    out_bricks: &mut Vec<EvaluatedBrickInstance>,
    out_cards: &mut Vec<EvaluatedCardInstance>,
    out_surfels: &mut Vec<EvaluatedSurfelInstance>,
    out_skin_matrices: &mut Vec<[[f32; 4]; 3]>,
    out_morph_weights: &mut Vec<f32>,
    subframe_smooth: bool,
    preview_driver: Option<&std::sync::Arc<voxlet_format::RigDriverSpec>>,
    view_values: Option<&HashMap<String, RigDriverSampleValue>>,
    edits: Option<&crate::layers::Edits>,
    out_layers: &mut Vec<crate::layers::EvaluatedLayer>,
    observations: Option<&mut Vec<crate::observation::ActorPose>>,
) {
    let starts = (out_bricks.len(), out_cards.len(), out_surfels.len());
    let wind_phase = motion_seed as f32 * 0.9;
    let rel = wrap_angle(effective_yaw - camera_yaw);
    let mut variant_clip: Option<String> = None;
    let mut variant_basis: Option<String> = None;
    let resolve = |id: &str, clock| {
        let explicit_variant = resolve_direction_variant(rig, id, rel);
        let directional = explicit_variant
            .as_ref()
            .map(|(index, _)| *index)
            .or_else(|| directional_clip(rig, id, rel));
        let resolved = directional.or_else(|| rig.clips.iter().position(|c| c.id == id));
        let index = resolved.unwrap_or(0);
        let time = explicit_variant
            .as_ref()
            .and_then(|_| rig.clips.iter().find(|clip| clip.id == id))
            .or_else(|| rig.clips.get(index))
            .map(|clip| clip_time(clip, clock));
        (
            index,
            time,
            directional.is_none() && compiled.holds.get(index).copied().unwrap_or(true),
            resolved,
            explicit_variant,
        )
    };
    let (clip, sampled, hold, resolved, explicit_var) = resolve(clip_id, clip_clock_ms);
    if let Some((vc, basis)) = explicit_var {
        variant_clip = Some(rig.clips[vc].id.clone());
        variant_basis = Some(basis);
    }
    let time = sampled.map_or(0., |sample| sample.progress);
    // Pose layers select concrete clips independently of camera direction.
    let mut layer_sample = pose_layers.map(|layers| layers.sampler(rig, scene_ms, clip_clock_ms));
    let prev_clip = cross_fade.as_ref().map(|cf| {
        let (index, sample, _, _, variant) = resolve(cf.prev_clip_id, cf.prev_clock_ms);
        (index, sample.map_or(0., |t| t.progress), variant.is_some())
    });

    let active_clip_name = if variant_clip.is_some() {
        clip_id
    } else {
        rig.clips
            .get(clip)
            .map(|c| c.id.as_str())
            .unwrap_or(clip_id)
    };
    let mut resolved_params = Vec::new();
    let mut pose_bone_offsets = HashMap::<usize, DriverBoneOffset>::new();
    let mut shared_bone_offsets = HashMap::<usize, DriverBoneOffset>::new();
    let mut morph_weight_map = HashMap::<(u16, u16), f32>::new();
    let mut bone_vis_override = HashMap::<usize, bool>::new();
    let mut bone_mat_override = HashMap::<usize, u16>::new();

    if let Some(ext) = &rig.extensions {
        let (param_vals, rp) = resolve_rig_params(
            ext,
            active_clip_name,
            time,
            param_overrides,
            interaction_params,
        );
        resolved_params = rp;
        // Apply ActorPose drivers before computing world matrices & IK so reference bone rotation is final.
        eval_scope_drivers(
            ext,
            RigDriverScope::ActorPose,
            &param_vals,
            None,
            &mut pose_bone_offsets,
            &mut morph_weight_map,
            &mut bone_vis_override,
            &mut bone_mat_override,
        );
        // Apply ActorShared drivers (helper bones, expressions, shared appearance).
        eval_scope_drivers(
            ext,
            RigDriverScope::ActorShared,
            &param_vals,
            None,
            &mut shared_bone_offsets,
            &mut morph_weight_map,
            &mut bone_vis_override,
            &mut bone_mat_override,
        );
        // Evaluate clip-level discrete StepHold appearance tracks and named morph tracks.
        if let Some(cext) = ext.clip_extensions.get(active_clip_name) {
            for ap in &cext.appearance_tracks {
                if let Some(bi) = rig.bones.iter().position(|b| b.id == ap.bone_id) {
                    if !ap.visibility_keys.is_empty() {
                        bone_vis_override.insert(bi, ap.visible_at(time));
                    }
                    if let Some(mi) = ap.material_at(time) {
                        bone_mat_override.insert(bi, mi);
                    }
                }
            }
            for mt in &cext.morph_tracks {
                if let Some(val) = sample_scalar_track(&mt.keyframes, time) {
                    for &(b_idx, _) in &compiled.bindings {
                        let binding = &surfel_bindings[b_idx];
                        if let Some(&s_idx) = surfel_lookup.get(&binding.surfel_id) {
                            if let Some(table) = &surfels[s_idx].morph_table {
                                if let Some(t_idx) =
                                    table.targets.iter().position(|t| t.name == mt.param_name)
                                {
                                    let entry = morph_weight_map
                                        .entry((s_idx as u16, t_idx as u16))
                                        .or_insert(0.0);
                                    *entry += val;
                                }
                            }
                        }
                    }
                }
            }
        }
        if view_values.is_some() {
            eval_scope_drivers(
                ext,
                RigDriverScope::ViewRelative,
                &param_vals,
                view_values,
                &mut shared_bone_offsets,
                &mut morph_weight_map,
                &mut bone_vis_override,
                &mut bone_mat_override,
            );
        }
    }
    let mut hidden_bones = Vec::new();
    let keys = |ci, bi| {
        if rig.clips.is_empty() {
            &[][..]
        } else {
            compiled.keys(rig, ci, bi)
        }
    };

    let actor_rot = Quat::from_euler(EulerRot::ZYX, effective_yaw, pitch, roll).normalize();
    let root_scale = Vec3::splat(actor_scale) * actor_scale_mul;
    let actor_root_mat = Mat4::from_scale_rotation_translation(root_scale, actor_rot, world_pos);

    let remap0 = [
        palette_remap.first().map(|p| p.0).unwrap_or(0),
        palette_remap.first().map(|p| p.1).unwrap_or(0),
        palette_remap.get(1).map(|p| p.0).unwrap_or(0),
        palette_remap.get(1).map(|p| p.1).unwrap_or(0),
    ];
    let remap1 = [
        palette_remap.get(2).map(|p| p.0).unwrap_or(0),
        palette_remap.get(2).map(|p| p.1).unwrap_or(0),
        palette_remap.get(3).map(|p| p.0).unwrap_or(0),
        palette_remap.get(3).map(|p| p.1).unwrap_or(0),
    ];

    let live = rig
        .extensions
        .as_ref()
        .and_then(|ext| ext.live_layers.as_ref());
    let bone_root = live.map_or(actor_root_mat, |layers| {
        actor_root_mat * crate::layers::canvas_to_actor(layers)
    });
    let mut layer_frames = live.map(|_| vec![None; rig.bones.len()]);
    let mut bone_world_mats = Vec::with_capacity(rig.bones.len());
    let mut bone_world_rots = Vec::with_capacity(rig.bones.len());
    let mut bone_world_scales = Vec::with_capacity(rig.bones.len());
    let mut ik = Vec::new();

    for (bi, bone) in rig.bones.iter().enumerate() {
        let current = key_interval(keys(clip, bi), time);
        let cur_sample = sample_pose(current, time);
        let mut variant_frame = None;
        let mut sample =
            if let (Some(cf), Some((pc, t, variant))) = (cross_fade.as_ref(), prev_clip) {
                let prev_sample = sample_pose(key_interval(keys(pc, bi), t), t);
                // The transition cache only knows the logical clip. The resolved
                // pose owns the outgoing drawing for this camera, including exact keys.
                variant_frame = variant.then_some(u32::from(prev_sample.frame_index));
                let w = cf.weight.clamp(0.0, 1.0);
                let (translation, rotation_quat, scale) =
                    blended_local_trs(&prev_sample, &cur_sample, w);
                BoneKeyframe {
                    t: cur_sample.t,
                    translation,
                    rotation_quat,
                    scale,
                    twist_yaw: prev_sample.twist_yaw
                        + (cur_sample.twist_yaw - prev_sample.twist_yaw) * w,
                    bend: prev_sample.bend + (cur_sample.bend - prev_sample.bend) * w,
                    ik_target_delta: Vec3::from_array(prev_sample.ik_target_delta)
                        .lerp(Vec3::from_array(cur_sample.ik_target_delta), w)
                        .to_array(),
                    frame_index: cur_sample.frame_index,
                    easing: cur_sample.easing,
                }
            } else {
                cur_sample
            };

        if let Some((clip, t, weight)) = layer_sample.as_mut().and_then(|sample| sample(bi)) {
            let overlay = sample_pose(key_interval(keys(clip, bi), t), t);
            (sample.translation, sample.rotation_quat, sample.scale) =
                blended_local_trs(&sample, &overlay, weight);
        }

        let rest_rot = Quat::from_array(bone.rest_rotation_quat).normalize();
        let mut local_rot = (rest_rot * Quat::from_array(sample.rotation_quat)).normalize();
        if let Some(offset) = joint_springs.and_then(|joints| joints.rotation_at(bi, scene_ms)) {
            local_rot = (local_rot * offset).normalize();
        }
        let mut local_pos =
            Vec3::from_array(bone.rest_offset) + Vec3::from_array(sample.translation);
        let mut local_scale = Vec3::from_array(bone.rest_scale) * Vec3::from_array(sample.scale);

        for offsets in [&pose_bone_offsets, &shared_bone_offsets] {
            if let Some(offset) = offsets.get(&bi) {
                offset.apply(&mut local_pos, &mut local_rot, &mut local_scale);
            }
        }

        if !bone_rot_overrides.is_empty() {
            if let Some(&(w, target_q)) = bone_rot_overrides.get(&(actor_idx, bone.id.as_str())) {
                local_rot = local_rot.slerp(target_q, w).normalize();
            }
        }

        let edit = edits.and_then(|e| e.get(&bi));
        if let Some(edit) = edit {
            edit.apply(&mut local_pos, &mut local_rot, &mut local_scale);
        }
        let local_mat = Mat4::from_scale_rotation_translation(local_scale, local_rot, local_pos);

        let (parent_mat, parent_rot, parent_scale) = match bone.parent_index {
            Some(pi) if (pi as usize) < bi => (
                bone_world_mats[pi as usize],
                bone_world_rots[pi as usize],
                bone_world_scales[pi as usize],
            ),
            _ => (bone_root, actor_rot, root_scale),
        };

        let world_mat = parent_mat * local_mat;
        let world_rot = (parent_rot * local_rot).normalize();
        let world_scale = parent_scale * local_scale;
        let bone_world_pos = world_mat.w_axis.truncate();
        bone_world_mats.push(world_mat);
        bone_world_rots.push(world_rot);
        bone_world_scales.push(world_scale);
        if probe.is_some() {
            continue;
        }

        let mut hidden_by_track = bone_vis_override.get(&bi).copied() == Some(false);
        if let Some(frames) = &mut layer_frames {
            let (frame, hidden) = edit
                .copied()
                .unwrap_or_default()
                .sample(sample.frame_index, hidden_by_track);
            frames[bi] = (!hidden).then_some(frame);
            hidden_by_track = hidden;
        }
        if hidden_by_track {
            hidden_bones.push(bi);
            if !matches!(&bone.visual, BoneVisual::IkLimb(_)) {
                continue;
            }
        }

        let hidden_by_socket = rig.sockets.iter().enumerate().any(|(si, sock)| {
            socket_parts.get(si).copied().flatten().is_some()
                && sock.hides_bones.iter().any(|h| h == &bone.id)
        });
        if hidden_by_socket {
            continue;
        }

        let override_brick = visual_overrides
            .get(bi)
            .copied()
            .flatten()
            .map(|i| spec.visual_overrides[i].brick_id.as_str());

        match &bone.visual {
            BoneVisual::Empty => {
                // Allow empty prop sockets (e.g. `prop_shoulder`) to attach a brick when overridden!
                if let Some(target_id) = override_brick {
                    if let Some(&b_idx) = brick_lookup.get(target_id) {
                        let brick = &bricks[b_idx];
                        out_bricks.push(EvaluatedBrickInstance {
                            world_from_local: world_mat,
                            local_from_world: world_mat.inverse(),
                            brick_index: b_idx as u32,
                            frame_index: 0,
                            dims: brick.dims,
                            pivot: brick.pivot,
                            outline_group: spec.outline_group,
                            twist_yaw: sample.twist_yaw,
                            bend: sample.bend,
                            remap_pair0: remap0,
                            remap_pair1: remap1,
                        });
                    }
                }
            }
            BoneVisual::Brick {
                brick_id,
                default_frame,
            } => {
                let target_id = override_brick.unwrap_or(brick_id.as_str());
                let Some(&b_idx) = brick_lookup.get(target_id) else {
                    continue;
                };
                let brick = &bricks[b_idx];
                let frame_count = brick.frames.len().max(1);
                let f_idx = if sample.frame_index > 0 {
                    (sample.frame_index as usize).min(frame_count - 1)
                } else {
                    (*default_frame as usize).min(frame_count - 1)
                };
                out_bricks.push(EvaluatedBrickInstance {
                    world_from_local: world_mat,
                    local_from_world: world_mat.inverse(),
                    brick_index: b_idx as u32,
                    frame_index: f_idx as u32,
                    dims: brick.dims,
                    pivot: brick.pivot,
                    outline_group: spec.outline_group,
                    twist_yaw: sample.twist_yaw,
                    bend: sample.bend,
                    remap_pair0: remap0,
                    remap_pair1: remap1,
                });
            }
            BoneVisual::PixelCard {
                card_id,
                size_voxels,
            } => {
                let Some(&c_idx) = card_lookup.get(card_id) else {
                    continue;
                };
                let card = &cards[c_idx];
                let (e_yaw, e_pitch, e_roll) = world_rot.to_euler(EulerRot::ZYX);
                let max_frame = card.frame_count().saturating_sub(1) as u32;
                let (cur_prev_fi, cur_next_fi, cur_local_u) = interval_frames(current);
                let (prev_fi, next_fi, frame_blend, arc_strength, is_cross_clip_morph) =
                    if let Some(cf) = cross_fade.as_ref() {
                        let pf = variant_frame
                            .or_else(|| cf.prev_frames.get(&bone.id).copied())
                            .unwrap_or_else(|| {
                                prev_clip.map_or(cur_prev_fi, |(pc, prev_time, _)| {
                                    frame_blend(keys(pc, bi), prev_time).0
                                })
                            });
                        (pf, cur_next_fi, cf.weight, cf.arc_strength, true)
                    } else {
                        (cur_prev_fi, cur_next_fi, cur_local_u, 0.04, false)
                    };
                let dir_frame_offset = directional_frame(card, rel, hold);
                let final_next_fi = (next_fi + dir_frame_offset).min(max_frame);
                let final_prev_fi = if is_cross_clip_morph {
                    prev_fi.min(max_frame)
                } else {
                    (prev_fi + dir_frame_offset).min(max_frame)
                };
                let card_scale_xy = Vec2::new(
                    actor_scale * (actor_scale_mul.x + actor_scale_mul.y) * 0.5,
                    actor_scale * actor_scale_mul.z,
                );
                out_cards.push(EvaluatedCardInstance {
                    backdrop: None,
                    anchor_world: bone_world_pos,
                    size_voxels: Vec2::from_array(*size_voxels) * card_scale_xy,
                    yaw: e_yaw,
                    pitch: e_pitch,
                    roll: e_roll,
                    card_index: c_idx as u32,
                    frame_index: final_next_fi,
                    prev_frame_index: final_prev_fi,
                    frame_blend,
                    morph_arc_strength: arc_strength,
                    is_cross_clip_morph,
                    facing: card.facing,
                    wind_phase,
                    wind_amplitude: if matches!(card.facing, CardFacing::HangingBanner) {
                        0.6
                    } else {
                        0.0
                    },
                    outline_group: spec.outline_group,
                    ffd_bend: (deform.bend + sample.bend).clamp(-1.0, 1.0),
                    ffd_squash: deform.squash.clamp(-1.0, 1.0),
                    ffd_hair_wave: deform.hair_wave.clamp(-1.0, 1.0),
                    ffd_blink: deform.blink.clamp(0.0, 1.0),
                });
            }
            BoneVisual::IkLimb(ik_spec) => {
                let root_world = bone_world_pos;
                let local_target = (Vec3::from_array(ik_spec.rest_target)
                    + Vec3::from_array(sample.ik_target_delta))
                    * actor_scale;
                let target_world = root_world + world_rot * local_target;
                let pole_world = world_rot * Vec3::from_array(ik_spec.pole_hint);

                let sol = solve_two_bone_ik(
                    root_world,
                    target_world,
                    ik_spec.upper_len * actor_scale,
                    ik_spec.lower_len * actor_scale,
                    pole_world,
                );
                if observations.is_some() {
                    ik.push((bi, sol));
                }
                if hidden_by_track {
                    continue;
                }

                if let Some(&ub_idx) = brick_lookup.get(&ik_spec.upper_brick_id) {
                    let ub = &bricks[ub_idx];
                    let u_mat = Mat4::from_scale_rotation_translation(
                        Vec3::splat(actor_scale),
                        sol.upper_rot,
                        sol.root_pos,
                    );
                    out_bricks.push(EvaluatedBrickInstance {
                        world_from_local: u_mat,
                        local_from_world: u_mat.inverse(),
                        brick_index: ub_idx as u32,
                        frame_index: 0,
                        dims: ub.dims,
                        pivot: ub.pivot,
                        outline_group: spec.outline_group,
                        twist_yaw: 0.0,
                        bend: 0.0,
                        remap_pair0: remap0,
                        remap_pair1: remap1,
                    });
                }

                if let Some(&lb_idx) = brick_lookup.get(&ik_spec.lower_brick_id) {
                    let lb = &bricks[lb_idx];
                    let l_mat = Mat4::from_scale_rotation_translation(
                        Vec3::splat(actor_scale),
                        sol.lower_rot,
                        sol.mid_pos,
                    );
                    out_bricks.push(EvaluatedBrickInstance {
                        world_from_local: l_mat,
                        local_from_world: l_mat.inverse(),
                        brick_index: lb_idx as u32,
                        frame_index: 0,
                        dims: lb.dims,
                        pivot: lb.pivot,
                        outline_group: spec.outline_group,
                        twist_yaw: 0.0,
                        bend: 0.0,
                        remap_pair0: remap0,
                        remap_pair1: remap1,
                    });
                }
            }
        }
    }

    if let Some(sample) = probe {
        sample.root = actor_root_mat;
        sample.bones = bone_world_mats;
        sample.params = resolved_params;
        return;
    }
    // Resolve the draw order only after the complete parent-first pose is known.
    let layer_start = out_layers.len();
    if let (Some(live), Some(frames)) = (live, layer_frames) {
        for layer in &live.layers {
            let bi = usize::from(layer.bone_index);
            let Some(frame) = frames[bi] else { continue };
            let Some(tile) = layer.frames.get(usize::from(frame)) else {
                continue;
            };
            let Some(&card_index) = card_lookup.get(&tile.card_id) else {
                continue;
            };
            let offset = Vec3::new(
                f32::from(tile.origin[0]) - layer.pivot[0],
                f32::from(tile.origin[1]) - layer.pivot[1],
                0.,
            );
            out_layers.push(crate::layers::EvaluatedLayer {
                actor_index: actor_idx,
                bone_index: bi,
                card_index,
                frame,
                sampling: layer.sampling,
                mask_bone: layer.mask_bone,
                mask_only: layer.mask_only,
                bend: edits
                    .and_then(|values| values.get(&bi))
                    .and_then(|edit| edit.bend),
                pixels_per_voxel: f32::from(live.canvas[1])
                    / (live.world_height * spec.scale.abs()),
                tile_to_world: bone_world_mats[bi] * Mat4::from_translation(offset),
            });
        }
    }
    let mut sockets = Vec::new();
    let mut socket_transforms = Vec::new();
    for (si, socket) in rig.sockets.iter().enumerate() {
        let Some(bone_idx) = compiled.socket_bones[si] else {
            continue;
        };
        let s_pos =
            bone_world_mats[bone_idx].transform_point3(Vec3::from_array(socket.local_offset));
        if observations.is_none() && socket_parts[si].is_none() {
            continue;
        }
        let bone_rot = bone_world_rots[bone_idx];
        let bone_scale = bone_world_scales[bone_idx];

        let raw_q = Quat::from_array(socket.local_rotation_quat);
        let local_rot = if raw_q.length_squared() > 1e-12 {
            raw_q.normalize()
        } else {
            Quat::IDENTITY
        };
        let s_rot = (bone_rot * local_rot).normalize();
        let s_scale = bone_scale * Vec3::from_array(socket.local_scale);
        let s_mat = Mat4::from_scale_rotation_translation(s_scale, s_rot, s_pos);
        if observations.is_some() {
            sockets.push((si, s_pos));
            socket_transforms.push(s_mat);
        }
        let Some(part) = socket_parts[si] else {
            continue;
        };
        let part_opt = &socket.allowed_parts[part];
        match &part_opt.visual {
            BoneVisual::Brick {
                brick_id,
                default_frame,
            } => {
                let Some(&b_idx) = brick_lookup.get(brick_id) else {
                    continue;
                };
                let brick = &bricks[b_idx];
                let frame_count = brick.frames.len().max(1);
                let f_idx = (*default_frame as usize).min(frame_count - 1);
                out_bricks.push(EvaluatedBrickInstance {
                    world_from_local: s_mat,
                    local_from_world: s_mat.inverse(),
                    brick_index: b_idx as u32,
                    frame_index: f_idx as u32,
                    dims: brick.dims,
                    pivot: brick.pivot,
                    outline_group: spec.outline_group,
                    twist_yaw: 0.0,
                    bend: 0.0,
                    remap_pair0: remap0,
                    remap_pair1: remap1,
                });
            }
            BoneVisual::PixelCard {
                card_id,
                size_voxels,
            } => {
                let Some(&c_idx) = card_lookup.get(card_id) else {
                    continue;
                };
                let card = &cards[c_idx];
                let (e_yaw, e_pitch, e_roll) = s_rot.to_euler(EulerRot::ZYX);
                let card_scale_xy = Vec2::new((s_scale.x + s_scale.y) * 0.5, s_scale.z);
                let max_frame = card.frame_count().saturating_sub(1) as u32;
                let dir_frame_offset = directional_frame(card, rel, hold);
                let final_fi = dir_frame_offset.min(max_frame);
                out_cards.push(EvaluatedCardInstance {
                    backdrop: None,
                    anchor_world: s_pos,
                    size_voxels: Vec2::from_array(*size_voxels) * card_scale_xy,
                    yaw: e_yaw,
                    pitch: e_pitch,
                    roll: e_roll,
                    card_index: c_idx as u32,
                    frame_index: final_fi,
                    prev_frame_index: final_fi,
                    frame_blend: 0.0,
                    morph_arc_strength: 0.0,
                    is_cross_clip_morph: false,
                    facing: card.facing,
                    wind_phase,
                    wind_amplitude: if matches!(card.facing, CardFacing::HangingBanner) {
                        0.6
                    } else {
                        0.0
                    },
                    outline_group: spec.outline_group,
                    ffd_bend: 0.0,
                    ffd_squash: 0.0,
                    ffd_hair_wave: 0.0,
                    ffd_blink: 0.0,
                });
            }
            BoneVisual::Empty | BoneVisual::IkLimb(_) => {}
        }
    }

    // Emit unified hollow surface particle (`SurfelAsset`) instances bound to this rig.
    for &(binding_idx, root_bi) in &compiled.bindings {
        let binding = &surfel_bindings[binding_idx];
        let Some(&s_idx) = surfel_lookup.get(&binding.surfel_id) else {
            continue;
        };
        let surfel = &surfels[s_idx];
        if surfel.points.is_empty() {
            continue;
        }
        // Only an explicit owning bone controls appearance. An unbound skin has no single owner.
        let has_owner = !surfel.is_skinned() || binding.root_bone_id.is_some();
        if has_owner && bone_vis_override.get(&root_bi).copied() == Some(false) {
            continue;
        }
        let material_override = bone_mat_override
            .get(&root_bi)
            .filter(|_| has_owner)
            .and_then(|&mi| {
                let entry = rig.extensions.as_ref()?.materials.get(mi as usize)?;
                Some(EvaluatedMaterialOverride {
                    rgb: entry.rgb,
                    metallic: entry.metallic,
                    roughness: entry.roughness,
                    emissive: entry.emissive,
                })
            });
        let morph_weight_offset = out_morph_weights.len() as u32;
        let mut morph_weight_count = 0u32;
        let (eff_bmin, eff_bmax) = if let Some(table) = &surfel.morph_table {
            let mut weights = Vec::with_capacity(table.targets.len());
            for ti in 0..table.targets.len() {
                let w = morph_weight_map
                    .get(&(s_idx as u16, ti as u16))
                    .copied()
                    .unwrap_or(0.0)
                    .clamp(0.0, 1.0);
                weights.push(w);
            }
            morph_weight_count = weights.len() as u32;
            out_morph_weights.extend_from_slice(&weights);
            surfel.expanded_bounds_for_weights(&weights)
        } else {
            (surfel.bounds_min, surfel.bounds_max)
        };
        let matrix_offset = out_skin_matrices.len() as u32;
        let outline_enabled = surfel_outline_override.unwrap_or(surfel.outline_enabled);
        // The composite pass reserves groups 0 and 1 for surfaces without ink.
        // An explicit preview override must also work on ungrouped actors.
        let outline_group = if surfel_outline_override == Some(true) && spec.outline_group < 2 {
            2u16.saturating_add(actor_idx as u16)
        } else {
            spec.outline_group
        };

        if let Some(skin) = &surfel.skin {
            let j_count = skin.joint_palette.len();
            if j_count > 0 {
                let mut sum_centroid = Vec3::ZERO;
                let mut sum_weight = 0.0f32;
                let mut w_min = Vec3::splat(f32::INFINITY);
                let mut w_max = Vec3::splat(f32::NEG_INFINITY);

                for (lj, &gi) in skin.joint_palette.iter().enumerate() {
                    let b_world = bone_world_mats
                        .get(gi as usize)
                        .copied()
                        .unwrap_or(actor_root_mat);
                    let ibm = binding
                        .inverse_bind_matrices
                        .get(lj)
                        .map(Mat4::from_cols_array)
                        .unwrap_or(Mat4::IDENTITY);
                    let skin_mat = b_world * ibm;
                    out_skin_matrices.push(mat4_to_affine3x4(skin_mat));

                    if let Some(&q) = skin.bone_weighted_centroids.get(lj) {
                        if q[3] > 1e-6 {
                            let wp = skin_mat.transform_point3(Vec3::new(
                                q[0] / q[3],
                                q[1] / q[3],
                                q[2] / q[3],
                            ));
                            sum_centroid += wp * q[3];
                            sum_weight += q[3];
                        }
                    }
                    if eff_bmin != surfel.bounds_min || eff_bmax != surfel.bounds_max {
                        // Morph deltas live in bind space, prior to the inverse bind matrix.
                        let (min, max) = transform_aabb(
                            skin_mat,
                            Vec3::from_array(eff_bmin),
                            Vec3::from_array(eff_bmax),
                        );
                        w_min = w_min.min(min);
                        w_max = w_max.max(max);
                    } else if let Some(&(bmin, bmax)) = skin.bone_local_bounds.get(lj) {
                        let (min, max) =
                            transform_aabb(b_world, Vec3::from_array(bmin), Vec3::from_array(bmax));
                        w_min = w_min.min(min);
                        w_max = w_max.max(max);
                    }
                }

                let (bounds_center, bounds_radius) = if w_min.x.is_finite() {
                    let c = (w_min + w_max) * 0.5;
                    let r = ((w_max - w_min).length() * 0.5 + surfel.radius_scale * actor_scale)
                        .max(1.0);
                    (c, r)
                } else {
                    let bmin = Vec3::from_array(eff_bmin);
                    let bmax = Vec3::from_array(eff_bmax);
                    let c = actor_root_mat.transform_point3((bmin + bmax) * 0.5);
                    let r = ((bmax - bmin).length() * 0.5 * actor_scale).max(1.0);
                    (c, r)
                };
                let world_centroid = if sum_weight > 1e-5 {
                    sum_centroid / sum_weight
                } else {
                    bounds_center
                };
                let uniform_scale = (root_scale.x + root_scale.y + root_scale.z) / 3.0;
                out_surfels.push(EvaluatedSurfelInstance {
                    surfel_index: s_idx as u32,
                    binding_index: binding_idx as u32,
                    actor_index: actor_idx as u32,
                    matrix_offset,
                    matrix_count: j_count as u32,
                    is_skinned: true,
                    weight_ramp: weight_ramps
                        .get(s_idx)
                        .copied()
                        .unwrap_or_else(|| ramp::from_asset(surfel)),
                    morph_weight_offset,
                    morph_weight_count,
                    material_override,
                    outline_group,
                    outline_enabled,
                    bounds_center,
                    bounds_radius,
                    world_centroid,
                    uniform_scale: uniform_scale.max(0.01),
                });
                continue;
            }
        }

        // Static / rigid single-bone attachment
        let rigid_mat = bone_world_mats
            .get(root_bi)
            .copied()
            .unwrap_or(actor_root_mat);
        out_skin_matrices.push(mat4_to_affine3x4(rigid_mat));
        let bmin = Vec3::from_array(eff_bmin);
        let bmax = Vec3::from_array(eff_bmax);
        let local_center = (bmin + bmax) * 0.5;
        let bounds_center = rigid_mat.transform_point3(local_center);
        let sx = rigid_mat.x_axis.truncate().length();
        let sy = rigid_mat.y_axis.truncate().length();
        let sz = rigid_mat.z_axis.truncate().length();
        let max_s = sx.max(sy).max(sz).max(0.01);
        let bounds_radius =
            ((bmax - bmin).length() * 0.5 * max_s + surfel.radius_scale * max_s).max(1.0);
        out_surfels.push(EvaluatedSurfelInstance {
            surfel_index: s_idx as u32,
            binding_index: binding_idx as u32,
            actor_index: actor_idx as u32,
            matrix_offset,
            matrix_count: 1,
            is_skinned: false,
            weight_ramp: glam::Vec4::ZERO,
            morph_weight_offset,
            morph_weight_count,
            material_override,
            outline_group,
            outline_enabled,
            bounds_center,
            bounds_radius,
            world_centroid: bounds_center,
            uniform_scale: max_s,
        });
    }
    if let Some(poses) = observations {
        let needs_view = rig.extensions.as_ref().is_some_and(|ext| {
            !ext.direction_variants.is_empty()
                || ext
                    .drivers
                    .iter()
                    .any(|d| d.scope == RigDriverScope::ViewRelative)
        }) || resolved.is_some_and(|ci| rig.clips[ci].id != clip_id)
            || directional_clip(rig, clip_id, rel).is_some()
            || out_cards[starts.1..].iter().any(|c| {
                let id = &cards[c.card_index as usize].id;
                id.ends_with("_dir4") || id.ends_with("_dir8")
            });
        let view_input = (needs_view && view_values.is_none()).then(|| {
            Box::new(crate::view::ActorViewInput {
                layer_edits: edits.cloned(),
                motion_seed,
                preview_driver: preview_driver.cloned(),
                world_pos,
                effective_yaw,
                pitch,
                roll,
                actor_scale,
                actor_scale_mul,
                deform,
                subframe_smooth,
                rotations: bone_rot_overrides
                    .iter()
                    .filter(|((idx, _), _)| *idx == actor_idx)
                    .map(|((_, name), &rot)| ((*name).to_owned(), rot))
                    .collect(),
                reference_rotations: bone_world_rots,
                overrides: param_overrides.clone(),
                interaction_params: interaction_params.cloned(),
                socket_parts: socket_parts.to_vec(),
                palette_remap: palette_remap.to_vec(),
                surfel_outline_override,
                previous: cross_fade.as_ref().map(|prev| crate::view::PreviousClip {
                    clip_id: prev.prev_clip_id.to_owned(),
                    clock_ms: prev.prev_clock_ms,
                    weight: prev.weight,
                    frames: prev.prev_frames.clone(),
                    arc_strength: prev.arc_strength,
                }),
            })
        });
        poses.push(crate::observation::ActorPose {
            view_input,
            pose_layers: pose_layers.cloned(),
            joint_springs: joint_springs.cloned(),
            placement: None,
            frame_remainder_ms: 0.,
            effective_yaw,
            actor_index: actor_idx,
            actor_id: spec.id.clone(),
            rig_id: rig.id.clone(),
            requested: clip_id.to_owned(),
            resolved: resolved.map(|i| rig.clips[i].id.clone()),
            progress: time,
            clock_ms: clip_clock_ms,
            sampled,
            transition: cross_fade.as_ref().and_then(|cf| {
                let (prev, _, _) = prev_clip?;
                Some(crate::observation::Transition::new(
                    &rig.clips.get(prev)?.id,
                    &rig.clips.get(clip)?.id,
                    cf.weight,
                ))
            }),
            transitioning: cross_fade.is_some(),
            sockets,
            socket_transforms,
            ik,
            root: actor_root_mat,
            bones: bone_world_mats,
            bricks: starts.0..out_bricks.len(),
            cards: starts.1..out_cards.len(),
            layers: layer_start..out_layers.len(),
            surfels: starts.2..out_surfels.len(),
            hidden_bones,
            resolved_params,
            variant_clip,
            variant_basis,
        });
    }
}
