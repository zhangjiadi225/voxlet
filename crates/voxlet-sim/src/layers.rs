//! Per-instance live drawing controls. Edits are applied to a sampled local
//! pose, before parenting, and never modify the rig or its shared drawings.
use std::collections::HashMap;

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use voxlet_format::{LayerSampling, LiveLayers, RigTemplate};

use crate::{
    observation::{ActorPose, ObservedFrame},
    skeleton::sample_bone_track,
    VoxletSimulation,
};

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
    /// Move the centre of the current tile in source pixels, fixing its boundary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bend: Option<[f32; 2]>,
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
            bend: None,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub mask_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bend: Option<[f32; 2]>,
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedLayer {
    pub actor_index: usize,
    pub pixels_per_voxel: f32,
    pub bone_index: usize,
    pub card_index: usize,
    pub frame: u16,
    pub sampling: LayerSampling,
    pub mask_bone: Option<u16>,
    pub mask_only: bool,
    pub bend: Option<[f32; 2]>,
    /// Maps tile pixels from their top left to world positions.
    pub tile_to_world: Mat4,
}

pub(crate) type Edits = HashMap<usize, LayerOverride>;

impl LayerOverride {
    /// An identity transform releases the preview. Explicit drawing and
    /// visibility pins still override animation, including 0 and false.
    fn normalized(mut self) -> Option<Self> {
        if self.bend == Some([0., 0.]) {
            self.bend = None;
        }
        (self != Self::default()).then_some(self)
    }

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

fn layer_pose<'a>(
    frame: &'a ObservedFrame,
    idx: usize,
    actor: &str,
    rig: &str,
) -> Option<(&'a ActorPose, &'a [EvaluatedLayer])> {
    let pose = frame
        .actors
        .iter()
        .find(|p| p.actor_index == idx && p.actor_id == actor && p.rig_id == rig)?;
    Some((pose, frame.frame.layer_instances.get(pose.layers.clone())?))
}

impl VoxletSimulation {
    fn layer_rig(&self, actor: &str) -> Option<(usize, &RigTemplate, &LiveLayers)> {
        let idx = *self.actor_lookup.get(actor)?;
        let spec = self.bundle.actors.get(idx)?;
        let rig = self.bundle.rigs.get(*self.rig_lookup.get(&spec.rig_id)?)?;
        Some((idx, rig, rig.extensions.as_ref()?.live_layers.as_ref()?))
    }

    /// After a live-layer miss, exclude those rigs before comparing depths.
    /// Even an entirely hidden drawing retains a coarse bounding box.
    pub fn pick_non_layered_actor_at_ndc(
        &self,
        ndc_x: f32,
        ndc_y: f32,
        aspect: f32,
    ) -> Option<String> {
        self.pick_actor_if(ndc_x, ndc_y, aspect, |id| self.layer_rig(id).is_none())
    }

    /// Recover an authored drawing on its original transparent canvas. The
    /// requested frame is independent of the current clip, masks and edits.
    pub fn layer_frame_rgba(&self, actor: &str, part: &str, frame: usize) -> Option<Vec<u8>> {
        let (_, rig, live) = self.layer_rig(actor)?;
        let layer = live.layers.iter().find(|layer| {
            rig.bones
                .get(usize::from(layer.bone_index))
                .is_some_and(|bone| bone.id == part)
        })?;
        let tile = layer.frames.get(frame)?;
        let card = self
            .bundle
            .cards
            .get(*self.card_lookup.get(&tile.card_id)?)?;
        let [w, h] = live.canvas.map(usize::from);
        let [x, y] = tile.origin.map(usize::from);
        let (cw, ch) = (usize::from(card.width), usize::from(card.height));
        let size = w.checked_mul(h)?.checked_mul(4)?;
        if x + cw > w
            || y + ch > h
            || size > voxlet_format::VoxletLimits::default().max_uncompressed_bytes
        {
            return None;
        }
        let pixels = card.decode_true_color_frame_rgba(0)?;
        if (cw, ch) == (w, h) {
            return Some(pixels);
        }
        let mut canvas = vec![0; size];
        for (row, bytes) in pixels.chunks_exact(cw * 4).enumerate() {
            let start = ((y + row) * w + x) * 4;
            canvas
                .get_mut(start..start + bytes.len())?
                .copy_from_slice(bytes);
        }
        Some(canvas)
    }

