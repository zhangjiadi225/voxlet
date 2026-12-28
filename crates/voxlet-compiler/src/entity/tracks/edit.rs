use super::{AngleKey, Document, JointTrack, PoseKey, Quat, Representation, TrsKey};
use crate::entity::Change;
use voxlet_format::VoxletLimits;

impl Document {
    pub(in crate::entity) fn edit_track(
        &mut self,
        rep: &str,
        part: &str,
        change: &Change,
    ) -> Result<(), String> {
        let (id, local, ms, value, insert) = match change {
            Change::InsertKey { action, local, key } => {
                (action, *local, key.ms(), Some(*key), true)
            }
            Change::UpdateKey { action, local, key } => {
                (action, *local, key.ms(), Some(*key), false)
            }
            Change::RemoveKey { action, local, ms } => (action, *local, *ms, None, false),
            _ => unreachable!(),
        };
        let context = |s: &str| format!("{id}/{rep}/{part} at {ms} ms: {s}");
        let clip = self
            .actions
            .get_mut(id)
            .ok_or_else(|| context("missing action"))?;
        let duration = clip.duration_ms();
        if ms > duration || (value.is_none() && (ms == 0 || ms == duration)) {
            return Err(context("time outside action or required endpoint"));
        }
        let trs = matches!(value, Some(PoseKey::Trs(_)));
        if trs
            && (!local
                || matches!(&self.representations[rep], Representation::Pixels(art) if art.live.is_none()))
        {
            return Err(context(
                "TRS requires local=true on a surface or live layers",
            ));
        }
        if !local
            && clip
                .representation_tracks
                .values()
                .any(|m| m.contains_key(part))
        {
            return Err(context("target already has local tracks"));
        }

        // Promote the one existing column only. A local override splits the shared
        // track explicitly so the other representations retain their old motion.
        if let Some(angles) = clip.angles_deg.remove(part) {
            if angles.len() != clip.beats_ms.len() {
                return Err(context("incomplete source column"));
            }
            // Independent tracks insert a signed midpoint near a half turn.
            // A local edit cannot introduce that key on an unselected surface.
            if local
                && angles
                    .windows(2)
                    .any(|p| super::needs_midpoint(p[1] - p[0]))
                && self
                    .representations
                    .iter()
                    .any(|(name, view)| name != rep && matches!(view, Representation::Surface(_)))
            {
                return Err(context(
                    "a half turn would change another surface; convert the shared angle track first",
                ));
            }
            let keys = clip
                .beats_ms
                .iter()
                .zip(angles)
                .map(|(&ms, deg)| AngleKey {
                    ms,
                    deg,
                    ease: None,
                })
                .collect();
            clip.tracks.insert(part.into(), JointTrack::Angle { keys });
        }
        let looped = clip.looped;
        let tracks = if local {
            if let Some(shared) = clip.tracks.remove(part) {
                let copies = self
                    .representations
                    .len()
                    .saturating_mul(shared.times().count());
                if copies > VoxletLimits::default().max_uncompressed_bytes / 128 {
                    return Err(context("local conversion exceeds motion budget"));
                }
                for name in self.representations.keys() {
                    clip.representation_tracks
                        .entry(name.clone())
                        .or_default()
                        .insert(part.to_owned(), shared.clone());
                }
            }
            clip.representation_tracks.entry(rep.into()).or_default()
        } else {
            &mut clip.tracks
        };
        let track = match tracks.entry(part.to_owned()) {
            std::collections::btree_map::Entry::Occupied(entry) => {
                if insert && entry.get().times().any(|t| t == ms) {
                    return Err(context("key already exists"));
                }
                entry.into_mut()
            }
            std::collections::btree_map::Entry::Vacant(entry) => {
                if !insert {
                    return Err(context("no track to update or remove"));
                }
                let new = if trs {
                    JointTrack::Trs {
                        keys: [0, duration].map(TrsKey::rest).to_vec(),
                    }
                } else {
                    JointTrack::Angle {
                        keys: vec![
                            AngleKey {
                                ms: 0,
                                deg: 0.,
                                ease: None,
                            },
                            AngleKey {
                                ms: duration,
                                deg: 0.,
                                ease: None,
                            },
                        ],
                    }
                };
                entry.insert(new)
            }
        };
        if let JointTrack::Angle { keys } = track {
            if trs {
                // Preserve all unedited hinges when a local transform key
                // promotes this channel. Canvas motion rotates about +Z.
                let axis = match &self.representations[rep] {
                    Representation::Pixels(_) => glam::Vec3::Z,
                    Representation::Surface(model) => model
                        .nodes
                        .get(part)
                        .ok_or_else(|| context("missing node"))?
                        .axis()
                        .map_err(|s| context(&s))?,
                };
                *track = JointTrack::Trs {
                    keys: keys
                        .iter()
                        .map(|k| TrsKey {
                            rotation_quat: Quat::from_axis_angle(axis, k.deg.to_radians())
                                .to_array(),
                            ease: k.ease,
                            ..TrsKey::rest(k.ms)
                        })
                        .collect(),
                };
            }
        }
        let peer = looped && (ms == 0 || ms == duration);
        match track {
            JointTrack::Angle { keys } => {
                let existing = keys.binary_search_by_key(&ms, |k| k.ms);
                let next = match value {
                    Some(PoseKey::Angle(k)) => Some(k),
                    None => None,
                    _ => return Err(context("expected hinge angle")),
                };
                if peer {
                    let i = existing.map_err(|_| context("missing endpoint"))?;
                    let last = keys.len() - 1;
                    let delta = next.ok_or_else(|| context("required endpoint"))?.deg - keys[i].deg;
                    keys[last - i].deg += delta;
                }
                replace(keys, existing, next, insert).map_err(context)?;
            }
            JointTrack::Trs { keys } => {
                let existing = keys.binary_search_by_key(&ms, |k| k.ms);
                let next = match value {
                    Some(PoseKey::Trs(k)) => Some(k),
                    None => None,
                    _ => return Err(context("expected a complete TRS key")),
                };
                if peer {
                    let i = existing.map_err(|_| context("missing endpoint"))?;
                    let last = keys.len() - 1;
                    keys[last - i] = TrsKey {
                        ms: duration - ms,
                        ease: keys[last - i].ease,
                        path: keys[last - i].path,
                        ..next.ok_or_else(|| context("required endpoint"))?
                    };
                }
                replace(keys, existing, next, insert).map_err(context)?;
            }
        }
        Ok(())
    }
}

impl TrsKey {
    fn rest(ms: u32) -> Self {
        Self {
            ms,
            translation: [0.; 3],
            rotation_quat: Quat::IDENTITY.to_array(),
            scale: [1.; 3],
            ease: None,
            path: None,
        }
    }
}

fn replace<T>(
    keys: &mut Vec<T>,
    index: Result<usize, usize>,
    key: Option<T>,
    insert: bool,
) -> Result<(), &'static str> {
    match (index, key) {
        (Ok(i), Some(k)) => keys[i] = k,
        (Ok(i), None) => {
            keys.remove(i);
        }
        (Err(i), Some(k)) if insert => keys.insert(i, k),
        _ => return Err("missing key, use insert_key first"),
    }
    Ok(())
}
