//! Rebase the joint's local frame. Resting surface bones translate only.
//! Point positions remain patch-local even for a rotated patch.
use super::{Document, Lock, Representation};
use crate::pipelines::surface::{JointBinding, SurfaceModel};
use glam::Vec3;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PivotPoint {
    pub part: String,
    pub patch: String,
    pub point_id: String,
}

// Absent keys keep their value. Only the nullable fields may be explicitly
// cleared, and that difference must survive a trial/accept round trip.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointEdit {
    /// Null detaches the joint from its parent.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub parent: Option<Option<String>>,
    /// New parent's rest coordinates, or model coordinates for a root.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub pivot: Option<[f32; 3]>,
    /// Alternative to pivot. Resolve a named source point at edit time.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub pivot_point: Option<PivotPoint>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub axis: Option<[f32; 3]>,
    /// Null removes the limits. Existing keys must satisfy any replacement.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub limits_deg: Option<Option<[f32; 2]>>,
}

#[derive(Clone, Copy, Default)]
struct Rest<'a> {
    origin: Vec3,
    option: Option<&'a str>,
    follows_target: bool,
}

impl JointEdit {
    pub(super) fn apply(&self, doc: &mut Document, key: &str, id: &str) -> Result<(), String> {
        if doc.representations.len() != 1 {
            return Err("set_joint needs a single surface representation".into());
        }
        let Some(Representation::Surface(model)) = doc.representations.get(key) else {
            return Err("set_joint expects a surface".into());
        };
        let rest = rest_frames(doc, model, id)?;
        let part = &doc.parts[id];
        let parent = self.parent.as_ref().unwrap_or(&part.parent);
        let base = match parent {
            Some(name) => *rest.get(name.as_str()).ok_or("unknown joint parent")?,
            None => Rest::default(),
        };
        if base.follows_target {
            return Err("joint parent would introduce a cycle".into());
        }
        // A move across optional subtrees can silently hide or activate a part
        // even when the part itself is not the root of a socket option.
        if parent != &part.parent && base.option != rest[id].option {
            return Err("cannot change socket membership by reparenting".into());
        }

        let node = &model.nodes[id];
        let offset = match (&self.pivot, &self.pivot_point) {
            (Some(_), Some(_)) => return Err("choose pivot or pivot_point".into()),
            (Some(v), None) => Vec3::from(*v),
            (None, Some(target)) => {
                let patch = model
                    .nodes
                    .get(&target.part)
                    .and_then(|n| n.patches.get(&target.patch))
                    .ok_or("missing pivot point source")?;
                let (point, visible, _) = patch.point(&target.point_id)?;
                if !visible {
                    return Err("erased pivot point".into());
                }
                let origin = rest
                    .get(target.part.as_str())
                    .ok_or("unknown pivot part")?
                    .origin;
                let local = Vec3::from(patch.center) + patch.rotation() * Vec3::from(point.pos);
                (origin - base.origin) + local
            }
            (None, None) if parent == &part.parent => Vec3::from(node.offset),
            (None, None) => rest[id].origin - base.origin,
        };
        let delta = base.origin + offset - rest[id].origin;
        if !delta.is_finite() {
            return Err("nonfinite joint pivot".into());
        }
        let axis = self.axis.or(node.axis);
        let limits = self.limits_deg.unwrap_or(part.limits_deg);
        let pose_changed =
            parent != &part.parent || offset.to_array() != node.offset || axis != node.axis;
        if !pose_changed && limits == part.limits_deg {
            return Err("set_joint made no change".into());
        }
        for (&name, frame) in &rest {
            if !frame.follows_target || (!pose_changed && name != id) {
                continue;
            }
            if !matches!(model.nodes[name].binding, JointBinding::Rigid) {
                return Err(format!("{name}: set_joint requires a rigid subtree"));
            }
            if doc.parts[name].locked.contains(&Lock::Motion) {
                return Err(format!("{name}: Motion is locked"));
            }
        }
        let part = doc.parts.get_mut(id).ok_or("unknown part")?;
        if let Some(parent) = &self.parent {
            part.parent.clone_from(parent);
        }
        part.limits_deg = limits;
        let Some(Representation::Surface(model)) = doc.representations.get_mut(key) else {
            unreachable!()
        };
        let node = model.nodes.get_mut(id).ok_or("unknown surface node")?;
        node.axis = axis;
        if axis.is_some() {
            node.axis()?;
        }
        node.offset = offset.to_array();
        if delta != Vec3::ZERO {
            for anchor in node.anchors.values_mut() {
                *anchor = (Vec3::from(*anchor) - delta).to_array();
            }
            for patch in node.patches.values_mut() {
                patch.center = (Vec3::from(patch.center) - delta).to_array();
            }
            // Compensating the first generation also keeps all lower descendants fixed.
            for (name, child) in &mut model.nodes {
                if doc.parts.get(name).and_then(|p| p.parent.as_deref()) == Some(id) {
                    child.offset = (Vec3::from(child.offset) - delta).to_array();
                }
            }
        }
        Ok(())
    }
}

fn rest_frames<'a>(
    doc: &'a Document,
    model: &SurfaceModel,
    target: &str,
) -> Result<BTreeMap<&'a str, Rest<'a>>, String> {
    let options: BTreeSet<&str> = doc
        .sockets
        .values()
        .flat_map(|s| s.options.values().map(String::as_str))
        .collect();
    let mut frames = BTreeMap::<&str, Rest<'_>>::new();
    for id in doc.part_order()? {
        let mut frame = doc.parts[id]
            .parent
            .as_deref()
            .map(|p| frames[p])
            .unwrap_or_default();
        frame.origin += Vec3::from(
            model
                .nodes
                .get(id)
                .ok_or("incomplete particle source")?
                .offset,
        );
        if options.contains(id) {
            frame.option = Some(id);
        }
        frame.follows_target |= id == target;
        frames.insert(id, frame);
    }
    Ok(frames)
}
