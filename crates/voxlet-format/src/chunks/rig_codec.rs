//! Clip-local timestamps and channel masks. Default channels have no payload,
//! constants have one value, and animated rotations can use a precision escape.
use super::{bad, charge, deserialize, narrow, serialize, Reader, Result};
use crate::{BoneKeyframe, BoneTrack, LoopMode, MotionClip3D};
use serde::{Deserialize, Serialize};
use std::f32::consts::FRAC_1_SQRT_2;

#[derive(Serialize, Deserialize)]
struct Clip {
    id: String,
    duration_ms: u32,
    mode: LoopMode,
    art_tick_hz: u8,
    unique_times: Vec<f32>,
    uses_all_times: Vec<u8>,
    tracks: Vec<Track>,
}

#[derive(Serialize, Deserialize)]
struct Track {
    bone_id: String,
    present: u8,
    animated: u8,
    // Only sparse tracks prefix the channel data with a count and shared time indices.
    values: Vec<u8>,
}

fn same_time(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

#[derive(Clone, Copy)]
pub(super) enum Rotations {
    Compact,
    Exact,
}

pub(super) fn encode(clip: &MotionClip3D, rotations: Rotations) -> Result<Vec<u8>> {
    let mut unique_times: Vec<_> = clip
        .tracks
        .iter()
        .flat_map(|t| t.keyframes.iter().map(|k| k.t))
        .collect();
    unique_times.sort_by(f32::total_cmp);
    unique_times.dedup_by(|a, b| same_time(*a, *b));
    let mut tracks = Vec::with_capacity(clip.tracks.len());
    let mut uses_all_times = vec![0u8; clip.tracks.len().div_ceil(8)];
    for (index, t) in clip.tracks.iter().enumerate() {
        let keys = &t.keyframes;
        let mut track = Track {
            bone_id: t.bone_id.clone(),
            present: 0,
            animated: 0,
            values: vec![],
        };
        if keys.len() == unique_times.len()
            && keys
                .iter()
                .zip(&unique_times)
                .all(|(k, &time)| same_time(k.t, time))
        {
            uses_all_times[index / 8] |= 1 << (index % 8);
        } else {
            track.values.extend(narrow(keys.len())?.to_le_bytes());
            for k in keys {
                let i = unique_times
                    .binary_search_by(|v| v.total_cmp(&k.t))
                    .unwrap();
                track.values.extend(narrow(i)?.to_le_bytes());
            }
        }
        if let Some(first) = keys.first() {
            let default = BoneKeyframe::default();
            macro_rules! channel {
                ($field:ident, $flag:expr) => {{
                    let animated = keys.iter().any(|k| k.$field != first.$field);
                    if animated || first.$field != default.$field {
                        track.present |= $flag;
                        if animated {
                            track.animated |= $flag;
                        }
                        for k in &keys[..if animated { keys.len() } else { 1 }] {
                            bincode::serialize_into(&mut track.values, &k.$field)
                                .map_err(|e| bad(&e.to_string()))?;
                        }
                    }
                }};
            }
            channel!(translation, 1);
            if keys.iter().any(|k| k.rotation_quat != first.rotation_quat) {
                track.present |= 2;
                track.animated |= 2;
                for k in keys {
                    write_rotation(&mut track.values, k.rotation_quat, rotations);
                }
            } else if first.rotation_quat != default.rotation_quat {
                track.present |= 2;
                track.values.extend(serialize(&first.rotation_quat)?);
            }
            channel!(scale, 4);
            channel!(twist_yaw, 8);
            channel!(bend, 16);
            channel!(ik_target_delta, 32);
            channel!(frame_index, 64);
            channel!(easing, 128);
        }
        tracks.push(track);
    }
    serialize(&Clip {
        id: clip.id.clone(),
        duration_ms: clip.duration_ms,
        mode: clip.mode,
        art_tick_hz: clip.art_tick_hz,
        unique_times,
        uses_all_times,
        tracks,
    })
}

pub fn decode(data: &[u8], budget: &mut usize) -> Result<MotionClip3D> {
    let clip: Clip = deserialize(data)?;
    if clip.uses_all_times.len() != clip.tracks.len().div_ceil(8) {
        return Err(bad("invalid clip time flags"));
    }
    let mut tracks = Vec::with_capacity(clip.tracks.len());
    for (index, track) in clip.tracks.into_iter().enumerate() {
        let mut input = Reader(&track.values);
        let dense = clip.uses_all_times[index / 8] & (1 << (index % 8)) != 0;
        let n = if dense {
            clip.unique_times.len()
        } else {
            let count = input.u32()? as usize;
            if count > input.0.len() / 4 {
                return Err(bad("truncated clip timestamps"));
            }
            count
        };
        if track.animated & !track.present != 0 || (n == 0 && track.present != 0) {
            return Err(bad("invalid animation channel flags"));
        }
        charge(budget, n, std::mem::size_of::<BoneKeyframe>())?;
        let mut keys = vec![BoneKeyframe::default(); n];
        for (i, k) in keys.iter_mut().enumerate() {
            let idx = if dense { i } else { input.u32()? as usize };
            k.t = *clip
                .unique_times
                .get(idx)
                .ok_or_else(|| bad("invalid clip timestamp index"))?;
        }
        macro_rules! channel {
            ($field:ident,$flag:expr) => {
                if track.present & $flag != 0 {
                    let animated = track.animated & $flag != 0;
                    for i in 0..n {
                        keys[i].$field = if i == 0 || animated {
                            bincode::deserialize_from(&mut input.0)
                                .map_err(|e| bad(&e.to_string()))?
                        } else {
                            keys[0].$field
                        };
                    }
                }
            };
        }
        channel!(translation, 1);
        if track.animated & 2 != 0 {
            let mut prev = [0.; 4];
            for k in &mut keys {
                let code = input.u32()?;
                let mut q = if code == RAW {
                    deserialize(input.take(16)?)?
                } else {
                    unpack(code)?
                };
                // A unit sample may also take the precision escape. Keep it in
                // the same hemisphere but preserve malformed raw values verbatim.
                if dot(q, prev) < 0. && (code != RAW || (dot(q, q).sqrt() - 1.).abs() <= 1e-3) {
                    q = q.map(|v| -v);
                }
                k.rotation_quat = q;
                prev = q;
            }
        } else {
            channel!(rotation_quat, 2);
        }
        channel!(scale, 4);
        channel!(twist_yaw, 8);
        channel!(bend, 16);
        channel!(ik_target_delta, 32);
        channel!(frame_index, 64);
        channel!(easing, 128);
        input.finish()?;
        tracks.push(BoneTrack {
            bone_id: track.bone_id,
            keyframes: keys,
        });
    }
    Ok(MotionClip3D {
        id: clip.id,
        duration_ms: clip.duration_ms,
        mode: clip.mode,
        art_tick_hz: clip.art_tick_hz,
        tracks,
    })
}

// Signed 10-bit SNORM never emits -512. Reserve it as a raw escape.
const RAW: u32 = 512;
const SCALE: f32 = 511.0 / FRAC_1_SQRT_2;

fn dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}

