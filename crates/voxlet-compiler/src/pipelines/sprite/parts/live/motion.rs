//! Join two clocks without baking poses. A draw switch samples the interpolated
//! transform at its time, while an independent pose key holds the last drawing.
use super::{DrawingKey, LayerSource};
use crate::entity::{
    tracks::{needs_midpoint, normalized},
    Action, Document, JointTrack, TrsKey, REST,
};
use glam::{Quat, Vec3};
use voxlet_format::{BoneKeyframe, BoneTrack, EasingKind, LoopMode, MotionClip3D};

pub(super) fn clips(
    doc: &Document,
    rep: &str,
    layers: &[LayerSource],
) -> Result<Vec<MotionClip3D>, String> {
    let inactive = doc.inactive_parts(&Default::default())?;
    let mut rest: Vec<_> = inactive
        .iter()
        .map(|part| rest_track(part, u16::MAX))
        .collect();
    for layer in layers {
        let frame = layer.rest_frame()?;
        if frame != 0 && !inactive.contains(&layer.part) {
            rest.push(rest_track(&layer.part, frame));
        }
    }
    let mut clips = vec![MotionClip3D {
        id: REST.into(),
        duration_ms: 1000,
        mode: LoopMode::Hold,
        art_tick_hz: 0,
        tracks: rest,
    }];
    for (name, action) in &doc.actions {
        let mut tracks = Vec::new();
        for layer in layers {
            let off = inactive.contains(&layer.part);
            if !action.has_motion(rep, &layer.part) && !off && !layer.keys.contains_key(name) {
                continue;
            }
            let keyframes = track(action, rep, name, layer, off)
                .map_err(|e| format!("{name}/{}: {e}", layer.part))?;
            tracks.push(BoneTrack {
                bone_id: layer.part.clone(),
                keyframes,
            });
        }
        clips.push(MotionClip3D {
            id: name.clone(),
            duration_ms: action.duration_ms(),
            mode: action.mode(),
            art_tick_hz: 0,
            tracks,
        });
    }
    Ok(clips)
}

fn rest_track(part: &str, frame_index: u16) -> BoneTrack {
    let mut key = BoneKeyframe {
        frame_index,
        ..Default::default()
    };
    // A visible frame selection must not acquire the bone in a pose overlay.
    // Retain the existing encoding for inactive socket options.
    if frame_index != u16::MAX {
        key.easing = EasingKind::StepHold;
    }
    BoneTrack {
        bone_id: part.into(),
        keyframes: vec![key],
    }
}

fn track(
    action: &Action,
    rep: &str,
    name: &str,
    layer: &LayerSource,
    off: bool,
) -> Result<Vec<BoneKeyframe>, String> {
    let part = &layer.part;
    let drawings = layer.keys.get(name);
    let original = action.track(rep, part);
    let baked = original.map(JointTrack::baked).transpose()?.flatten();
    let joint = baked.as_ref().or(original);
    let duration = action.duration_ms();
    let mut times = vec![0, duration];
    if let Some(keys) = drawings {
        times.extend(
            action
                .beats_ms
                .iter()
                .skip(1)
                .zip(keys.windows(2))
                .filter_map(|(&ms, pair)| (pair[0] != pair[1]).then_some(ms)),
        );
    }
    if let Some(track) = joint {
        times.extend(track.times());
    } else if action.angles_deg.contains_key(part) {
        times.extend(&action.beats_ms);
    }
    times.sort_unstable();
    times.dedup();

    let mut frames = Vec::<BoneKeyframe>::with_capacity(times.len());
    let mut previous: Option<f32> = None;
    for ms in times {
        let beat = action.beats_ms.partition_point(|&b| b <= ms) - 1;
        let drawing = drawings.map_or(DrawingKey::default(), |d| d[beat]);
        let mut key = BoneKeyframe {
            t: normalized(ms, duration),
            frame_index: if off || drawing.hidden {
                u16::MAX
            } else {
                drawing.frame
            },
            easing: EasingKind::Linear,
            ..Default::default()
        };
        if let Some(JointTrack::Trs { keys }) = joint {
            sample_trs(&mut key, keys, ms);
        } else if let Some(deg) = action.angle_at(rep, part, ms) {
            key.rotation_quat = Quat::from_rotation_z(deg.to_radians()).to_array();
            if let (Some(left), Some(prev)) = (previous, frames.last()) {
                if (deg - left).abs() > 180. {
                    return Err("subdivide rotations over 180 degrees".into());
                }
                if needs_midpoint(deg - left) {
                    let t = (prev.t + key.t) * 0.5;
                    if t <= prev.t || t >= key.t {
                        return Err("cannot disambiguate half turn".into());
                    }
                    frames.push(BoneKeyframe {
                        t,
                        rotation_quat: Quat::from_rotation_z(
                            (left + (deg - left) * 0.5).to_radians(),
                        )
                        .to_array(),
                        ..prev.clone()
                    });
                }
            }
            previous = Some(deg);
        }
        frames.push(key);
    }
    Ok(frames)
}

fn sample_trs(out: &mut BoneKeyframe, keys: &[TrsKey], ms: u32) {
    let i = keys.partition_point(|k| k.ms < ms);
    let right = keys[i];
    if right.ms == ms {
        out.translation = right.translation;
        out.rotation_quat = Quat::from_array(right.rotation_quat).normalize().to_array();
        out.scale = right.scale;
    } else {
        let left = keys[i - 1];
        let u = normalized(ms - left.ms, right.ms - left.ms);
        let lerp = |a: [f32; 3], b: [f32; 3]| Vec3::from(a).lerp(Vec3::from(b), u).to_array();
        out.translation = lerp(left.translation, right.translation);
        out.scale = lerp(left.scale, right.scale);
        out.rotation_quat = Quat::from_array(left.rotation_quat)
            .normalize()
            .slerp(Quat::from_array(right.rotation_quat).normalize(), u)
            .normalize()
            .to_array();
    }
}
