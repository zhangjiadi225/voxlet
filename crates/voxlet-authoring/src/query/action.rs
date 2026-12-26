//! A motion pattern carries joint intent across proportions. Frame numbers,
//! painted pixels and instance IDs are local to their source.
mod poses;
use crate::guard::{Check, Mutation, Policy, Rule};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Change, Document, Edit, Product, Representation, Selector};
use voxlet_sim::packet::HostPacket;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub beats_ms: Vec<u32>,
    #[serde(default)]
    pub looped: bool,
    pub tracks: BTreeMap<String, Channel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contacts: Vec<Contact>,
}

/// Keep dimensionless contact intent. Distances, absolute rays and camera
/// coordinates must be supplied for the target's own dimensions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub first: Selector,
    pub second: Selector,
    pub beat: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub selector: Selector,
    #[serde(default)]
    pub parent_role: Option<String>,
    #[serde(default)]
    pub parent_track: Option<String>,
    #[serde(default)]
    pub axis: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angles_deg: Option<Vec<f32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poses: Option<Vec<String>>,
}

fn axis(doc: &Document, joint: &str) -> Result<Option<Vec3>, String> {
    let mut found: Option<Vec3> = None;
    for (key, rep) in &doc.representations {
        if let Representation::Surface(model) = rep {
            let node = model
                .nodes
                .get(joint)
                .ok_or_else(|| format!("{key}/{joint}: missing node"))?;
            let direction = node.axis().map_err(|e| format!("{key}/{joint}: {e}"))?;
            if found.is_some_and(|a| a.dot(direction) < 0.9999) {
                return Err(format!("{joint}: different axes across representations"));
            }
            found = Some(direction);
        }
    }
    Ok(found)
}

impl Pattern {
    fn read(doc: &Document, name: &str, policy: &Policy) -> Result<Self, String> {
        let action = doc.actions.get(name).ok_or("missing source action")?;
        if !action.tracks.is_empty() || !action.representation_tracks.is_empty() {
            return Err("the beat-based pattern cannot transfer independent joint tracks".into());
        }
        let poses = poses::read(doc, name)?;
        let ids: BTreeSet<_> = action.angles_deg.keys().chain(poses.keys()).collect();
        if ids.is_empty() {
            return Err("no joint or named pixel tracks to transfer".into());
        }
        let mut tracks = BTreeMap::new();
        for &id in &ids {
            let angles = action.angles_deg.get(id);
            let part = doc
                .parts
                .get(id)
                .ok_or_else(|| format!("{name}: unknown part {id}"))?;
            let selector = Selector {
                role: Some(part.role.clone()),
                side: part.side.clone(),
                ..Selector::default()
            };
            tracks.insert(
                id.clone(),
                Channel {
                    selector,
                    parent_role: part.parent.as_ref().map(|p| doc.parts[p].role.clone()),
                    parent_track: part.parent.clone().filter(|p| ids.contains(p)),
                    axis: if angles.is_some() {
                        axis(doc, id)?.map(|a| a.to_array())
                    } else {
                        None
                    },
                    angles_deg: angles.cloned(),
                    poses: poses.get(id).cloned(),
                },
            );
        }
        let selector = |part: &str| -> Result<Selector, String> {
            let p = doc.parts.get(part).ok_or("missing contact part")?;
            Ok(Selector {
                role: Some(p.role.clone()),
                side: p.side.clone(),
                ..Default::default()
            })
        };
        let mut contacts = vec![];
        for r in policy.rules.values() {
            if let Check::PixelContact {
                action,
                beat,
                first,
                second,
            } = &r.test
            {
                if action == name {
                    contacts.push(Contact {
                        first: selector(first)?,
                        second: selector(second)?,
                        beat: *beat,
                    });
                }
            }
        }
        Ok(Self {
            contacts,
            beats_ms: action.beats_ms.clone(),
            looped: action.looped,
            tracks,
        })
    }

