//! Preserve runtime state across edits which add assets or change actor membership.
//! Existing rig definitions, cues, splines and actor identities stay stable.
use super::{
    math, sample_environment_z, ActorAgentState, ActorRuntime, PacketEffect, RigReach,
    VoxletSimulation,
};
use glam::Vec3;
use voxlet_format::{ActorBehavior, SurfaceMode, VoxletLimits, VoxletWorldBundle};

type Placement = ([f32; 3], f32, Option<f32>);

#[derive(Clone, Debug)]
pub(super) struct Movement {
    from: (Vec3, f32, f32),
    to: (Vec3, f32, f32),
    elapsed_ms: f64,
    duration_ms: u32,
}

impl ActorRuntime {
    pub(super) fn advance_placement(&mut self, dt_ms: f32) {
        let Some(movement) = &mut self.movement else {
            return;
        };
        movement.elapsed_ms += f64::from(dt_ms);
        let progress = movement.elapsed_ms / f64::from(movement.duration_ms);
        if progress >= 1. {
            (self.position, self.yaw, self.scale) = movement.to;
            self.movement = None;
            return;
        }
        let t = math::smoothstep(0., 1., progress as f32);
        let (start, yaw, scale) = movement.from;
        let (end, target_yaw, target_scale) = movement.to;
        self.position = start * (1. - t) + end * t;
        self.yaw = math::lerp_angle(math::wrap_angle(yaw), math::wrap_angle(target_yaw), t);
        self.scale = scale * (1. - t) + target_scale * t;
    }

    pub(super) fn movement_target(&self) -> Option<([f32; 3], f32, f32, f64)> {
        let motion = self.movement.as_ref()?;
        let (position, yaw, scale) = motion.to;
        Some((
            position.to_array(),
            yaw,
            scale,
            f64::from(motion.duration_ms) - motion.elapsed_ms,
        ))
    }
}

impl VoxletSimulation {
    /// Placement before secondary motion or director cues. Authored defaults stay in the bundle.
    pub fn actor_transform(&self, id: &str) -> Option<([f32; 3], f32, f32)> {
        let state = self.actors.get(*self.actor_lookup.get(id)?)?;
        Some((state.position.to_array(), state.yaw, state.scale))
    }

    pub(super) fn actor_placement(
        &self,
        actor_id: &str,
        transform: Option<Placement>,
    ) -> Result<(usize, Vec3, f32, f32), String> {
        let idx = *self
            .actor_lookup
            .get(actor_id)
            .filter(|_| actor_id != "*")
            .ok_or_else(|| format!("expected one known actor, got {actor_id}"))?;
        let actor = &self.actors[idx];
        let spec = &self.bundle.actors[actor.spec_idx];
        if !matches!(spec.behavior, ActorBehavior::Stationary { .. }) {
            return Err(format!(
                "actor {actor_id} is controlled by a path or formation"
            ));
        }
        if transform.is_some_and(|(_, _, scale)| scale.is_some_and(|s| !s.is_finite() || s <= 0.)) {
            return Err(format!(
                "scale must be positive and finite for actor {actor_id}"
            ));
        }
        let (position, yaw, scale) = transform.unwrap_or_else(|| {
            let [x, y, z] = spec.initial_position;
            let z = sample_environment_z(&self.bundle.environment, x, y, z, spec.surface_mode);
            ([x, y, z], spec.initial_yaw, Some(spec.scale))
        });
        let position = Vec3::from_array(position);
        if !position.is_finite() || !yaw.is_finite() {
            return Err(format!("non-finite transform for actor {actor_id}"));
        }
        Ok((idx, position, yaw, scale.unwrap_or(actor.scale)))
    }

    pub(super) fn place_actor(
        &mut self,
        id: &str,
        transform: Option<Placement>,
        duration_ms: u32,
    ) -> Result<PacketEffect, String> {
        let (index, position, yaw, scale) = self.actor_placement(id, transform)?;
        let state = &mut self.actors[index];
        let from = (state.position, state.yaw, state.scale);
        let to = (position, yaw, scale);
        if duration_ms > 0 && from != to {
            state.movement = Some(Box::new(Movement {
                from,
                to,
                duration_ms,
                elapsed_ms: 0.,
            }));
            return Ok(PacketEffect::Queued);
        }
        let cancelled = state.movement.take().is_some();
        let changed = from != to || cancelled;
        state.position = position;
        state.yaw = yaw;
        state.scale = scale;
        if changed && !self.speech_bubbles.is_empty() {
            self.refresh_bubble_positions();
        }
        Ok(PacketEffect::changed(changed))
    }

    pub fn is_runtime_actor(&self, id: &str) -> bool {
        self.actor_lookup
            .get(id)
            .is_some_and(|&i| self.actors[i].spawned)
    }

