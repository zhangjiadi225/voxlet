//! Transient rotations use the same parent-local pose overrides as director cues.
use super::{HostPacket, VoxletSimulation};
use glam::{Quat, Vec4};

#[derive(Clone)]
pub(super) struct BonePreview {
    pub clip_id: String,
    pub bone_id: String,
    pub rotation: Quat,
}

impl VoxletSimulation {
    /// Preflight strict packet inputs before applying a batch. Existing commands
    /// retain their permissive fallbacks for unknown actors and clip IDs.
    pub fn validate_packet(&self, packet: &HostPacket) -> Result<(), String> {
        match packet {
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
            HostPacket::SeekActorTimeMs {
                actor_id,
                clip_id,
                time_ms,
            } => {
                self.seek_target(actor_id, clip_id, *time_ms)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn preview_target(
        &self,
        actor_id: &str,
        bone_id: &str,
        rotation: Option<[f32; 4]>,
    ) -> Result<(usize, Option<Quat>), String> {
        if actor_id == "*" {
            return Err("a bone preview requires a single actor".into());
        }
        let &idx = self
            .actor_lookup
            .get(actor_id)
            .ok_or_else(|| format!("unknown actor {actor_id}"))?;
        let actor = &self.bundle.actors[self.actors[idx].spec_idx];
        let &ri = self.rig_lookup.get(&actor.rig_id).ok_or("missing rig")?;
        if !self.bundle.rigs[ri].bones.iter().any(|b| b.id == bone_id) {
            return Err(format!("no bone {bone_id} on rig {}", actor.rig_id));
        }
        let Some(q) = rotation.map(Vec4::from_array) else {
            return Ok((idx, None));
        };
        if !q.is_finite() || q == Vec4::ZERO {
            return Err("rotation_quat must be finite and nonzero".into());
        }
        // Scale before normalizing to keep the squared length finite and nonzero.
        let unit = (q / q.abs().max_element()).normalize();
        Ok((idx, Some(Quat::from_array(unit.to_array()))))
    }

    pub(super) fn set_bone_preview(
        &mut self,
        actor_id: &str,
        bone_id: String,
        rotation: Option<[f32; 4]>,
    ) -> Result<(), String> {
        let (idx, rotation) = self.preview_target(actor_id, &bone_id, rotation)?;
        if let Some(rotation) = rotation {
            self.bone_previews.insert(
                idx,
                BonePreview {
                    clip_id: self.actors[idx].requested_clip().to_owned(),
                    bone_id,
                    rotation,
                },
            );
        } else if self
            .bone_previews
            .get(&idx)
            .is_some_and(|p| p.bone_id == bone_id)
        {
            self.bone_previews.remove(&idx);
        }
        Ok(())
    }
}
