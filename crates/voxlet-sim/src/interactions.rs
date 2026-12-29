//! Solve only the participants before the regular draw pass. We use the
//! same skeleton evaluator for probes and draws, including layers, pose
//! drivers and host previews. Only event delivery remembers previous contacts.
use super::ResolvedParamValue;
use glam::{Mat4, Vec3};
use std::collections::{HashMap, HashSet};
use voxlet_format::interactions::{Binding, BoundPoint, Drive, Interactions};

impl super::VoxletSimulation {
    /// Extend a set of changed poses to the actors that read those poses.
    /// Bindings are already in evaluation order, including contact responses
    /// that become the source of another constraint in the same frame.
    pub fn include_interaction_dependents(&self, actor: String, changed: &mut HashSet<String>) {
        if !self.actor_lookup.contains_key(&actor) || !changed.insert(actor) {
            return;
        }
        for binding in &self.interaction_plan {
            let actor = &self.bundle.actors[binding.actor].id;
            if changed.contains(actor) {
                continue;
            }
            let reads = |point: BoundPoint| changed.contains(&self.bundle.actors[point.actor].id);
            if binding.follow.is_some_and(|(source, _)| reads(source))
                || binding
                    .contacts
                    .iter()
                    .any(|c| reads(c.source) || reads(c.target))
            {
                changed.insert(actor.clone());
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Probe {
    pub root: Mat4,
    pub bones: Vec<Mat4>,
    pub params: Vec<ResolvedParamValue>,
    shift: Vec3,
}

impl Probe {
    fn point(&self, p: BoundPoint) -> Vec3 {
        let frame = p.bone.map_or(self.root, |i| self.bones[i]);
        frame.transform_point3(p.offset.into()) + self.shift
    }
}

#[derive(Default)]
pub(super) struct Effect<'a> {
    pub shift: Vec3,
    pub action: Option<(&'a str, f64)>,
    pub params: HashMap<String, f32>,
}

#[derive(Default)]
pub(super) struct Frame<'a> {
    actors: HashMap<usize, Solved<'a>>,
}

struct Solved<'a> {
    effect: Effect<'a>,
    points: Vec<Vec3>,
    params: Vec<ResolvedParamValue>,
}

/// Probe both sides before drawing any actor. A contact can switch clips
/// and change attachment points. Measure the response once for downstream
/// consumers without feeding the recipient's reaction back into its sensor.
pub(super) fn passes(
    plan: &[Binding],
    count: usize,
) -> impl Iterator<Item = (usize, Option<(&Binding, bool)>)> {
    plan.iter()
        .flat_map(|node| {
            std::iter::once((node.actor, Some((node, false))))
                .chain((!node.contacts.is_empty()).then_some((node.actor, Some((node, true)))))
        })
        .chain((0..count).map(|i| (i, None)))
}

impl<'a> Frame<'a> {
    pub fn effect(&self, actor: usize) -> Option<&Effect<'a>> {
        self.actors.get(&actor).map(|a| &a.effect)
    }

    pub fn params(&self, actor: usize) -> Option<&[ResolvedParamValue]> {
        self.actors.get(&actor).map(|a| a.params.as_slice())
    }

    pub fn measure(
        &mut self,
        links: &'a Interactions,
        node: &Binding,
        after: bool,
        mut pose: Probe,
        clock_ms: f64,
        observe: &mut dyn FnMut(usize, bool),
    ) {
        let mut effect = self
            .actors
            .remove(&node.actor)
            .map(|a| a.effect)
            .unwrap_or_default();
        if let Some((source, target)) = node.follow {
            let delta = self.actors[&source.actor].points[source.slot] - pose.point(target);
            if delta.is_finite() {
                pose.shift = delta;
                effect.shift += delta;
            }
        }
        if !after {
            let point = |p: BoundPoint| {
                if p.actor == node.actor {
                    pose.point(p)
                } else {
                    self.actors[&p.actor].points[p.slot]
                }
            };
            for binding in &node.contacts {
                let contact = &links.contacts[binding.index];
                let gap = point(binding.source).distance(point(binding.target)) - contact.radius;
                observe(binding.index, gap <= 0.);
                let value = if gap <= 0. {
                    1.
                } else if contact.falloff > 0. && gap.is_finite() {
                    (1. - gap / contact.falloff).max(0.)
                } else {
                    0.
                };
                let response = &contact.response;
                if let Some(param) = &response.param {
                    effect.params.insert(param.clone(), value);
                }
                if let (Some(action), Some(duration)) = (&response.action, binding.duration_ms) {
                    effect.action = match response.drive {
                        Drive::Clock if gap <= 0. => Some((action.as_str(), clock_ms)),
                        Drive::Proximity if value > 0. => {
                            Some((action.as_str(), f64::from(value) * f64::from(duration)))
                        }
                        _ => None,
                    };
                }
            }
        }
        // A large rig can have thousands of bones. Keep only the anchor
        // positions requested by downstream links, never a pose per actor.
        let points = if !after && !node.contacts.is_empty() {
            Vec::new()
        } else {
            node.outputs.iter().map(|&p| pose.point(p)).collect()
        };
        self.actors.insert(
            node.actor,
            Solved {
                effect,
                points,
                params: pose.params,
            },
        );
    }
}