    pub(super) fn spawn_template(
        &self,
        id: &str,
        template: &str,
        position: [f32; 3],
        yaw: f32,
    ) -> Result<usize, String> {
        if id.trim().is_empty()
            || id.trim() != id
            || id == "*"
            || id.chars().any(char::is_control)
            || self.actor_lookup.contains_key(id)
        {
            return Err(format!("expected an unused concrete actor ID, got {id:?}"));
        }
        if self.actors.len() >= VoxletLimits::default().max_actors {
            return Err("scene actor limit reached".into());
        }
        let (idx, _, _, _) = self.actor_placement(template, Some((position, yaw, None)))?;
        let spec = &self.bundle.actors[idx];
        if !self.rig_lookup.contains_key(&spec.rig_id) {
            return Err(format!("missing rig for template {template}"));
        }
        Ok(idx)
    }

    // A template supplies authored visuals and defaults, never its live clip, overrides or equipment.
    // No scene reload, new geometry or reset of unrelated animation clocks.
    pub(super) fn spawn_actor(
        &mut self,
        id: &str,
        template: &str,
        position: [f32; 3],
        yaw: f32,
    ) -> Result<(), String> {
        let source = self.spawn_template(id, template, position, yaw)?;
        let mut spec = self.bundle.actors[source].clone();
        let ActorBehavior::Stationary {
            clip_id,
            phase_offset_ms,
        } = &spec.behavior
        else {
            unreachable!("spawn_template validated stationary ownership")
        };
        spec.id = id.to_owned();
        spec.initial_position = position;
        spec.initial_yaw = yaw;
        spec.surface_mode = SurfaceMode::Free3D;
        let rig = &self.bundle.rigs[self.rig_lookup[&spec.rig_id]];
        let parts = Self::default_socket_parts(rig);
        let idx = self.actors.len();
        // The initial loader defers reach computation for one- and two-actor scenes.
        // Populate those radii before switching on multi-actor culling.
        if idx == 2 {
            for (i, existing) in self.bundle.actors.iter().enumerate() {
                let Some(&ri) = self.rig_lookup.get(&existing.rig_id) else {
                    continue;
                };
                let reach = RigReach::new(
                    &self.bundle,
                    &self.bundle.rigs[ri],
                    &self.compiled_rigs[ri],
                    &self.brick_lookup,
                    &self.card_lookup,
                    &self.surfel_lookup,
                );
                self.actors[i].visual_radius = reach.actor_radius(
                    existing,
                    &self.actors[i].visual_overrides,
                    &self.bundle,
                    &self.brick_lookup,
                );
            }
        }
        let motion_seed = self
            .actors
            .iter()
            .map(|state| state.motion_seed)
            .max()
            .map_or(0, |last| last.wrapping_add(1));
        self.actors.push(ActorRuntime {
            spawned: true,
            motion_seed,
            scale: spec.scale,
            spec_idx: idx,
            visual_overrides: self.actors[source].visual_overrides.clone(),
            visual_radius: self.actors[source].visual_radius,
            position: position.into(),
            yaw,
            active_clip_id: clip_id.clone(),
            clip_clock_ms: f64::from(*phase_offset_ms),
            ..Default::default()
        });
        self.socket_explicit.push(vec![false; parts.len()]);
        self.socket_parts.push(parts);
        self.agent_states.push(ActorAgentState::default());
        self.actor_lookup.insert(spec.id.clone(), idx);
        self.bundle.actors.push(spec);
        self.roster_revision = self.roster_revision.wrapping_add(1);
        if let Some(default) = self
            .state_machine
            .as_ref()
            .map(|machine| machine.default_state)
        {
            self.apply_agent_state_to_actor(idx, default);
        }
        Ok(())
    }

    pub(super) fn default_socket_parts(rig: &voxlet_format::RigTemplate) -> Vec<Option<usize>> {
        rig.sockets
            .iter()
            .map(|s| {
                let id = s.default_part_id.as_deref()?;
                s.allowed_parts.iter().position(|part| part.id == id)
            })
            .collect()
    }

    pub(super) fn spawned_index(&self, id: &str) -> Result<usize, String> {
        self.actor_lookup
            .get(id)
            .copied()
            .filter(|&i| self.actors[i].spawned)
            .ok_or_else(|| format!("despawn requires a runtime instance, got {id}"))
    }

    pub(super) fn despawn_actor(&mut self, id: &str) -> Result<(), String> {
        let idx = self.spawned_index(id)?;
        self.forget_animation(id);
        self.speech_bubbles.retain(|bubble| bubble.actor_id != id);
        self.actor_lookup.remove(id);
        self.bundle.actors.remove(idx);
        self.roster_revision = self.roster_revision.wrapping_add(1);
        self.actors.remove(idx);
        self.agent_states.remove(idx);
        self.socket_parts.remove(idx);
        self.socket_explicit.remove(idx);
        // Preserve draw and broadcast order. Both preview tables use actor slots.
        self.bone_previews.remove(&idx);
        self.layer_overrides.remove(&idx);
        for i in idx..self.actors.len() {
            self.actors[i].spec_idx = i;
            *self
                .actor_lookup
                .get_mut(&self.bundle.actors[i].id)
                .unwrap() = i;
            if let Some(preview) = self.bone_previews.remove(&(i + 1)) {
                self.bone_previews.insert(i, preview);
            }
            if let Some(edits) = self.layer_overrides.remove(&(i + 1)) {
                self.layer_overrides.insert(i, edits);
            }
        }
        Ok(())
    }

