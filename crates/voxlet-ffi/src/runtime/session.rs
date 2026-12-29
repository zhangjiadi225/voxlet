//! Host-only edits for recorded sessions. Never take an embedded actor ID or a
//! general packet here. The same bound target is used for preflight and apply.
use super::{HostPacket, VoxletEngineRuntime};
use serde::{Deserialize, Serialize};
use serde_json::json;
use voxlet_sim::packet::{JointSpring, TimedActorPoseLayer};

#[derive(Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Edit {
    #[serde(rename = "setActorPoseLayers")]
    PoseLayers { layers: Vec<TimedActorPoseLayer> },
    #[serde(rename = "setActorJointSprings")]
    JointSprings { joints: Vec<JointSpring> },
    #[serde(rename = "setLayerFrame")]
    LayerFrame {
        part: String,
        // Explicit null releases a pin. A missing value is a malformed request.
        #[serde(deserialize_with = "Option::deserialize")]
        frame: Option<u16>,
    },
}

fn concrete(id: &str) -> bool {
    !matches!(id.trim(), "" | "*")
}

impl VoxletEngineRuntime {
    pub(super) fn session_edit(
        &mut self,
        cursor: &str,
        actor_id: String,
        edit: Edit,
        check: bool,
    ) -> Result<String, String> {
        let sim = self.sim.as_ref().ok_or("noScene")?;
        if cursor != sim.control_cursor(self.control_epoch) {
            return Err("staleState".into());
        }
        if !concrete(&actor_id) || !sim.bundle.actors.iter().any(|a| a.id == actor_id) {
            return Err("unknownActor".into());
        }
        let checked = || Ok(json!({"ok":true, "cursor":cursor}).to_string());
        let applied = match edit {
            Edit::PoseLayers { layers } => {
                let packet = HostPacket::SetActorPoseLayers {
                    actor_id: actor_id.clone(),
                    layers,
                };
                if check {
                    sim.validate_packet(&packet)?;
                    return checked();
                }
                self.apply_host_packet(packet, false)?;
                let sim = self.sim.as_ref().ok_or("noScene")?;
                Edit::PoseLayers {
                    layers: sim.actor_pose_layers(&actor_id).ok_or("unknownActor")?,
                }
            }
            Edit::JointSprings { joints } => {
                let packet = HostPacket::SetActorJointSprings {
                    actor_id: actor_id.clone(),
                    joints,
                };
                if check {
                    sim.validate_packet(&packet)?;
                    return checked();
                }
                self.apply_host_packet(packet, false)?;
                let sim = self.sim.as_ref().ok_or("noScene")?;
                Edit::JointSprings {
                    joints: sim.actor_joint_springs(&actor_id).ok_or("unknownActor")?,
                }
            }
            Edit::LayerFrame { part, frame } => {
                if !concrete(&part) {
                    return Err("unknownLayer".into());
                }
                let override_ = sim.layer_frame_edit(&actor_id, &part, frame)?;
                if check {
                    return checked();
                }
                let sim = self.sim.as_mut().ok_or("noScene")?;
                sim.set_layer_override(&actor_id, &part, override_)?;
                // A confirmed host input spends its turn even when the drawing
                // is already pinned (or already released). Direct edits keep
                // their existing change-only cursor semantics.
                if sim.control_cursor(self.control_epoch) == cursor {
                    sim.pass_turn();
                }
                self.invalidate_actor_sample(actor_id.clone());
                Edit::LayerFrame { part, frame }
            }
        };
        let sim = self.sim.as_ref().ok_or("noScene")?;
        Ok(json!({
            "ok":true, "cursor":sim.control_cursor(self.control_epoch),
            "timeMs":sim.time_ms, "actorId":actor_id, "edit":applied
        })
        .to_string())
    }
}
