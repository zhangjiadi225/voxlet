//! Resolve action-local point constraints into ordinary surface tracks. All
//! dependency and contact state exists only while compiling the source clip.
mod bake;
mod locks;
mod trace;

use super::{Action, Document, DriverTargetSpec, JointTrack, Representation};
use crate::pipelines::surface::SurfaceModel;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use trace::Trace;
use voxlet_format::RigParamKind;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkPoint {
    pub part: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    #[serde(default)]
    pub offset: [f32; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MotionLink {
    Follow {
        source: LinkPoint,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_anchor: Option<String>,
    },
    Contact {
        source: LinkPoint,
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_anchor: Option<String>,
        radius: f32,
        #[serde(default)]
        falloff: f32,
        param: String,
    },
    Trace {
        source: LinkPoint,
        target: String,
        path: Vec<[f32; 3]>,
        radius: f32,
        param: String,
    },
}

struct Plan<'a> {
    joints: Vec<Joint<'a>>,
    order: Vec<usize>,
    probes: Vec<Probe<'a>>,
}

struct Joint<'a> {
    name: &'a str,
    parent: Option<usize>,
    rest: Vec3,
    follow: Option<(Point, Vec3)>,
}

#[derive(Clone, Copy)]
struct Point {
    bone: usize,
    local: Vec3,
}

struct Probe<'a> {
    source: Point,
    target: usize,
    radius: f32,
    param: &'a str,
    sensor: Sensor,
}

enum Sensor {
    Distance { center: Vec3, falloff: f32 },
    Path(Trace),
}

impl MotionLink {
    fn ends(&self) -> (&LinkPoint, &str) {
        match self {
            Self::Follow { source, target, .. }
            | Self::Contact { source, target, .. }
            | Self::Trace { source, target, .. } => (source, target),
        }
    }
}

fn anchor(model: &SurfaceModel, part: &str, name: Option<&str>) -> Result<Vec3, String> {
    let Some(name) = name else {
        return Ok(Vec3::ZERO);
    };
    model.nodes[part]
        .anchors
        .get(name)
        .copied()
        .map(Vec3::from)
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("{part}: unknown or invalid anchor {name}"))
}

impl Action {
    pub(super) fn validate_links(&self, doc: &Document, id: &str) -> Result<usize, String> {
        let mut work = 0usize;
        for (rep, links) in &self.motion_links {
            let plan = Plan::build(doc, self, rep, links)
                .map_err(|e| format!("{id}/{rep}/motion_links: {e}"))?;
            // Charge the shared motion budget for every sampled transform and
            // sensor, before allocating a single output track.
            let steps = (self.duration_ms() as usize).saturating_add(1);
            work = work.saturating_add(steps.saturating_mul(plan.joints.len() + plan.probes.len()));
        }
        Ok(work)
    }
}

