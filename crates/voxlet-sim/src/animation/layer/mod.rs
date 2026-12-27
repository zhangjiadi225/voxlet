//! Bind an optional pose overlay once, then reuse the immutable selection
//! across playback, observations and any number of cameras.
use crate::{packet::ActorPoseLayer, PacketEffect, Reporter, VoxletSimulation};
use glam::{Quat, Vec3};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct BoundPoseLayer {
    pub spec: ActorPoseLayer,
    pub clip: usize,
    /// Only nonempty tracks within the selected subtree participate.
    pub affected: Box<[bool]>,
}

impl VoxletSimulation {
    pub(crate) fn pose_layer_target(
        &self,
        actor_id: &str,
        layer: Option<&ActorPoseLayer>,
    ) -> Result<(usize, Option<Arc<BoundPoseLayer>>), String> {
        let &idx = self
            .actor_lookup
            .get(actor_id)
            .filter(|_| actor_id != "*")
            .ok_or_else(|| format!("expected one known actor, got {actor_id}"))?;
        let Some(layer) = layer else {
            return Ok((idx, None));
        };
        if !(0.0..=1.0).contains(&layer.weight) {
            return Err("pose layer weight must be finite and in 0..1".into());
        }
        let actor = &self.bundle.actors[self.actors[idx].spec_idx];
        let &ri = self.rig_lookup.get(&actor.rig_id).ok_or("missing rig")?;
        let rig = &self.bundle.rigs[ri];
        let clip = rig
            .clips
            .iter()
            .position(|c| c.id == layer.clip_id)
            .ok_or_else(|| format!("no clip {} on rig {}", layer.clip_id, rig.id))?;
        let root = rig
            .bones
            .iter()
            .position(|b| b.id == layer.root_bone_id)
            .ok_or_else(|| format!("no bone {} on rig {}", layer.root_bone_id, rig.id))?;

        // Parents precede children. Build the whole subtree before masking
        // empty tracks so an unkeyed parent can still have keyed children.
        let mut affected = vec![false; rig.bones.len()];
        for (bi, bone) in rig.bones.iter().enumerate().skip(root) {
            affected[bi] = bi == root
                || bone
                    .parent_index
                    .is_some_and(|p| usize::from(p) < bi && affected[usize::from(p)]);
        }
        for (bi, selected) in affected.iter_mut().enumerate().filter(|(_, hit)| **hit) {
            let keys = self.compiled_rigs[ri].keys(rig, clip, bi);
            *selected = !keys.is_empty();
            for key in keys {
                let scale = Vec3::from_array(key.scale);
                let norm = Quat::from_array(key.rotation_quat).length_squared();
                if !Vec3::from_array(key.translation).is_finite()
                    || !scale.is_finite()
                    || scale.min_element() <= 0.
                    || !norm.is_finite()
                    || norm <= 0.
                {
                    return Err(format!(
                        "invalid pose layer transform on {}",
                        rig.bones[bi].id
                    ));
                }
            }
        }
        if !affected.iter().any(|hit| *hit) {
            return Err("pose layer needs a keyed bone in the requested subtree".into());
        }
        Ok((
            idx,
            Some(Arc::new(BoundPoseLayer {
                spec: layer.clone(),
                clip,
                affected: affected.into_boxed_slice(),
            })),
        ))
    }

    pub(crate) fn set_actor_pose_layer(
        &mut self,
        actor_id: &str,
        layer: Option<&ActorPoseLayer>,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let (idx, bound) = self.pose_layer_target(actor_id, layer)?;
        let slot = &mut self.actors[idx].pose_layer;
        let changed = slot.as_ref().map(|l| &l.spec) != layer;
        if changed {
            *slot = bound;
        }
        report.actor(actor_id, PacketEffect::changed(changed));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
