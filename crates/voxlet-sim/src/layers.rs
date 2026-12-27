//! Per-instance live drawing controls. Edits are applied to a sampled local
//! pose, before parenting, and never modify the rig or its shared drawings.
use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use voxlet_format::{LayerSampling, LiveLayers, RigTemplate};

use crate::{skeleton::sample_bone_track, VoxletSimulation};

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct LayerOverride {
    pub dx: f32,
    pub dy: f32,
    /// Clockwise degrees in canvas space.
    pub angle: f32,
    pub scale: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
}

impl Default for LayerOverride {
    fn default() -> Self {
        Self {
            dx: 0.,
            dy: 0.,
            angle: 0.,
            scale: 1.,
            frame: None,
            hidden: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LayerInfo {
    pub part: String,
    pub parent: Option<String>,
    pub pivot: [f32; 2],
    pub frames: usize,
    pub frame: u16,
    pub hidden: bool,
    pub dx: f32,
    pub dy: f32,
    pub angle: f32,
    pub scale: f32,
    pub frame_override: Option<u16>,
    pub hidden_override: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedLayer {
    pub actor_index: usize,
    pub pixels_per_voxel: f32,
    pub bone_index: usize,
    pub card_index: usize,
    pub frame: u16,
    pub sampling: LayerSampling,
    /// Maps tile pixels from their top left to world positions.
    pub tile_to_world: Mat4,
}

pub(crate) type Edits = HashMap<usize, LayerOverride>;

impl LayerOverride {
    pub(crate) fn sample(&self, frame: u16, hidden: bool) -> (u16, bool) {
        (
            self.frame
                .unwrap_or(if frame == u16::MAX { 0 } else { frame }),
            self.hidden.unwrap_or(hidden || frame == u16::MAX),
        )
    }

    pub(crate) fn apply(&self, pos: &mut Vec3, rot: &mut Quat, scale: &mut Vec3) {
        *pos += Vec3::new(self.dx, self.dy, 0.);
        *rot *= Quat::from_rotation_z(self.angle.to_radians());
        *scale *= Vec3::new(self.scale, self.scale, 1.);
    }
}

/// A canvas is grounded at its bottom centre in the actor's local XZ plane.
pub(crate) fn canvas_to_actor(live: &LiveLayers) -> Mat4 {
    let [w, h] = live.canvas.map(f32::from);
    let step = live.world_height / h;
    Mat4::from_cols(
        (Vec3::X * step).extend(0.),
        (-Vec3::Z * step).extend(0.),
        (Vec3::Y * step).extend(0.),
        Vec3::new(-w * step * 0.5, 0., live.world_height).extend(1.),
    )
}

impl VoxletSimulation {
    fn layer_rig(&self, actor: &str) -> Option<(usize, &RigTemplate, &LiveLayers)> {
        let idx = *self.actor_lookup.get(actor)?;
        let spec = self.bundle.actors.get(idx)?;
        let rig = self.bundle.rigs.get(*self.rig_lookup.get(&spec.rig_id)?)?;
        Some((idx, rig, rig.extensions.as_ref()?.live_layers.as_ref()?))
    }

    pub fn live_layers(&self, actor: &str) -> Vec<LayerInfo> {
        self.live_layers_at(actor, None)
    }

    /// Use the last presented draw when available, including visibility drivers
    /// and any temporary director reaction. Unrendered edits sample the track.
    pub fn live_layers_at(
        &self,
        actor: &str,
        observed: Option<&crate::observation::ObservedFrame>,
    ) -> Vec<LayerInfo> {
        let Some((idx, rig, live)) = self.layer_rig(actor) else {
            return vec![];
        };
        let state = &self.actors[idx];
        let pose = observed
            .filter(|o| o.frame.roster_revision == self.roster_revision)
            .and_then(|o| {
                o.actors
                    .iter()
                    .find(|p| p.actor_index == idx && p.actor_id == actor && p.rig_id == rig.id)
                    .map(|p| (p, &o.frame.layer_instances[p.layers.clone()]))
            });
        let clip = rig
            .clips
            .iter()
            .find(|c| c.id == state.requested_clip())
            .or_else(|| rig.clips.first());
        live.layers
            .iter()
            .map(|layer| {
                let i = usize::from(layer.bone_index);
                let bone = &rig.bones[i];
                let edit = state.layer_overrides.get(&i).copied().unwrap_or_default();
                let (frame, hidden) = if let Some((pose, draws)) = pose {
                    let frame = draws.iter().find(|d| d.bone_index == i).map(|d| d.frame);
                    (
                        frame.or(edit.frame).unwrap_or(0),
                        pose.hidden_bones.contains(&i),
                    )
                } else {
                    let key = clip.map_or(0, |c| {
                        sample_bone_track(c, &bone.id, state.clip_clock_ms).frame_index
                    });
                    edit.sample(key, false)
                };
                LayerInfo {
                    part: bone.id.clone(),
                    parent: bone
                        .parent_index
                        .map(|index| rig.bones[index as usize].id.clone()),
                    pivot: layer.pivot,
                    frames: layer.frames.len(),
                    frame,
                    hidden,
                    dx: edit.dx,
                    dy: edit.dy,
                    scale: edit.scale,
                    angle: edit.angle,
                    frame_override: edit.frame,
                    hidden_override: edit.hidden,
                }
            })
            .collect()
    }

    pub fn set_layer_override(
        &mut self,
        actor: &str,
        part: &str,
        edit: Option<LayerOverride>,
    ) -> Result<(), String> {
        let (idx, rig, live) = self
            .layer_rig(actor)
            .ok_or_else(|| format!("actor '{actor}' has no live layers"))?;
        if part == "*" && edit.is_none() {
            self.actors[idx].layer_overrides.clear();
            return Ok(());
        }
        let layer = live
            .layers
            .iter()
            .find(|layer| rig.bones[usize::from(layer.bone_index)].id == part)
            .ok_or_else(|| format!("unknown layer '{part}'"))?;
        let bi = usize::from(layer.bone_index);
        if let Some(value) = edit {
            if ![value.dx, value.dy, value.angle, value.scale]
                .iter()
                .all(|v| v.is_finite())
                || value.scale <= 0.
                || value
                    .frame
                    .is_some_and(|f| usize::from(f) >= layer.frames.len())
            {
                return Err(format!("invalid layer override for '{part}'"));
            }
            self.actors[idx].layer_overrides.insert(bi, value);
        } else {
            self.actors[idx].layer_overrides.remove(&bi);
        }
        Ok(())
    }
}
