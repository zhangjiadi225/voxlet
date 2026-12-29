//! Packet-order evidence and a separate, single post-batch observation.

use super::{tool_error, tool_text_ok};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use voxlet_sim::{packet::HostPacket, PacketEffect, VoxletSimulation};

pub(super) struct Batch {
    pub receipts: Vec<Value>,
    pub accepted: usize,
    pub applied: usize,
    pub complete: bool,
    pub observe: BTreeSet<String>,
    pub membership_changed: bool,
}

impl Batch {
    fn rejected(mut self, index: usize, reason: String) -> Value {
        let receipt = &mut self.receipts[index];
        receipt["status"] = json!("rejected");
        receipt["reason"] = json!(reason);
        let mut result = tool_text_ok(json!({
            "ok": false,
            "error": format!("invalid HostPacket at index {index}: {reason}"),
            "received": self.receipts.len(),
            "accepted": self.accepted,
            "applied": self.applied,
            "receipts": self.receipts,
            "step_ms": 0,
        }));
        result["isError"] = json!(true);
        result
    }
}

pub(super) fn dispatch(
    sim: &mut VoxletSimulation,
    args: &Value,
    preview_active: bool,
) -> Result<Batch, Value> {
    let mut observe = BTreeSet::new();
    if let Some(ids) = args.get("observe") {
        for id in ids
            .as_array()
            .ok_or_else(|| tool_error("observe must be an array of actor IDs"))?
        {
            let Some(id) = id.as_str().filter(|s| !s.is_empty() && *s != "*") else {
                return Err(tool_error("observe requires concrete nonempty actor IDs"));
            };
            observe.insert(id.to_owned());
        }
    }
    let mut raw = Vec::new();
    if let Some(packet) = args.get("packet") {
        raw.push(packet);
    }
    if let Some(packets) = args.get("packets") {
        raw.extend(
            packets
                .as_array()
                .ok_or_else(|| tool_error("packets must be an array"))?,
        );
    }
    // Only a guarded, explicit [] passes. Legacy observe-only calls keep
    // their read-only semantics, including clients that always send [].
    if raw.is_empty() && args.get("expected_cursor").is_some() && args.get("packets").is_some() {
        sim.pass_turn();
    } else if raw.is_empty() && observe.is_empty() {
        return Err(tool_error(
            "provide packet, non-empty packets, or actor IDs in observe",
        ));
    }
    let mut batch = Batch {
        receipts: raw
            .iter()
            .enumerate()
            .map(|(index, packet)| {
                let mut item = json!({
                    "index": index,
                    "cmd": packet.get("cmd").and_then(Value::as_str),
                    "status": "not_executed",
                    "targets": [],
                });
                for key in [
                    "actor_id",
                    "clip_id",
                    "socket_id",
                    "bone_id",
                    "driver_id",
                    "input_deg",
                    "part_id",
                    "name",
                    "time_ms",
                    "group",
                ] {
                    if let Some(value) = packet.get(key) {
                        item[key] = value.clone();
                    }
                }
                item
            })
            .collect(),
        accepted: 0,
        applied: 0,
        complete: true,
        membership_changed: false,
        observe,
    };
    // Decode and check the entire batch before performing the first write.
    let mut parsed = Vec::with_capacity(raw.len());
    for (index, input) in raw.into_iter().enumerate() {
        let packet = match serde_json::from_value::<HostPacket>(input.clone()) {
            Ok(packet) => packet,
            Err(e) => {
                return Err(batch.rejected(index, format!("{e} (see voxlet://schemas/host-packet)")))
            }
        };
        // The native decoder treats an omitted part_id like null. A misspelled
        // tool argument must not silently detach an equipped part.
        if matches!(packet, HostPacket::SetSocketPart { .. }) && input.get("part_id").is_none() {
            return Err(batch.rejected(
                index,
                "setSocketPart requires part_id. Pass null to detach the current part.".into(),
            ));
        }
        if matches!(
            packet,
            HostPacket::SpawnActor { .. } | HostPacket::DespawnActor { .. }
        ) {
            if preview_active {
                return Err(batch.rejected(
                    index,
                    "undo or reload the world preview before changing membership".into(),
                ));
            }
            // A structural operation changes which targets the remaining preflight would see.
            // Require a fresh observation of the new roster before addressing it.
            if batch.receipts.len() != 1 {
                return Err(batch.rejected(index, "send a membership change by itself".into()));
            }
            batch.membership_changed = true;
        }
        if let Err(reason) = sim.validate_packet(&packet) {
            return Err(batch.rejected(index, reason));
        }
        parsed.push(packet);
    }
    for (index, packet) in parsed.into_iter().enumerate() {
        let read_back = matches!(
            packet,
            HostPacket::PlayActorClip { .. }
                | HostPacket::SetActorPoseLayer { .. }
                | HostPacket::SetActorPoseLayers { .. }
                | HostPacket::SetActorJointSprings { .. }
                | HostPacket::SetClipMarkers { .. }
                | HostPacket::PlayActorSequence { .. }
                | HostPacket::SetActorTransform { .. }
                | HostPacket::ResetActorTransform { .. }
                | HostPacket::SpawnActor { .. }
                | HostPacket::SeekActorTimeMs { .. }
                | HostPacket::SeekTimeline { .. }
                | HostPacket::SetSocketPart { .. }
                | HostPacket::SetBonePreview { .. }
                | HostPacket::SetViewRotationPreview { .. }
                | HostPacket::SetAgentState { .. }
                | HostPacket::SetAgentParam { .. }
                | HostPacket::ClearAgentParam { .. }
        );
        let targets = match sim.try_apply_packet_with_receipt(packet) {
            Ok(targets) => targets,
            // Preserve earlier actual results if execution ever diverges
            // from preflight. No implied rollback of those writes.
            Err(reason) => return Err(batch.rejected(index, reason)),
        };
        if read_back {
            batch.observe.extend(
                targets
                    .iter()
                    .filter_map(|target| target.actor_id.as_ref().filter(|id| *id != "*").cloned()),
            );
        }
        let accepted = targets.iter().filter(|t| t.effect.accepted()).count();
        let applied = targets.iter().any(|t| t.effect.applied());
        let complete = accepted == targets.len();
        batch.complete &= complete;
        batch.accepted += usize::from(accepted > 0);
        batch.applied += usize::from(applied);
        let status = if accepted > 0 && !complete {
            "partial"
        } else if applied {
            "applied"
        } else if complete {
            "unchanged"
        } else if targets
            .iter()
            .any(|t| matches!(t.effect, PacketEffect::Unresolved { .. }))
        {
            "unresolved"
        } else if targets
            .iter()
            .any(|t| matches!(t.effect, PacketEffect::Unverified { .. }))
        {
            "unverified"
        } else {
            "skipped"
        };
        batch.receipts[index]["status"] = json!(status);
        batch.receipts[index]["targets"] = json!(targets);
    }
    Ok(batch)
}

