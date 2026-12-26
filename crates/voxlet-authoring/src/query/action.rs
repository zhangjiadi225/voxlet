//! A motion pattern carries joint intent across proportions. Frame numbers,
//! painted pixels and instance IDs are local to their source.
use crate::guard::Mutation;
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
    pub angles_deg: Vec<f32>,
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
    fn read(doc: &Document, name: &str) -> Result<Self, String> {
        let action = doc.actions.get(name).ok_or("missing source action")?;
        for (rep, source) in &doc.representations {
            if let Representation::Pixels(art) = source {
                for layer in &art.layers {
                    if layer.keys.get(name).is_some_and(|keys| {
                        keys.iter()
                            .any(|k| k.frame != 0 || k.hidden || k.shift != [0.; 2])
                    }) {
                        return Err(format!(
                            "{rep}/{}: remap the local pixel keys explicitly",
                            layer.part
                        ));
                    }
                }
            }
        }
        if action.angles_deg.is_empty() {
            return Err("no joint tracks to transfer".into());
        }
        let mut tracks = BTreeMap::new();
        for (id, angles) in &action.angles_deg {
            let part = &doc.parts[id];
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
                    parent_track: part
                        .parent
                        .clone()
                        .filter(|p| action.angles_deg.contains_key(p)),
                    axis: axis(doc, id)?.map(|a| a.to_array()),
                    angles_deg: angles.clone(),
                },
            );
        }
        Ok(Self {
            beats_ms: action.beats_ms.clone(),
            looped: action.looped,
            tracks,
        })
    }

    fn propose(&self, doc: &Document, name: &str) -> Result<Value, String> {
        if doc.actions.contains_key(name) {
            return Err(format!("{name}: action already exists"));
        }
        let mut binding = BTreeMap::new();
        let mut assigned = BTreeSet::new();
        for (key, channel) in &self.tracks {
            if channel.angles_deg.len() != self.beats_ms.len() {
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
            binding.insert(key, part);
        }
        let mut ops = vec![];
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
            if let (Some(reference), Some(current)) = (channel.axis, axis(doc, id)?) {
                if Vec3::from(reference)
                    .try_normalize()
                    .is_none_or(|a| a.dot(current) < 0.9999)
                {
                    return Err(format!("{key}/{id}: incompatible hinge axis"));
                }
            }
            ops.push(Edit {
                part: id.into(),
                change: Change::Animate {
                    action: name.into(),
                    beats_ms: self.beats_ms.clone(),
                    looped: self.looped,
                    angles_deg: Some(channel.angles_deg.clone()),
                    keys: None,
                },
            });
        }
        let rep = doc
            .representations
            .keys()
            .next()
            .ok_or("missing representation")?
            .clone();
        // Each target representation compiles against its own pivots, hinge
        // axes and lengths. Only a trial can establish the actual excursion.
        let candidate = doc.edited(&rep, &ops)?;
        Ok(
            json!({"status":"can_generate","binding":binding,"changes":[Mutation{rep,ops}],
            "candidate_revision":candidate.revision()?,"requires_playback_check":true}),
        )
    }
}

/// List authored tracks and the nearest shared hinge for each action.
/// Per-layer shifts and visibility live on their own representation.
pub(super) fn parts(doc: &Document, selected: &[&str]) -> Result<Value, String> {
    let mut direct = BTreeMap::<&str, BTreeSet<&str>>::new();
    let mut pivots = BTreeMap::<&str, BTreeMap<&str, &str>>::new();
    for (name, clip) in &doc.actions {
        for id in clip.angles_deg.keys() {
            direct.entry(id).or_default().insert(name);
            pivots.entry(id).or_default().insert(name, id);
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
        if selected.contains(id) {
            parts.insert(
                id.into(),
                json!({"source":part,"driven_by":direct.remove(id).unwrap_or_default(),
                "inherited_pivots":inherited}),
            );
        }
        inherited.extend(pivots.remove(id).unwrap_or_default());
        pivots.insert(id, inherited);
    }
    Ok(Value::Object(parts))
}

pub(super) fn inspect(
    doc: &Document,
    name: &str,
    pattern: Option<&Pattern>,
    fetch: impl Fn(&str) -> Result<Option<(String, Product)>, String>,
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
    let mut answer = json!({"action":name,"representations":reps});
    match Pattern::read(doc, name) {
        Ok(recipe) => answer["pattern"] = json!(recipe),
        Err(e) => answer["transfer_blocked"] = json!(e),
    }
    Ok(answer)
}
