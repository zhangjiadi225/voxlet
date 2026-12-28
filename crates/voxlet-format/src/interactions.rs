//! Scene-space relationships between already posed actors. Cast-only names
//! for anchors are resolved to part-local offsets before a v6 scene is saved.
use crate::{FormatError, RigParamKind, VoxletLimits, VoxletWorldBundle};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Interactions {
    pub follows: Vec<Follow>,
    pub contacts: Vec<Contact>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorPoint {
    pub actor: String,
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub anchor: Option<String>,
    #[serde(default)]
    pub offset: [f32; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    pub source: ActorPoint,
    pub target: ActorPoint,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    pub source: ActorPoint,
    pub target: ActorPoint,
    pub radius: f32,
    #[serde(default)]
    pub falloff: f32,
    pub response: Response,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub actor: String,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub drive: Drive,
    #[serde(default)]
    pub param: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Drive {
    #[default]
    Clock,
    Proximity,
}

/// Indices are local to one verified roster. Rebind on replacement.
#[derive(Debug, Clone, Copy)]
pub struct BoundPoint {
    pub actor: usize,
    pub bone: Option<usize>,
    /// Index in the source binding’s exported points for cross-actor reads.
    pub slot: usize,
    pub offset: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct BoundContact {
    pub index: usize,
    pub source: BoundPoint,
    pub target: BoundPoint,
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub actor: usize,
    pub follow: Option<(BoundPoint, BoundPoint)>,
    pub contacts: Vec<BoundContact>,
    pub outputs: Vec<BoundPoint>,
}

fn invalid(message: impl std::fmt::Display) -> FormatError {
    FormatError::Codec(format!("environment.interactions: {message}"))
}

impl Interactions {
    pub fn is_empty(&self) -> bool {
        self.follows.is_empty() && self.contacts.is_empty()
    }

    pub fn references(&self, id: &str) -> bool {
        self.follows
            .iter()
            .any(|f| f.source.actor == id || f.target.actor == id)
            || self
                .contacts
                .iter()
                .any(|c| c.source.actor == id || c.target.actor == id || c.response.actor == id)
    }

    /// Drop complete constraints when removing a participating actor.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.follows
            .retain(|f| keep(&f.source.actor) && keep(&f.target.actor));
        self.contacts
            .retain(|c| keep(&c.source.actor) && keep(&c.target.actor) && keep(&c.response.actor));
    }

    pub fn points_mut(&mut self) -> impl Iterator<Item = &mut ActorPoint> {
        self.follows
            .iter_mut()
            .flat_map(|f| [&mut f.source, &mut f.target])
            .chain(
                self.contacts
                    .iter_mut()
                    .flat_map(|c| [&mut c.source, &mut c.target]),
            )
    }

    pub fn plan(
        &self,
        world: &VoxletWorldBundle,
        limits: &VoxletLimits,
    ) -> Result<Vec<Binding>, FormatError> {
        if self.is_empty() {
            return Ok(Vec::new());
        }
        if self.follows.len().saturating_add(self.contacts.len()) > limits.max_actors {
            return Err(FormatError::LimitExceeded(
                "too many scene interactions".into(),
            ));
        }
        let actors: HashMap<_, _> = world
            .actors
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.as_str(), i))
            .collect();
        let rigs: HashMap<_, _> = world.rigs.iter().map(|r| (r.id.as_str(), r)).collect();
        if actors.len() != world.actors.len() || rigs.len() != world.rigs.len() {
            return Err(invalid("ambiguous actor or rig ID"));
        }
        let actor = |id: &str| {
            let i = actors
                .get(id)
                .copied()
                .filter(|_| !id.trim().is_empty() && id != "*")
                .ok_or_else(|| invalid(format!("unknown actor '{id}'")))?;
            let rig = rigs
                .get(world.actors[i].rig_id.as_str())
                .ok_or_else(|| invalid(format!("missing rig for '{id}'")))?;
            Ok::<_, FormatError>((i, *rig))
        };
        let point = |p: &ActorPoint| {
            let (actor, rig) = actor(&p.actor)?;
            if p.anchor.is_some() || !p.offset.iter().all(|v| v.is_finite()) {
                return Err(invalid(format!(
                    "unresolved anchor or invalid offset on '{}'",
                    p.actor
                )));
            }
            let bone = p
                .part
                .as_ref()
                .map(|name| {
                    rig.bones
                        .iter()
                        .position(|b| b.id == *name)
                        .ok_or_else(|| invalid(format!("unknown part '{}.{name}'", p.actor)))
                })
                .transpose()?;
            Ok(BoundPoint {
                actor,
                bone,
                offset: p.offset,
                slot: 0,
            })
        };
        let mut graph = Graph::default();
        for f in &self.follows {
            let (a, b) = (point(&f.source)?, point(&f.target)?);
            let a = graph.depend(a, b.actor);
            if a.actor == b.actor || graph.binding(b.actor).follow.replace((a, b)).is_some() {
                return Err(invalid(format!(
                    "self or multiple follow on '{}'",
                    f.target.actor
                )));
            }
        }
        let mut params = HashSet::new();
        let mut clips = HashSet::new();
        for (index, c) in self.contacts.iter().enumerate() {
            let (source, target) = (point(&c.source)?, point(&c.target)?);
            let r = &c.response;
            let (owner, rig) = actor(&r.actor)?;
            if source.actor == target.actor
                || c.radius <= 0.
                || c.falloff < 0.
                || !(c.radius + c.falloff).is_finite()
            {
                return Err(invalid(format!("contact {index} needs distinct actors, positive radius and nonnegative falloff")));
            }
            if r.action.is_none() && (r.param.is_none() || r.drive != Drive::Clock) {
                return Err(invalid(format!(
                    "contact {index} needs a parameter or an action to drive"
                )));
            }
            let duration_ms = r
                .action
                .as_ref()
                .map(|id| {
                    if !clips.insert(owner) {
                        return Err(invalid(format!(
                            "multiple action writers for '{}'",
                            r.actor
                        )));
                    }
                    rig.clips
                        .iter()
                        .find(|clip| clip.id == *id && clip.duration_ms > 0)
                        .map(|clip| clip.duration_ms)
                        .ok_or_else(|| invalid(format!("unknown action '{}.{id}'", r.actor)))
                })
                .transpose()?;
            if let Some(id) = &r.param {
                let valid = rig.extensions.as_ref().is_some_and(|e| {
                    e.params.iter().any(|p| {
                        p.id == *id
                            && p.kind == RigParamKind::Scalar
                            && p.allow_action
                            && p.min <= 0.
                            && p.max >= 1.
                    })
                });
                if !valid || !params.insert((owner, id)) {
                    return Err(invalid(format!("expected one writer and an action-writable scalar '{}.{id}' covering [0, 1]",r.actor)));
                }
            }
            // The recipient measures its own unreacted pose. All other
            // endpoints use their fully resolved poses from this snapshot.
            let source = graph.depend(source, owner);
            let target = graph.depend(target, owner);
            let contacts = &mut graph.binding(owner).contacts;
            if contacts.len() >= limits.max_drivers_per_rig {
                return Err(FormatError::LimitExceeded(format!(
                    "too many contacts for '{}'",
                    r.actor
                )));
            }
            contacts.push(BoundContact {
                index,
                source,
                target,
                duration_ms,
            });
        }
        graph.sorted()
    }
}

#[derive(Default)]
struct Graph {
    nodes: BTreeMap<usize, Binding>,
    outgoing: BTreeMap<usize, BTreeSet<usize>>,
    pending: BTreeMap<usize, usize>,
}

impl Graph {
    fn binding(&mut self, actor: usize) -> &mut Binding {
        self.nodes.entry(actor).or_insert_with(|| Binding {
            actor,
            follow: None,
            contacts: vec![],
            outputs: vec![],
        })
    }
    fn depend(&mut self, mut point: BoundPoint, owner: usize) -> BoundPoint {
        if point.actor != owner {
            let outputs = &mut self.binding(point.actor).outputs;
            point.slot = outputs.len();
            outputs.push(point);
            if self.outgoing.entry(point.actor).or_default().insert(owner) {
                *self.pending.entry(owner).or_default() += 1;
            }
        }
        point
    }
    fn sorted(mut self) -> Result<Vec<Binding>, FormatError> {
        let mut order: Vec<_> = self
            .nodes
            .keys()
            .filter(|i| !self.pending.contains_key(i))
            .copied()
            .collect();
        let mut sorted = Vec::with_capacity(self.nodes.len());
        while let Some(i) = order.pop() {
            sorted.push(self.nodes.remove(&i).unwrap());
            for child in self.outgoing.get(&i).into_iter().flatten() {
                let count = self.pending.get_mut(child).unwrap();
                *count -= 1;
                if *count == 0 {
                    order.push(*child);
                }
            }
        }
        if !self.nodes.is_empty() {
            return Err(invalid("cycle between follow and contact dependencies"));
        }
        Ok(sorted)
    }
}

// The core environment layout stays fixed. Binary interactions have their
// own capability-gated v6 scene chunk.
pub(crate) mod wire {
    use super::*;
    pub fn serialize<S: serde::Serializer>(value: &Interactions, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            value.serialize(s)
        } else {
            s.serialize_unit()
        }
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Interactions, D::Error> {
        if d.is_human_readable() {
            Interactions::deserialize(d)
        } else {
            <()>::deserialize(d)?;
            Ok(Interactions::default())
        }
    }
}