fn write_rotation(out: &mut Vec<u8>, q: [f32; 4], rotations: Rotations) {
    let len = dot(q, q).sqrt();
    if (len - 1.).abs() <= 1e-3 {
        let largest = (0..4)
            .max_by(|&a, &b| q[a].abs().total_cmp(&q[b].abs()))
            .unwrap();
        let unit = q.map(|v| v * q[largest].signum() / len);
        let mut code = largest as u32;
        for (i, v) in unit.into_iter().enumerate() {
            if i != largest {
                let quantized = (v * SCALE).round() as i32;
                code = (code << 10) | (quantized as u32 & 1023);
            }
        }
        // Component rounding can exceed the angular bound near four equal components.
        // Bound the chord (2 sin(angle/4)) before accepting the 32-bit representation.
        if let Ok(decoded) = unpack(code) {
            let fits = match rotations {
                Rotations::Compact => {
                    let diff = std::array::from_fn(|k| unit[k] - decoded[k]);
                    dot(diff, diff) < 9.98e-7
                }
                Rotations::Exact => decoded == q || decoded == q.map(|v| -v),
            };
            if fits {
                out.extend(code.to_le_bytes());
                return;
            }
        }
    }
    out.extend(RAW.to_le_bytes());
    for v in q {
        out.extend(v.to_le_bytes());
    }
}

fn unpack(mut code: u32) -> Result<[f32; 4]> {
    let largest = (code >> 30) as usize;
    let mut q = [0.; 4];
    for i in (0..4).rev() {
        if i != largest {
            let signed = ((code << 22) as i32) >> 22;
            if signed == -512 {
                return Err(bad("invalid rotation component"));
            }
            q[i] = signed as f32 / SCALE;
            code >>= 10;
        }
    }
    let sq = 1. - dot(q, q);
    if sq < 0. {
        return Err(bad("invalid smallest-three rotation"));
    }
    q[largest] = sq.sqrt();
    Ok(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_tracks_fold_defaults_and_constants_without_time_indices() {
        let mut keys: Vec<_> = (0..64)
            .map(|i| BoneKeyframe {
                t: i as f32 / 64.,
                ..Default::default()
            })
            .collect();
        let mut tracks = vec![BoneTrack {
            bone_id: "identity".into(),
            keyframes: keys.clone(),
        }];
        for k in &mut keys {
            k.translation = [1., 2., 3.];
        }
        tracks.push(BoneTrack {
            bone_id: "constant".into(),
            keyframes: keys.clone(),
        });
        for k in &mut keys {
            k.rotation_quat = [0., k.t.sin(), 0., k.t.cos()];
        }
        tracks.push(BoneTrack {
            bone_id: "animated".into(),
            keyframes: keys,
        });
        let src = MotionClip3D {
            id: "fold".into(),
            duration_ms: 1000,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks,
        };
        let wire: Clip = deserialize(&encode(&src, Rotations::Compact).unwrap()).unwrap();
        assert_eq!(wire.uses_all_times, [7]);
        assert_eq!(wire.unique_times.len(), 64);
        assert_eq!(wire.tracks[0].present, 0);
        assert!(wire.tracks[0].values.is_empty());
        assert_eq!(wire.tracks[1].values.len(), 12);
        assert_eq!(wire.tracks[2].animated, 2);
        assert_eq!(wire.tracks[2].values.len(), 12 + 4 * 64);
    }
}