    /// Use for additive imports, placing/removing actors and updating initial
    /// transforms. Loading a different scene still requires a fresh simulation.
    pub fn reconcile_members(&mut self, bundle: VoxletWorldBundle) {
        let mut next = Self::new(bundle);
        let mut new_indices = Vec::new();
        let mut next_seed = self
            .actors
            .iter()
            .map(|actor| actor.motion_seed)
            .max()
            .map_or(0, |last| last.wrapping_add(1));
        for i in 0..next.bundle.actors.len() {
            let spec = &next.bundle.actors[i];
            let Some(&j) = self
                .actor_lookup
                .get(&spec.id)
                .filter(|&&j| self.bundle.actors[j].rig_id == spec.rig_id)
            else {
                next.actors[i].motion_seed = next_seed;
                next_seed = next_seed.wrapping_add(1);
                new_indices.push(i);
                continue;
            };
            let old = &self.bundle.actors[j];
            let state = &mut next.actors[i];
            let mut preserved = self.actors[j].clone();
            preserved.spec_idx = i;
            preserved.visual_radius = state.visual_radius;
            preserved.visual_overrides = std::mem::take(&mut state.visual_overrides);
            if old.initial_position != spec.initial_position
                || old.initial_yaw != spec.initial_yaw
                || old.scale != spec.scale
                || !matches!(spec.behavior, ActorBehavior::Stationary { .. })
            {
                preserved.movement = None;
            }
            if old.initial_position != spec.initial_position {
                preserved.position = state.position;
            }
            if old.initial_yaw != spec.initial_yaw {
                preserved.yaw = state.yaw;
            }
            if old.scale != spec.scale {
                preserved.scale = state.scale;
            }
            let palette = std::mem::take(&mut preserved.palette_override);
            *state = preserved;
            next.agent_states[i] = self.agent_states[j].clone();
            if let Some(edits) = self.layer_overrides.remove(&j) {
                next.layer_overrides.insert(i, edits);
            }
            let id = spec.id.clone();
            if !palette.is_empty() {
                // A replacement visual may no longer use the same material slots.
                next.apply_packet(crate::packet::HostPacket::SetActorPalette {
                    actor_id: id.clone(),
                    remap: palette,
                });
            }
            for socket in self.actor_sockets(&id).into_iter().filter(|s| s.explicit) {
                next.apply_packet(crate::packet::HostPacket::SetSocketPart {
                    actor_id: id.clone(),
                    socket_id: socket.id,
                    part_id: socket.active_part_id,
                });
            }
        }
        let discarded: Vec<_> = self
            .bundle
            .actors
            .iter()
            .filter(|actor| {
                !next
                    .actor_lookup
                    .get(&actor.id)
                    .is_some_and(|&idx| next.bundle.actors[idx].rig_id == actor.rig_id)
            })
            .map(|actor| actor.id.clone())
            .collect();
        if !new_indices.is_empty()
            || !discarded.is_empty()
            || self
                .bundle
                .actors
                .iter()
                .zip(&next.bundle.actors)
                .any(|(a, b)| a.id != b.id)
        {
            self.roster_revision = self.roster_revision.wrapping_add(1);
        }
        for id in discarded {
            self.forget_animation(&id);
        }
        self.speech_bubbles
            .retain(|b| next.actor_lookup.contains_key(&b.actor_id));
        self.control_revision = self.control_revision.wrapping_add(1);
        self.bundle = next.bundle;
        self.brick_lookup = next.brick_lookup;
        self.brick_materials = next.brick_materials;
        self.card_lookup = next.card_lookup;
        self.surfel_lookup = next.surfel_lookup;
        self.weight_ramps = next.weight_ramps;
        self.rig_lookup = next.rig_lookup;
        self.compiled_rigs = next.compiled_rigs;
        self.spline_lookup = next.spline_lookup;
        self.actor_lookup = next.actor_lookup;
        self.actors = next.actors;
        self.bone_previews.clear();
        self.layer_overrides = next.layer_overrides;
        self.socket_parts = next.socket_parts;
        self.socket_explicit = next.socket_explicit;
        self.agent_states = next.agent_states;
        if let Some(default) = self
            .state_machine
            .as_ref()
            .map(|machine| machine.default_state)
        {
            for index in new_indices {
                self.apply_agent_state_to_actor(index, default);
            }
        }
        self.refresh_bubble_positions();
    }
}
