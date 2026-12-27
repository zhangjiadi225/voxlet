//! Resolve explicit view variants before falling back to directional clip or frame conventions.

use voxlet_format::{MotionClip3D, PixelCardAsset, RigTemplate};

use crate::math::wrap_angle;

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

pub(super) fn clip_is_single_frame_hold(clip: Option<&MotionClip3D>) -> bool {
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

pub(super) fn directional_frame(card: &PixelCardAsset, rel: f32, hold: bool) -> u32 {
    if hold && card.id.ends_with("_dir8") && card.frame_count() >= 8 {
        quantize_azimuth_sector(rel, 8)
    } else if hold && card.id.ends_with("_dir4") && card.frame_count() >= 4 {
        quantize_azimuth_sector(rel, 4)
    } else {
        0
    }
}

// Match the original priority order without formatting candidate names per bone.
pub(super) fn directional_clip(rig: &RigTemplate, clip_id: &str, rel: f32) -> Option<usize> {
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
