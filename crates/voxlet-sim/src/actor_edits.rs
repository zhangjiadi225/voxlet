//! Persistent actor inputs, independent of the inspected actor and the last draw.
use crate::{layers::LayerOverride, VoxletSimulation};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActorEdits<'a> {
    pub actor_id: &'a str,
    pub clip_id: Option<&'a str>,
    pub time_ms: u64,
    pub equipment: BTreeMap<&'a str, Option<&'a str>>,
    pub palette: &'a [(u8, u8)],
    pub params: BTreeMap<&'a str, f32>,
    pub layers: BTreeMap<&'a str, LayerOverride>,
}

impl VoxletSimulation {
    /// Omit inherited slots, sampled animation channels and transient previews.
    /// An explicit empty socket must survive a save as a present key with null value.
    pub fn actor_edits(&self) -> Vec<ActorEdits<'_>> {
        self.bundle
            .actors
            .iter()
            .zip(&self.actors)
            .filter_map(|(spec, actor)| {
                let rig = &self.bundle.rigs[*self.rig_lookup.get(&spec.rig_id)?];
                let equipment = actor.explicit_equipment(rig);
                let layers: BTreeMap<_, _> = actor
                    .layer_overrides
                    .iter()
                    .filter(|(_, edit)| **edit != LayerOverride::default())
                    .map(|(&bone, &edit)| (rig.bones[bone].id.as_str(), edit))
                    .collect();
                // Paused groups and reverse playback need the current clocks even
                // when the cast inherited its initial clips from the scene.
                let grouped = spec.behavior.sync_group().is_some();
                let clip_id = actor.override_clip_id.as_deref().or_else(|| {
                    ((self.paused && grouped) || self.time_scale < 0.)
                        .then(|| actor.requested_clip())
                });
                let params = &actor.agent.param_overrides;
                if clip_id.is_none()
                    && equipment.is_empty()
                    && actor.palette_override.is_empty()
                    && params.is_empty()
                    && layers.is_empty()
                {
                    return None;
                }
                Some(ActorEdits {
                    actor_id: &spec.id,
                    clip_id,
                    time_ms: match clip_id {
                        Some(_) if self.paused || self.time_scale < 0. => {
                            actor.clip_clock_ms as u64
                        }
                        Some(_) if grouped => u64::from(spec.behavior.phase_ms()),
                        _ => 0,
                    },
                    equipment,
                    palette: &actor.palette_override,
                    params: params
                        .iter()
                        .map(|(id, &value)| (id.as_str(), value))
                        .collect(),
                    layers,
                })
            })
            .collect()
    }
}