    pub fn live_layers(&self, actor: &str) -> Vec<LayerInfo> {
        self.live_layers_at(actor, None)
    }

    /// Prefer this actor's last presented draw. A missing or culled interaction
    /// participant needs the resolved pose, not just the requested clip.
    pub fn live_layers_at(&self, actor: &str, observed: Option<&ObservedFrame>) -> Vec<LayerInfo> {
        let Some((idx, rig, live)) = self.layer_rig(actor) else {
            return vec![];
        };
        let state = &self.actors[idx];
        let presented = observed
            .filter(|o| o.frame.roster_revision == self.roster_revision)
            .and_then(|o| layer_pose(o, idx, actor, &rig.id));
        let sampled;
        let pose = if presented.is_none() && self.bundle.environment.interactions.references(actor)
        {
            sampled = self.peek_observed();
            layer_pose(&sampled, idx, actor, &rig.id)
        } else {
            presented
        };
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
                    mask: layer
                        .mask_bone
                        .map(|b| rig.bones[usize::from(b)].id.clone()),
                    mask_only: layer.mask_only,
                    bend: edit.bend,
                }
            })
            .collect()
    }

    /// Resolve a host drawing selection without pinning the currently sampled
    /// transform or visibility. A release restores animation for this channel.
    pub fn layer_frame_edit(
        &self,
        actor: &str,
        part: &str,
        frame: Option<u16>,
    ) -> Result<Option<LayerOverride>, String> {
        let (idx, rig, live) = self
            .layer_rig(actor)
            .ok_or_else(|| format!("actor '{actor}' has no live layers"))?;
        let layer = live
            .layers
            .iter()
            .find(|l| rig.bones[usize::from(l.bone_index)].id == part)
            .ok_or_else(|| format!("unknown layer '{part}'"))?;
        if frame.is_some_and(|f| usize::from(f) >= layer.frames.len()) {
            return Err(format!("invalid drawing for '{part}'"));
        }
        let mut edit = self.actors[idx]
            .layer_overrides
            .get(&usize::from(layer.bone_index))
            .copied()
            .unwrap_or_default();
        edit.frame = frame;
        Ok(edit.normalized())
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
            if !self.actors[idx].layer_overrides.is_empty() {
                self.actors[idx].layer_overrides.clear();
                self.control_revision = self.control_revision.wrapping_add(1);
            }
            return Ok(());
        }
        let layer = live
            .layers
            .iter()
            .find(|layer| rig.bones[usize::from(layer.bone_index)].id == part)
            .ok_or_else(|| format!("unknown layer '{part}'"))?;
        let bi = usize::from(layer.bone_index);
        let edit = edit.and_then(LayerOverride::normalized);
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
            if let Some([x, y]) = value.bend {
                // Every local drawing can become active without another edit.
                // Keep all eight triangles oriented through a drawing change.
                if live
                    .layers
                    .iter()
                    .any(|l| l.mask_bone == Some(layer.bone_index))
                    || !layer.frames.iter().all(|tile| {
                        self.card_lookup.get(&tile.card_id).is_some_and(|&i| {
                            let card = &self.bundle.cards[i];
                            [(card.width as f32, x), (card.height as f32, y)]
                                .into_iter()
                                .all(|(size, offset)| {
                                    let center = size * 0.5 + offset;
                                    center > 0. && center < size
                                })
                        })
                    })
                {
                    return Err(format!("invalid bend or mask source on '{part}'"));
                }
            }
        }
        let overrides = &mut self.actors[idx].layer_overrides;
        if overrides.get(&bi) != edit.as_ref() {
            if let Some(value) = edit {
                overrides.insert(bi, value);
            } else {
                overrides.remove(&bi);
            }
            self.control_revision = self.control_revision.wrapping_add(1);
        }
        Ok(())
    }
}
