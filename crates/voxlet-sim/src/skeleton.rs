//! Quaternion `TRS` skeletal hierarchy & 2-bone IK pose evaluator producing GPU draw instances.

pub(crate) mod ramp;

use std::collections::HashMap;

use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use voxlet_format::{
    BoneKeyframe, BoneVisual, CardFacing, EasingKind, LoopMode, MotionClip3D, PixelCardAsset,
    RigDriverCombine, RigDriverInput, RigDriverSample, RigDriverSampleValue, RigDriverScope,
    RigDriverTarget, RigExtensions, RigTemplate, ScalarKeyframe, SceneActorSpec, SurfelAsset,
    SurfelRigBinding, VoxelBrickAsset, VoxletWorldBundle,
};

use crate::agent_rt::{ParamValueSource, ResolvedParamValue};
use crate::ik::solve_two_bone_ik;
use crate::math::{apply_easing, wrap_angle};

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

pub(crate) fn sample_scalar_track(kfs: &[ScalarKeyframe], t: f32) -> Option<f32> {
    let first = kfs.first()?;
    if t <= first.t || kfs.len() == 1 {
        return Some(first.value);
    }
    let last = kfs.last()?;
    if t >= last.t {
        return Some(last.value);
    }
    let right = kfs.partition_point(|k| k.t < t).clamp(1, kfs.len() - 1);
    let (a, b) = (kfs[right - 1], kfs[right]);
    let span = (b.t - a.t).max(1e-6);
    let u = ((t - a.t) / span).clamp(0.0, 1.0);
    Some(a.value + (b.value - a.value) * u)
}

pub(crate) fn sample_driver_value(
    samples: &[RigDriverSample],
    input: f32,
) -> Option<(RigDriverSampleValue, [f32; 2], f32)> {
    let first = samples.first()?;
    if samples.len() == 1 || input <= first.input {
        return Some((first.value.clone(), [first.input, first.input], 0.0));
    }
    let last = samples.last()?;
    if input >= last.input {
        return Some((last.value.clone(), [last.input, last.input], 1.0));
    }
    let right = samples
        .partition_point(|s| s.input <= input)
        .clamp(1, samples.len() - 1);
    let (a, b) = (&samples[right - 1], &samples[right]);
    let u = ((input - a.input) / (b.input - a.input).max(1e-6)).clamp(0.0, 1.0);
    let value = match (&a.value, &b.value) {
        (
            RigDriverSampleValue::Scalar { value: v0 },
            RigDriverSampleValue::Scalar { value: v1 },
        ) => RigDriverSampleValue::Scalar {
            value: v0 + (v1 - v0) * u,
        },
        (
            RigDriverSampleValue::Trs {
                translation: t0,
                rotation_quat: r0,
                scale: s0,
            },
            RigDriverSampleValue::Trs {
                translation: t1,
                rotation_quat: r1,
                scale: s1,
            },
        ) => {
            let q0 = Quat::from_array(*r0).normalize();
            let mut q1 = Quat::from_array(*r1).normalize();
            if q0.dot(q1) < 0.0 {
                q1 = -q1;
            }
            RigDriverSampleValue::Trs {
                translation: Vec3::from_array(*t0)
                    .lerp(Vec3::from_array(*t1), u)
                    .to_array(),
                rotation_quat: q0.slerp(q1, u).normalize().to_array(),
                scale: Vec3::from_array(*s0)
                    .lerp(Vec3::from_array(*s1), u)
                    .to_array(),
            }
        }
        (RigDriverSampleValue::Bool { value: v0 }, _) => RigDriverSampleValue::Bool { value: *v0 },
        (RigDriverSampleValue::MaterialIndex { index }, _) => {
            RigDriverSampleValue::MaterialIndex { index: *index }
        }
        _ => a.value.clone(),
    };
    Some((value, [a.input, b.input], u))
}

pub(crate) fn resolve_direction_variant(
    rig: &RigTemplate,
    clip_id: &str,
    rel_yaw: f32,
) -> Option<(usize, String)> {
    let spec = rig
        .extensions
        .as_ref()?
        .direction_variants
        .iter()
        .find(|d| d.logical_clip == clip_id)?;
    let sector = quantize_azimuth_sector(rel_yaw, u32::from(spec.sectors)) as u8;
    let (_, target) = spec.variants.iter().find(|(s, _)| *s == sector)?;
    Some((
        rig.clips.iter().position(|c| c.id == *target)?,
        format!("direction_variant:{clip_id}:sector_{sector}"),
    ))
}

pub(crate) fn resolve_rig_params(
    ext: &RigExtensions,
    clip_id: &str,
    time: f32,
    overrides: &HashMap<String, f32>,
) -> (Vec<f32>, Vec<ResolvedParamValue>) {
    let cext = ext.clip_extensions.get(clip_id);
    let mut values = Vec::with_capacity(ext.params.len());
    let mut resolved = Vec::with_capacity(ext.params.len());
    for p in &ext.params {
        let mut val = p.default_value;
        let mut src = ParamValueSource::Default;
        if p.allow_action {
            if let Some(track) =
                cext.and_then(|c| c.param_tracks.iter().find(|t| t.param_name == p.id))
            {
                let sampled = match p.kind {
                    voxlet_format::RigParamKind::Scalar => {
                        sample_scalar_track(&track.keyframes, time)
                    }
                    _ => {
                        let next = track.keyframes.partition_point(|k| k.t <= time);
                        track.keyframes.get(next.saturating_sub(1)).map(|k| k.value)
                    }
                };
                if let Some(v) = sampled {
                    val = v.clamp(p.min, p.max);
                    src = ParamValueSource::ActionTrack;
                }
            }
        }
        if p.allow_host {
            if let Some(&ov) = overrides.get(&p.id) {
                if ov.is_finite() {
                    val = ov.clamp(p.min, p.max);
                    src = ParamValueSource::HostOverride;
                }
            }
        }
        values.push(val);
        resolved.push(ResolvedParamValue {
            id: p.id.clone(),
            value: val,
            min: p.min,
            max: p.max,
            allow_host: p.allow_host,
            kind: p.kind,
            source: src,
        });
    }
    (values, resolved)
}

#[derive(Default)]
struct DriverBoneOffset {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

impl DriverBoneOffset {
    fn identity() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    fn apply_scalar_angle(&mut self, axis: [f32; 3], deg: f32) {
        let ax = Vec3::from_array(axis).normalize_or_zero();
        if ax.length_squared() > 0.0 && deg.is_finite() {
            let dq = Quat::from_axis_angle(ax, deg.to_radians());
            self.rotation = (self.rotation * dq).normalize();
        }
    }

