//! Immutable per-actor bindings shared by the main draw, observations and alternate cameras.
use crate::{
    packet::{ActorPoseLayer, TimedActorPoseLayer},
    skeleton::{clip_time, CompiledRig},
    transport::MAX_EXACT_MS,
    PacketEffect, Reporter, VoxletSimulation,
};
use glam::{Quat, Vec3};
use std::sync::Arc;
use voxlet_format::RigTemplate;

#[derive(Debug, PartialEq)]
struct BoundLayer {
    // Only the legacy, actor-clock selection keeps an absent start after binding.
    spec: TimedActorPoseLayer,
    clip: usize,
}

#[derive(Debug, PartialEq)]
pub(crate) struct BoundPoseLayers {
    layers: Vec<BoundLayer>,
    /// Index by bone. Unkeyed descendants inherit the parent transform as usual.
    keyed: Vec<Option<usize>>,
}

impl BoundPoseLayers {
    fn bind(
        rig: &RigTemplate,
        compiled: &CompiledRig,
        specs: Vec<TimedActorPoseLayer>,
    ) -> Result<Self, String> {
        let mut keyed = vec![None; rig.bones.len()];
        let mut layers = Vec::with_capacity(specs.len());
        for spec in specs {
            if !(0.0..=1.0).contains(&spec.weight) {
                return Err("pose layer weight must be finite and in 0..1".into());
            }
            let clip = rig
                .clips
                .iter()
                .position(|c| c.id == spec.clip_id)
                .ok_or_else(|| format!("no clip {} on rig {}", spec.clip_id, rig.id))?;
            let root = rig
                .bones
                .iter()
                .position(|b| b.id == spec.root_bone_id)
                .ok_or_else(|| format!("no bone {} on rig {}", spec.root_bone_id, rig.id))?;
            if keyed[root].replace(layers.len()).is_some() {
                return Err(format!("duplicate pose layer root {}", spec.root_bone_id));
            }
            layers.push(BoundLayer { spec, clip });
        }

        // Parents precede children. First assign the full subtrees so unkeyed
        // parents still propagate ownership and cannot conceal nested roots.
        for (bi, bone) in rig.bones.iter().enumerate() {
            let inherited = bone
                .parent_index
                .map(usize::from)
                .filter(|&p| p < bi)
                .and_then(|p| keyed[p]);
            if let Some(owner) = inherited {
                if keyed[bi].replace(owner).is_some() {
                    return Err(format!("overlapping pose layer at {}", bone.id));
                }
            }
        }
        let mut matched = vec![false; layers.len()];
        let live = rig
            .extensions
            .as_ref()
            .and_then(|ext| ext.live_layers.as_ref());
        for (bi, owner) in keyed.iter_mut().enumerate() {
            let Some(i) = *owner else { continue };
            let clip = layers[i].clip;
            let keys = compiled.keys(rig, clip, bi);
            if keys.is_empty()
                || live.is_some_and(|art| art.is_rest_drawing_selector(&rig.clips[clip], bi, keys))
            {
                *owner = None;
                continue;
            }
            matched[i] = true;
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
        if let Some(i) = matched.iter().position(|&hit| !hit) {
            return Err(format!(
                "pose layer needs a keyed bone in subtree {}",
                layers[i].spec.root_bone_id
            ));
        }
        Ok(Self { layers, keyed })
    }

    fn retained_start(&self, spec: &TimedActorPoseLayer) -> Option<u64> {
        let index = self
            .layers
            .binary_search_by(|l| l.spec.root_bone_id.cmp(&spec.root_bone_id))
            .ok()?;
        let old = &self.layers[index].spec;
        old.start_ms.filter(|_| old.clip_id == spec.clip_id)
    }

    pub(crate) fn active_at(&self, scene_ms: u64) -> bool {
        self.layers.iter().any(|layer| {
            layer.spec.weight > 0. && layer.spec.start_ms.is_none_or(|start| start <= scene_ms)
        })
    }

    /// A rig usually visits a subtree's tracks together. Reuse that phase
    /// without allocating another array for each pose or mutating the binding.
    pub(crate) fn sampler<'a>(
        &'a self,
        rig: &'a RigTemplate,
        scene_ms: u64,
        actor_ms: f64,
    ) -> impl FnMut(usize) -> Option<(usize, f32, f32)> + 'a {
        let mut previous = None;
        let mut sample = None;
        move |bone: usize| {
            let index = self.keyed.get(bone).copied().flatten()?;
            if previous != Some(index) {
                let layer = &self.layers[index];
                let clip = rig.clips.get(layer.clip)?;
                if layer.spec.weight == 0. || clip.id != layer.spec.clip_id {
                    return None;
                }
                let clock = match layer.spec.start_ms {
                    Some(start) => scene_ms.checked_sub(start)? as f64,
                    None => actor_ms,
                };
                sample = Some((
                    layer.clip,
                    clip_time(clip, clock).progress,
                    layer.spec.weight,
                ));
                previous = Some(index);
            }
            sample
        }
    }

    /// Preserve the old wire shape for actor-clock layers. Scene-clock layers
    /// always include their absolute origin, even before they become active.
    pub(crate) fn specs(&self) -> (Option<ActorPoseLayer>, Option<Vec<TimedActorPoseLayer>>) {
        let first = &self.layers[0].spec;
        if first.start_ms.is_none() {
            return (
                Some(ActorPoseLayer {
                    root_bone_id: first.root_bone_id.clone(),
                    clip_id: first.clip_id.clone(),
                    weight: first.weight,
                }),
                None,
            );
        }
        (
            None,
            Some(self.layers.iter().map(|l| l.spec.clone()).collect()),
        )
    }
}

