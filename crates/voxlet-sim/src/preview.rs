//! One transient edit per actor. Absolute edits override the local pose, whereas
//! view edits replace one driver key before interpolation and pose composition.
use super::{HostPacket, VoxletSimulation};
use glam::{Quat, Vec4};
use std::sync::Arc;
use voxlet_format::{
    RigDriverInput, RigDriverSampleValue, RigDriverScope, RigDriverSpec, RigDriverTarget,
    RigTemplate,
};

#[derive(Clone, PartialEq)]
pub(super) struct BonePreview {
    pub clip_id: String,
    pub target: PreviewTarget,
}

#[derive(Clone, PartialEq)]
pub(super) enum PreviewTarget {
    Absolute {
        bone_id: String,
        rotation: Quat,
    },
    ViewSample {
        driver: Arc<RigDriverSpec>,
        input_deg: f32,
    },
}

fn normalized_rotation(rotation: Option<[f32; 4]>) -> Result<Option<Quat>, String> {
    let Some(q) = rotation.map(Vec4::from_array) else {
        return Ok(None);
    };
    if !q.is_finite() || q == Vec4::ZERO {
        return Err("rotation_quat must be finite and nonzero".into());
    }
    // Scale before normalizing to keep the squared length finite and nonzero.
    let unit = (q / q.abs().max_element()).normalize();
    Ok(Some(Quat::from_array(unit.to_array())))
}

