//! Sampling uses a single logical clock for poses, card drawings and telemetry.

use glam::{Quat, Vec3};
use voxlet_format::{BoneKeyframe, BoneVisual, EasingKind, LoopMode, MotionClip3D, RigTemplate};

use crate::math::apply_easing;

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
pub(super) fn key_interval(
    kfs: &[BoneKeyframe],
    t: f32,
) -> Option<(&BoneKeyframe, &BoneKeyframe, f32)> {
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

pub(super) fn sample_pose(
    interval: Option<(&BoneKeyframe, &BoneKeyframe, f32)>,
    norm_t: f32,
) -> BoneKeyframe {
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
pub(super) fn blended_local_trs(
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

pub(super) fn interval_frames(
    interval: Option<(&BoneKeyframe, &BoneKeyframe, f32)>,
) -> (u32, u32, f32) {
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
