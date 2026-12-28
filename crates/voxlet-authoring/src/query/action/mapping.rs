//! Structured motion-template mapping preview, conflict reporting, and upgrade diffing (G2/G3).
use super::{axis, poses, Pattern, PATTERN_VERSION_V1, PATTERN_VERSION_V2};
use crate::guard::{Check, Mutation, Policy, Rule};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{
    ActionProvenance, AngleKey, Change, Compilation, Document, Edit, JointTrack, Lock, ParamKey,
    Representation, TrsKey,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TransferOptions {
    /// Optional explicit subset of donor channel names to transfer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_channels: Option<BTreeSet<String>>,
    /// Explicit target reference lengths keyed by target part ID for TRS translation scaling.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub target_reference_lengths: BTreeMap<String, f32>,
    /// Explicit target length units (must match donor channel units before scaling translations).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_units: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisAdaptation {
    Unchanged,
    NegatedOppositeAxis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MappingConflict {
    NoMatch {
        channel: String,
        reason: String,
    },
    AmbiguousCandidates {
        channel: String,
        candidates: Vec<String>,
    },
    DuplicateClaim {
        channel: String,
        part: String,
    },
    ParentRoleMismatch {
        channel: String,
        part: String,
        expected_role: String,
    },
    ParentChainMismatch {
        channel: String,
        part: String,
        expected_parent: String,
    },
    IncompatibleAxis {
        channel: String,
        part: String,
    },
    LimitExceeded {
        channel: String,
        part: String,
        time_ms: u32,
        angle_deg: f32,
        limits: [f32; 2],
    },
    MissingPose {
        rep: String,
        part: String,
        pose: String,
        beat: usize,
    },
    UnscaledTranslation {
        channel: String,
        part: String,
        reason: String,
    },
    LockedPart {
        channel: String,
        part: String,
    },
    UnsupportedChannel {
        channel: String,
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelMapping {
    pub donor_channel: String,
    pub target_part: String,
    pub axis_adaptation: AxisAdaptation,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation_scale: Option<f32>,
}

impl MappingConflict {
    fn message(&self) -> String {
        match self {
            Self::AmbiguousCandidates {
                channel,
                candidates,
            } => format!("{channel}: ambiguous selection: {}", candidates.join(", ")),
            Self::LockedPart { part, .. } => format!("{part}: motion locked"),
            Self::LimitExceeded { part, time_ms, .. } => {
                format!("{part}: limit violation at beat or key {time_ms} ms")
            }
            Self::IncompatibleAxis { part, .. } => format!("{part}: incompatible axis"),
            Self::MissingPose {
                rep,
                part,
                pose,
                beat,
            } => format!("{rep}/{part}: missing pose {pose} at beat {beat}"),
            Self::UnsupportedChannel { channel, reason }
            | Self::NoMatch { channel, reason }
            | Self::UnscaledTranslation {
                channel, reason, ..
            } => format!("{channel}: {reason}"),
            Self::DuplicateClaim { part, .. } => format!("{part}: duplicate target"),
            Self::ParentRoleMismatch { part, .. } | Self::ParentChainMismatch { part, .. } => {
                format!("{part}: incompatible parent chain")
            }
        }
    }
}

fn flip_track(track: &JointTrack) -> JointTrack {
    match track {
        JointTrack::Angle { keys } => JointTrack::Angle {
            keys: keys
                .iter()
                .map(|k| AngleKey { deg: -k.deg, ..*k })
                .collect(),
        },
        JointTrack::Trs { keys } => JointTrack::Trs { keys: keys.clone() },
    }
}

fn scale_track_translation(track: &JointTrack, factor: f32) -> JointTrack {
    match track {
        JointTrack::Angle { keys } => JointTrack::Angle { keys: keys.clone() },
        JointTrack::Trs { keys } => JointTrack::Trs {
            keys: keys
                .iter()
                .map(|k| TrsKey {
                    translation: k.translation.map(|v| v * factor),
                    path: k.path.map(|mut path| {
                        path.controls = path.controls.map(|p| p.map(|v| v * factor));
                        path
                    }),
                    ..*k
                })
                .collect(),
        },
    }
}

fn has_nonzero_translation(track: &JointTrack) -> bool {
    match track {
        JointTrack::Angle { .. } => false,
        JointTrack::Trs { keys } => keys
            .iter()
            .any(|k| k.path.is_some() || k.translation.iter().any(|v| v.abs() > 1e-6)),
    }
}

/// Produce a structured transfer preview with explicit conflicts, axis flips,
/// scaling ratios, and skipped channels. `can_confirm` is false whenever any
/// ambiguity or unresolved conflict remains.
pub(super) fn propose_with_options(
    pattern: &Pattern,
    doc: &Document,
    name: &str,
    options: &TransferOptions,
    upgrade: bool,
) -> Result<Value, String> {
    if !matches!(
        pattern.schema_version,
        PATTERN_VERSION_V1 | PATTERN_VERSION_V2
    ) {
        return Err("unsupported motion template version".into());
    }
    if pattern.schema_version == PATTERN_VERSION_V1
        && (!pattern.param_tracks.is_empty()
            || pattern
                .tracks
                .values()
                .any(|c| c.track.is_some() || !c.local_tracks.is_empty()))
    {
        return Err("independent tracks require template version 2".into());
    }
    let previous = if upgrade {
        let old = doc
            .action_provenance
            .get(name)
            .ok_or("no confirmed transfer to upgrade")?;
        if old.source_entity_id != pattern.source_entity_id {
            return Err("template source changed; explicit rebinding required".into());
        }
        Some(old)
    } else {
        None
    };
    if !upgrade && doc.actions.contains_key(name) {
        return Err(format!("{name}: action already exists"));
    }
    if pattern.tracks.is_empty() {
        return Err("empty motion pattern".into());
    }
    let has_pixels = doc
        .representations
        .values()
        .any(|r| matches!(r, Representation::Pixels(_)));
    let has_surface = doc
        .representations
        .values()
        .any(|r| matches!(r, Representation::Surface(_)));

    let mut binding = BTreeMap::<String, String>::new();
    let mut assigned = BTreeSet::<String>::new();
    let mut pixel_only_parts = BTreeSet::<String>::new();
    let mut skipped = Vec::<Value>::new();
    let mut conflicts = Vec::<MappingConflict>::new();
    let mut mappings = Vec::<ChannelMapping>::new();
    let mut axis_flips = Vec::<String>::new();

    for (key, channel) in &pattern.tracks {
        if let Some(selected) = &options.selected_channels {
            if !selected.contains(key) {
                skipped.push(json!({"channel": key, "reason": "not selected"}));
                continue;
            }
        }
        if channel.angles_deg.is_none()
            && channel.track.is_none()
            && channel.local_tracks.is_empty()
            && channel.poses.is_none()
        {
            conflicts.push(MappingConflict::UnsupportedChannel {
                channel: key.clone(),
                reason: "empty track".into(),
            });
            continue;
        }
        if let Some(poses) = &channel.poses {
            if !has_pixels {
                conflicts.push(MappingConflict::UnsupportedChannel {
                    channel: key.clone(),
                    reason: "no target pixel layer".into(),
                });
                continue;
            }
            if poses.len() != pattern.beats_ms.len() {
                conflicts.push(MappingConflict::UnsupportedChannel {
                    channel: key.clone(),
                    reason: "expected one pose per beat".into(),
                });
                continue;
            }
        }
        if channel
            .angles_deg
            .as_ref()
            .is_some_and(|v| v.len() != pattern.beats_ms.len())
        {
            conflicts.push(MappingConflict::UnsupportedChannel {
                channel: key.clone(),
                reason: "expected one angle per beat".into(),
            });
            continue;
        }
        if channel.selector.role.is_none() && channel.selector.id.is_none() {
            conflicts.push(MappingConflict::NoMatch {
                channel: key.clone(),
                reason: "specify target role or part ID".into(),
            });
            continue;
        }
        let matches = doc.select(&channel.selector)?;
        let part = match matches.as_slice() {
            [single] => (*single).to_owned(),
            [] => {
                conflicts.push(MappingConflict::NoMatch {
                    channel: key.clone(),
                    reason: "selection matched no parts".into(),
                });
                continue;
            }
            many => {
                conflicts.push(MappingConflict::AmbiguousCandidates {
                    channel: key.clone(),
                    candidates: many.iter().map(|s| (*s).to_owned()).collect(),
                });
                continue;
            }
        };
        if !assigned.insert(part.clone()) {
            conflicts.push(MappingConflict::DuplicateClaim {
                channel: key.clone(),
                part,
            });
            continue;
        }
        if doc.parts[&part].locked.contains(&Lock::Motion) {
            conflicts.push(MappingConflict::LockedPart {
                channel: key.clone(),
                part,
            });
            continue;
        }
        if channel.angles_deg.is_none()
            && channel.track.is_none()
            && channel.local_tracks.is_empty()
        {
            pixel_only_parts.insert(part.clone());
        }
        binding.insert(key.clone(), part);
    }

    // Validate parent relationships, local axes (supporting opposite-axis sign flip),
    // translation scaling, and target joint limits.
    let mut adapted_angles = BTreeMap::<String, Vec<f32>>::new();
    let mut adapted_tracks = BTreeMap::<(String, String), JointTrack>::new();
    let mut translation_scales = BTreeMap::new();
    let mut param_tracks = BTreeMap::new();

    for (key, channel) in &pattern.tracks {
        let Some(id) = binding.get(key) else {
            continue;
        };
        let parent = doc.parts[id].parent.as_deref();
        if let Some(role) = &channel.parent_role {
            if parent.is_none_or(|p| doc.parts[p].role != *role) {
                conflicts.push(MappingConflict::ParentRoleMismatch {
                    channel: key.clone(),
                    part: id.clone(),
                    expected_role: role.clone(),
                });
            }
        }
        if let Some(parent_key) = &channel.parent_track {
            if let Some(expected) = binding.get(parent_key) {
                if parent != Some(expected.as_str()) {
                    conflicts.push(MappingConflict::ParentChainMismatch {
                        channel: key.clone(),
                        part: id.clone(),
                        expected_parent: expected.clone(),
                    });
                }
            } else {
                conflicts.push(MappingConflict::ParentChainMismatch {
                    channel: key.clone(),
                    part: id.clone(),
                    expected_parent: parent_key.clone(),
                });
            }
        }

        let mut adaptation = AxisAdaptation::Unchanged;
        if let Some(reference) = channel.axis {
            if let Some(current) = axis(doc, id)? {
                let norm = Vec3::from(reference).try_normalize();
                match norm {
                    Some(a) if a.dot(current) >= 0.9999 => {
                        adaptation = AxisAdaptation::Unchanged;
                    }
                    Some(a) if a.dot(current) <= -0.9999 => {
                        adaptation = AxisAdaptation::NegatedOppositeAxis;
                        axis_flips.push(id.clone());
                    }
                    _ => {
                        conflicts.push(MappingConflict::IncompatibleAxis {
                            channel: key.clone(),
                            part: id.clone(),
                        });
                    }
                }
            }
        }

        let mut scale_ratio = None;
        if let Some(angles) = &channel.angles_deg {
            let values: Vec<f32> = if adaptation == AxisAdaptation::NegatedOppositeAxis {
                angles.iter().map(|a| -*a).collect()
            } else {
                angles.clone()
            };
            if let Some([lo, hi]) = doc.parts[id].limits_deg {
                for (beat, &deg) in values.iter().enumerate() {
                    if deg < lo || deg > hi {
                        conflicts.push(MappingConflict::LimitExceeded {
                            channel: key.clone(),
                            part: id.clone(),
                            time_ms: pattern.beats_ms[beat],
                            angle_deg: deg,
                            limits: [lo, hi],
                        });
                    }
                }
            }
            adapted_angles.insert(key.clone(), values);
        }
        if !channel.local_tracks.is_empty()
            && (channel.track.is_some() || channel.angles_deg.is_some())
        {
            return Err(format!("{key}: conflicting local and shared channels"));
        }
        for (source_view, track) in channel
            .track
            .iter()
            .map(|t| (None, t))
            .chain(channel.local_tracks.iter().map(|(r, t)| (Some(r), t)))
        {
            let target_view = if source_view.is_some() || matches!(track, JointTrack::Trs { .. }) {
                let pixels = source_view.is_some_and(|r| channel.pixel_views.contains(r));
                let choices: Vec<_> = doc
                    .representations
                    .iter()
                    .filter(|(_, view)| matches!(view, Representation::Pixels(_)) == pixels)
                    .map(|(rep, _)| rep)
                    .collect();
                let view =
                    source_view
                        .filter(|r| choices.contains(r))
                        .or(match choices.as_slice() {
                            [single] => Some(*single),
                            _ => None,
                        });
                let Some(view) = view else {
                    conflicts.push(MappingConflict::UnsupportedChannel {
                        channel: key.clone(),
                        reason: "missing or ambiguous target representation for local track".into(),
                    });
                    continue;
                };
                view.clone()
            } else {
                String::new()
            };
            let mut next = if adaptation == AxisAdaptation::NegatedOppositeAxis {
                flip_track(track)
            } else {
                track.clone()
            };
            if has_nonzero_translation(&next) {
                match (
                    channel.reference_length,
                    channel.units.as_deref(),
                    options.target_reference_lengths.get(id).copied(),
                    options.target_units.as_deref(),
                ) {
                    (Some(src_len), Some(src_u), Some(dst_len), Some(dst_u))
                        if src_len > 0.0
                            && dst_len > 0.0
                            && !src_u.trim().is_empty()
                            && src_u == dst_u =>
                    {
                        let factor = dst_len / src_len;
                        scale_ratio = Some(factor);
                        translation_scales.insert(id.clone(), factor);
                        next = scale_track_translation(&next, factor);
                    }
                    _ => {
                        conflicts.push(MappingConflict::UnscaledTranslation {
                            channel: key.clone(),
                            part: id.clone(),
                            reason: "non-zero TRS translation requires matching units and positive reference lengths".into(),
                        });
                    }
                }
            }
            if let (JointTrack::Angle { keys }, Some([lo, hi])) = (&next, doc.parts[id].limits_deg)
            {
                for k in keys {
                    if k.deg < lo || k.deg > hi {
                        conflicts.push(MappingConflict::LimitExceeded {
                            channel: key.clone(),
                            part: id.clone(),
                            time_ms: k.ms,
                            angle_deg: k.deg,
                            limits: [lo, hi],
                        });
                    }
                }
            }
            if adapted_tracks
                .insert((key.clone(), target_view), next)
                .is_some()
            {
                conflicts.push(MappingConflict::UnsupportedChannel {
                    channel: key.clone(),
                    reason: "multiple local tracks map to one target representation".into(),
                });
            }
        }
        mappings.push(ChannelMapping {
            donor_channel: key.clone(),
            target_part: id.clone(),
            axis_adaptation: adaptation,
            translation_scale: scale_ratio,
        });
    }

    for (param, track) in &pattern.param_tracks {
        if doc.params.get(param).is_some_and(|p| {
            p.allow_action && p.unit == track.unit && [p.min, p.max] == track.range
        }) {
            param_tracks.insert(
                param.clone(),
                track
                    .keys
                    .iter()
                    .map(|&(ms, value)| ParamKey { ms, value })
                    .collect(),
            );
        } else {
            skipped.push(json!({"param":param, "reason":"missing target parameter or incompatible units, range or permissions"}));
        }
    }
    if binding.is_empty() && conflicts.is_empty() {
        return Err("no selected channels".into());
    }
    if has_surface
        && pattern
            .tracks
            .keys()
            .filter(|k| binding.contains_key(*k))
            .all(|k| {
                !adapted_angles.contains_key(k)
                    && !adapted_tracks.keys().any(|(channel, _)| channel == k)
            })
    {
        conflicts.push(MappingConflict::UnsupportedChannel {
            channel: name.into(),
            reason: "pixel poses alone cannot drive the target surface".into(),
        });
    }

    // Check missing pixel poses upfront so conflicts are reported together.
    for (rep, source) in &doc.representations {
        if let Representation::Pixels(art) = source {
            for (key, channel) in &pattern.tracks {
                let Some(id) = binding.get(key) else {
                    continue;
                };
                if let Some(names) = &channel.poses {
                    let layer = art.layers.iter().find(|l| l.part == *id);
                    for (beat, pose) in names.iter().enumerate() {
                        if layer.is_none_or(|l| !l.poses.contains_key(pose)) {
                            conflicts.push(MappingConflict::MissingPose {
                                rep: rep.clone(),
                                part: id.clone(),
                                pose: pose.clone(),
                                beat,
                            });
                        }
                    }
                }
            }
        }
    }

    if !conflicts.is_empty() {
        return Ok(json!({
            "status": "blocked",
            "can_confirm": false,
            "reason": conflicts.iter().map(MappingConflict::message).collect::<Vec<_>>().join("; "),
            "conflicts": conflicts,
            "binding": binding,
            "mappings": mappings,
            "skipped": skipped,
            "pixel_only_parts": pixel_only_parts,
        }));
    }

    if let Some(old) = previous {
        if binding != old.binding {
            return Err("changed mapping requires explicit rebinding".into());
        }
        let mut local = vec![];
        for (channel, part) in &binding {
            let current = doc.transferred_channel_digest(name, part)?;
            if old.channel_digests.get(part) != Some(&current) {
                local.push(json!({"channel":channel, "target_part":part, "reason":"local edits preserved; manual merge required"}));
            }
        }
        if !local.is_empty() {
            return Ok(
                json!({"status":"upgrade_diff_conflict","can_confirm":false,"local_override_conflicts":local,"binding":binding,"mappings":mappings}),
            );
        }
    }
    // Build ordered mutation list (angles/tracks written once, pixel keys per view).
    let mut changes = Vec::new();

    for (index, (rep, source)) in doc.representations.iter().enumerate() {
        let mut ops = Vec::new();
        for (key, channel) in &pattern.tracks {
            let Some(id) = binding.get(key) else {
                continue;
            };
            let angles_deg = if index == 0 {
                adapted_angles.get(key).cloned()
            } else {
                None
            };
            let local_track = adapted_tracks.get(&(key.clone(), rep.clone()));
            let track = local_track
                .or_else(|| {
                    if index == 0 {
                        adapted_tracks.get(&(key.clone(), String::new()))
                    } else {
                        None
                    }
                })
                .cloned();
            let keys = match (source, &channel.poses) {
                (Representation::Pixels(art), Some(names)) => {
                    Some(poses::resolve(art, rep, id, names)?)
                }
                _ => None,
            };
            if angles_deg.is_none() && track.is_none() && keys.is_none() {
                continue;
            }
            ops.push(Edit {
                part: id.clone(),
                change: Change::Animate {
                    action: name.into(),
                    beats_ms: pattern.beats_ms.clone(),
                    looped: pattern.looped,
                    angles_deg,
                    track,
                    local: local_track.is_some(),
                    param_tracks: std::mem::take(&mut param_tracks),
                    replace_digest: previous
                        .and_then(|old| old.channel_digests.get(id))
                        .cloned(),
                    keys,
                },
            });
        }
        if !ops.is_empty() {
            changes.push(Mutation {
                rep: rep.clone(),
                ops,
            });
        }
    }

    let (mut candidate, _) = Compilation::replay(
        doc,
        changes.iter().map(|m| (m.rep.as_str(), m.ops.as_slice())),
    )?;
    let mut updated_channels = Vec::new();
    let mut channel_digests = BTreeMap::new();
    for (key, part) in &binding {
        let digest = candidate.transferred_channel_digest(name, part)?;
        if previous.is_some_and(|old| old.channel_digests.get(part) != Some(&digest)) {
            updated_channels.push(json!({"channel":key,"target_part":part,"new_digest":digest}));
        }
        channel_digests.insert(part.clone(), digest);
    }
    let provenance = ActionProvenance {
        template_id: Some(name.into()),
        template_version: pattern.schema_version,
        source_entity_id: pattern.source_entity_id.clone(),
        source_revision: pattern.source_revision.clone(),
        binding: binding.clone(),
        axis_flips,
        translation_scales,
        channel_digests,
    };
    candidate
        .action_provenance
        .insert(name.into(), provenance.clone());
    changes.last_mut().ok_or("empty transfer")?.ops.push(Edit {
        part: binding.values().next().ok_or("empty binding")?.clone(),
        change: Change::SetActionProvenance {
            action: name.into(),
            provenance,
        },
    });
    if candidate.revision()? == doc.revision()? {
        return Err("template is already current".into());
    }

    let mut add_goals = Policy::default();
    for (index, contact) in pattern.contacts.iter().enumerate() {
        if !has_pixels || contact.beat >= pattern.beats_ms.len() {
            return Err("pixel contact has no target drawing or beat".into());
        }
        let first = doc.unique_part(&contact.first)?;
        let second = doc.unique_part(&contact.second)?;
        if first == second {
            return Err("contact resolves to one part".into());
        }
        for (rep, source) in &doc.representations {
            if matches!(source, Representation::Pixels(_)) {
                add_goals.rules.insert(
                    format!("{name}.contact.{index}.{rep}"),
                    Rule {
                        rep: rep.clone(),
                        test: Check::PixelContact {
                            first: first.into(),
                            second: second.into(),
                            action: name.into(),
                            beat: contact.beat,
                        },
                    },
                );
            }
        }
    }

    Ok(json!({
        "status": if upgrade {"can_upgrade"} else {"can_generate"},
        "updated_channels": updated_channels,
        "can_confirm": true,
        "add_goals": add_goals,
        "binding": binding,
        "mappings": mappings,
        "skipped": skipped,
        "conflicts": [],
        "changes": changes,
        "pixel_only_parts": pixel_only_parts,
        "candidate_revision": candidate.revision()?,
        "requires_playback_check": true,
        "goal_scope": crate::guard::track_scope(doc, &changes)
            .into_iter()
            .flat_map(|((rep, action), parts)| {
                parts
                    .into_keys()
                    .map(move |part| json!({"action": action, "part": part, "rep": rep}))
            })
            .collect::<Vec<_>>(),
    }))
}