    fn propose(&self, doc: &Document, name: &str) -> Result<Value, String> {
        if doc.actions.contains_key(name) {
            return Err(format!("{name}: action already exists"));
        }
        if self.tracks.is_empty() {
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
        if has_surface && self.tracks.values().all(|c| c.angles_deg.is_none()) {
            return Err("pixel poses alone cannot drive the target surface".into());
        }
        let mut binding = BTreeMap::new();
        let mut assigned = BTreeSet::new();
        let mut pixel_only_parts = BTreeSet::new();
        for (key, channel) in &self.tracks {
            if channel.angles_deg.is_none() && channel.poses.is_none() {
                return Err(format!("{key}: empty track"));
            }
            if let Some(poses) = &channel.poses {
                if !has_pixels {
                    return Err(format!("{key}: no target layer for pixel poses"));
                }
                if poses.len() != self.beats_ms.len() {
                    return Err(format!("{key}: expected one pose per beat"));
                }
            }
            if channel
                .angles_deg
                .as_ref()
                .is_some_and(|v| v.len() != self.beats_ms.len())
            {
                return Err(format!("{key}: expected one angle per beat"));
            }
            if channel.selector.role.is_none() && channel.selector.id.is_none() {
                return Err(format!("{key}: specify the target role or part ID"));
            }
            let part = doc
                .unique_part(&channel.selector)
                .map_err(|e| format!("{key}: {e}"))?;
            if !assigned.insert(part) {
                return Err(format!("{key}: multiple channels claim {part}"));
            }
            if channel.angles_deg.is_none() {
                pixel_only_parts.insert(part);
            }
            binding.insert(key, part);
        }
        for (key, channel) in &self.tracks {
            let id = binding[key];
            let parent = doc.parts[id].parent.as_deref();
            if let Some(role) = &channel.parent_role {
                if parent.is_none_or(|p| doc.parts[p].role != *role) {
                    return Err(format!("{key}/{id}: expected parent role {role}"));
                }
            }
            if let Some(parent_key) = &channel.parent_track {
                let expected = binding
                    .get(parent_key)
                    .ok_or_else(|| format!("{key}: missing parent track {parent_key}"))?;
                if parent != Some(*expected) {
                    return Err(format!("{key}/{id}: expected parent {expected}"));
                }
            }
            if let Some(reference) = channel.axis {
                let Some(current) = axis(doc, id)? else {
                    continue;
                };
                if Vec3::from(reference)
                    .try_normalize()
                    .is_none_or(|a| a.dot(current) < 0.9999)
                {
                    return Err(format!("{key}/{id}: incompatible hinge axis"));
                }
            }
        }
        // Angles are shared. Resolve named drawings separately in every target
        // representation. The exported mutations are replayed in this order.
        let mut changes = Vec::new();
        let mut candidate = doc.clone();
        for (index, (rep, source)) in doc.representations.iter().enumerate() {
            let mut ops = vec![];
            for (key, channel) in &self.tracks {
                let id = binding[key];
                let angles_deg = if index == 0 {
                    channel.angles_deg.clone()
                } else {
                    None
                };
                let keys = match (source, &channel.poses) {
                    (Representation::Pixels(art), Some(names)) => {
                        Some(poses::resolve(art, rep, id, names)?)
                    }
                    _ => None,
                };
                if angles_deg.is_none() && keys.is_none() {
                    continue;
                }
                ops.push(Edit {
                    part: id.into(),
                    change: Change::Animate {
                        action: name.into(),
                        beats_ms: self.beats_ms.clone(),
                        looped: self.looped,
                        angles_deg,
                        keys,
                    },
                });
            }
            if !ops.is_empty() {
                candidate = candidate.edited(rep, &ops)?;
                changes.push(Mutation {
                    rep: rep.clone(),
                    ops,
                });
            }
        }
        let mut add_goals = Policy::default();
        for (index, contact) in self.contacts.iter().enumerate() {
            if !has_pixels || contact.beat >= self.beats_ms.len() {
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
        Ok(
            json!({"status":"can_generate","add_goals":add_goals,"binding":binding,"changes":changes,
            "pixel_only_parts":pixel_only_parts,
            "candidate_revision":candidate.revision()?,"requires_playback_check":true,
        "goal_scope":crate::guard::track_scope(doc,&changes).into_iter().flat_map(|((rep,action),parts)|
                    parts.into_keys().map(move |part|json!({"action":action,"part":part,"rep":rep}))).collect::<Vec<_>>()}),
        )
    }
}

/// List authored tracks and the nearest shared hinge for each action.
/// Per-layer shifts and visibility live on their own representation.
pub(super) fn parts(doc: &Document, selected: &[&str]) -> Result<Value, String> {
    type Drivers<'a> = BTreeMap<&'a str, &'a str>;
    let mut direct = BTreeMap::<&str, BTreeSet<&str>>::new();
    let mut pivots = BTreeMap::<&str, Drivers<'_>>::new();
    let mut local = BTreeMap::<&str, BTreeMap<&str, Drivers<'_>>>::new();
    for (name, clip) in &doc.actions {
        for id in clip.angles_deg.keys().chain(clip.tracks.keys()) {
            direct.entry(id).or_default().insert(name);
            pivots.entry(id).or_default().insert(name, id);
        }
        for (rep, tracks) in &clip.representation_tracks {
            for id in tracks.keys() {
                direct.entry(id).or_default().insert(name);
                local
                    .entry(id)
                    .or_default()
                    .entry(rep)
                    .or_default()
                    .insert(name, id);
            }
        }
    }
    for rep in doc.representations.values() {
        if let Representation::Pixels(art) = rep {
            for layer in &art.layers {
                direct
                    .entry(&layer.part)
                    .or_default()
                    .extend(layer.keys.keys().map(String::as_str));
            }
        }
    }
    let selected: BTreeSet<_> = selected.iter().copied().collect();
    let mut parts = serde_json::Map::new();
    for id in doc.part_order()? {
        let part = &doc.parts[id];
        let mut inherited = part
            .parent
            .as_deref()
            .and_then(|p| pivots.get(p))
            .cloned()
            .unwrap_or_default();
        let mut drivers = part
            .parent
            .as_deref()
            .and_then(|p| local.get(p))
            .cloned()
            .unwrap_or_default();
        for (rep, tracks) in local.remove(id).unwrap_or_default() {
            drivers.entry(rep).or_default().extend(tracks);
        }
        if selected.contains(id) {
            let mut info = json!({"source":part,"driven_by":direct.remove(id).unwrap_or_default(),
                "inherited_pivots":inherited});
            if !drivers.is_empty() {
                info["representation_drivers"] = json!(drivers);
            }
            parts.insert(id.into(), info);
        }
        if !drivers.is_empty() {
            local.insert(id, drivers);
        }
        inherited.extend(pivots.remove(id).unwrap_or_default());
        pivots.insert(id, inherited);
    }
    Ok(Value::Object(parts))
}

pub(super) fn inspect<P: std::borrow::Borrow<Product>>(
    doc: &Document,
    name: &str,
    pattern: Option<&Pattern>,
    policy: &Policy,
    fetch: impl Fn(&str) -> Result<Option<(String, P)>, String>,
) -> Result<Value, String> {
    if let Some(template) = pattern {
        return Ok(template
            .propose(doc, name)
            .unwrap_or_else(|reason| json!({"status":"blocked","reason":reason})));
    }
    let mut reps = BTreeMap::new();
    for key in doc.representations.keys() {
        let Some((artifact, product)) = fetch(key)? else {
            reps.insert(key, json!({"status":"unbuilt"}));
            continue;
        };
        let product = product.borrow();
        let actor = product
            .bundle
            .actors
            .first()
            .ok_or("missing preview actor")?;
        let rig = product
            .bundle
            .rigs
            .iter()
            .find(|r| r.id == actor.rig_id)
            .ok_or("missing preview rig")?;
        let Some(clip) = rig.clips.iter().find(|c| c.id == name) else {
            reps.insert(key, json!({"status":"missing_clip","artifact":artifact}));
            continue;
        };
        let play = HostPacket::PlayActorClip {
            actor_id: actor.id.clone(),
            clip_id: clip.id.clone(),
        };
        reps.insert(
            key,
            json!({"status":"playable","rig_id":rig.id,"artifact":artifact,
            "play":play,"duration_ms":clip.duration_ms,"mode":clip.mode}),
        );
    }
    let scoped: BTreeMap<_, _> = policy
        .rules
        .iter()
        .filter(|(_, r)| r.test.action() == name)
        .collect();
    let mut answer = json!({"action":name,"representations":reps,"source_goals":scoped});
    if let Some(action) = doc.actions.get(name) {
        if !action.tracks.is_empty() || !action.representation_tracks.is_empty() {
            answer["source"] = json!(action);
        }
    }
    match Pattern::read(doc, name, policy) {
        Ok(recipe) => answer["pattern"] = json!(recipe),
        Err(e) => answer["transfer_blocked"] = json!(e),
    }
    Ok(answer)
}
