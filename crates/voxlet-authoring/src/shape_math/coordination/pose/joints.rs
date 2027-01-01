//! Read-only local rotations applied by the existing player, including rigs
//! with no declared scalar drivers. These are not edits to source angle keys.
use super::{Document, Group, Prepared, RigTemplate};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::Lock;
use voxlet_format::RigParamKind;
use voxlet_sim::packet::JointSpring;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Joint {
    Offset {
        axis: [f32; 3],
        angle: String,
    },
    Release {
        axis: [f32; 3],
        initial: String,
        max_deg: f32,
        frequency_hz: f32,
        damping_ratio: f32,
        #[serde(default)]
        velocity_deg_s: f32,
        #[serde(default)]
        start_ms: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Offset,
    Release,
}

/// These limits apply to authored keys. A local offset combined with an
/// animated pose, scalar drivers and IK is not itself a source joint angle.
#[derive(Debug, Clone, Serialize)]
pub(super) struct Source {
    kind: Kind,
    pub control: String,
    pub source_limits_deg: Option<[f32; 2]>,
    pub motion_locked: bool,
}

pub(super) struct Bound {
    index: usize,
    pub source: Source,
    pub spec: JointSpring,
}

impl Bound {
    pub fn applied(&self, values: &[f32]) -> JointSpring {
        let mut spec = self.spec.clone();
        let angle = values[self.index];
        spec.initial_deg = angle;
        // Equal initial and rest angle and zero velocity make the displacement
        // identically zero. The remaining local rotation is exactly the offset.
        if self.source.kind == Kind::Offset {
            spec.rest_deg = angle;
        }
        spec
    }
}

impl Prepared<'_> {
    pub(in crate::shape_math::coordination) fn joint_bounds(&self) -> Vec<(String, f32, bool)> {
        self.joints
            .iter()
            .map(|binding| {
                (
                    binding.source.control.clone(),
                    binding.spec.max_deg,
                    binding.source.kind == Kind::Release,
                )
            })
            .collect()
    }
}

pub(super) fn bind(
    group: &Group,
    controls: &[String],
    doc: &Document,
    rig: &RigTemplate,
) -> Result<Vec<Bound>, String> {
    if group.joints.is_empty() {
        return Ok(Vec::new());
    }
    if group.joints.len() > rig.bones.len() {
        return Err("joint springs require distinct bones".into());
    }
    // One control may fan out to many bones. Resolve its name without
    // scanning all parameters of the representation for each bone.
    let indices = controls
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect::<BTreeMap<_, _>>();
    let mut blocked = BTreeSet::new();
    if let Some(ext) = &rig.extensions {
        for p in &ext.params {
            if !p.allow_host || p.kind != RigParamKind::Scalar || !doc.params.contains_key(&p.id) {
                blocked.insert(p.id.as_str());
            }
        }
    }
    let mut bindings = Vec::with_capacity(group.joints.len());
    for (bone_id, joint) in &group.joints {
        let part = doc
            .parts
            .get(bone_id)
            .ok_or_else(|| format!("unknown joint part {bone_id}"))?;
        let mut spec = JointSpring {
            bone_id: bone_id.clone(),
            axis: [0.; 3],
            rest_deg: 0.,
            initial_deg: 0.,
            max_deg: 180.,
            frequency_hz: 1.,
            damping_ratio: 1.,
            velocity_deg_s: 0.,
            start_ms: Some(0),
        };
        let (control, kind) = match joint {
            Joint::Offset { angle, axis } => {
                spec.axis = *axis;
                (angle, Kind::Offset)
            }
            Joint::Release {
                initial,
                axis,
                max_deg,
                frequency_hz,
                damping_ratio,
                velocity_deg_s,
                start_ms,
            } => {
                spec.axis = *axis;
                spec.max_deg = *max_deg;
                spec.frequency_hz = *frequency_hz;
                spec.damping_ratio = *damping_ratio;
                spec.velocity_deg_s = *velocity_deg_s;
                spec.start_ms = Some(u64::from(*start_ms));
                (initial, Kind::Release)
            }
        };
        let &index = indices
            .get(control.as_str())
            .ok_or_else(|| format!("{bone_id}: unknown joint control {control}"))?;
        // A joint channel does not grant permission to repurpose an existing
        // non-scalar or read-only input, even on a view without its driver.
        let source = doc.params.get(control);
        if source.is_some_and(|p| !p.allow_host || p.kind != RigParamKind::Scalar)
            || blocked.contains(control.as_str())
        {
            return Err(format!("{control} is not a host-controllable scalar"));
        }
        bindings.push(Bound {
            index,
            source: Source {
                kind,
                control: control.clone(),
                source_limits_deg: part.limits_deg,
                motion_locked: part.locked.contains(&Lock::Motion),
            },
            spec,
        });
    }
    Ok(bindings)
}

type Track<'a> = (&'a str, &'a str);

/// All views of a representation and action describe the same actor.
/// Copy an omitted overlay only after the expanded evidence cost is known.
pub(in crate::shape_math::coordination) struct Shared<'a> {
    tracks: BTreeMap<Track<'a>, &'a BTreeMap<String, Joint>>,
}

impl<'a> Shared<'a> {
    pub(in crate::shape_math::coordination) fn new(
        poses: &'a BTreeMap<String, Group>,
        times: &[u32],
    ) -> Result<Self, String> {
        let last = *times.last().ok_or("missing coordination times")?;
        let mut tracks = BTreeMap::new();
        for group in poses.values().filter(|p| !p.joints.is_empty()) {
            let key = (group.rep.as_str(), group.action.as_str());
            if tracks
                .insert(key, &group.joints)
                .is_some_and(|previous| previous != &group.joints)
            {
                return Err(format!(
                    "{}/{} has conflicting joint controls across views",
                    group.rep, group.action
                ));
            }
            for (part, joint) in &group.joints {
                if matches!(joint, Joint::Release{start_ms,..} if *start_ms > last) {
                    return Err(format!("{part}: no sample reaches the joint release time"));
                }
            }
        }
        let reports = poses.values().fold(0usize, |n, group| {
            let key = (group.rep.as_str(), group.action.as_str());
            n.saturating_add(tracks.get(&key).map_or(0, |j| j.len()))
        });
        if reports.saturating_mul(times.len()) > 8192 {
            return Err("at most 8192 joint reports across all views and times".into());
        }
        Ok(Self { tracks })
    }

    pub(in crate::shape_math::coordination) fn group(&self, group: &'a Group) -> Cow<'a, Group> {
        if group.joints.is_empty() {
            if let Some(&joints) = self
                .tracks
                .get(&(group.rep.as_str(), group.action.as_str()))
            {
                let mut view = group.clone();
                view.joints.clone_from(joints);
                return Cow::Owned(view);
            }
        }
        Cow::Borrowed(group)
    }
}
