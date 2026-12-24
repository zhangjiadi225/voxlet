//! Quaternion `TRS` skeletal hierarchy & 2-bone IK pose evaluator producing GPU draw instances.

use std::collections::HashMap;

use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use voxlet_format::{
    BoneKeyframe, BoneVisual, CardFacing, LoopMode, MotionClip3D, PixelCardAsset, RigTemplate,
    SceneActorSpec, VoxelBrickAsset,
};

use crate::ik::solve_two_bone_ik;
use crate::math::apply_easing;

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
            let span = (kfs[i + 1].t - kfs[i].t).max(1e-6);
            let local_u = ((norm_t - kfs[i].t) / span).clamp(0.0, 1.0);
            return (kfs[i].frame_index as u32, kfs[i + 1].frame_index as u32, local_u);
        }
    }
    let f = last.frame_index as u32;
    (f, f, 0.0)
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
    clip_id: &str,
    clip_clock_ms: f64,
    bricks: &[VoxelBrickAsset],
    cards: &[PixelCardAsset],
    brick_lookup: &HashMap<String, usize>,
    card_lookup: &HashMap<String, usize>,
    bone_rot_overrides: &HashMap<(usize, String), (f32, Quat)>,
    out_bricks: &mut Vec<EvaluatedBrickInstance>,
    out_cards: &mut Vec<EvaluatedCardInstance>,
) {
    let clip = rig
        .clips
        .iter()
        .find(|c| c.id == clip_id)
        .or_else(|| rig.clips.first());

    let actor_rot = Quat::from_euler(EulerRot::ZYX, effective_yaw, pitch, roll).normalize();
    let actor_root_mat =
        Mat4::from_scale_rotation_translation(Vec3::splat(spec.scale), actor_rot, world_pos);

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
    let mut bone_world_rots = Vec::with_capacity(rig.bones.len());

    for (bi, bone) in rig.bones.iter().enumerate() {
        let sample = clip
            .map(|c| sample_bone_track(c, &bone.id, clip_clock_ms))
            .unwrap_or_default();

        let rest_rot = Quat::from_array(bone.rest_rotation_quat).normalize();
        let mut local_rot = (rest_rot * Quat::from_array(sample.rotation_quat)).normalize();

        if let Some(&(w, target_q)) = bone_rot_overrides.get(&(actor_idx, bone.id.clone())) {
            local_rot = local_rot.slerp(target_q, w).normalize();
        }

        let local_pos = Vec3::from_array(bone.rest_offset) + Vec3::from_array(sample.translation);
        let local_scale = Vec3::from_array(bone.rest_scale) * Vec3::from_array(sample.scale);
        let local_mat = Mat4::from_scale_rotation_translation(local_scale, local_rot, local_pos);

        let (parent_mat, parent_rot) = match bone.parent_index {
            Some(pi) if (pi as usize) < bi => {
                (bone_world_mats[pi as usize], bone_world_rots[pi as usize])
            }
            _ => (actor_root_mat, actor_rot),
        };

        let world_mat = parent_mat * local_mat;
        let world_rot = (parent_rot * local_rot).normalize();
        bone_world_mats.push(world_mat);
        bone_world_rots.push(world_rot);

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
                let (prev_fi, next_fi, local_u) = clip
                    .map(|c| sample_bone_frame_blend(c, &bone.id, clip_clock_ms))
                    .unwrap_or((sample.frame_index as u32, sample.frame_index as u32, 0.0));
                out_cards.push(EvaluatedCardInstance {
                    anchor_world: b_pos,
                    size_voxels: Vec2::from_array(*size_voxels) * spec.scale,
                    yaw: e_yaw,
                    pitch: e_pitch,
                    roll: e_roll,
                    card_index: c_idx as u32,
                    frame_index: next_fi.min(max_frame),
                    prev_frame_index: prev_fi.min(max_frame),
                    frame_blend: local_u,
                    morph_arc_strength: 0.04,
                    is_cross_clip_morph: false,
                    facing: card.facing,
                    wind_phase: actor_idx as f32 * 0.9,
                    wind_amplitude: if matches!(card.facing, CardFacing::HangingBanner) {
                        0.6
                    } else {
                        0.0
                    },
                    outline_group: spec.outline_group,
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
}
