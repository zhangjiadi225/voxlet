//! Independent joint times. Drawing beats and their indices are never edited here.
mod curve;
mod edit;
pub use curve::{MotionPath, Preset as TimingPreset, TimingCurve};

use super::{Action, Document, Representation};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

// The v6 codec bounds each compressed unit quaternion's chord error to
// < 0.001. Two rounded endpoints can flip the slerp hemisphere when their
// dot product is within 0.002 of zero. Keep a small floating-point margin.
const HALF_TURN_DOT: f32 = 0.0021;

pub(crate) fn needs_midpoint(delta_deg: f32) -> bool {
    // cos(179.75° / 2) > HALF_TURN_DOT. Larger arcs need a signed midpoint.
    delta_deg.abs() >= 179.75
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AngleKey {
    pub ms: u32,
    pub deg: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<TimingCurve>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrsKey {
    pub ms: u32,
    pub translation: [f32; 3],
    pub rotation_quat: [f32; 4],
    pub scale: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ease: Option<TimingCurve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<MotionPath>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PoseKey {
    Angle(AngleKey),
    Trs(TrsKey),
}

impl PoseKey {
    pub fn ms(&self) -> u32 {
        match self {
            Self::Angle(key) => key.ms,
            Self::Trs(key) => key.ms,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum JointTrack {
    Angle { keys: Vec<AngleKey> },
    Trs { keys: Vec<TrsKey> },
}

impl JointTrack {
    pub fn times(&self) -> impl Iterator<Item = u32> + '_ {
        let (angles, poses): (&[AngleKey], &[TrsKey]) = match self {
            Self::Angle { keys } => (keys, &[]),
            Self::Trs { keys } => (&[], keys),
        };
        angles
            .iter()
            .map(|k| k.ms)
            .chain(poses.iter().map(|k| k.ms))
    }

    /// Endpoint-inclusive, unwrapped interpolation. Playback owns loop wrapping.
    pub fn angle_at(&self, ms: u32) -> Option<f32> {
        let Self::Angle { keys } = self else {
            return None;
        };
        let i = keys.partition_point(|k| k.ms < ms);
        let Some(right) = keys.get(i) else {
            return keys.last().map(|k| k.deg);
        };
        if i == 0 || right.ms == ms {
            return Some(right.deg);
        }
        let left = &keys[i - 1];
        let u = f64::from(ms - left.ms) / f64::from(right.ms - left.ms);
        let u = right.ease.map_or(u, |curve| f64::from(curve.at(u as f32)));
        Some((f64::from(left.deg) + f64::from(right.deg - left.deg) * u) as f32)
    }
}

impl Action {
    pub fn track(&self, rep: &str, part: &str) -> Option<&JointTrack> {
        self.representation_tracks
            .get(rep)
            .and_then(|m| m.get(part))
            .or_else(|| self.tracks.get(part))
    }

    pub fn angle_at(&self, rep: &str, part: &str, ms: u32) -> Option<f32> {
        if let Some(track) = self.track(rep, part) {
            return track.angle_at(ms);
        }
        let values = self.angles_deg.get(part)?;
        let i = self.beats_ms.partition_point(|&time| time < ms);
        let Some(&next) = self.beats_ms.get(i) else {
            return values.last().copied();
        };
        let right = *values.get(i)?;
        if i == 0 || next == ms {
            return Some(right);
        }
        let start = self.beats_ms[i - 1];
        let u = f64::from(ms - start) / f64::from(next - start);
        Some((f64::from(values[i - 1]) + f64::from(right - values[i - 1]) * u) as f32)
    }

    pub fn has_motion(&self, rep: &str, part: &str) -> bool {
        self.angles_deg.contains_key(part)
            || self.track(rep, part).is_some()
            || self.motion_links.get(rep).is_some_and(|links| {
                links.iter().any(
                    |link| matches!(link, super::MotionLink::Follow {target, ..} if target == part),
                )
            })
    }

    pub(super) fn has_independent_track(&self, part: &str) -> bool {
        self.tracks.contains_key(part)
            || self
                .representation_tracks
                .values()
                .any(|m| m.contains_key(part))
    }

    pub(crate) fn independent<'a>(
        &'a self,
        rep: &str,
    ) -> impl Iterator<Item = (&'a String, &'a JointTrack)> {
        self.tracks
            .iter()
            .chain(self.representation_tracks.get(rep).into_iter().flatten())
    }

    // Use precisely the same angle samples as the pixel pose cache. A key between
    // beats must not change the pack version if it changes no rendered inputs.
    pub(super) fn effective(&self, rep: &str, pixels: bool) -> Self {
        let mut projected = Self {
            beats_ms: self.beats_ms.clone(),
            looped: self.looped,
            angles_deg: self.angles_deg.clone(),
            ..Self::default()
        };
        for (part, track) in self.independent(rep) {
            // Alignment permits reuse of another surface's pre-split legacy
            // column only if it compiles to the exact same list of keyframes.
            let same_column = matches!(track, JointTrack::Angle { keys }
                if keys.iter().all(|k| k.ease.is_none()) && keys.iter().map(|k| k.ms).eq(self.beats_ms.iter().copied())
                && keys.windows(2).all(|pair| !needs_midpoint(pair[0].deg - pair[1].deg)));
            if pixels || same_column {
                let angles = (0..self.beats_ms.len())
                    .map(|beat| self.angle(rep, part, beat))
                    .collect();
                projected.angles_deg.insert(part.clone(), angles);
            } else {
                projected.tracks.insert(part.clone(), track.clone());
            }
        }
        if let Some(links) = self.motion_links.get(rep) {
            projected.motion_links.insert(rep.to_owned(), links.clone());
        }
        projected
    }
}

impl Document {
    pub(super) fn validate_tracks(&self, id: &str, action: &Action) -> Result<usize, String> {
        // Very long clips can collapse distinct integer times even across
        // different joints or the shared drawing clock.
        let duration = action.duration_ms();
        if duration > 1 << 24 {
            let mut instants = std::collections::BTreeMap::new();
            let mut check = |part: &str, ms: u32| {
                let t = normalized(ms, duration).to_bits();
                match instants.insert(t, ms) {
                    Some(old) if ms != old => Err(format!(
                        "{id}/{part}: indistinguishable times {old} and {ms} ms"
                    )),
                    _ => Ok(()),
                }
            };
            for &ms in &action.beats_ms {
                check("beats_ms", ms)?;
            }
            for (part, track) in action
                .tracks
                .iter()
                .chain(action.representation_tracks.values().flatten())
            {
                for ms in track.times() {
                    check(part, ms)?;
                }
            }
        }
        let mut count = 0usize;
        for (part, track) in &action.tracks {
            if !matches!(track, JointTrack::Angle { .. }) {
                return Err(format!(
                    "{id}/{part}: TRS requires a surface representation"
                ));
            }
            for (rep, view) in &self.representations {
                if let Representation::Surface(model) = view {
                    model
                        .nodes
                        .get(part)
                        .ok_or_else(|| format!("{id}/{rep}/{part}: missing node"))?
                        .axis()
                        .map_err(|s| format!("{id}/{rep}/{part}: {s}"))?;
                }
            }
            count = count.saturating_add(
                self.check_track(action, part, track, None)
                    .map_err(|s| format!("{id}/{part}: {s}"))?,
            );
        }
        for (rep, tracks) in &action.representation_tracks {
            let view = self
                .representations
                .get(rep)
                .ok_or_else(|| format!("{id}: unknown representation {rep}"))?;
            if tracks.is_empty() {
                return Err(format!("{id}/{rep}: empty track group"));
            }
            for (part, track) in tracks {
                if action.tracks.contains_key(part) {
                    return Err(format!(
                        "{id}/{rep}/{part}: overlapping shared and local tracks"
                    ));
                }
                count = count.saturating_add(
                    self.check_track(action, part, track, Some(view))
                        .map_err(|s| format!("{id}/{rep}/{part}: {s}"))?,
                );
            }
        }
        Ok(count)
    }

    fn check_track(
        &self,
        action: &Action,
        part: &str,
        track: &JointTrack,
        view: Option<&Representation>,
    ) -> Result<usize, String> {
        let joint = self.parts.get(part).ok_or("unknown joint")?;
        if action.angles_deg.contains_key(part) {
            return Err("duplicate angle source".into());
        }
        let duration = action.duration_ms();
        let mut previous = None;
        let mut count = 0;
        for ms in track.times() {
            let t = normalized(ms, duration);
            if ms > duration || previous.map_or(ms != 0, |p| t <= p) {
                return Err(format!(
                    "{ms} ms: invalid, duplicate or indistinguishable key time"
                ));
            }
            count += 1;
            previous = Some(t);
        }
        if count < 2 || track.times().last() != Some(duration) {
            return Err(format!("expected endpoints at 0 and {duration} ms"));
        }
        let node = match view {
            Some(Representation::Surface(model)) => {
                Some(model.nodes.get(part).ok_or("missing joint node")?)
            }
            _ => None,
        };
        match track {
            JointTrack::Angle { keys } => {
                if let Some(n) = node {
                    n.axis()?;
                }
                for key in keys {
                    if !key.deg.is_finite()
                        || joint
                            .limits_deg
                            .is_some_and(|[lo, hi]| !(lo..=hi).contains(&key.deg))
                    {
                        return Err(format!(
                            "{} ms: invalid or out-of-limit hinge angle",
                            key.ms
                        ));
                    }
                }
                for pair in keys.windows(2) {
                    let delta = (pair[1].deg - pair[0].deg).abs();
                    if delta > 180. {
                        return Err(format!(
                            "{} ms: subdivide rotations over 180 degrees",
                            pair[1].ms
                        ));
                    }
                    if needs_midpoint(delta) {
                        count += 1;
                        let left = normalized(pair[0].ms, duration);
                        let right = normalized(pair[1].ms, duration);
                        let mid = (left + right) * 0.5;
                        if mid <= left || mid >= right {
                            return Err(format!(
                                "{} ms: cannot disambiguate half turn",
                                pair[1].ms
                            ));
                        }
                    }
                }
                let delta = keys[keys.len() - 1].deg - keys[0].deg;
                if action.looped
                    && (!delta.is_finite() || (delta - 360. * (delta / 360.).round()).abs() > 1e-3)
                {
                    return Err("loop endpoints must agree up to whole turns".into());
                }
            }
            JointTrack::Trs { keys } => {
                let live = matches!(view, Some(Representation::Pixels(art)) if art.live.is_some());
                if node.is_none() && !live {
                    return Err("TRS requires a surface representation or live layers".into());
                }
                let hinge = joint
                    .limits_deg
                    .map(|bounds| {
                        node.map_or(Ok(Vec3::Z), |n| n.axis())
                            .map(|axis| (bounds, axis))
                    })
                    .transpose()?;
                let mut prev_rotation: Option<Quat> = None;
                let mut prev_angle: Option<f32> = None;
                for k in keys {
                    let q = Quat::from_array(k.rotation_quat);
                    let scale = Vec3::from(k.scale);
                    if live
                        && (k.translation[2] != 0.
                            || q.x != 0.
                            || q.y != 0.
                            || scale.z != 1.
                            || k.path
                                .is_some_and(|p| p.controls.iter().any(|point| point[2] != 0.)))
                    {
                        return Err(format!(
                            "{} ms: live layers require XY translation/scale and Z rotation",
                            k.ms
                        ));
                    }
                    if !q.is_finite()
                        || (q.length_squared() - 1.).abs() > 1e-4
                        || !scale.is_finite()
                        || scale.min_element() <= 0.
                        || !Vec3::from(k.translation).is_finite()
                    {
                        return Err(format!("{} ms: expected finite translation, unit quaternion and positive scale", k.ms));
                    }
                    if prev_rotation.is_some_and(|p| p.dot(q).abs() < HALF_TURN_DOT) {
                        return Err(format!(
                            "{} ms: insert an intermediate orientation for a half turn",
                            k.ms
                        ));
                    }
                    prev_rotation = Some(q);
                    if let Some(([lo, hi], axis)) = hinge {
                        let q = if q.w < 0. { -q } else { q };
                        let v = Vec3::new(q.x, q.y, q.z);
                        let a = 2. * v.dot(axis).atan2(q.w).to_degrees();
                        if v.cross(axis).length() > 1e-5
                            || a < lo - 1e-4
                            || a > hi + 1e-4
                            || prev_angle.is_some_and(|prev| (a - prev).abs() >= 180.)
                        {
                            return Err(format!(
                                "{} ms: rotation cannot satisfy hinge limits",
                                k.ms
                            ));
                        }
                        prev_angle = Some(a);
                    }
                }
                let (a, b) = (keys[0], keys[keys.len() - 1]);
                if action.looped
                    && (a.translation != b.translation
                        || a.scale != b.scale
                        || Quat::from_array(a.rotation_quat)
                            .normalize()
                            .dot(Quat::from_array(b.rotation_quat).normalize())
                            .abs()
                            < 1. - 1e-6)
                {
                    return Err("loop transforms must close".into());
                }
            }
        }
        if let Some(baked) = track.baked()? {
            // Generated poses must pass the same limits, loop and hinge checks as direct keys.
            return self.check_track(action, part, &baked, view);
        }
        Ok(count)
    }
}

pub(crate) fn normalized(ms: u32, duration: u32) -> f32 {
    (f64::from(ms) / f64::from(duration)) as f32
}