impl<'a> Plan<'a> {
    fn build(
        doc: &'a Document,
        action: &Action,
        rep: &str,
        links: &'a [MotionLink],
    ) -> Result<Self, String> {
        let Some(Representation::Surface(model)) = doc.representations.get(rep) else {
            return Err("motion links require a known surface representation".into());
        };
        if links.is_empty() {
            return Err("empty motion link list".into());
        }
        // Only ancestors of the two endpoints contribute to relative motion.
        let mut names = BTreeSet::new();
        for link in links {
            let (source, target) = link.ends();
            for end in [source.part.as_str(), target] {
                let mut part = Some(end);
                while let Some(name) = part {
                    if !names.insert(name) {
                        break;
                    }
                    let node = doc
                        .parts
                        .get(name)
                        .filter(|_| model.nodes.contains_key(name))
                        .ok_or_else(|| format!("unknown motion link part {name}"))?;
                    part = node.parent.as_deref();
                }
            }
        }
        let indices: BTreeMap<_, _> = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| (name, i))
            .collect();
        // Pose drivers run *after* clip sampling. Using such a bone here
        // would either read a stale transform or feed the result back into itself.
        for (name, driver) in &doc.drivers {
            if driver.rep.as_deref().is_some_and(|r| r != rep) {
                continue;
            }
            if let DriverTargetSpec::BoneAngle { part, .. } | DriverTargetSpec::BoneTrs { part } =
                &driver.target
            {
                if indices.contains_key(part.as_str()) {
                    return Err(format!(
                        "motion link depends on {part}, posed at runtime by driver {name}"
                    ));
                }
            }
        }
        let mut joints: Vec<_> = indices
            .keys()
            .map(|&name| Joint {
                name,
                parent: doc.parts[name].parent.as_deref().map(|p| indices[p]),
                rest: model.nodes[name].offset.into(),
                follow: None,
            })
            .collect();
        let mut probes = Vec::new();
        let mut params = BTreeSet::new();
        for link in links {
            let (point, name) = link.ends();
            let source = Point {
                bone: indices[point.part.as_str()],
                local: anchor(model, &point.part, point.anchor.as_deref())?
                    + Vec3::from(point.offset),
            };
            if !source.local.is_finite() {
                return Err(format!("{}: invalid source offset", point.part));
            }
            let target = indices[name];
            let (param, radius, sensor) = match link {
                MotionLink::Follow { target_anchor, .. } => {
                    let translated = matches!(action.track(rep, name), Some(JointTrack::Trs {keys})
                        if keys.iter().any(|key| key.translation != [0.;3] || key.path.is_some()));
                    if translated || joints[target].follow.is_some() {
                        return Err(format!("{name}: conflicting translation writers"));
                    }
                    joints[target].follow =
                        Some((source, anchor(model, name, target_anchor.as_deref())?));
                    continue;
                }
                MotionLink::Contact {
                    target_anchor,
                    radius,
                    falloff,
                    param,
                    ..
                } => {
                    if *falloff < 0. || !(radius + falloff).is_finite() {
                        return Err(format!("{name}: invalid contact falloff or radius"));
                    }
                    (
                        param,
                        *radius,
                        Sensor::Distance {
                            center: anchor(model, name, target_anchor.as_deref())?,
                            falloff: *falloff,
                        },
                    )
                }
                MotionLink::Trace {
                    path,
                    radius,
                    param,
                    ..
                } => (param, *radius, Sensor::Path(Trace::new(path)?)),
            };
            if !radius.is_finite() || radius <= 0. {
                return Err(format!("{name}: expected a positive finite radius"));
            }
            if !doc.params.get(param).is_some_and(|p| {
                p.kind == RigParamKind::Scalar && p.allow_action && p.min <= 0. && p.max >= 1.
            }) {
                return Err(format!(
                    "{param}: expected an action-writable scalar parameter covering [0, 1]"
                ));
            }
            if !params.insert(param) || action.param_tracks.contains_key(param) {
                return Err(format!("{param}: conflicting parameter writers"));
            }
            probes.push(Probe {
                source,
                target,
                radius,
                param,
                sensor,
            });
        }
        let order = dependency_order(&joints)?;
        Ok(Self {
            joints,
            order,
            probes,
        })
    }
}

// A follow edge and a parent edge both require the source pose first.
// Sorting the combined graph also catches a parent following its own child.
fn dependency_order(joints: &[Joint<'_>]) -> Result<Vec<usize>, String> {
    let mut next = vec![Vec::new(); joints.len()];
    let mut pending = vec![0; joints.len()];
    let mut order = Vec::new();
    for (i, joint) in joints.iter().enumerate() {
        for from in [joint.parent, joint.follow.map(|(p, _)| p.bone)]
            .into_iter()
            .flatten()
        {
            next[from].push(i);
            pending[i] += 1;
        }
        if pending[i] == 0 {
            order.push(i);
        }
    }
    let mut cursor = 0;
    while cursor < order.len() {
        for &i in &next[order[cursor]] {
            pending[i] -= 1;
            if pending[i] == 0 {
                order.push(i);
            }
        }
        cursor += 1;
    }
    if let Some(i) = pending.iter().position(|&n| n > 0) {
        return Err(format!("motion link cycle at {}", joints[i].name));
    }
    Ok(order)
}