impl VoxletSimulation {
    /// Read the resolved scene-clock selection. Legacy actor-clock layers and
    /// cleared selections have no timed layers. An unknown actor returns None.
    pub fn actor_pose_layers(&self, actor_id: &str) -> Option<Vec<TimedActorPoseLayer>> {
        let actor = &self.actors[*self.actor_lookup.get(actor_id)?];
        Some(
            actor
                .pose_layers
                .as_ref()
                .and_then(|layers| layers.specs().1)
                .unwrap_or_default(),
        )
    }

    pub(crate) fn pose_layers_target(
        &self,
        actor_id: &str,
        legacy: Option<&ActorPoseLayer>,
        timed: Option<&[TimedActorPoseLayer]>,
    ) -> Result<(usize, Option<Arc<BoundPoseLayers>>), String> {
        let &idx = self
            .actor_lookup
            .get(actor_id)
            .filter(|_| actor_id != "*")
            .ok_or_else(|| format!("expected one known actor, got {actor_id}"))?;
        if legacy.is_some() && timed.is_some() {
            return Err("poseLayer and poseLayers are mutually exclusive".into());
        }
        let timed = timed.unwrap_or_default();
        if legacy.is_none() && timed.is_empty() {
            return Ok((idx, None));
        }
        let actor = &self.bundle.actors[idx];
        let &ri = self.rig_lookup.get(&actor.rig_id).ok_or("missing rig")?;
        let rig = &self.bundle.rigs[ri];
        let specs = if let Some(layer) = legacy {
            vec![TimedActorPoseLayer {
                root_bone_id: layer.root_bone_id.clone(),
                clip_id: layer.clip_id.clone(),
                weight: layer.weight,
                start_ms: None,
            }]
        } else {
            if timed.len() > rig.bones.len() {
                return Err("pose layers require distinct root bones".into());
            }
            let current = self.actors[idx].pose_layers.as_ref();
            let mut specs = timed.to_vec();
            // Disjoint layers commute. Reordering a set must not retrigger it.
            specs.sort_unstable_by(|a, b| a.root_bone_id.cmp(&b.root_bone_id));
            for spec in &mut specs {
                let start = spec
                    .start_ms
                    .or_else(|| current?.retained_start(spec))
                    .unwrap_or(self.time_ms);
                if start > MAX_EXACT_MS {
                    return Err("pose layer start_ms exceeds the exact clock range".into());
                }
                spec.start_ms = Some(start);
            }
            specs
        };
        let bound = BoundPoseLayers::bind(rig, &self.compiled_rigs[ri], specs)?;
        Ok((idx, Some(Arc::new(bound))))
    }

    pub(crate) fn set_actor_pose_layers(
        &mut self,
        actor_id: &str,
        legacy: Option<&ActorPoseLayer>,
        timed: Option<&[TimedActorPoseLayer]>,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let (idx, bound) = self.pose_layers_target(actor_id, legacy, timed)?;
        let slot = &mut self.actors[idx].pose_layers;
        let changed = *slot != bound;
        if changed {
            *slot = bound;
        }
        report.actor(actor_id, PacketEffect::changed(changed));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
