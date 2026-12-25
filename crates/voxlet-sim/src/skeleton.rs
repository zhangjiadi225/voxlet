//! Quaternion `TRS` skeletal hierarchy & 2-bone IK pose evaluator producing GPU draw instances.

use std::collections::HashMap;

use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use voxlet_format::{
    BoneKeyframe, BoneVisual, CardFacing, EasingKind, LoopMode, MotionClip3D, PixelCardAsset,
    RigTemplate, SceneActorSpec, SurfelAsset, SurfelRigBinding, VoxelBrickAsset,
};

use crate::ik::solve_two_bone_ik;
use crate::math::{apply_easing, wrap_angle};

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedSurfelInstance {
    pub surfel_index: u32,
    pub actor_index: u32,
    /// Offset into `SimFrameSnapshot.surfel_skin_matrices`.
    pub matrix_offset: u32,
    /// `1` for static/rigid single-bone attachment, `> 1` (or `joint_palette.len()`) for 4-bone GPU skinning.
    pub matrix_count: u32,
    pub is_skinned: bool,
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

/// Quantizes a relative azimuth angle `rel_yaw = wrap_angle(actor_yaw - camera_yaw)`
/// into a directional sector in `0..sectors` (`4` or `8`).
pub fn quantize_azimuth_sector(rel_yaw: f32, sectors: u32) -> u32 {
    let sectors = sectors.max(1);
    let wrapped = wrap_angle(rel_yaw);
    let step = std::f32::consts::TAU / (sectors as f32);
    let shifted = (wrapped + step * 0.5).rem_euclid(std::f32::consts::TAU);
    ((shifted / step).floor() as u32) % sectors
}

fn strip_directional_suffix(clip_id: &str) -> &str {
    const CARDINALS: [&str; 4] = ["front", "right", "back", "left"];
    if CARDINALS.contains(&clip_id) {
        return "";
    }
    if let Some(d) = clip_id
        .strip_prefix("dir_")
        .or_else(|| clip_id.strip_prefix("dir"))
    {
        if d.len() == 1 && matches!(d.as_bytes()[0], b'0'..=b'7') {
            return "";
        }
    }
    for dir in CARDINALS {
        let suffix = format!("_{dir}");
        if let Some(base) = clip_id.strip_suffix(suffix.as_str()) {
            return base;
        }
    }
    for i in 0..8u8 {
        let s_under = format!("_dir_{i}");
        if let Some(base) = clip_id.strip_suffix(s_under.as_str()) {
            return base;
        }
        let s_compact = format!("_dir{i}");
        if let Some(base) = clip_id.strip_suffix(s_compact.as_str()) {
            return base;
        }
    }
    clip_id
}

fn clip_is_single_frame_hold(clip: Option<&MotionClip3D>) -> bool {
    let Some(c) = clip else {
        return true;
    };
    if c.tracks.is_empty() {
        return true;
    }
    c.tracks.iter().all(|tr| {
        if tr.keyframes.len() <= 1 {
            return true;
        }
        let first_fi = tr.keyframes[0].frame_index;
        tr.keyframes.iter().all(|kf| kf.frame_index == first_fi)
    })
}

/// Domain-agnostic 4/8-direction automatic billboard facing resolver.
///
/// Given relative camera-to-actor azimuth `rel_yaw = wrap_angle(actor_yaw - camera_yaw)`:
/// - Checks whether `rig` contains 8 directional clips (`{base}_dir0..7`, `{base}_dir_0..7`, or `dir_0..7`)
///   or 4 directional clips (`{base}_front/right/back/left`, `{base}_dir0..3`, or `dir_0..3`).
/// - Otherwise, if `card` has an id ending in `_dir8` (`>= 8` frames) or `_dir4` (`>= 4` frames)
///   and the current clip is a 1-frame / static hold, returns the quantized azimuth sector as a frame offset.
///
/// Returns `(resolved_clip_id, card_frame_offset)`.
pub fn select_directional_clip_or_frame(
    rig: &RigTemplate,
    clip_id: &str,
    card: Option<&PixelCardAsset>,
    actor_yaw: f32,
    camera_yaw: f32,
) -> (String, u32) {
    const CARDINALS: [&str; 4] = ["front", "right", "back", "left"];

    let rel_yaw = wrap_angle(actor_yaw - camera_yaw);
    let sec8 = quantize_azimuth_sector(rel_yaw, 8);
    let sec4 = quantize_azimuth_sector(rel_yaw, 4);

    let has_clip = |name: &str| rig.clips.iter().any(|c| c.id == name);
    let has_all_8 = |prefix: &str| (0..8u32).all(|i| has_clip(&format!("{prefix}{i}")));
    let has_all_4_num = |prefix: &str| (0..4u32).all(|i| has_clip(&format!("{prefix}{i}")));
    let has_all_4_cardinal = |prefix: &str| {
        CARDINALS
            .iter()
            .all(|dir| has_clip(&format!("{prefix}{dir}")))
    };

    let base = strip_directional_suffix(clip_id);
    if !base.is_empty() {
        let p8 = format!("{base}_dir");
        if has_all_8(&p8) {
            return (format!("{p8}{sec8}"), 0);
        }
        let p8_u = format!("{base}_dir_");
        if has_all_8(&p8_u) {
            return (format!("{p8_u}{sec8}"), 0);
        }
        let p4_c = format!("{base}_");
        if has_all_4_cardinal(&p4_c) {
            return (format!("{p4_c}{}", CARDINALS[sec4 as usize]), 0);
        }
        if has_all_4_num(&p8) {
            return (format!("{p8}{sec4}"), 0);
        }
        if has_all_4_num(&p8_u) {
            return (format!("{p8_u}{sec4}"), 0);
        }
    }

    if base.is_empty() || !has_clip(clip_id) {
        if has_all_8("dir_") {
            return (format!("dir_{sec8}"), 0);
        }
        if has_all_8("dir") {
            return (format!("dir{sec8}"), 0);
        }
        if has_all_4_cardinal("") {
            return (CARDINALS[sec4 as usize].to_string(), 0);
        }
        if has_all_4_num("dir_") {
            return (format!("dir_{sec4}"), 0);
        }
        if has_all_4_num("dir") {
            return (format!("dir{sec4}"), 0);
        }
    }

    if let Some(card_asset) = card {
        let active_clip = rig
            .clips
            .iter()
            .find(|c| c.id == clip_id)
            .or_else(|| rig.clips.first());
        if clip_is_single_frame_hold(active_clip) {
            if card_asset.id.ends_with("_dir8") && card_asset.frame_count() >= 8 {
                return (clip_id.to_string(), sec8);
            }
            if card_asset.id.ends_with("_dir4") && card_asset.frame_count() >= 4 {
                return (clip_id.to_string(), sec4);
            }
        }
    }

    (clip_id.to_string(), 0)
}

pub fn sample_bone_track(clip: &MotionClip3D, bone_id: &str, clock_ms: f64) -> BoneKeyframe {
    let Some(track) = clip.tracks.iter().find(|t| t.bone_id == bone_id) else {
        return BoneKeyframe::default();
    };
    if track.keyframes.is_empty() {
        return BoneKeyframe::default();
    }
    if track.keyframes.len() == 1 {
        return track.keyframes[0].clone();
    }

    let dur = (clip.duration_ms.max(16)) as f64;
    let effective_clock = if clip.art_tick_hz > 0 {
        let step_ms = 1000.0 / (clip.art_tick_hz as f64);
        (clock_ms / step_ms).floor() * step_ms
    } else {
        clock_ms
    };

    let norm_t = match clip.mode {
        LoopMode::Loop => (effective_clock.rem_euclid(dur) / dur) as f32,
        LoopMode::PingPong => {
            let cyc = effective_clock.rem_euclid(dur * 2.0) / dur;
            (if cyc <= 1.0 { cyc } else { 2.0 - cyc }) as f32
        }
        LoopMode::Once | LoopMode::Hold => (effective_clock / dur).clamp(0.0, 1.0) as f32,
    };

    let kfs = &track.keyframes;
    if norm_t <= kfs[0].t {
        return kfs[0].clone();
    }
    let last = kfs.last().unwrap();
    if norm_t >= last.t {
        return last.clone();
    }

    let mut prev = &kfs[0];
    let mut next = last;
    for i in 0..kfs.len() - 1 {
        if norm_t >= kfs[i].t && norm_t <= kfs[i + 1].t {
            prev = &kfs[i];
            next = &kfs[i + 1];
            break;
        }
    }

    let span = (next.t - prev.t).max(1e-6);
    let local_u = ((norm_t - prev.t) / span).clamp(0.0, 1.0);
    let e = apply_easing(next.easing, local_u);

    BoneKeyframe {
        t: norm_t,
        translation: Vec3::from_array(prev.translation)
            .lerp(Vec3::from_array(next.translation), e)
            .to_array(),
        rotation_quat: Quat::from_array(prev.rotation_quat)
            .normalize()
            .slerp(Quat::from_array(next.rotation_quat).normalize(), e)
            .normalize()
            .to_array(),
        scale: Vec3::from_array(prev.scale)
            .lerp(Vec3::from_array(next.scale), e)
            .to_array(),
        twist_yaw: prev.twist_yaw + (next.twist_yaw - prev.twist_yaw) * e,
        bend: prev.bend + (next.bend - prev.bend) * e,
        ik_target_delta: Vec3::from_array(prev.ik_target_delta)
            .lerp(Vec3::from_array(next.ik_target_delta), e)
            .to_array(),
        frame_index: if local_u >= 0.999 {
            next.frame_index
        } else {
            prev.frame_index
        },
        easing: next.easing,
    }
}

/// Samples `(prev_frame_index, next_frame_index, local_u)` for smooth sub-frame pixel flow interpolation.
pub fn sample_bone_frame_blend(clip: &MotionClip3D, bone_id: &str, clock_ms: f64) -> (u32, u32, f32) {
    let Some(track) = clip.tracks.iter().find(|t| t.bone_id == bone_id) else {
        return (0, 0, 0.0);
    };
    let kfs = &track.keyframes;
    if kfs.is_empty() {
        return (0, 0, 0.0);
    }
    if kfs.len() == 1 {
        let f = kfs[0].frame_index as u32;
        return (f, f, 0.0);
    }

    let dur = (clip.duration_ms.max(16)) as f64;
    let effective_clock = if clip.art_tick_hz > 0 {
        let step_ms = 1000.0 / (clip.art_tick_hz as f64);
        (clock_ms / step_ms).floor() * step_ms
    } else {
        clock_ms
    };
    let norm_t = match clip.mode {
        LoopMode::Loop => (effective_clock.rem_euclid(dur) / dur) as f32,
        LoopMode::PingPong => {
            let cyc = effective_clock.rem_euclid(dur * 2.0) / dur;
            (if cyc <= 1.0 { cyc } else { 2.0 - cyc }) as f32
        }
        LoopMode::Once | LoopMode::Hold => (effective_clock / dur).clamp(0.0, 1.0) as f32,
    };

    if norm_t <= kfs[0].t {
        let f = kfs[0].frame_index as u32;
        return (f, f, 0.0);
    }
    let last = kfs.last().unwrap();
    if norm_t >= last.t {
        let f = last.frame_index as u32;
        return (f, f, 0.0);
    }
    for i in 0..kfs.len() - 1 {
        if norm_t >= kfs[i].t && norm_t <= kfs[i + 1].t {
            if kfs[i].easing == EasingKind::StepHold {
                let f = kfs[i].frame_index as u32;
                return (f, f, 0.0);
            }
            let span = (kfs[i + 1].t - kfs[i].t).max(1e-6);
            let local_u = ((norm_t - kfs[i].t) / span).clamp(0.0, 1.0);
            return (
                kfs[i].frame_index as u32,
                kfs[i + 1].frame_index as u32,
                local_u,
            );
        }
    }
    let f = last.frame_index as u32;
    (f, f, 0.0)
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
    let (resolved_clip_id, _) =
        select_directional_clip_or_frame(rig, clip_id, None, effective_yaw, camera_yaw);
    let clip = rig
        .clips
        .iter()
        .find(|c| c.id == resolved_clip_id)
        .or_else(|| rig.clips.first());
    let prev_clip = cross_fade.as_ref().and_then(|cf| {
        let (resolved_prev_id, _) = select_directional_clip_or_frame(
            rig,
            cf.prev_clip_id,
            None,
            effective_yaw,
            camera_yaw,
        );
        rig.clips
            .iter()
            .find(|c| c.id == resolved_prev_id)
            .or_else(|| rig.clips.first())
    });

    let actor_rot = Quat::from_euler(EulerRot::ZYX, effective_yaw, pitch, roll).normalize();
    let root_scale = Vec3::splat(spec.scale) * actor_scale_mul;
    let actor_root_mat = Mat4::from_scale_rotation_translation(root_scale, actor_rot, world_pos);

    let remap0 = [
        spec.palette_remap.first().map(|p| p.0).unwrap_or(0),
        spec.palette_remap.first().map(|p| p.1).unwrap_or(0),
        spec.palette_remap.get(1).map(|p| p.0).unwrap_or(0),
        spec.palette_remap.get(1).map(|p| p.1).unwrap_or(0),
    ];
    let remap1 = [
        spec.palette_remap.get(2).map(|p| p.0).unwrap_or(0),
        spec.palette_remap.get(2).map(|p| p.1).unwrap_or(0),
        spec.palette_remap.get(3).map(|p| p.0).unwrap_or(0),
        spec.palette_remap.get(3).map(|p| p.1).unwrap_or(0),
    ];

    let mut bone_world_mats = Vec::with_capacity(rig.bones.len());
    let mut bone_world_positions = Vec::with_capacity(rig.bones.len());
    let mut bone_world_rots = Vec::with_capacity(rig.bones.len());
    let mut bone_world_scales = Vec::with_capacity(rig.bones.len());

    for (bi, bone) in rig.bones.iter().enumerate() {
        let cur_sample = clip
            .map(|c| sample_bone_track(c, &bone.id, clip_clock_ms))
            .unwrap_or_default();
        let sample = if let (Some(cf), Some(pc)) = (cross_fade.as_ref(), prev_clip) {
            let prev_sample = sample_bone_track(pc, &bone.id, cf.prev_clock_ms);
            let w = cf.weight.clamp(0.0, 1.0);
            let q0 = Quat::from_array(prev_sample.rotation_quat).normalize();
            let mut q1 = Quat::from_array(cur_sample.rotation_quat).normalize();
            if q0.dot(q1) < 0.0 {
                q1 = -q1;
            }
            BoneKeyframe {
                t: cur_sample.t,
                translation: Vec3::from_array(prev_sample.translation)
                    .lerp(Vec3::from_array(cur_sample.translation), w)
                    .to_array(),
                rotation_quat: q0.slerp(q1, w).normalize().to_array(),
                scale: Vec3::from_array(prev_sample.scale)
                    .lerp(Vec3::from_array(cur_sample.scale), w)
                    .to_array(),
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

        let rest_rot = Quat::from_array(bone.rest_rotation_quat).normalize();
        let mut local_rot = (rest_rot * Quat::from_array(sample.rotation_quat)).normalize();

        if let Some(&(w, target_q)) = bone_rot_overrides.get(&(actor_idx, bone.id.clone())) {
            local_rot = local_rot.slerp(target_q, w).normalize();
        }

        let local_pos = Vec3::from_array(bone.rest_offset) + Vec3::from_array(sample.translation);
        let local_scale = Vec3::from_array(bone.rest_scale) * Vec3::from_array(sample.scale);
        let local_mat = Mat4::from_scale_rotation_translation(local_scale, local_rot, local_pos);

        let (parent_mat, parent_rot, parent_scale) = match bone.parent_index {
            Some(pi) if (pi as usize) < bi => (
                bone_world_mats[pi as usize],
                bone_world_rots[pi as usize],
                bone_world_scales[pi as usize],
            ),
            _ => (actor_root_mat, actor_rot, root_scale),
        };

        let world_mat = parent_mat * local_mat;
        let world_rot = (parent_rot * local_rot).normalize();
        let world_scale = parent_scale * local_scale;
        let bone_world_pos = world_mat.w_axis.truncate();
        bone_world_mats.push(world_mat);
        bone_world_positions.push(bone_world_pos);
        bone_world_rots.push(world_rot);
        bone_world_scales.push(world_scale);

        let override_brick = spec
            .visual_overrides
            .iter()
            .find(|ov| ov.bone_id == bone.id)
            .map(|ov| ov.brick_id.as_str());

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
                let (_, _, b_pos) = world_mat.to_scale_rotation_translation();
                let (e_yaw, e_pitch, e_roll) = world_rot.to_euler(EulerRot::ZYX);
                let max_frame = card.frame_count().saturating_sub(1) as u32;
                let (cur_prev_fi, cur_next_fi, cur_local_u) = clip
                    .map(|c| sample_bone_frame_blend(c, &bone.id, clip_clock_ms))
                    .unwrap_or((sample.frame_index as u32, sample.frame_index as u32, 0.0));
                let (prev_fi, next_fi, frame_blend, arc_strength, is_cross_clip_morph) =
                    if let Some(cf) = cross_fade.as_ref() {
                        let fallback_prev = prev_clip
                            .map(|pc| sample_bone_frame_blend(pc, &bone.id, cf.prev_clock_ms).0)
                            .unwrap_or(cur_prev_fi);
                        let pf = cf.prev_frames.get(&bone.id).copied().unwrap_or(fallback_prev);
                        (pf, cur_next_fi, cf.weight, cf.arc_strength, true)
                    } else {
                        (cur_prev_fi, cur_next_fi, cur_local_u, 0.04, false)
                    };
                let (_, dir_frame_offset) = select_directional_clip_or_frame(
                    rig,
                    &resolved_clip_id,
                    Some(card),
                    effective_yaw,
                    camera_yaw,
                );
                let final_next_fi = (next_fi + dir_frame_offset).min(max_frame);
                let final_prev_fi = if is_cross_clip_morph {
                    prev_fi.min(max_frame)
                } else {
                    (prev_fi + dir_frame_offset).min(max_frame)
                };
                let card_scale_xy = Vec2::new(
                    spec.scale * (actor_scale_mul.x + actor_scale_mul.y) * 0.5,
                    spec.scale * actor_scale_mul.z,
                );
                out_cards.push(EvaluatedCardInstance {
                    anchor_world: b_pos,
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
                    wind_phase: actor_idx as f32 * 0.9,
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
                let (_, _, root_world) = world_mat.to_scale_rotation_translation();
                let local_target = (Vec3::from_array(ik_spec.rest_target)
                    + Vec3::from_array(sample.ik_target_delta))
                    * spec.scale;
                let target_world = root_world + world_rot * local_target;
                let pole_world = world_rot * Vec3::from_array(ik_spec.pole_hint);

                let sol = solve_two_bone_ik(
                    root_world,
                    target_world,
                    ik_spec.upper_len * spec.scale,
                    ik_spec.lower_len * spec.scale,
                    pole_world,
                );

                if let Some(&ub_idx) = brick_lookup.get(&ik_spec.upper_brick_id) {
                    let ub = &bricks[ub_idx];
                    let u_mat = Mat4::from_scale_rotation_translation(
                        Vec3::splat(spec.scale),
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
                        Vec3::splat(spec.scale),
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

    for socket in &rig.sockets {
        let active_part_id = socket_parts
            .get(&(spec.id.clone(), socket.id.clone()))
            .map(|opt| opt.as_deref())
            .unwrap_or(socket.default_part_id.as_deref());
        let Some(part_id) = active_part_id else {
            continue;
        };
        let Some(part_opt) = socket.allowed_parts.iter().find(|p| p.id == part_id) else {
            continue;
        };
        let Some(bone_idx) = rig.bones.iter().position(|b| b.id == socket.bone_id) else {
            continue;
        };

        let bone_pos = bone_world_positions[bone_idx];
        let bone_rot = bone_world_rots[bone_idx];
        let bone_scale = bone_world_scales[bone_idx];

        let raw_q = Quat::from_array(socket.local_rotation_quat);
        let local_rot = if raw_q.length_squared() > 1e-12 {
            raw_q.normalize()
        } else {
            Quat::IDENTITY
        };
        let s_rot = (bone_rot * local_rot).normalize();
        let s_pos = bone_pos + bone_rot * (Vec3::from_array(socket.local_offset) * bone_scale);
        let s_scale = bone_scale * Vec3::from_array(socket.local_scale);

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
                let s_mat = Mat4::from_scale_rotation_translation(s_scale, s_rot, s_pos);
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
                let (_, dir_frame_offset) = select_directional_clip_or_frame(
                    rig,
                    &resolved_clip_id,
                    Some(card),
                    effective_yaw,
                    camera_yaw,
                );
                let final_fi = dir_frame_offset.min(max_frame);
                out_cards.push(EvaluatedCardInstance {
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
                    wind_phase: actor_idx as f32 * 0.9,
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
    for binding in surfel_bindings {
        if binding.rig_id != rig.id {
            continue;
        }
        let Some(&s_idx) = surfel_lookup.get(&binding.surfel_id) else {
            continue;
        };
        let surfel = &surfels[s_idx];
        if surfel.points.is_empty() {
            continue;
        }
        let matrix_offset = out_skin_matrices.len() as u32;
        let outline_enabled = surfel_outline_override.unwrap_or(surfel.outline_enabled);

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
                            let wp = skin_mat.transform_point3(Vec3::new(q[0] / q[3], q[1] / q[3], q[2] / q[3]));
                            sum_centroid += wp * q[3];
                            sum_weight += q[3];
                        }
                    }
                    if let Some(&(bmin, bmax)) = skin.bone_local_bounds.get(lj) {
                        for ix in 0..2 {
                            for iy in 0..2 {
                                for iz in 0..2 {
                                    let corner = Vec3::new(
                                        if ix == 0 { bmin[0] } else { bmax[0] },
                                        if iy == 0 { bmin[1] } else { bmax[1] },
                                        if iz == 0 { bmin[2] } else { bmax[2] },
                                    );
                                    let wc = b_world.transform_point3(corner);
                                    w_min = w_min.min(wc);
                                    w_max = w_max.max(wc);
                                }
                            }
                        }
                    }
                }

                let (bounds_center, bounds_radius) = if w_min.x.is_finite() {
                    let c = (w_min + w_max) * 0.5;
                    let r = ((w_max - w_min).length() * 0.5 + surfel.radius_scale * spec.scale)
                        .max(1.0);
                    (c, r)
                } else {
                    let bmin = Vec3::from_array(surfel.bounds_min);
                    let bmax = Vec3::from_array(surfel.bounds_max);
                    let c = actor_root_mat.transform_point3((bmin + bmax) * 0.5);
                    let r = ((bmax - bmin).length() * 0.5 * spec.scale).max(1.0);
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
                    actor_index: actor_idx as u32,
                    matrix_offset,
                    matrix_count: j_count as u32,
                    is_skinned: true,
                    outline_group: spec.outline_group,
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
        let root_bi = binding
            .root_bone_id
            .as_deref()
            .and_then(|rid| rig.bones.iter().position(|b| b.id == rid))
            .unwrap_or(0);
        let rigid_mat = bone_world_mats
            .get(root_bi)
            .copied()
            .unwrap_or(actor_root_mat);
        out_skin_matrices.push(mat4_to_affine3x4(rigid_mat));
        let bmin = Vec3::from_array(surfel.bounds_min);
        let bmax = Vec3::from_array(surfel.bounds_max);
        let local_center = (bmin + bmax) * 0.5;
        let bounds_center = rigid_mat.transform_point3(local_center);
        let sx = rigid_mat.x_axis.truncate().length();
        let sy = rigid_mat.y_axis.truncate().length();
        let sz = rigid_mat.z_axis.truncate().length();
        let max_s = sx.max(sy).max(sz).max(0.01);
        let bounds_radius = ((bmax - bmin).length() * 0.5 * max_s + surfel.radius_scale * max_s)
            .max(1.0);
        out_surfels.push(EvaluatedSurfelInstance {
            surfel_index: s_idx as u32,
            actor_index: actor_idx as u32,
            matrix_offset,
            matrix_count: 1,
            is_skinned: false,
            outline_group: spec.outline_group,
            outline_enabled,
            bounds_center,
            bounds_radius,
            world_centroid: bounds_center,
            uniform_scale: max_s,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    use super::*;
    use crate::packet::HostPacket;
    use crate::VoxletSimulation;
    use voxlet_format::{
        ActorBehavior, BoneTrack, BundleMetadata, CameraPreset, EasingKind, EnvironmentSpec,
        MaterialPalette, RigBoneSpec, SurfaceMode, VoxletWorldBundle,
    };

    fn make_rig_with_clips(clip_ids: &[&str], multi_frame: bool) -> RigTemplate {
        RigTemplate {
            id: "dir_rig".into(),
            bones: vec![RigBoneSpec {
                id: "root".into(),
                parent_index: None,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Empty,
            }],
            clips: clip_ids
                .iter()
                .map(|id| MotionClip3D {
                    id: (*id).into(),
                    duration_ms: 1000,
                    mode: LoopMode::Loop,
                    art_tick_hz: 0,
                    tracks: if multi_frame {
                        vec![BoneTrack {
                            bone_id: "root".into(),
                            keyframes: vec![
                                BoneKeyframe {
                                    t: 0.0,
                                    frame_index: 0,
                                    easing: EasingKind::Linear,
                                    ..Default::default()
                                },
                                BoneKeyframe {
                                    t: 0.5,
                                    frame_index: 1,
                                    easing: EasingKind::Linear,
                                    ..Default::default()
                                },
                            ],
                        }]
                    } else {
                        vec![BoneTrack {
                            bone_id: "root".into(),
                            keyframes: vec![BoneKeyframe {
                                t: 0.0,
                                frame_index: 0,
                                easing: EasingKind::Linear,
                                ..Default::default()
                            }],
                        }]
                    },
                })
                .collect(),
            walk_reference_speed: 12.0,
            sockets: Vec::new(),
        }
    }

    fn make_card(id: &str, frame_count: usize) -> PixelCardAsset {
        PixelCardAsset {
            id: id.into(),
            width: 4,
            height: 4,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: vec![vec![1u8; 16]; frame_count],
            rgba_frames: Vec::new(),
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        }
    }

    #[test]
    fn directional_8_and_4_clip_and_card_sector_selection() {
        // 8-direction prefixed clips: {base}_dir0..7
        let rig8 = make_rig_with_clips(
            &[
                "walk_dir0",
                "walk_dir1",
                "walk_dir2",
                "walk_dir3",
                "walk_dir4",
                "walk_dir5",
                "walk_dir6",
                "walk_dir7",
            ],
            false,
        );
        for sector in 0..8u32 {
            let rel = sector as f32 * FRAC_PI_4;
            let (clip, offset) =
                select_directional_clip_or_frame(&rig8, "walk", None, rel, 0.0);
            assert_eq!(clip, format!("walk_dir{sector}"));
            assert_eq!(offset, 0);
            // Also works when clip_id already has a directional suffix
            let (clip2, _) =
                select_directional_clip_or_frame(&rig8, "walk_dir0", None, rel, 0.0);
            assert_eq!(clip2, format!("walk_dir{sector}"));
        }

        // 8-direction bare clips: dir_0..dir_7
        let rig8_bare = make_rig_with_clips(
            &[
                "dir_0", "dir_1", "dir_2", "dir_3", "dir_4", "dir_5", "dir_6", "dir_7",
            ],
            false,
        );
        assert_eq!(
            select_directional_clip_or_frame(&rig8_bare, "dir_0", None, PI, 0.0),
            ("dir_4".into(), 0)
        );

        // 4-direction cardinal clips: {base}_front/right/back/left
        let rig4 = make_rig_with_clips(
            &["idle_front", "idle_right", "idle_back", "idle_left"],
            false,
        );
        assert_eq!(
            select_directional_clip_or_frame(&rig4, "idle", None, 0.0, 0.0),
            ("idle_front".into(), 0)
        );
        assert_eq!(
            select_directional_clip_or_frame(&rig4, "idle_front", None, FRAC_PI_2, 0.0),
            ("idle_right".into(), 0)
        );
        assert_eq!(
            select_directional_clip_or_frame(&rig4, "idle", None, PI, 0.0),
            ("idle_back".into(), 0)
        );
        assert_eq!(
            select_directional_clip_or_frame(&rig4, "idle", None, -FRAC_PI_2, 0.0),
            ("idle_left".into(), 0)
        );

        // 4-direction bare clips: dir_0..dir_3
        let rig4_bare = make_rig_with_clips(&["dir_0", "dir_1", "dir_2", "dir_3"], false);
        assert_eq!(
            select_directional_clip_or_frame(&rig4_bare, "dir_0", None, -FRAC_PI_2, 0.0),
            ("dir_3".into(), 0)
        );

        // Card _dir4 and _dir8 frame offsets on 1-frame static hold clips
        let rig_static = make_rig_with_clips(&["idle"], false);
        let card4 = make_card("sprite_dir4", 4);
        let card8 = make_card("sprite_dir8", 8);
        assert_eq!(
            select_directional_clip_or_frame(&rig_static, "idle", Some(&card4), FRAC_PI_2, 0.0),
            ("idle".into(), 1)
        );
        assert_eq!(
            select_directional_clip_or_frame(
                &rig_static,
                "idle",
                Some(&card8),
                3.0 * FRAC_PI_4,
                0.0
            ),
            ("idle".into(), 3)
        );

        // Multi-frame animated clip does NOT apply static-hold directional frame offset
        let rig_anim = make_rig_with_clips(&["walk"], true);
        assert_eq!(
            select_directional_clip_or_frame(&rig_anim, "walk", Some(&card4), FRAC_PI_2, 0.0),
            ("walk".into(), 0)
        );
    }

    #[test]
    fn orbiting_camera_switches_dir4_card_frame_index() {
        let mut rig = make_rig_with_clips(&["idle"], false);
        rig.bones[0].visual = BoneVisual::PixelCard {
            card_id: "hero_dir4".into(),
            size_voxels: [10.0, 12.0],
        };
        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "dir_test".into(),
                title: "Dir Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks: Vec::new(),
            cards: vec![make_card("hero_dir4", 4)],
            placed_cards: Vec::new(),
            rigs: vec![rig],
            splines: Vec::new(),
            actors: vec![SceneActorSpec {
                id: "hero".into(),
                role_tag: "agent".into(),
                rig_id: "dir_rig".into(),
                initial_position: [0.0; 3],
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
                id: "front".into(),
                name: "Front".into(),
                target: [0.0, 0.0, 6.0],
                yaw_rad: 0.0,
                pitch_rad: 0.3,
                ortho_height_voxels: 40.0,
            }],
            scroll_tour: Vec::new(),
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        };

        let mut sim = VoxletSimulation::new(bundle);
        assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 0);

        // Orbit camera by -90 deg -> rel_yaw = actor(0) - cam(-PI/2) = +PI/2 -> sector 1
        sim.apply_packet(HostPacket::OrbitCamera {
            dyaw: -FRAC_PI_2,
            dpitch: 0.0,
        });
        assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 1);

        // Orbit another -90 deg -> rel_yaw = PI -> sector 2
        sim.apply_packet(HostPacket::OrbitCamera {
            dyaw: -FRAC_PI_2,
            dpitch: 0.0,
        });
        assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 2);

        // Orbit another -90 deg -> rel_yaw = -PI/2 -> sector 3
        sim.apply_packet(HostPacket::OrbitCamera {
            dyaw: -FRAC_PI_2,
            dpitch: 0.0,
        });
        assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 3);
    }

    #[test]
    fn set_socket_part_attaches_and_detaches_rigid_voxel_brick_on_animated_bone() {
        use voxlet_format::{RigSocketSpec, SocketPartOption, VoxelBrickFrame};

        let body_brick = VoxelBrickAsset {
            id: "body_brick".into(),
            dims: [4, 4, 6],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "idle".into(),
                voxels: vec![1u8; 4 * 4 * 6],
                sparse_surface: None,
            }],
        };
        let crown_brick = VoxelBrickAsset {
            id: "crown_brick".into(),
            dims: [2, 2, 2],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "default".into(),
                voxels: vec![2u8; 8],
                sparse_surface: None,
            }],
        };
        let badge_card = make_card("badge_card", 1);

        let rot_90_z = Quat::from_rotation_z(FRAC_PI_2).to_array();
        let rig = RigTemplate {
            id: "modular_rig".into(),
            bones: vec![
                RigBoneSpec {
                    id: "root".into(),
                    parent_index: None,
                    rest_offset: [0.0, 0.0, 0.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Brick {
                        brick_id: "body_brick".into(),
                        default_frame: 0,
                    },
                },
                RigBoneSpec {
                    id: "head".into(),
                    parent_index: Some(0),
                    rest_offset: [0.0, 0.0, 6.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Empty,
                },
            ],
            clips: vec![MotionClip3D {
                id: "turn_head".into(),
                duration_ms: 1000,
                mode: LoopMode::Hold,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "head".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            translation: [0.0, 0.0, 0.0],
                            rotation_quat: [0.0, 0.0, 0.0, 1.0],
                            easing: EasingKind::Linear,
                            ..Default::default()
                        },
                        BoneKeyframe {
                            t: 1.0,
                            translation: [0.0, 0.0, 4.0],
                            rotation_quat: rot_90_z,
                            easing: EasingKind::Linear,
                            ..Default::default()
                        },
                    ],
                }],
            }],
            walk_reference_speed: 12.0,
            sockets: vec![RigSocketSpec {
                id: "head_top".into(),
                label: "Headgear".into(),
                bone_id: "head".into(),
                category: "hat".into(),
                local_offset: [1.0, 0.0, 2.0],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                local_scale: [0.5, 0.5, 0.5],
                default_part_id: None,
                allowed_parts: vec![
                    SocketPartOption {
                        id: "crown".into(),
                        label: "Golden Crown".into(),
                        visual: BoneVisual::Brick {
                            brick_id: "crown_brick".into(),
                            default_frame: 0,
                        },
                    },
                    SocketPartOption {
                        id: "badge".into(),
                        label: "Star Badge".into(),
                        visual: BoneVisual::PixelCard {
                            card_id: "badge_card".into(),
                            size_voxels: [4.0, 4.0],
                        },
                    },
                ],
            }],
        };

        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "socket_test".into(),
                title: "Socket Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks: vec![body_brick, crown_brick],
            cards: vec![badge_card],
            placed_cards: Vec::new(),
            rigs: vec![rig],
            splines: Vec::new(),
            actors: vec![SceneActorSpec {
                id: "hero".into(),
                role_tag: "agent".into(),
                rig_id: "modular_rig".into(),
                initial_position: [10.0, 20.0, 0.0],
                initial_yaw: 0.0,
                scale: 2.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 7,
                palette_remap: vec![(1, 5), (2, 9)],
                visual_overrides: Vec::new(),
                behavior: ActorBehavior::Stationary {
                    clip_id: "turn_head".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: Vec::new(),
            camera_presets: vec![CameraPreset::default()],
            scroll_tour: Vec::new(),
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        };

        let mut sim = VoxletSimulation::new(bundle);
        // Disable ambient breathing/sway for exact deterministic transform assertions.
        sim.secondary_motion_enabled = false;

        let initial_sockets = sim.actor_sockets("hero");
        assert_eq!(initial_sockets.len(), 1);
        assert_eq!(initial_sockets[0].id, "head_top");
        assert_eq!(initial_sockets[0].bone_id, "head");
        assert_eq!(initial_sockets[0].active_part_id, None);
        assert_eq!(initial_sockets[0].options.len(), 2);

        // Initially detached -> only body_brick is emitted.
        let snap0 = sim.evaluate_snapshot();
        assert_eq!(snap0.brick_instances.len(), 1);
        assert_eq!(snap0.card_instances.len(), 0);

        // Attach crown brick via HostPacket::SetSocketPart.
        sim.apply_packet(HostPacket::SetSocketPart {
            actor_id: "hero".into(),
            socket_id: "head_top".into(),
            part_id: Some("crown".into()),
        });
        assert_eq!(
            sim.actor_sockets("hero")[0].active_part_id.as_deref(),
            Some("crown")
        );

        let snap_t0 = sim.evaluate_snapshot();
        assert_eq!(snap_t0.brick_instances.len(), 2);
        let crown_t0 = snap_t0.brick_instances[1];
        assert_eq!(crown_t0.brick_index, 1);
        assert_eq!(crown_t0.outline_group, 7);
        assert_eq!(crown_t0.twist_yaw, 0.0);
        assert_eq!(crown_t0.bend, 0.0);
        assert_eq!(crown_t0.remap_pair0, [1, 5, 2, 9]);
        // At t=0: head_pos = (10,20,0) + (0,0,6)*2 = (10,20,12); offset (1,0,2)*2 = (2,0,4) -> (12,20,16)
        let (scale0, _, pos0) = crown_t0.world_from_local.to_scale_rotation_translation();
        assert!(pos0.distance(Vec3::new(12.0, 20.0, 16.0)) < 1e-3, "pos0={pos0:?}");
        assert!(scale0.distance(Vec3::ONE) < 1e-3, "scale0={scale0:?}");

        // Advance to end of clip (1000ms): head translated +4Z (world +8Z -> Z=20) & rotated +90° Z.
        // Local offset (1,0,2)*2 = (2,0,4) rotated +90° Z -> (0,2,4) => world pos (10,22,24).
        let snap_t1 = sim.step(1000.0);
        assert_eq!(snap_t1.brick_instances.len(), 2);
        let crown_t1 = snap_t1.brick_instances[1];
        let (_, rot1, pos1) = crown_t1.world_from_local.to_scale_rotation_translation();
        assert!(pos1.distance(Vec3::new(10.0, 22.0, 24.0)) < 1e-3, "pos1={pos1:?}");
        let expected_rot = Quat::from_rotation_z(FRAC_PI_2);
        assert!(rot1.angle_between(expected_rot) < 1e-3, "rot1={rot1:?}");

        // Swap socket to PixelCard part ("badge") and verify rigid card emission with zero FFD.
        sim.apply_packet(HostPacket::SetSocketPart {
            actor_id: "hero".into(),
            socket_id: "head_top".into(),
            part_id: Some("badge".into()),
        });
        let snap_card = sim.evaluate_snapshot();
        assert_eq!(snap_card.brick_instances.len(), 1);
        assert_eq!(snap_card.card_instances.len(), 1);
        let badge = snap_card.card_instances[0];
        assert!(badge.anchor_world.distance(Vec3::new(10.0, 22.0, 24.0)) < 1e-3);
        assert_eq!(badge.outline_group, 7);
        assert_eq!(badge.ffd_bend, 0.0);
        assert_eq!(badge.ffd_squash, 0.0);
        assert_eq!(badge.ffd_hair_wave, 0.0);
        assert_eq!(badge.ffd_blink, 0.0);

        // Detach using wildcard actor_id = "*" and part_id = None.
        sim.apply_packet(HostPacket::SetSocketPart {
            actor_id: "*".into(),
            socket_id: "head_top".into(),
            part_id: None,
        });
        assert_eq!(sim.actor_sockets("hero")[0].active_part_id, None);
        let snap_detached = sim.evaluate_snapshot();
        assert_eq!(snap_detached.brick_instances.len(), 1);
        assert_eq!(snap_detached.card_instances.len(), 0);
    }

    #[test]
    fn sample_bone_frame_blend_respects_step_hold_without_ghosting() {
        use voxlet_format::BoneTrack;

        let mk_clip = |easing: EasingKind| MotionClip3D {
            id: "wave".into(),
            duration_ms: 1000,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "sprite_body".into(),
                keyframes: vec![
                    BoneKeyframe {
                        t: 0.0,
                        frame_index: 4,
                        easing,
                        ..BoneKeyframe::default()
                    },
                    BoneKeyframe {
                        t: 0.5,
                        frame_index: 5,
                        easing,
                        ..BoneKeyframe::default()
                    },
                    BoneKeyframe {
                        t: 1.0,
                        frame_index: 4,
                        easing,
                        ..BoneKeyframe::default()
                    },
                ],
            }],
        };

        let step_clip = mk_clip(EasingKind::StepHold);
        assert_eq!(
            sample_bone_frame_blend(&step_clip, "sprite_body", 250.0),
            (4, 4, 0.0),
            "StepHold must hold frame 4 sharply with zero cross-fade weight mid-span"
        );
        assert_eq!(
            sample_bone_frame_blend(&step_clip, "sprite_body", 750.0),
            (5, 5, 0.0),
            "StepHold must hold frame 5 sharply with zero cross-fade weight mid-span"
        );

        let linear_clip = mk_clip(EasingKind::Linear);
        let (prev_f, next_f, blend) = sample_bone_frame_blend(&linear_clip, "sprite_body", 250.0);
        assert_eq!((prev_f, next_f), (4, 5));
        assert!((blend - 0.5).abs() < 1e-4, "Linear easing should preserve sub-frame blend");
    }
}
