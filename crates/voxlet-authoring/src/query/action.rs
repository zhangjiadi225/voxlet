//! A motion pattern carries joint intent across proportions. Frame numbers,
//! painted pixels and instance IDs are local to their source.
mod mapping;
mod poses;
use crate::guard::{Check, Policy};
use glam::Vec3;
pub use mapping::{AxisAdaptation, ChannelMapping, MappingConflict, TransferOptions};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Document, JointTrack, Product, Representation, Selector};
use voxlet_sim::packet::HostPacket;

pub const PATTERN_VERSION_V1: u32 = 1;
pub const PATTERN_VERSION_V2: u32 = 2;

fn default_pattern_v1() -> u32 {
    PATTERN_VERSION_V1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamPatternTrack {
    pub unit: String,
    pub range: [f32; 2],
    pub keys: Vec<(u32, f32)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    #[serde(default = "default_pattern_v1")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<String>,
    pub beats_ms: Vec<u32>,
    #[serde(default)]
    pub looped: bool,
    pub tracks: BTreeMap<String, Channel>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub param_tracks: BTreeMap<String, ParamPatternTrack>,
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
    pub track: Option<JointTrack>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub local_tracks: BTreeMap<String, JointTrack>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub pixel_views: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_length: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<String>,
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
        let has_independent = !action.tracks.is_empty()
            || !action.representation_tracks.is_empty()
            || !action.param_tracks.is_empty();
        if !action.morph_tracks.is_empty() || !action.appearance_tracks.is_empty() {
            return Err(
                "local morph and appearance tracks require explicit target bindings".into(),
            );
        }
        let poses = poses::read(doc, name)?;
        let mut ids: BTreeSet<&String> = action
            .angles_deg
            .keys()
            .chain(action.tracks.keys())
            .chain(poses.keys())
            .collect();
        for local in action.representation_tracks.values() {
            ids.extend(local.keys());
        }
        if ids.is_empty() {
            return Err("no joint or named pixel tracks to transfer".into());
        }
        let mut tracks = BTreeMap::new();
        for &id in &ids {
            let angles = action.angles_deg.get(id);
            let independent = action.tracks.get(id);
            let local_tracks: BTreeMap<_, _> = action
                .representation_tracks
                .iter()
                .filter_map(|(rep, map)| map.get(id).map(|track| (rep.clone(), track.clone())))
                .collect();
            let pixel_views = local_tracks
                .keys()
                .filter(|rep| matches!(doc.representations[*rep], Representation::Pixels(_)))
                .cloned()
                .collect();
            let part = doc
                .parts
                .get(id)
                .ok_or_else(|| format!("{name}: unknown part {id}"))?;
            let selector = Selector {
                role: Some(part.role.clone()),
                side: part.side.clone(),
                ..Selector::default()
            };
            let track_axis = if angles.is_some()
                || matches!(independent, Some(JointTrack::Angle { .. }))
                || local_tracks
                    .values()
                    .any(|t| matches!(t, JointTrack::Angle { .. }))
            {
                axis(doc, id)?.map(|a| a.to_array())
            } else {
                None
            };
            tracks.insert(
                id.clone(),
                Channel {
                    selector,
                    parent_role: part.parent.as_ref().map(|p| doc.parts[p].role.clone()),
                    parent_track: part.parent.clone().filter(|p| ids.contains(p)),
                    axis: track_axis,
                    angles_deg: angles.cloned(),
                    track: independent.cloned(),
                    local_tracks,
                    pixel_views,
                    reference_length: None,
                    units: None,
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
            schema_version: if has_independent {
                PATTERN_VERSION_V2
            } else {
                PATTERN_VERSION_V1
            },
            source_entity_id: Some(doc.entity_id.clone()),
            source_revision: Some(doc.revision()?),
            contacts,
            beats_ms: action.beats_ms.clone(),
            looped: action.looped,
            tracks,
            param_tracks: action
                .param_tracks
                .iter()
                .map(|(id, keys)| {
                    let spec = &doc.params[id];
                    (
                        id.clone(),
                        ParamPatternTrack {
                            unit: spec.unit.clone(),
                            range: [spec.min, spec.max],
                            keys: keys.iter().map(|k| (k.ms, k.value)).collect(),
                        },
                    )
                })
                .collect(),
        })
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
    upgrade: bool,
    options: Option<&TransferOptions>,
    policy: &Policy,
    fetch: impl Fn(&str) -> Result<Option<(String, P)>, String>,
) -> Result<Value, String> {
    if let Some(template) = pattern {
        let defaults = TransferOptions::default();
        let result = mapping::propose_with_options(
            template,
            doc,
            name,
            options.unwrap_or(&defaults),
            upgrade,
        );
        return Ok(result.unwrap_or_else(
            |reason| json!({"status":"blocked","can_confirm":false,"reason":reason}),
        ));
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
