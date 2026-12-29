//! Preserve runtime state across edits which add assets or change actor membership.
//! Existing rig definitions, cues, splines and actor identities stay stable.
use super::{
    math, sample_environment_z, ActorRuntime, CompiledRig, PacketEffect, RigReach, VoxletSimulation,
};
use glam::Vec3;
use std::collections::{BTreeSet, HashMap};
use voxlet_format::{SceneActorSpec, SurfaceMode, VoxletLimits, VoxletWorldBundle};

#[cfg(test)]
mod tests;

type Placement = ([f32; 3], f32, Option<f32>);

#[derive(Clone, Debug)]
pub(super) struct Movement {
    from: (Vec3, f32, f32),
    to: (Vec3, f32, f32),
    elapsed_ms: f64,
    duration_ms: u32,
}

impl ActorRuntime {
    fn reconcile_placement(&mut self, old: &SceneActorSpec, spec: &SceneActorSpec, state: &Self) {
        if old.initial_position != spec.initial_position
            || old.initial_yaw != spec.initial_yaw
            || old.scale != spec.scale
            || !spec.behavior.is_stationary()
        {
            self.movement = None;
        }
        if old.initial_position != spec.initial_position {
            self.position = state.position;
        }
        if old.initial_yaw != spec.initial_yaw {
            self.yaw = state.yaw;
        }
        if old.scale != spec.scale {
            self.scale = state.scale;
        }
    }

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
        let spec = &self.bundle.actors[idx];
        if !spec.behavior.is_stationary() {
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
        spec.id = id.to_owned();
        spec.initial_position = position;
        spec.initial_yaw = yaw;
        spec.surface_mode = SurfaceMode::Free3D;
        let rig = &self.bundle.rigs[self.rig_lookup[&spec.rig_id]];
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
        let mut actor =
            ActorRuntime::new(idx, &spec, &self.bundle.environment, &self.spline_lookup);
        if spec.behavior.sync_group().is_some() {
            actor.clip_clock_ms += self.time_ms as f64 + self.clock_remainder_ms;
        }
        actor.spawned = true;
        actor.motion_seed = self.next_motion_seed();
        actor.visual_overrides = self.actors[source].visual_overrides.clone();
        actor.visual_radius = self.actors[source].visual_radius;
        actor.init_sockets(rig);
        self.actors.push(actor);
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

    fn next_motion_seed(&self) -> usize {
        self.actors
            .iter()
            .map(|actor| actor.motion_seed)
            .max()
            .map_or(0, |last| last.wrapping_add(1))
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
        self.rebind_interactions();
        self.bone_previews.remove(id);
        // Remove in order. The only slots to update are the ID lookups.
        for (i, spec) in self.bundle.actors.iter().enumerate().skip(idx) {
            *self.actor_lookup.get_mut(&spec.id).unwrap() = i;
        }
        Ok(())
    }

    /// Use for additive imports, placing/removing actors and updating initial
    /// transforms. Loading a different scene still requires a fresh simulation.
    pub fn reconcile_members(&mut self, bundle: VoxletWorldBundle) {
        self.reconcile_cast(bundle, &Default::default());
    }

    /// An edited source, clock or fitting invalidates that actor's live state.
    /// Preserve the clock and overrides of other instances, including after reorder.
    pub fn reconcile_cast(&mut self, bundle: VoxletWorldBundle, reset: &BTreeSet<String>) {
        let mut next = Self::new(bundle);
        let mut new_indices = Vec::new();
        let mut next_seed = self.next_motion_seed();
        for i in 0..next.bundle.actors.len() {
            let spec = &next.bundle.actors[i];
            let Some(&j) = self.actor_lookup.get(&spec.id).filter(|&&j| {
                !reset.contains(&spec.id) && self.bundle.actors[j].rig_id == spec.rig_id
            }) else {
                // A newly resident group member joins the live scene clock.
                if spec.behavior.sync_group().is_some() {
                    next.actors[i].clip_clock_ms += self.time_ms as f64 + self.clock_remainder_ms;
                }
                next.actors[i].motion_seed = next_seed;
                next_seed = next_seed.wrapping_add(1);
                new_indices.push(i);
                continue;
            };
            let old = &self.bundle.actors[j];
            let state = &mut next.actors[i];
            // Only explicit choices survive. A replacement rig may have different
            // socket defaults, bone indices or available drawings.
            let old_rig = self
                .rig_lookup
                .get(&old.rig_id)
                .map(|&ri| &self.bundle.rigs[ri]);
            let sockets = old_rig
                .map(|rig| self.actors[j].explicit_equipment(rig))
                .unwrap_or_default();
            let mut preserved = std::mem::take(&mut self.actors[j]);
            let edits = std::mem::take(&mut preserved.layer_overrides);
            preserved.socket_parts = std::mem::take(&mut state.socket_parts);
            preserved.socket_explicit = std::mem::take(&mut state.socket_explicit);
            preserved.visual_radius = state.visual_radius;
            preserved.visual_overrides = std::mem::take(&mut state.visual_overrides);
            preserved.reconcile_placement(old, spec, state);
            let palette = std::mem::take(&mut preserved.palette_override);
            let pose_layers = preserved.pose_layers.take();
            let joint_springs = preserved.joint_springs.take();
            *state = preserved;
            let id = spec.id.clone();
            // Rebind the complete selection by name. A new rig can make
            // previously disjoint roots overlap or remove a required track.
            if let Some(layers) = pose_layers {
                let (legacy, timed) = layers.specs();
                if let Ok((_, bound)) =
                    next.pose_layers_target(&id, legacy.as_ref(), timed.as_deref())
                {
                    next.actors[i].pose_layers = bound;
                }
            }
            if let Some(joints) = joint_springs {
                if let Ok((_, bound)) = next.joint_springs_target(&id, &joints.specs()) {
                    next.actors[i].joint_springs = bound;
                }
            }
            if !palette.is_empty() {
                // A replacement visual may no longer use the same material slots.
                next.apply_packet(crate::packet::HostPacket::SetActorPalette {
                    actor_id: id.clone(),
                    remap: palette,
                });
            }
            for (socket, part) in sockets {
                next.apply_packet(crate::packet::HostPacket::SetSocketPart {
                    actor_id: id.clone(),
                    socket_id: socket.to_owned(),
                    part_id: part.map(str::to_owned),
                });
            }
            if let Some(rig) = old_rig {
                for (index, edit) in edits {
                    if let Some(bone) = rig.bones.get(index) {
                        // Discard obsolete edits using the normal part and frame checks.
                        let _ = next.set_layer_override(&id, &bone.id, Some(edit));
                    }
                }
            }
        }
        if self.bundle.environment.interactions.contacts
            != next.bundle.environment.interactions.contacts
        {
            self.active_contacts = next.active_contacts;
            self.pending_events
                .retain(|e| !matches!(e, crate::packet::EngineEvent::ContactChanged { .. }));
        }
        let previous = std::mem::replace(&mut self.bundle, next.bundle);
        self.brick_lookup = next.brick_lookup;
        self.brick_materials = next.brick_materials;
        self.card_lookup = next.card_lookup;
        self.surfel_lookup = next.surfel_lookup;
        self.weight_ramps = next.weight_ramps;
        self.rig_lookup = next.rig_lookup;
        self.compiled_rigs = next.compiled_rigs;
        self.interaction_plan = next.interaction_plan;
        self.spline_lookup = next.spline_lookup;
        self.actor_lookup = next.actor_lookup;
        self.actors = next.actors;
        self.finish_roster(previous.actors, reset, new_indices);
    }

    /// Update an already validated roster against the *same* resident assets.
    /// Only actor slots move. Compiled rigs, particle arrays, ramps and lookup
    /// tables stay in place. Include changed clock or fitting IDs in reset.
    pub fn reconcile_actor_specs(&mut self, specs: Vec<SceneActorSpec>, reset: &BTreeSet<String>) {
        let mut actors = Vec::with_capacity(specs.len());
        let mut lookup = HashMap::with_capacity(specs.len());
        let mut new_indices = Vec::new();
        let mut next_seed = self.next_motion_seed();
        let mut reaches = HashMap::new();
        for (i, spec) in specs.iter().enumerate() {
            lookup.insert(spec.id.clone(), i);
            let retained = self.actor_lookup.get(&spec.id).copied().filter(|&j| {
                !reset.contains(&spec.id) && self.bundle.actors[j].rig_id == spec.rig_id
            });
            let mut actor = if let Some(j) = retained {
                let old = &self.bundle.actors[j];
                let mut actor = std::mem::take(&mut self.actors[j]);
                if old.initial_position != spec.initial_position
                    || old.initial_yaw != spec.initial_yaw
                    || old.scale != spec.scale
                    || !spec.behavior.is_stationary()
                {
                    let defaults =
                        ActorRuntime::new(i, spec, &self.bundle.environment, &self.spline_lookup);
                    actor.reconcile_placement(old, spec, &defaults);
                }
                actor
            } else {
                let mut actor =
                    ActorRuntime::new(i, spec, &self.bundle.environment, &self.spline_lookup);
                if spec.behavior.sync_group().is_some() {
                    actor.clip_clock_ms += self.time_ms as f64 + self.clock_remainder_ms;
                }
                actor.motion_seed = next_seed;
                next_seed = next_seed.wrapping_add(1);
                new_indices.push(i);
                actor
            };
            if let Some(&ri) = self.rig_lookup.get(&spec.rig_id) {
                let rig = &self.bundle.rigs[ri];
                if retained.is_none() {
                    actor.init_sockets(rig);
                }
                let visuals = retained.is_none_or(|j| {
                    !spec.visual_overrides.is_empty()
                        || !self.bundle.actors[j].visual_overrides.is_empty()
                });
                if visuals {
                    actor.visual_overrides = CompiledRig::overrides(rig, spec);
                }
                // Reach is first needed when the third actor enters. A new
                // costume can change it even when its underlying rig is shared.
                if specs.len() <= 2 {
                    actor.visual_radius = 0.;
                } else if visuals || self.bundle.actors.len() <= 2 {
                    let reach = reaches.entry(ri).or_insert_with(|| {
                        RigReach::new(
                            &self.bundle,
                            rig,
                            &self.compiled_rigs[ri],
                            &self.brick_lookup,
                            &self.card_lookup,
                            &self.surfel_lookup,
                        )
                    });
                    actor.visual_radius = reach.actor_radius(
                        spec,
                        &actor.visual_overrides,
                        &self.bundle,
                        &self.brick_lookup,
                    );
                }
            }
            actors.push(actor);
        }
        let previous = std::mem::replace(&mut self.bundle.actors, specs);
        self.actors = actors;
        self.actor_lookup = lookup;
        self.rebind_interactions();
        self.finish_roster(previous, reset, new_indices);
    }

    fn rebind_interactions(&mut self) {
        self.interaction_plan = self
            .bundle
            .environment
            .interactions
            .plan(&self.bundle, &Default::default())
            .unwrap_or_default();
    }

    fn finish_roster(
        &mut self,
        previous: Vec<SceneActorSpec>,
        reset: &BTreeSet<String>,
        new_indices: Vec<usize>,
    ) {
        self.roster_revision = self.roster_revision.wrapping_add(1);
        for actor in previous {
            if reset.contains(&actor.id)
                || !self
                    .actor_lookup
                    .get(&actor.id)
                    .is_some_and(|&idx| self.bundle.actors[idx].rig_id == actor.rig_id)
            {
                self.forget_animation(&actor.id);
            }
        }
        self.speech_bubbles.retain(|b| {
            !reset.contains(&b.actor_id) && self.actor_lookup.contains_key(&b.actor_id)
        });
        self.control_revision = self.control_revision.wrapping_add(1);
        if self.time_scale < 0.
            && self
                .bundle
                .actors
                .iter()
                .any(|actor| !actor.behavior.is_stationary())
        {
            self.time_scale = -self.time_scale;
        }
        self.bone_previews.clear();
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
