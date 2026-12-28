//! Small control observations are independent of the last rendered screen.
//! Scenes with pose-dependent constraints share one fresh world sample per
//! query. Other scenes read the motion controller directly. Neither steps time.
use super::{HostPacket, VoxletSimulation};
use serde_json::{json, Value};

/// A live observation reads the same instance state as the motion controller.
/// The optional allowlist is applied before a distance ranking or result limit.
#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActorQuery {
    #[serde(
        default,
        alias = "actor_ids",
        deserialize_with = "crate::packet::supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub actor_ids: Option<Vec<String>>,
    #[serde(default)]
    pub catalog: bool,
    #[serde(
        default,
        deserialize_with = "crate::packet::supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub near: Option<NearbyActors>,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NearbyActors {
    #[serde(alias = "actor_id")]
    pub actor_id: String,
    pub radius: f64,
    #[serde(
        default,
        deserialize_with = "crate::packet::supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub limit: Option<u32>,
}

impl VoxletSimulation {
    /// Constrained positions use the same world roots as this frame’s renderer.
    /// Exclude the anchor, include the radius boundary and keep source order on ties.
    pub fn observe_actors(&self, generation: u64, query: &ActorQuery) -> Result<Value, String> {
        let index_of = |id: &str| {
            self.actor_lookup
                .get(id)
                .copied()
                .filter(|_| !id.is_empty() && id != "*")
                .ok_or_else(|| format!("unknown observation target {id}"))
        };
        let mut selected = Vec::new();
        if let Some(ids) = &query.actor_ids {
            let mut seen = std::collections::HashSet::new();
            for id in ids {
                let index = index_of(id)?;
                if !seen.insert(index) {
                    return Err(format!("duplicate observation target {id}"));
                }
                selected.push(index);
            }
        } else {
            selected.extend(0..self.actors.len());
        }
        let frame = self.interaction_poses();
        let pose = |index: usize| {
            frame
                .as_ref()
                .and_then(|f| f.actors.get(index))
                .filter(|p| p.actor_index == index)
        };
        let position = |index: usize| {
            pose(index).map_or(self.actors[index].position, |p| p.root.w_axis.truncate())
        };
        let read = |index: usize| self.control_actor_at(index, query.catalog, pose(index));
        let actors = if let Some(near) = &query.near {
            if !near.radius.is_finite() || near.radius < 0. {
                return Err("radius must be finite and non-negative".into());
            }
            let anchor = index_of(&near.actor_id)?;
            let origin = position(anchor).as_dvec3();
            let mut ranked = Vec::new();
            for i in selected {
                if i == anchor {
                    continue;
                }
                let distance = origin.distance(position(i).as_dvec3());
                if distance <= near.radius {
                    ranked.push((i, distance));
                }
            }
            ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
            if let Some(limit) = near.limit {
                ranked.truncate(limit as usize);
            }
            let mut output = Vec::with_capacity(ranked.len());
            for (index, distance) in ranked {
                let mut actor = read(index)?;
                actor["distance"] = json!(distance);
                output.push(actor);
            }
            output
        } else {
            selected
                .into_iter()
                .map(read)
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok(json!({
            "ok": true, "cursor": self.control_cursor(generation),
            "timeMs": self.time_ms, "paused": self.paused, "actors": actors,
        }))
    }

    /// The host supplies the current load generation. The revision invalidates
    /// stale decisions even if an override or another controller acted at dt=0.
    pub fn control_cursor(&self, generation: u64) -> String {
        format!("{generation}:{}", self.control_revision)
    }

    /// An explicit pass consumes the same turn token as a nonempty batch.
    pub fn pass_turn(&mut self) {
        self.control_revision = self.control_revision.wrapping_add(1);
    }

    pub fn control_actor(&self, id: &str, catalog: bool) -> Result<Value, String> {
        let &i = self
            .actor_lookup
            .get(id)
            .ok_or_else(|| format!("unknown actor {id}"))?;
        let frame = self.interaction_poses();
        let pose = frame
            .as_ref()
            .and_then(|f| f.actors.get(i))
            .filter(|p| p.actor_index == i);
        self.control_actor_at(i, catalog, pose)
    }

    fn control_actor_at(
        &self,
        i: usize,
        catalog: bool,
        pose: Option<&super::ActorPose>,
    ) -> Result<Value, String> {
        let spec = &self.bundle.actors[i];
        let id = spec.id.as_str();
        let state = &self.actors[i];
        let mut observation = json!({
            "id": id,
            "position": pose.map_or(state.position,|p|p.root.w_axis.truncate()).to_array(),
            "yaw": state.yaw,
            "scale": state.scale,
            "requestedClip": pose.map_or_else(|| state.requested_clip(),|p|p.requested.as_str()),
            "clockMs": pose.map_or(state.clip_clock_ms, |p|p.clock_ms),
            "controllable": spec.behavior.is_stationary(),
            "state": state.agent.state,
            "spawned": state.spawned
        });
        if let Some((position, yaw, scale, remaining)) = state.movement_target() {
            observation["movement"] = json!({ "position": position, "yaw": yaw, "scale": scale, "remainingMs": remaining });
        }
        if let Some((index, length, priority)) = state.sequence_status() {
            observation["sequence"] =
                json!({ "index": index, "length": length, "priority": priority });
        }
        if catalog {
            let rig = &self.bundle.rigs[*self.rig_lookup.get(&spec.rig_id).ok_or("missing rig")?];
            let base;
            let parameters = if let Some(p) = pose {
                &p.resolved_params
            } else {
                base = self.base_actor_params(id);
                &base
            };
            observation["parameters"] = json!(parameters
                .iter()
                .filter(|p| p.allow_host)
                .collect::<Vec<_>>());
            observation["clips"] = json!(rig.clips.iter().map(|c| &c.id).collect::<Vec<_>>());
            observation["sockets"] = json!(rig.sockets.iter().map(|s| &s.id).collect::<Vec<_>>());
            observation["bones"] = json!(rig.bones.iter().map(|b| &b.id).collect::<Vec<_>>());
        }
        Ok(observation)
    }

    /// Only unambiguous single-instance instructions are accepted from a controller.
    /// World edits, camera, authoring and simulation clocks stay with the host.
    pub fn validate_agent_packet(&self, packet: &HostPacket) -> Result<(), String> {
        let id = match packet {
            HostPacket::SetActorTransform { actor_id, .. }
            | HostPacket::ResetActorTransform { actor_id }
            | HostPacket::PlayActorSequence { actor_id, .. }
            | HostPacket::PlayActorClip { actor_id, .. }
            | HostPacket::SeekActorTimeMs { actor_id, .. }
            | HostPacket::SetAgentParam { actor_id, .. }
            | HostPacket::ClearAgentParam { actor_id, .. }
            | HostPacket::SetAgentState { actor_id, .. } => actor_id,
            _ => return Err("command requires host authority".into()),
        };
        let &index = self
            .actor_lookup
            .get(id)
            .filter(|_| id.as_str() != "*")
            .ok_or_else(|| format!("expected one known actor, got {id:?}"))?;
        if let HostPacket::SetAgentParam { name, .. } | HostPacket::ClearAgentParam { name, .. } =
            packet
        {
            if !self
                .declared_parameter(index, name)
                .is_some_and(|p| p.allow_host)
            {
                return Err(format!("parameter {name:?} is not exposed for {id}"));
            }
        }
        if let HostPacket::PlayActorClip { clip_id, .. } = packet {
            let spec = &self.bundle.actors[index];
            if !self.rig_lookup.get(&spec.rig_id).is_some_and(|&ri| {
                self.bundle.rigs[ri]
                    .clips
                    .iter()
                    .any(|clip| clip.id == *clip_id)
            }) {
                return Err(format!("unknown clip {clip_id:?} for {id}"));
            }
        }
        self.validate_packet(packet)
    }
}