pub(super) fn observe(sim: &VoxletSimulation, mut ids: BTreeSet<String>) -> Map<String, Value> {
    let mut observations = Map::new();
    if ids.is_empty() {
        return observations;
    }
    let frame = sim.peek_observed();
    for pose in &frame.actors {
        if !ids.contains(&pose.actor_id) {
            continue;
        }
        let Some(state) = sim.actor_playback_at(&pose.actor_id, Some(&frame)) else {
            continue;
        };
        ids.remove(&pose.actor_id);
        let status = if pose.resolved.is_none() {
            "unresolved"
        } else if pose.requested != state.requested_clip_id {
            "overridden"
        } else if !sim.matches_action(pose, &state.requested_clip_id, frame.frame.camera.yaw_rad) {
            "unverified"
        } else if pose.transitioning {
            "transitioning"
        } else {
            "sampled"
        };
        let transition = pose.transition.as_ref().map(|t| {
            json!({
                "from": t.from_clip_id, "to": t.to_clip_id, "weight": t.weight,
            })
        });
        let sockets: Vec<_> = sim
            .actor_sockets(&pose.actor_id)
            .into_iter()
            .map(|s| {
                json!({
                    "socket_id": s.id, "active_part_id": s.active_part_id, "explicit": s.explicit,
                })
            })
            .collect();
        observations.insert(
            pose.actor_id.clone(),
            json!({
                "status": status,
                "control": sim.control_actor(&pose.actor_id, false).ok(),
                "root": pose.root.w_axis.truncate().to_array(),
                "requested_clip": state.requested_clip_id,
                "effective_clip": pose.requested,
                "resolved_clip": pose.resolved,
                "sampled_clip": state.clip_id,
                "clock_ms": pose.clock_ms,
                "progress": pose.progress,
                "transition": transition,
                "sockets": sockets,
                "params": pose.resolved_params,
            }),
        );
    }
    for id in ids {
        // A stationary prop may have no animation clips. Its placement is
        // still authoritative even when there is no playback pose to verify.
        let observation = match sim.control_actor(&id, false) {
            Ok(control) => json!({"status": "no_visual_evaluation", "control": control}),
            Err(_) => json!({"status": "unknown_actor"}),
        };
        observations.insert(id, observation);
    }
    observations
}