    fn apply_trs(&mut self, t: [f32; 3], r: [f32; 4], s: [f32; 3]) {
        self.translation += Vec3::from_array(t);
        self.rotation = (self.rotation * Quat::from_array(r).normalize()).normalize();
        self.scale *= Vec3::from_array(s);
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_scope_drivers(
    ext: &RigExtensions,
    scope: RigDriverScope,
    param_values: &[f32],
    view_values: Option<&HashMap<String, RigDriverSampleValue>>,
    bone_offsets: &mut HashMap<usize, DriverBoneOffset>,
    morph_weights: &mut HashMap<(u16, u16), f32>,
    bone_vis: &mut HashMap<usize, bool>,
    bone_mat: &mut HashMap<usize, u16>,
) {
    let mut matching: Vec<_> = ext.drivers.iter().filter(|d| d.scope == scope).collect();
    matching.sort_by_key(|d| match d.combine {
        RigDriverCombine::Exclusive => (0u8, 0u32),
        RigDriverCombine::Additive { order, .. } => (1u8, order),
    });
    for drv in matching {
        let value = match drv.input {
            RigDriverInput::Param { param_index } => param_values
                .get(param_index as usize)
                .and_then(|&p| sample_driver_value(&drv.samples, p))
                .map(|s| s.0),
            RigDriverInput::ViewAzimuthDeg { .. } => {
                view_values.and_then(|v| v.get(&drv.id)).cloned()
            }
        };
        let Some(val) = value else {
            continue;
        };
        let clamped_scalar = |v: f32| match drv.combine {
            RigDriverCombine::Additive {
                clamp: Some([lo, hi]),
                ..
            } => v.clamp(lo, hi),
            _ => v,
        };
        match (&drv.target, val) {
            (
                RigDriverTarget::BoneAngle { bone_index, axis },
                RigDriverSampleValue::Scalar { value },
            ) => {
                bone_offsets
                    .entry(*bone_index as usize)
                    .or_insert_with(DriverBoneOffset::identity)
                    .apply_scalar_angle(*axis, clamped_scalar(value));
            }
            (
                RigDriverTarget::BoneTrs { bone_index },
                RigDriverSampleValue::Trs {
                    translation,
                    rotation_quat,
                    scale,
                },
            ) => {
                bone_offsets
                    .entry(*bone_index as usize)
                    .or_insert_with(DriverBoneOffset::identity)
                    .apply_trs(translation, rotation_quat, scale);
            }
            (
                RigDriverTarget::MorphWeight {
                    surfel_index,
                    target_index,
                },
                RigDriverSampleValue::Scalar { value },
            ) => {
                let entry = morph_weights
                    .entry((*surfel_index, *target_index))
                    .or_insert(0.0);
                match drv.combine {
                    RigDriverCombine::Exclusive => *entry = value.clamp(0.0, 1.0),
                    RigDriverCombine::Additive { .. } => {
                        *entry += clamped_scalar(value);
                    }
                }
            }
            (
                RigDriverTarget::PartVisibility { bone_index },
                RigDriverSampleValue::Bool { value },
            ) => {
                bone_vis.insert(*bone_index as usize, value);
            }
            (
                RigDriverTarget::PartMaterial { bone_index },
                RigDriverSampleValue::MaterialIndex { index },
            ) => {
                bone_mat.insert(*bone_index as usize, index);
            }
            _ => {}
        }
    }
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
    for suffix in ["_front", "_right", "_back", "_left"] {
        if let Some(base) = clip_id.strip_suffix(suffix) {
            return base;
        }
    }
    if matches!(clip_id.as_bytes().last(), Some(b'0'..=b'7')) {
        let prefix = &clip_id[..clip_id.len() - 1];
        if let Some(base) = prefix
            .strip_suffix("_dir_")
            .or_else(|| prefix.strip_suffix("_dir"))
        {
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
/// - A declared direction variant has priority over all legacy names.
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
    let rel = wrap_angle(actor_yaw - camera_yaw);
    if let Some(index) = resolve_direction_variant(rig, clip_id, rel)
        .map(|(index, _)| index)
        .or_else(|| directional_clip(rig, clip_id, rel))
    {
        return (rig.clips[index].id.clone(), 0);
    }
    let clip = rig
        .clips
        .iter()
        .find(|c| c.id == clip_id)
        .or_else(|| rig.clips.first());
    let offset = card.map_or(0, |c| {
        directional_frame(c, rel, clip_is_single_frame_hold(clip))
    });
    (clip_id.to_owned(), offset)
}

fn directional_frame(card: &PixelCardAsset, rel: f32, hold: bool) -> u32 {
    if hold && card.id.ends_with("_dir8") && card.frame_count() >= 8 {
        quantize_azimuth_sector(rel, 8)
    } else if hold && card.id.ends_with("_dir4") && card.frame_count() >= 4 {
        quantize_azimuth_sector(rel, 4)
    } else {
        0
    }
}

// Match the original priority order without formatting candidate names per bone.
fn directional_clip(rig: &RigTemplate, clip_id: &str, rel: f32) -> Option<usize> {
    if rig.clips.len() < 4 {
        return None;
    }
    const NUM: [&str; 8] = ["0", "1", "2", "3", "4", "5", "6", "7"];
    const CARDINALS: [&str; 4] = ["front", "right", "back", "left"];
    let family = |base: &str, compact: &str, under: &str, cardinal: &str| {
        let find = |prefix: &str, suffixes: &[&str]| {
            let sector = quantize_azimuth_sector(rel, suffixes.len() as u32) as usize;
            let mut index = 0;
            for (i, suffix) in suffixes.iter().enumerate() {
                let matched = rig.clips.iter().position(|c| {
                    c.id.strip_prefix(base).and_then(|s| s.strip_prefix(prefix)) == Some(*suffix)
                })?;
                if i == sector {
                    index = matched;
                }
            }
            Some(index)
        };
        find(compact, &NUM)
            .or_else(|| find(under, &NUM))
            .or_else(|| find(cardinal, &CARDINALS))
            .or_else(|| find(compact, &NUM[..4]))
            .or_else(|| find(under, &NUM[..4]))
    };
    let base = strip_directional_suffix(clip_id);
    if !base.is_empty() {
        if let Some(index) = family(base, "_dir", "_dir_", "_") {
            return Some(index);
        }
        if rig.clips.iter().any(|c| c.id == clip_id) {
            return None;
        }
    }
    family("", "dir_", "dir", "")
}

/// One sampling decision for the pose, telemetry, and observations. The requested
/// clock remains unwrapped so the next tick preserves loop and return phases.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipSample {
    pub requested_ms: f64,
    pub sampled_ms: f64,
    pub progress: f32,
    pub direction: i8,
    /// Older hosts expect a phase modulo duration, even for Once and PingPong.
    pub(crate) legacy_phase_ms: f64,
    segment_start_ms: f64,
}

impl ClipSample {
    /// Motion deltas are meaningful only within one uninterrupted leg.
    pub fn follows(self, previous: Self) -> bool {
        self.requested_ms > previous.requested_ms
            && self.segment_start_ms == previous.segment_start_ms
            && self.direction == previous.direction
            && (self.sampled_ms - previous.sampled_ms) * f64::from(self.direction) > 0.
    }
}

pub fn clip_time(clip: &MotionClip3D, clock_ms: f64) -> ClipSample {
    let dur = f64::from(clip.duration_ms.max(16));
    let effective = if clip.art_tick_hz > 0 {
        let step = 1000. / f64::from(clip.art_tick_hz);
        (clock_ms / step).floor() * step
    } else {
        clock_ms
    };
    let legacy_phase_ms = effective.rem_euclid(dur);
    // Preserve the original absolute art ticks. If the last tick predates a
    // seam, hold that seam until the next tick rather than jumping back.
    let segment_start_ms = match clip.mode {
        LoopMode::Once | LoopMode::Hold => 0.,
        _ => (clock_ms / dur).floor() * dur,
    };
    let phase = if effective < segment_start_ms {
        0.
    } else {
        legacy_phase_ms
    };
    let (sampled_ms, direction) = match clip.mode {
        LoopMode::Loop => (phase, 1),
        LoopMode::PingPong if clock_ms.rem_euclid(2. * dur) >= dur => (dur - phase, -1),
        LoopMode::PingPong => (phase, 1),
        LoopMode::Once | LoopMode::Hold if clock_ms >= dur => (dur, 1),
        LoopMode::Once | LoopMode::Hold => (effective.clamp(0., dur), 1),
    };
    ClipSample {
        requested_ms: clock_ms,
        sampled_ms,
        progress: (sampled_ms / dur) as f32,
        direction,
        legacy_phase_ms,
        segment_start_ms,
    }
}

/// A drawing index belongs to the inspected card's bone. Pose-only tracks
/// have no image sequence, even when they contain many transform keys.
pub fn card_keys<'a>(rig: &RigTemplate, clip: &'a MotionClip3D) -> &'a [BoneKeyframe] {
    rig.bones
        .iter()
        .find(|b| matches!(b.visual, BoneVisual::PixelCard { .. }))
        .and_then(|b| clip.tracks.iter().find(|t| t.bone_id == b.id))
        .map_or(&[], |track| track.keyframes.as_slice())
}

// At an exact interior key, the old linear scan selected the interval ending there.
// This matters for StepHold and for the previous-frame side of a cross-fade.
fn key_interval(kfs: &[BoneKeyframe], t: f32) -> Option<(&BoneKeyframe, &BoneKeyframe, f32)> {
    let first = kfs.first()?;
    if t <= first.t || kfs.len() == 1 {
        return Some((first, first, 0.0));
    }
    let last = kfs.last()?;
    if t >= last.t {
        return Some((last, last, 0.0));
    }
    let right = kfs.partition_point(|kf| kf.t < t).clamp(1, kfs.len() - 1);
    let (prev, next) = (&kfs[right - 1], &kfs[right]);
    // At an interior key select the endpoint. Before it, division rounded
    // to 1 must not advance a held drawing early, even on a long interval.
    let u = if t == next.t {
        1.
    } else {
        ((t - prev.t) / (next.t - prev.t)).min(1.0_f32.next_down())
    };
    Some((prev, next, u))
}

pub fn sample_bone_track(clip: &MotionClip3D, bone_id: &str, clock_ms: f64) -> BoneKeyframe {
    let Some(track) = clip.tracks.iter().find(|t| t.bone_id == bone_id) else {
        return BoneKeyframe::default();
    };
    let t = clip_time(clip, clock_ms).progress;
    sample_pose(key_interval(&track.keyframes, t), t)
}

fn sample_pose(interval: Option<(&BoneKeyframe, &BoneKeyframe, f32)>, norm_t: f32) -> BoneKeyframe {
    let Some((prev, next, local_u)) = interval else {
        return BoneKeyframe::default();
    };
    if std::ptr::eq(prev, next) {
        return prev.clone();
    }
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
        frame_index: if local_u >= 1.0 {
            next.frame_index
        } else {
            prev.frame_index
        },
        easing: next.easing,
    }
}

/// Shared shortest-arc transform blend for base transitions and masked poses.
/// Image selection, deformation and IK targets remain owned by the base clip.
fn blended_local_trs(
    from: &BoneKeyframe,
    to: &BoneKeyframe,
    weight: f32,
) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let q0 = Quat::from_array(from.rotation_quat).normalize();
    let mut q1 = Quat::from_array(to.rotation_quat).normalize();
    if q0.dot(q1) < 0.0 {
        q1 = -q1;
    }
    (
        Vec3::from_array(from.translation)
            .lerp(Vec3::from_array(to.translation), weight)
            .to_array(),
        q0.slerp(q1, weight).normalize().to_array(),
        Vec3::from_array(from.scale)
            .lerp(Vec3::from_array(to.scale), weight)
            .to_array(),
    )
}

