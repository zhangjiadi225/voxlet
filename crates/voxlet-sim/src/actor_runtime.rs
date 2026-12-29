//! Shared actor initialization for scene loads, template spawns, and clock resets.
use super::{sample_environment_z, ActorRuntime, CompiledSpline};
use glam::Vec3;
use std::collections::{BTreeMap, HashMap};
use voxlet_format::{ActorBehavior, EnvironmentSpec, RigTemplate, SceneActorSpec};

#[cfg(test)]
mod tests;

impl ActorRuntime {
    pub(super) fn new(
        idx: usize,
        spec: &SceneActorSpec,
        environment: &EnvironmentSpec,
        splines: &HashMap<String, CompiledSpline>,
    ) -> Self {
        let mut actor = Self {
            motion_seed: idx,
            ..Self::default()
        };
        actor.reset_playback(idx, spec, environment, splines);
        actor
    }

    pub(super) fn init_sockets(&mut self, rig: &RigTemplate) {
        self.socket_parts = rig
            .sockets
            .iter()
            .map(|socket| {
                let id = socket.default_part_id.as_deref()?;
                socket.allowed_parts.iter().position(|part| part.id == id)
            })
            .collect();
        self.socket_explicit = vec![false; self.socket_parts.len()];
    }

    /// Resolve only explicit choices to their stable names. A detached part
    /// has a present key with no value, unlike an inherited default.
    pub(super) fn explicit_equipment<'a>(
        &self,
        rig: &'a RigTemplate,
    ) -> BTreeMap<&'a str, Option<&'a str>> {
        rig.sockets
            .iter()
            .enumerate()
            .filter(|(i, _)| self.socket_explicit[*i])
            .map(|(i, socket)| {
                let part = self.socket_parts[i].map(|p| socket.allowed_parts[p].id.as_str());
                (socket.id.as_str(), part)
            })
            .collect()
    }

    /// Rewind the authored trajectory and clip clock in place. Keep bound
    /// visuals, actor controls, marker tracks and the current pose layer.
    pub(super) fn reset_playback(
        &mut self,
        idx: usize,
        spec: &SceneActorSpec,
        environment: &EnvironmentSpec,
        splines: &HashMap<String, CompiledSpline>,
    ) {
        self.interrupt_animation(false);
        self.clear_transition();
        self.movement = None;
        self.particle_motion = None;
        self.stop_hold_remaining_ms = 0.;
        self.last_stop_idx = None;
        self.palette_override.clear();
        self.scale = spec.scale;
        self.pitch = 0.;
        self.roll = 0.;
        self.position = Vec3::from_array(spec.initial_position);
        self.yaw = spec.initial_yaw;
        let (clip, clock_ms, progress, path) = match &spec.behavior {
            ActorBehavior::Stationary {
                clip_id,
                phase_offset_ms,
            }
            | ActorBehavior::Synced {
                clip_id,
                phase_offset_ms,
                ..
            } => (clip_id, f64::from(*phase_offset_ms), 0., None),
            ActorBehavior::SplinePatrol {
                spline_id,
                initial_progress_u,
                lateral_offset,
                walk_clip_id,
                ..
            } => (
                walk_clip_id,
                (idx as f64 * 173.) % 1200.,
                *initial_progress_u,
                Some((spline_id, *lateral_offset)),
            ),
            ActorBehavior::FormationFollow {
                spline_id,
                progress_delta_u,
                lateral_offset,
                active_clip_id,
                ..
            } => (
                active_clip_id,
                (idx as f64 * 211.) % 900.,
                progress_delta_u.rem_euclid(1.),
                Some((spline_id, *lateral_offset)),
            ),
        };
        self.active_clip_id
            .clone_from(self.override_clip_id.as_ref().unwrap_or(clip));
        self.clip_clock_ms = clock_ms;
        self.progress_u = progress;
        if let Some((spline, offset)) =
            path.and_then(|(id, offset)| splines.get(id).map(|s| (s, offset)))
        {
            (self.position, self.yaw) = spline.sample(progress, offset);
        }
        self.position.z = sample_environment_z(
            environment,
            self.position.x,
            self.position.y,
            self.position.z,
            spec.surface_mode,
        );
    }

    pub(super) fn clear_transition(&mut self) {
        self.transition_from_clip_id = None;
        self.transition_from_clock_ms = 0.;
        self.transition_from_frames.clear();
        self.transition_from_frame = None;
        self.transition_elapsed_ms = 0.;
        self.transition_duration_ms = 0.;
    }

    pub(super) fn seek(&mut self, clip_id: &str, clock_ms: f64) {
        self.interrupt_animation(false);
        self.clear_transition();
        self.override_clip_id = Some(clip_id.into());
        self.active_clip_id = clip_id.into();
        self.clip_clock_ms = clock_ms;
    }

    pub(super) fn requested_clip(&self) -> &str {
        self.override_clip_id
            .as_deref()
            .unwrap_or(&self.active_clip_id)
    }
}