impl VoxletSimulation {
    /// Preflight strict packet inputs before applying a batch. Existing commands
    /// retain their permissive fallbacks for unknown actors and clip IDs.
    pub fn validate_packet(&self, packet: &HostPacket) -> Result<(), String> {
        match packet {
            HostPacket::PlayActorParticles { duration_ms, .. } => {
                crate::actor_particles::Clock::Scene {
                    start: self.time_ms,
                    duration: *duration_ms,
                }
                .validate()?;
            }
            HostPacket::SetActorParticles { progress, .. } => {
                crate::actor_particles::Clock::Manual(*progress).validate()?;
            }
            HostPacket::SetCamera {
                target,
                yaw_rad,
                pitch_rad,
                ortho_height_voxels,
            } => {
                super::camera::validate_absolute(
                    (*target).into(),
                    *yaw_rad,
                    *pitch_rad,
                    *ortho_height_voxels,
                )?;
            }
            HostPacket::SetAgentParam {
                actor_id,
                name,
                value,
            } => {
                self.parameter_writes(actor_id, name, *value)
                    .map_err(|(idx, reason)| {
                        format!("{} parameter {name}: {reason}", self.bundle.actors[idx].id)
                    })?;
            }
            HostPacket::SetBonePreview {
                actor_id,
                bone_id,
                rotation_quat,
            } => {
                self.preview_target(actor_id, bone_id, *rotation_quat)?;
            }
            HostPacket::SetViewRotationPreview {
                actor_id,
                driver_id,
                input_deg,
                rotation_quat,
            } => {
                self.view_preview_target(actor_id, driver_id, *input_deg)?;
                normalized_rotation(*rotation_quat)?;
            }
            HostPacket::SetActorPoseLayer { actor_id, layer } => {
                self.pose_layers_target(actor_id, layer.as_ref(), None)?;
            }
            HostPacket::SetActorPoseLayers { actor_id, layers } => {
                self.pose_layers_target(actor_id, None, Some(layers))?;
            }
            HostPacket::SetActorJointSprings { actor_id, joints } => {
                self.joint_springs_target(actor_id, joints)?;
            }
            HostPacket::SetClipMarkers {
                actor_id,
                clip_id,
                markers,
            } => {
                self.marker_target(actor_id, clip_id, markers.as_deref())?;
            }
            HostPacket::PlayActorSequence {
                actor_id, clips, ..
            } => {
                self.sequence_target(actor_id, clips)?;
            }
            HostPacket::SetTimeScale { scale } => {
                self.timeline_speed(*scale)?;
            }
            HostPacket::SeekTimeline { time_ms, group } => {
                self.timeline_targets(*time_ms, group.as_deref())?;
            }
            HostPacket::SeekActorTimeMs {
                actor_id,
                clip_id,
                time_ms,
            } => {
                self.seek_target(actor_id, clip_id, *time_ms)?;
            }
            HostPacket::SpawnActor {
                actor_id,
                template_id,
                position,
                yaw,
            } => {
                self.spawn_template(actor_id, template_id, *position, *yaw)?;
            }
            HostPacket::DespawnActor { actor_id } => {
                self.spawned_index(actor_id)?;
            }
            HostPacket::SetActorTransform {
                actor_id,
                position,
                yaw,
                scale,
                ..
            } => {
                self.actor_placement(actor_id, Some((*position, *yaw, *scale)))?;
            }
            HostPacket::ResetActorTransform { actor_id } => {
                self.actor_placement(actor_id, None)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn preview_rig(&self, actor_id: &str) -> Result<(usize, &RigTemplate), String> {
        if actor_id == "*" {
            return Err("a bone preview requires a single actor".into());
        }
        let &idx = self
            .actor_lookup
            .get(actor_id)
            .ok_or_else(|| format!("unknown actor {actor_id}"))?;
        let actor = &self.bundle.actors[idx];
        let &ri = self.rig_lookup.get(&actor.rig_id).ok_or("missing rig")?;
        Ok((idx, &self.bundle.rigs[ri]))
    }

    fn preview_target(
        &self,
        actor_id: &str,
        bone_id: &str,
        rotation: Option<[f32; 4]>,
    ) -> Result<(usize, Option<Quat>), String> {
        let (idx, rig) = self.preview_rig(actor_id)?;
        if !rig.bones.iter().any(|b| b.id == bone_id) {
            return Err(format!("no bone {bone_id} on rig {}", rig.id));
        }
        Ok((idx, normalized_rotation(rotation)?))
    }

    fn view_preview_target(
        &self,
        actor_id: &str,
        driver_id: &str,
        input_deg: f32,
    ) -> Result<(usize, &RigDriverSpec, usize), String> {
        let (idx, rig) = self.preview_rig(actor_id)?;
        let driver = rig
            .extensions
            .as_ref()
            .and_then(|ext| {
                ext.drivers.iter().find(|d| {
                    d.id == driver_id
                        && d.scope == RigDriverScope::ViewRelative
                        && matches!(d.input, RigDriverInput::ViewAzimuthDeg { .. })
                        && matches!(d.target, RigDriverTarget::BoneTrs { .. })
                })
            })
            .ok_or_else(|| format!("no view bone driver {driver_id} on rig {}", rig.id))?;
        let key = driver
            .samples
            .iter()
            .position(|s| {
                s.input == input_deg && matches!(s.value, RigDriverSampleValue::Trs { .. })
            })
            .ok_or_else(|| format!("no rotation sample at {input_deg} on {driver_id}"))?;
        Ok((idx, driver, key))
    }

    fn replace_preview(&mut self, idx: usize, target: PreviewTarget) -> bool {
        let preview = BonePreview {
            clip_id: self.actors[idx].requested_clip().to_owned(),
            target,
        };
        let id = &self.bundle.actors[idx].id;
        if self.bone_previews.get(id) == Some(&preview) {
            return false;
        }
        self.bone_previews.insert(id.clone(), preview);
        true
    }

    pub(super) fn set_bone_preview(
        &mut self,
        actor_id: &str,
        bone_id: String,
        rotation: Option<[f32; 4]>,
    ) -> Result<bool, String> {
        let (idx, rotation) = self.preview_target(actor_id, &bone_id, rotation)?;
        if let Some(rotation) = rotation {
            return Ok(self.replace_preview(idx, PreviewTarget::Absolute { bone_id, rotation }));
        }
        if self.bone_previews.get(actor_id).is_some_and(
            |p| matches!(&p.target, PreviewTarget::Absolute { bone_id: id, .. } if id == &bone_id),
        ) {
            self.bone_previews.remove(actor_id);
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn set_view_rotation_preview(
        &mut self,
        actor_id: &str,
        driver_id: &str,
        input_deg: f32,
        rotation: Option<[f32; 4]>,
    ) -> Result<bool, String> {
        let (idx, driver, key) = self.view_preview_target(actor_id, driver_id, input_deg)?;
        if let Some(rotation) = normalized_rotation(rotation)? {
            // Clone once per edit, never per view or frame. Previously observed frames
            // keep their own driver even after the preview changes or is cleared.
            let mut driver = driver.clone();
            if let RigDriverSampleValue::Trs { rotation_quat, .. } = &mut driver.samples[key].value
            {
                *rotation_quat = rotation.to_array();
            }
            return Ok(self.replace_preview(
                idx,
                PreviewTarget::ViewSample {
                    driver: Arc::new(driver),
                    input_deg,
                },
            ));
        }
        if self.bone_previews.get(actor_id).is_some_and(|p| {
            matches!(&p.target, PreviewTarget::ViewSample { driver, input_deg: key }
                if driver.id == driver_id && *key == input_deg)
        }) {
            self.bone_previews.remove(actor_id);
            return Ok(true);
        }
        Ok(false)
    }
}