/// Samples (previous frame, next frame, local weight) for pixel flow interpolation.
pub fn sample_bone_frame_blend(
    clip: &MotionClip3D,
    bone_id: &str,
    clock_ms: f64,
) -> (u32, u32, f32) {
    let Some(track) = clip.tracks.iter().find(|t| t.bone_id == bone_id) else {
        return (0, 0, 0.0);
    };
    frame_blend(&track.keyframes, clip_time(clip, clock_ms).progress)
}

pub(crate) fn frame_blend(kfs: &[BoneKeyframe], t: f32) -> (u32, u32, f32) {
    interval_frames(key_interval(kfs, t))
}

fn interval_frames(interval: Option<(&BoneKeyframe, &BoneKeyframe, f32)>) -> (u32, u32, f32) {
    interval.map_or((0, 0, 0.0), |(a, b, u)| {
        if b.easing == EasingKind::StepHold {
            if u >= 1.0 {
                (a.frame_index as u32, b.frame_index as u32, 1.0)
            } else {
                let f = a.frame_index as u32;
                (f, f, 0.0)
            }
        } else {
            (a.frame_index as u32, b.frame_index as u32, u)
        }
    })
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
        camera_yaw,
        deform,
        &empty_overrides,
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
    pose_layer: Option<&std::sync::Arc<crate::animation::BoundPoseLayer>>,
    camera_yaw: f32,
    deform: CardDeformContext,
    param_overrides: &HashMap<String, f32>,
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
    // The layer selects a concrete clip independent of camera direction.
    // Its own cadence and loop mode use the same unwrapped actor clock.
    let layer_sample = pose_layer
        .filter(|layer| layer.spec.weight > 0.)
        .and_then(|layer| {
            let clip = rig.clips.get(layer.clip)?;
            (clip.id == layer.spec.clip_id)
                .then(|| (layer, clip_time(clip, clip_clock_ms).progress))
        });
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
        let (param_vals, rp) = resolve_rig_params(ext, active_clip_name, time, param_overrides);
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

        if let Some((layer, t)) = layer_sample.filter(|(l, _)| l.affected.get(bi) == Some(&true)) {
            let overlay = sample_pose(key_interval(keys(layer.clip, bi), t), t);
            (sample.translation, sample.rotation_quat, sample.scale) =
                blended_local_trs(&sample, &overlay, layer.spec.weight);
        }

        let rest_rot = Quat::from_array(bone.rest_rotation_quat).normalize();
        let mut local_rot = (rest_rot * Quat::from_array(sample.rotation_quat)).normalize();
        let mut local_pos =
            Vec3::from_array(bone.rest_offset) + Vec3::from_array(sample.translation);
        let mut local_scale = Vec3::from_array(bone.rest_scale) * Vec3::from_array(sample.scale);

        if let Some(off) = pose_bone_offsets.get(&bi) {
            local_pos += off.translation;
            local_rot = (local_rot * off.rotation).normalize();
            local_scale *= off.scale;
        }
        if let Some(off) = shared_bone_offsets.get(&bi) {
            local_pos += off.translation;
            local_rot = (local_rot * off.rotation).normalize();
            local_scale *= off.scale;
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
            pose_layer: pose_layer.cloned(),
            placement: None,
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
            extensions: None,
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
            let (clip, offset) = select_directional_clip_or_frame(&rig8, "walk", None, rel, 0.0);
            assert_eq!(clip, format!("walk_dir{sector}"));
            assert_eq!(offset, 0);
            // Also works when clip_id already has a directional suffix
            let (clip2, _) = select_directional_clip_or_frame(&rig8, "walk_dir0", None, rel, 0.0);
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

    fn panel() -> SurfelAsset {
        SurfelAsset {
            id: "panel".into(),
            bounds_min: [0.; 3],
            bounds_max: [1.; 3],
            radius_scale: 1.,
            surface_area: 1.,
            points: vec![[0; 4]],
            skin: None,
            lod_levels: Vec::new(),
            outline_enabled: false,
            double_sided: false,
            unlit_shading: false,
            morph_table: None,
        }
    }

    #[test]
    fn importing_draws_replaces_the_precomputed_skin_fields() {
        let mut world = directional_bundle();
        let mut sim = crate::VoxletSimulation::new(world.clone());
        world.surfels.push(panel());
        sim.reconcile_members(world);
        assert_eq!(sim.weight_ramps.len(), 1);
        assert_eq!(
            sim.weight_ramps[0],
            ramp::from_asset(&sim.bundle.surfels[0])
        );
        sim.reconcile_members(directional_bundle());
        assert!(sim.weight_ramps.is_empty());
    }

    fn directional_bundle() -> VoxletWorldBundle {
        let mut rig = make_rig_with_clips(&["idle"], false);
        rig.bones[0].visual = BoneVisual::PixelCard {
            card_id: "hero_dir4".into(),
            size_voxels: [10.0, 12.0],
        };
        VoxletWorldBundle {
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
        }
    }

    #[test]
    fn clock_preserves_endpoints_return_direction_and_art_cadence() {
        let mut clip = MotionClip3D {
            id: "idle".into(),
            duration_ms: 1200,
            art_tick_hz: 0,
            mode: LoopMode::Once,
            tracks: vec![],
        };
        for mode in [LoopMode::Once, LoopMode::Hold] {
            clip.mode = mode;
            for ms in [1200., 1300.] {
                let sample = clip_time(&clip, ms);
                assert_eq!(sample.requested_ms, ms);
                assert_eq!(sample.sampled_ms, 1200.);
                assert_eq!(sample.progress, 1.);
            }
        }
        clip.mode = LoopMode::Loop;
        assert_eq!(clip_time(&clip, 1200.).sampled_ms, 0.);
        clip.mode = LoopMode::PingPong;
        assert_eq!(clip_time(&clip, 1200.).sampled_ms, 1200.);
        let back = clip_time(&clip, 1300.);
        assert_eq!(back.sampled_ms, 1100.);
        assert_eq!(back.direction, -1);
        clip.art_tick_hz = 4;
        assert_eq!(clip_time(&clip, 249.).sampled_ms, 0.);
        assert_eq!(clip_time(&clip, 250.).sampled_ms, 250.);
        assert_eq!(clip_time(&clip, 1201.).sampled_ms, 1200.);
        assert_eq!(clip_time(&clip, 1450.).sampled_ms, 1150.);
        assert_eq!(clip_time(&clip, 2400.).sampled_ms, 0.);
        clip.mode = LoopMode::Loop;
        assert_eq!(clip_time(&clip, 1201.).sampled_ms, 0.);
        assert_eq!(clip_time(&clip, 1250.).sampled_ms, 50.);
        assert!(!clip_time(&clip, 2700.).follows(clip_time(&clip, 1250.)));
    }

    #[test]
    fn exact_seek_validates_before_mutating_and_does_not_depend_on_track_order() {
        let mut world = directional_bundle();
        let mut other = world.actors[0].clone();
        other.id = "other".into();
        world.actors.push(other);
        let rig = &mut world.rigs[0];
        let mut child = rig.bones[0].clone();
        child.id = "child".into();
        child.parent_index = Some(0);
        child.visual = BoneVisual::Empty;
        rig.bones.push(child);
        rig.bones[0].visual = BoneVisual::Empty;
        let clip = &mut rig.clips[0];
        clip.duration_ms = 1200;
        clip.mode = LoopMode::Once;
        clip.tracks[0].keyframes.clear();
        clip.tracks.push(BoneTrack {
            bone_id: "child".into(),
            keyframes: vec![
                BoneKeyframe::default(),
                BoneKeyframe {
                    t: 1.,
                    translation: [12., 0., 0.],
                    easing: EasingKind::Linear,
                    ..Default::default()
                },
            ],
        });
        for order in 0..3 {
            let mut copy = world.clone();
            let tracks = &mut copy.rigs[0].clips[0].tracks;
            if order == 1 {
                tracks.reverse();
            } else if order == 2 {
                tracks.clear();
            }
            let mut sim = VoxletSimulation::new(copy);
            sim.apply_packet(HostPacket::SetPaused { paused: true });
            let seek = |id: &str| HostPacket::SeekActorTimeMs {
                actor_id: id.into(),
                clip_id: "idle".into(),
                time_ms: 250,
            };
            sim.try_apply_packet(seek("hero")).unwrap();
            assert!(sim.validate_packet(&seek("missing")).is_err());
            assert!(sim.try_apply_packet(seek("*")).is_err());
            assert!(sim.seek_actor_time_ms("hero", "missing", 0).is_err());
            let observed = sim.step_observed(0.);
            let state = sim.actor_playback_at("hero", Some(&observed)).unwrap();
            assert_eq!(state.clip_clock_ms, 250.);
            assert_eq!(state.frame_count, 0);
            assert_eq!(state.progress, 250. / 1200.);
            assert_eq!(observed.actor("other").unwrap().clock_ms, 0.);
            assert_eq!(observed.frame.time_ms, 0);
            let x = observed.actor("hero").unwrap().bones[1].w_axis.x;
            assert!((x - if order == 2 { 0. } else { 2.5 }).abs() < 1e-5);
            sim.seek_actor_time_ms("hero", "idle", 1200).unwrap();
            let end = sim.actor_playback("hero").unwrap();
            assert_eq!(end.clip_clock_ms, 0.);
            assert_eq!(end.sample.sampled_ms, 1200.);
        }
    }

    #[test]
    fn observed_point_blends_the_draws_joint_palette_after_inverse_bind() {
        let mut world = directional_bundle();
        let rig = &mut world.rigs[0];
        let mut child = rig.bones[0].clone();
        child.id = "child".into();
        child.parent_index = Some(0);
        child.rest_offset = [4., 0., 0.];
        child.visual = BoneVisual::Empty;
        rig.bones.push(child);
        let mut surface = panel();
        surface.skin = Some(voxlet_format::SurfelSkinStream {
            joint_palette: vec![0, 1],
            influences: vec![[
                u32::from_le_bytes([0, 1, 0, 0]),
                u32::from_le_bytes([85, 170, 0, 0]),
            ]],
            extended_joints: vec![],
            bone_weighted_centroids: vec![],
            bone_local_bounds: vec![],
        });
        world.surfels.push(surface);
        world.surfel_bindings.push(SurfelRigBinding {
            rig_id: rig.id.clone(),
            surfel_id: "panel".into(),
            root_bone_id: None,
            inverse_bind_matrices: vec![
                Mat4::IDENTITY.to_cols_array(),
                Mat4::from_translation(-Vec3::X).to_cols_array(),
            ],
        });
        let mut sim = VoxletSimulation::new(world);
        let sample = sim.evaluate_rendered();
        let draw = sample.actor("hero").unwrap().surfels.start;
        let world = sample.world_point(&sim.bundle, draw, 0).unwrap();
        assert!(world.distance(2. * Vec3::X) < 1e-5);
        assert_eq!(sample.world_point(&sim.bundle, draw, 1), None);
    }

    #[test]
    fn hiding_visuals_preserves_child_cards_sockets_and_contact_solutions() {
        use voxlet_format::{
            ClipExtensions, DiscreteAppearanceTrack, RigExtensions, RigSocketSpec, TwoBoneIkSpec,
        };
        let mut world = directional_bundle();
        let rig = &mut world.rigs[0];
        let mut child = rig.bones[0].clone();
        child.id = "child".into();
        child.parent_index = Some(0);
        child.rest_offset = [3., 0., 0.];
        let mut arm = child.clone();
        arm.id = "arm".into();
        arm.visual = BoneVisual::IkLimb(TwoBoneIkSpec {
            upper_len: 2.,
            lower_len: 2.,
            rest_target: [2., 0., 0.],
            pole_hint: [0., 1., 0.],
            upper_brick_id: "upper".into(),
            lower_brick_id: "lower".into(),
        });
        rig.bones.extend([child, arm]);
        rig.sockets.push(RigSocketSpec {
            id: "marker".into(),
            label: "Marker".into(),
            bone_id: "root".into(),
            category: String::new(),
            local_offset: [1., 0., 0.],
            local_rotation_quat: Quat::IDENTITY.to_array(),
            local_scale: [1.; 3],
            default_part_id: None,
            allowed_parts: vec![],
            hides_bones: vec![],
        });
        let appearance_tracks = ["root", "arm"]
            .into_iter()
            .map(|bone| DiscreteAppearanceTrack {
                bone_id: bone.into(),
                visibility_keys: vec![(0.5, false), (0.75, true)],
                material_keys: vec![],
            })
            .collect();
        let clip = ClipExtensions {
            appearance_tracks,
            ..Default::default()
        };
        rig.extensions = Some(RigExtensions {
            clip_extensions: [("idle".into(), clip)].into(),
            ..Default::default()
        });
        let mut sim = VoxletSimulation::new(world);
        let start = sim.evaluate_rendered();
        let reference = start.actor("hero").unwrap();
        assert_eq!(reference.sockets.len(), 1);
        assert_eq!(reference.ik.len(), 1);
        for (ms, hidden) in [(499, false), (500, true), (749, true), (750, false)] {
            sim.seek_actor_time_ms("hero", "idle", ms).unwrap();
            let frame = sim.evaluate_rendered();
            let pose = frame.actor("hero").unwrap();
            assert_eq!(pose.cards.len(), if hidden { 1 } else { 2 });
            assert_eq!(pose.hidden_bones.contains(&0), hidden);
            assert_eq!(pose.hidden_bones.contains(&2), hidden);
            assert_eq!(pose.sockets, reference.sockets);
            assert_eq!(pose.ik[0].1.end_pos, reference.ik[0].1.end_pos);
            assert_eq!(
                frame.frame.card_instances.last().unwrap().anchor_world,
                start.frame.card_instances[1].anchor_world
            );
        }
    }

    #[test]
    fn pose_layer_moves_the_card_without_replacing_its_drawing_or_deformation() {
        let mut world = directional_bundle();
        let rig = &mut world.rigs[0];
        let mut overlay = rig.clips[0].clone();
        overlay.id = "lift".into();
        let key = &mut overlay.tracks[0].keyframes[0];
        key.translation = [0., 0., 8.];
        key.frame_index = 3;
        key.bend = 0.75;
        rig.clips.push(overlay);
        let mut sim = VoxletSimulation::new(world);
        sim.secondary_motion_enabled = false;
        let before = sim.peek_world();
        sim.try_apply_packet(HostPacket::SetActorPoseLayer {
            actor_id: "hero".into(),
            layer: Some(crate::packet::ActorPoseLayer {
                root_bone_id: "root".into(),
                clip_id: "lift".into(),
                weight: 0.5,
            }),
        })
        .unwrap();
        let after = sim.peek_world();
        let a = &before.frame.card_instances[0];
        let b = &after.frame.card_instances[0];
        assert_eq!(b.anchor_world.z, a.anchor_world.z + 4.);
        assert_eq!(b.frame_index, a.frame_index);
        assert_eq!(b.prev_frame_index, a.prev_frame_index);
        assert_eq!(b.ffd_bend, a.ffd_bend);
    }

    #[test]
    fn observed_anchors_and_ik_follow_blended_and_previewed_transforms() {
        use voxlet_format::{RigSocketSpec, TwoBoneIkSpec};
        let mut world = directional_bundle();
        let mut rig = make_rig_with_clips(&["idle", "reach"], false);
        rig.bones[0].rest_offset = [1., 0., 0.];
        rig.bones[0].visual = BoneVisual::IkLimb(TwoBoneIkSpec {
            upper_len: 2.,
            lower_len: 2.,
            rest_target: [2., 0., 0.],
            pole_hint: [0., 1., 0.],
            upper_brick_id: "upper".into(),
            lower_brick_id: "lower".into(),
        });
        let key = &mut rig.clips[1].tracks[0].keyframes[0];
        key.translation = [4., 0., 0.];
        key.scale = [2., 1., 1.];
        key.ik_target_delta = [1., 0., 0.];
        rig.sockets.push(RigSocketSpec {
            id: "grip".into(),
            label: "Grip".into(),
            bone_id: "root".into(),
            category: String::new(),
            local_offset: [1., 0., 0.],
            local_rotation_quat: Quat::IDENTITY.to_array(),
            local_scale: [1.; 3],
            default_part_id: None,
            allowed_parts: vec![],
            hides_bones: vec![],
        });
        world.rigs[0] = rig;
        let mut sim = VoxletSimulation::new(world);
        sim.apply_packet(HostPacket::PlayActorClip {
            actor_id: "hero".into(),
            clip_id: "reach".into(),
        });
        let blended = sim.step_observed(120.);
        let pose = blended.actor("hero").unwrap();
        let t = pose.transition.as_ref().unwrap();
        assert_eq!(t.from_clip_id, "idle");
        assert_eq!(t.to_clip_id, "reach");
        assert!(t.weight > 0. && t.weight < 1.);
        let root = 1. + 4. * t.weight;
        assert!((pose.sockets[0].1.x - root - 1. - t.weight).abs() < 1e-5);
        assert!((pose.ik[0].1.end_pos.x - root - 2. - t.weight).abs() < 1e-5);
        sim.apply_packet(HostPacket::SetBonePreview {
            actor_id: "hero".into(),
            bone_id: "root".into(),
            rotation_quat: Some([0., 0., 1., 0.]),
        });
        let preview = sim.evaluate_rendered();
        let pose = preview.actor("hero").unwrap();
        assert!((pose.sockets[0].1.x - root + 1. + t.weight).abs() < 1e-5);
        assert!((pose.ik[0].1.end_pos.x - root + 2. + t.weight).abs() < 1e-5);
        assert_eq!(pose.clock_ms, 120.);
        sim.seek_actor_time_ms("hero", "reach", 500).unwrap();
        let settled = sim.evaluate_rendered();
        let pose = settled.actor("hero").unwrap();
        assert!(pose.transition.is_none());
        assert_eq!(pose.sockets[0].1.x, 7.);
    }

    #[test]
    fn paused_preview_updates_only_one_actor_and_its_child_draw() {
        let mut world = directional_bundle();
        let mut other = world.actors[0].clone();
        other.id = "other".into();
        world.actors.push(other);
        let rig = &mut world.rigs[0];
        let mut child = rig.bones[0].clone();
        child.id = "child".into();
        child.parent_index = Some(0);
        child.rest_offset = Vec3::X.to_array();
        child.visual = BoneVisual::Empty;
        rig.bones.push(child);
        rig.bones[0].rest_rotation_quat = Quat::from_rotation_z(FRAC_PI_2).to_array();
        world.surfels.push(panel());
        world.surfel_bindings.push(SurfelRigBinding {
            rig_id: rig.id.clone(),
            surfel_id: "panel".into(),
            root_bone_id: Some("child".into()),
            inverse_bind_matrices: vec![],
        });
        let original = world.encode_vxc().unwrap();
        let mut sim = VoxletSimulation::new(world);
        sim.apply_packet(HostPacket::SetPaused { paused: true });
        let before = sim.step(0.);
        let set = |quat| HostPacket::SetBonePreview {
            actor_id: "hero".into(),
            bone_id: "root".into(),
            rotation_quat: quat,
        };
        for (rotation, offset) in [([0., 0., 0., 2.], Vec3::X), ([0., 0., 1., 0.], -Vec3::X)] {
            sim.apply_packet(set(Some(rotation)));
            let preview = sim.step_observed(10.);
            let pose = preview.actor("hero").unwrap();
            assert_eq!(pose.clock_ms, 0.);
            assert!(pose.bones[1].w_axis.truncate().abs_diff_eq(offset, 1e-5));
            let matrices = &preview.frame.surfel_skin_matrices;
            assert_eq!(matrices[0], mat4_to_affine3x4(pose.bones[1]));
            assert_eq!(matrices[1], before.surfel_skin_matrices[1]);
            assert_eq!(sim.step(0.).surfel_skin_matrices, *matrices);
            assert_eq!(sim.bundle.encode_vxc().unwrap(), original);
        }
        sim.apply_packet(set(None));
        assert_eq!(
            sim.step(0.).surfel_skin_matrices,
            before.surfel_skin_matrices
        );
    }

    #[test]
    fn bad_previews_do_not_mutate_a_valid_preview_and_replay_clears_it() {
        let mut world = directional_bundle();
        world.rigs[0].clips = make_rig_with_clips(&["idle", "move"], false).clips;
        let mut sim = VoxletSimulation::new(world);
        let packet = r#"{"cmd":"setBonePreview","actor_id":"hero","bone_id":"root","rotation_quat":[0,0,1,0]}"#;
        let bone =
            |sim: &mut VoxletSimulation| sim.step_observed(0.).actor("hero").unwrap().bones[0];
        let rest = bone(&mut sim);
        sim.receive_packet_json(packet).unwrap();
        let preview = bone(&mut sim);
        assert_ne!(preview, rest);
        for bad in [
            packet.replace("hero", "*"),
            packet.replace("hero", "absent"),
            packet.replace("root", "absent"),
            packet.replace("[0,0,1,0]", "[0,0,0,0]"),
            packet.replace(r#","rotation_quat":[0,0,1,0]"#, ""),
        ] {
            assert!(sim.receive_packet_json(&bad).is_err());
        }
        sim.apply_packet(HostPacket::SetBonePreview {
            actor_id: "hero".into(),
            bone_id: "root".into(),
            rotation_quat: Some([f32::NAN; 4]),
        });
        assert_eq!(bone(&mut sim), preview);
        sim.receive_packet_json(&packet.replace("[0,0,1,0]", "null"))
            .unwrap();
        assert_eq!(bone(&mut sim), rest);
        for command in [
            HostPacket::PlayActorClip {
                actor_id: "hero".into(),
                clip_id: "move".into(),
            },
            HostPacket::SeekActorClip {
                actor_id: "*".into(),
                clip_id: "idle".into(),
                progress: 0.,
                frame_index: None,
            },
            HostPacket::SeekTimeMs { time_ms: 0 },
        ] {
            sim.receive_packet_json(packet).unwrap();
            sim.apply_packet(command);
            assert_eq!(bone(&mut sim), rest);
        }
    }

    #[test]
    fn preview_survives_a_paused_director_reaction() {
        use voxlet_format::{DirectorAction, DirectorCueSpec, DirectorTrigger};
        let mut world = directional_bundle();
        world.rigs[0].clips = make_rig_with_clips(&["idle", "move"], false).clips;
        world.director_cues.push(DirectorCueSpec {
            id: "reaction".into(),
            name: "Reaction".into(),
            trigger: DirectorTrigger::TimeWindow {
                cycle_ms: 1000,
                start_ms: 0,
                peak_start_ms: 10,
                peak_end_ms: 500,
                end_ms: 800,
            },
            actions: vec![DirectorAction::CrowdReaction {
                role_tag_match: world.actors[0].role_tag.clone(),
                reaction_clip_id: "move".into(),
                look_at_actor_id: None,
            }],
        });
        let mut sim = VoxletSimulation::new(world);
        sim.step(100.);
        sim.apply_packet(HostPacket::SetPaused { paused: true });
        let before = sim.step_observed(0.);
        assert_eq!(
            before.actor("hero").unwrap().resolved.as_deref(),
            Some("move")
        );
        let status = sim.actor_playback_at("hero", Some(&before)).unwrap();
        assert_eq!(status.requested_clip_id, "idle");
        assert_eq!(status.resolved_clip_id.as_deref(), Some("move"));
        sim.apply_packet(HostPacket::SetBonePreview {
            actor_id: "hero".into(),
            bone_id: "root".into(),
            rotation_quat: Some([0., 0., 1., 0.]),
        });
        let after = sim.step_observed(0.);
        assert_ne!(
            before.actor("hero").unwrap().bones[0],
            after.actor("hero").unwrap().bones[0]
        );
    }

    #[test]
    fn body_and_socket_wind_follow_the_instance_across_compaction_and_view_replay() {
        use voxlet_format::{RigSocketSpec, SocketPartOption};

        let mut world = directional_bundle();
        world.cards[0].facing = CardFacing::HangingBanner;
        let rig = &mut world.rigs[0];
        rig.sockets.push(RigSocketSpec {
            id: "mount".into(),
            label: "Mount".into(),
            bone_id: "root".into(),
            category: String::new(),
            local_offset: [1., 0., 0.],
            local_rotation_quat: Quat::IDENTITY.to_array(),
            local_scale: [1.; 3],
            default_part_id: Some("banner".into()),
            allowed_parts: vec![SocketPartOption {
                id: "banner".into(),
                label: "Banner".into(),
                visual: rig.bones[0].visual.clone(),
            }],
            hides_bones: Vec::new(),
        });
        let mut sim = VoxletSimulation::new(world);
        for id in ["earlier", "survivor"] {
            sim.try_apply_packet(HostPacket::SpawnActor {
                actor_id: id.into(),
                template_id: "hero".into(),
                position: [0.; 3],
                yaw: 0.,
            })
            .unwrap();
        }
        let phases = |frame: &crate::SimFrameSnapshot, pose: &crate::observation::ActorPose| {
            let cards = &frame.card_instances[pose.cards.clone()];
            assert_eq!(cards.len(), 2);
            [cards[0].wind_phase, cards[1].wind_phase]
        };
        let before = sim.peek_world();
        let expected = phases(&before.frame, before.actor("survivor").unwrap());
        assert_ne!(
            expected,
            phases(&before.frame, before.actor("earlier").unwrap())
        );

        sim.try_apply_packet(HostPacket::DespawnActor {
            actor_id: "earlier".into(),
        })
        .unwrap();
        let frozen = sim.peek_world();
        let survivor = frozen.actor("survivor").unwrap();
        assert_eq!(survivor.actor_index, 1);
        assert_eq!(phases(&frozen.frame, survivor), expected);

        // The same roster freshly loaded assigns a different seed to slot 1.
        // Re-evaluating the frozen directional drawing must use its original seed.
        let fresh = VoxletSimulation::new(sim.bundle.clone());
        let view = fresh.evaluate_view(
            &frozen,
            &crate::ViewSpec {
                view_id: "side".into(),
                camera: crate::CameraState {
                    yaw_rad: FRAC_PI_2,
                    ..sim.camera
                },
                camera_version: 1,
                parallax_strength: 0.,
                lod_bias: 1.,
            },
        );
        assert_eq!(phases(&view.frame, &view.actors[1]), expected);
    }

    #[test]
    fn observed_pose_is_the_selected_direction_and_own_draw_range() {
        let mut world = directional_bundle();
        let mut rig = make_rig_with_clips(
            &["idle", "idle_front", "idle_right", "idle_back", "idle_left"],
            false,
        );
        rig.bones[0].visual = world.rigs[0].bones[0].visual.clone();
        world.rigs[0] = rig;
        let mut other = world.actors[0].clone();
        other.id = "other".into();
        world.actors.push(other);
        let mut replay = VoxletSimulation::new(world);
        assert!(replay.start_observation("*", "idle").is_err());
        assert!(replay.start_observation("hero", "missing").is_err());
        replay.start_observation("hero", "idle").unwrap();
        let front = replay.step_observed(0.0);
        let pose = front.actor("hero").unwrap();
        assert_eq!(pose.resolved.as_deref(), Some("idle_front"));
        assert_eq!(pose.cards, 0..1);
        assert_eq!(front.actor("other").unwrap().cards, 1..2);
        assert_eq!(pose.bones.len(), 1);
        replay.camera.yaw_rad = PI;
        let back = replay.step_observed(10.0);
        assert_eq!(
            back.actor("hero").unwrap().resolved.as_deref(),
            Some("idle_back")
        );
        assert_eq!(back.frame.time_ms, 10);
    }

    #[test]
    fn compiled_tracks_keep_step_hold_boundaries_and_missing_tracks() {
        let mut rig = make_rig_with_clips(&["idle", "move"], true);
        let mut extra = rig.bones[0].clone();
        extra.id = "extra".into();
        rig.bones.push(extra);
        let clip = &mut rig.clips[1];
        clip.tracks.insert(
            0,
            BoneTrack {
                bone_id: "unused".into(),
                keyframes: Vec::new(),
            },
        );
        let keys = &mut clip.tracks[1].keyframes;
        keys[1].easing = EasingKind::StepHold;
        keys[1].translation = [2.0; 3];
        keys.push(BoneKeyframe {
            t: 1.0,
            frame_index: 2,
            easing: EasingKind::Linear,
            ..Default::default()
        });
        clip.mode = LoopMode::PingPong;
        clip.art_tick_hz = 4;
        let compiled = CompiledRig::new(&rig, &[]);
        assert_eq!(compiled.tracks, [vec![Some(0), None], vec![Some(1), None]]);
        let clip = &rig.clips[1];
        assert_eq!(sample_bone_track(clip, "root", 500.0).translation, [0.0; 3]);
        assert_eq!(sample_bone_frame_blend(clip, "root", 500.0), (0, 1, 1.0));
        assert_eq!(sample_bone_frame_blend(clip, "root", 1250.0), (1, 2, 0.5));
        assert_eq!(sample_bone_track(clip, "root", 799.0).translation, [1.0; 3]);
        assert_eq!(sample_bone_frame_blend(clip, "extra", 500.0), (0, 0, 0.0));
    }

    #[test]
    fn affine_bounds_match_all_eight_corners_with_shear_and_reflection() {
        let min = Vec3::new(-5.0, 1.0, -2.0);
        let max = Vec3::new(2.0, 8.0, 3.0);
        let m = Mat4::from_scale_rotation_translation(
            Vec3::new(3.0, -2.0, 0.25),
            Quat::from_rotation_z(0.82),
            Vec3::new(4.0, 7.0, -3.0),
        ) * Mat4::from_rotation_y(-0.61);
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for x in [min.x, max.x] {
            for y in [min.y, max.y] {
                for z in [min.z, max.z] {
                    let pt = m.transform_point3(Vec3::new(x, y, z));
                    lo = lo.min(pt);
                    hi = hi.max(pt);
                }
            }
        }
        let (actual_lo, actual_hi) = transform_aabb(m, min, max);
        assert!(actual_lo.abs_diff_eq(lo, 1e-5));
        assert!(actual_hi.abs_diff_eq(hi, 1e-5));
    }

    #[test]
    fn crowd_culling_preserves_patrol_cues_clocks_overlays_and_reentry() {
        use voxlet_format::{DirectorAction, DirectorCueSpec, DirectorTrigger, NavSpline};
        let mut bundle = directional_bundle();
        let mut far = bundle.actors[0].clone();
        far.id = "far".into();
        far.initial_position[0] = 2000.0;
        bundle.actors.push(far.clone());
        assert_eq!(
            VoxletSimulation::new(bundle.clone())
                .evaluate_snapshot()
                .card_instances
                .len(),
            2
        );
        far.id = "patrol".into();
        far.behavior = ActorBehavior::SplinePatrol {
            spline_id: "path".into(),
            speed_vps: 12.0,
            initial_progress_u: 0.0,
            lateral_offset: 0.0,
            walk_clip_id: "idle".into(),
            stops: vec![],
        };
        bundle.splines.push(NavSpline {
            id: "path".into(),
            waypoints: vec![[1000.0, 0.0, 0.0], [1100.0, 0.0, 0.0]],
            closed_loop: false,
            surface_mode: SurfaceMode::Free3D,
        });
        bundle.actors.push(far);
        bundle.director_cues.push(DirectorCueSpec {
            id: "turn".into(),
            name: "turn".into(),
            trigger: DirectorTrigger::ActorXWindow {
                actor_id: "patrol".into(),
                x_enter: 1001.0,
                x_peak_start: 1002.0,
                x_peak_end: 1070.0,
                x_exit: 1090.0,
            },
            actions: vec![DirectorAction::BoneRotationOverride {
                actor_id: "patrol".into(),
                bone_id: "root".into(),
                target_euler_zyx: [0.75, 0.0, 0.0],
            }],
        });
        let mut sim = VoxletSimulation::new(bundle);
        let start = sim.actor_playback("patrol").unwrap().clip_clock_ms;
        assert_eq!(sim.evaluate_snapshot().card_instances.len(), 1);
        let snap = sim.step(500.0);
        assert_eq!(snap.card_instances.len(), 1);
        assert_eq!(snap.active_cues, ["turn"]);
        assert_ne!(sim.actor_playback("patrol").unwrap().clip_clock_ms, start);
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "far".into(),
            text: "hi".into(),
            emoji: None,
            duration_ms: 1000,
        });
        sim.apply_packet(HostPacket::SetEmotion {
            actor_id: "patrol".into(),
            emotion: "spark".into(),
            intensity: 1.0,
        });
        let annotated = sim.step(50.0);
        assert_eq!(annotated.card_instances.len(), 3);
        assert_eq!(annotated.speech_bubbles.len(), 1);
        assert_eq!(annotated.emotion_bursts.len(), 1);
        let expired = sim.step(1600.0);
        assert_eq!(expired.card_instances.len(), 1);
        assert!(expired.speech_bubbles.is_empty() && expired.emotion_bursts.is_empty());
        sim.apply_packet(HostPacket::SetShatter { amount: 0.5 });
        assert_eq!(sim.evaluate_snapshot().card_instances.len(), 3);
        sim.apply_packet(HostPacket::SetShatter { amount: 0.0 });
        sim.camera.target.x = 1025.0;
        let reentered = sim.evaluate_snapshot();
        assert_eq!(reentered.card_instances.len(), 1);
        let card = &reentered.card_instances[0];
        assert!((card.anchor_world.x - 1025.8).abs() < 0.01);
        assert!((card.yaw - 0.75).abs() < 0.001);
    }

    #[test]
    fn actor_reach_includes_animated_parent_scale_and_overridden_bricks() {
        use voxlet_format::{BoneVisualOverride, VoxelBrickFrame};
        let mut bundle = directional_bundle();
        let rig = &mut bundle.rigs[0];
        let mut child = rig.bones[0].clone();
        child.id = "child".into();
        child.parent_index = Some(0);
        child.rest_offset[0] = -250.0;
        rig.bones[0].visual = BoneVisual::Empty;
        rig.bones[0].rest_scale = [2.0; 3];
        rig.clips[0].tracks[0].keyframes[0].translation[0] = -500.0;
        rig.bones.push(child);
        bundle.bricks.push(VoxelBrickAsset {
            id: "extension".into(),
            dims: [600, 1, 1],
            pivot: [1.0, 0.5, 0.5],
            frames: vec![VoxelBrickFrame {
                name: "one".into(),
                voxels: vec![1; 600],
                sparse_surface: None,
            }],
        });
        let mut actor = bundle.actors[0].clone();
        actor.initial_position[0] = 2000.0;
        actor.scale = 2.0;
        actor.id = "shifted".into();
        bundle.actors.push(actor.clone());
        actor.initial_position[0] = 3000.0;
        actor.id = "extended".into();
        actor.visual_overrides.push(BoneVisualOverride {
            bone_id: "root".into(),
            brick_id: "extension".into(),
        });
        bundle.actors.push(actor);
        let snap = VoxletSimulation::new(bundle).evaluate_snapshot();
        assert!(snap
            .card_instances
            .iter()
            .any(|ci| ci.anchor_world.x.abs() < 0.001));
        assert_eq!(snap.brick_instances.len(), 1);
    }

    #[test]
    fn palette_is_per_actor_preserved_by_view_replay_and_validated_before_writes() {
        let mut bundle = directional_bundle();
        let mut prop = bundle.rigs[0].bones[0].clone();
        prop.id = "prop".into();
        prop.visual = BoneVisual::Brick {
            brick_id: "badge".into(),
            default_frame: 0,
        };
        bundle.rigs[0].bones.push(prop);
        bundle.bricks.push(VoxelBrickAsset {
            id: "badge".into(),
            dims: [2, 1, 1],
            pivot: [0.5; 3],
            frames: vec![voxlet_format::VoxelBrickFrame {
                name: "one".into(),
                voxels: vec![1, 2],
                sparse_surface: None,
            }],
        });
        for (index, slot) in (1..=4).zip(&mut bundle.palette.slots[1..=4]) {
            slot.albedo_rgba = [index, 0, 0, 255];
        }
        bundle.actors[0].palette_remap = vec![(1, 3)];
        let mut second = bundle.actors[0].clone();
        second.id = "friend".into();
        bundle.actors.push(second);
        let mut sim = VoxletSimulation::new(bundle);
        let apply = |actor: &str, remap| HostPacket::SetActorPalette {
            actor_id: actor.into(),
            remap,
        };
        let before = sim.actor_palette("hero").unwrap();
        assert_eq!(before.slots.iter().filter(|s| s.used).count(), 2);
        assert_eq!(before.defaults, [(1, 3)]);
        sim.try_apply_packet(apply("hero", vec![(1, 4), (2, 3)]))
            .unwrap();
        let sample = sim.step_observed(0.);
        assert_eq!(sample.frame.brick_instances[0].remap_pair0, [1, 4, 2, 3]);
        assert_eq!(sample.frame.brick_instances[1].remap_pair0, [1, 3, 0, 0]);
        assert_eq!(sim.bundle.actors[0].palette_remap, [(1, 3)]);
        for bad in [
            vec![(0, 2)],
            vec![(3, 1)],
            vec![(1, 0)],
            vec![(1, 5)],
            vec![(1, 2), (1, 3)],
            vec![(1, 2); 5],
        ] {
            assert!(sim.try_apply_packet(apply("*", bad)).is_err());
        }
        assert!(sim.try_apply_packet(apply("missing", vec![])).is_err());
        assert_eq!(
            sim.actor_palette("hero").unwrap().overrides,
            [(1, 4), (2, 3)]
        );
        assert!(sim.actor_palette("friend").unwrap().overrides.is_empty());
        sim.reconcile_members(sim.bundle.clone());
        assert_eq!(
            sim.actor_palette("hero").unwrap().overrides,
            [(1, 4), (2, 3)]
        );
        let receipts = sim
            .try_apply_packet_with_receipt(apply("*", vec![]))
            .unwrap();
        assert_eq!(receipts.len(), 2);
        assert_eq!(receipts[0].actor_id.as_deref(), Some("hero"));
        assert_eq!(receipts[0].effect, crate::PacketEffect::Changed);
        assert_eq!(receipts[1].actor_id.as_deref(), Some("friend"));
        assert_eq!(receipts[1].effect, crate::PacketEffect::Unchanged);
        assert_eq!(
            sim.evaluate_snapshot().brick_instances[0].remap_pair0,
            [1, 3, 0, 0]
        );
        let view = sim.evaluate_view(
            &sample,
            &crate::ViewSpec {
                view_id: "side".into(),
                camera_version: 1,
                camera: crate::CameraState {
                    yaw_rad: -FRAC_PI_2,
                    ..sample.frame.camera
                },
                parallax_strength: 0.,
                lod_bias: 1.,
            },
        );
        assert_eq!(view.frame.brick_instances[0].remap_pair0, [1, 4, 2, 3]);
        assert_eq!(view.frame.brick_instances[1].remap_pair0, [1, 3, 0, 0]);
        let mut card = VoxletSimulation::new(directional_bundle());
        assert!(card.actor_palette("hero").is_none());
        assert!(card.try_apply_packet(apply("hero", vec![(1, 2)])).is_err());
    }

    #[test]
    fn orbiting_camera_switches_dir4_card_frame_index() {
        let mut sim = VoxletSimulation::new(directional_bundle());
        let base = sim.step_observed(0.);
        for (angle, frame) in [(0., 0), (-FRAC_PI_2, 1), (PI, 2), (FRAC_PI_2, 3), (0., 0)] {
            let view = sim.evaluate_view(
                &base,
                &crate::ViewSpec {
                    view_id: "angle".into(),
                    camera_version: frame.into(),
                    camera: crate::CameraState {
                        yaw_rad: angle,
                        ..base.frame.camera
                    },
                    parallax_strength: 0.,
                    lod_bias: 1.,
                },
            );
            assert_eq!(view.frame.card_instances[0].frame_index, frame);
        }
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
                hides_bones: vec![],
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
            extensions: None,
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
        assert!(
            pos0.distance(Vec3::new(12.0, 20.0, 16.0)) < 1e-3,
            "pos0={pos0:?}"
        );
        assert!(scale0.distance(Vec3::ONE) < 1e-3, "scale0={scale0:?}");

        // Advance to end of clip (1000ms): head translated +4Z (world +8Z -> Z=20) & rotated +90° Z.
        // Local offset (1,0,2)*2 = (2,0,4) rotated +90° Z -> (0,2,4) => world pos (10,22,24).
        let snap_t1 = sim.step(1000.0);
        assert_eq!(snap_t1.brick_instances.len(), 2);
        let crown_t1 = snap_t1.brick_instances[1];
        let (_, rot1, pos1) = crown_t1.world_from_local.to_scale_rotation_translation();
        assert!(
            pos1.distance(Vec3::new(10.0, 22.0, 24.0)) < 1e-3,
            "pos1={pos1:?}"
        );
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
        assert!(
            (blend - 0.5).abs() < 1e-4,
            "Linear easing should preserve sub-frame blend"
        );
    }
}
