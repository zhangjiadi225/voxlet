//! Host transport for deterministic animation. A group seek changes the world
//! clock, but leaves placements, independent clock overrides and other groups alone.
use crate::{camera::advance_camera_track, PacketEffect, Reporter, VoxletSimulation};

#[cfg(test)]
mod tests;

pub(crate) const MAX_EXACT_MS: u64 = (1 << 53) - 1;

impl VoxletSimulation {
    pub(super) fn timeline_speed(&self, scale: f32) -> Result<f32, String> {
        if !scale.is_finite() {
            return Err("playback speed must be finite".into());
        }
        if scale < 0.
            && self
                .bundle
                .actors
                .iter()
                .any(|a| !a.behavior.is_stationary())
        {
            return Err("reverse playback requires a stationary cast".into());
        }
        Ok(if scale < 0. {
            scale.clamp(-6., -0.1)
        } else {
            scale.clamp(0.1, 6.)
        })
    }

    /// Preflight the entire set before changing any playhead or preview.
    pub(super) fn timeline_targets(
        &self,
        time_ms: u64,
        group: Option<&str>,
    ) -> Result<Vec<usize>, String> {
        if time_ms > MAX_EXACT_MS {
            return Err("timeline time exceeds the exact clock range".into());
        }
        let Some(group) = group else {
            return Ok(Vec::new());
        };
        let mut targets = Vec::new();
        for (idx, spec) in self.bundle.actors.iter().enumerate() {
            if !spec.behavior.is_stationary()
                || (group != "*" && spec.behavior.sync_group() != Some(group))
            {
                continue;
            }
            self.seek_target(
                &spec.id,
                self.actors[idx].requested_clip(),
                time_ms + u64::from(spec.behavior.phase_ms()),
            )?;
            targets.push(idx);
        }
        if targets.is_empty() {
            return Err(format!("unknown or empty timeline group {group}"));
        }
        Ok(targets)
    }

    pub(super) fn seek_timeline(
        &mut self,
        time_ms: u64,
        group: Option<&str>,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let targets = self.timeline_targets(time_ms, group)?;
        let changed = self.time_ms != time_ms || self.clock_remainder_ms != 0.;
        let previous = self.camera;
        self.time_ms = time_ms;
        self.clock_remainder_ms = 0.;
        self.sample_tour();
        report.global(PacketEffect::changed(changed || self.camera != previous));
        for idx in targets {
            let spec = &self.bundle.actors[idx];
            let local = time_ms + u64::from(spec.behavior.phase_ms());
            let id = spec.id.clone();
            let clip = self.actors[idx].requested_clip().to_owned();
            let changed = self.seek_actor_time_ms_changed(&id, &clip, local)?;
            report.actor(&id, PacketEffect::changed(changed));
        }
        Ok(())
    }

    fn sample_tour(&mut self) {
        if self.tour_playing {
            advance_camera_track(
                &mut self.camera,
                &mut self.camera_goal,
                true,
                &self.bundle.scroll_tour,
                self.time_ms,
                0.,
            );
        }
    }

    /// Walk clip clocks backwards without integrating physics with negative dt
    /// or emitting forward marker crossings. Each actor retains its own phase.
    pub(super) fn rewind_timeline(&mut self, delta: f64) {
        let clock = self.time_ms as f64 + self.clock_remainder_ms;
        let next = (clock - delta).max(0.);
        self.time_ms = next.round() as u64;
        self.clock_remainder_ms = next - self.time_ms as f64;
        self.sample_tour();
        for (actor, spec) in self.actors.iter_mut().zip(&self.bundle.actors) {
            actor.interrupt_animation(false);
            actor.clear_transition();
            let phase = f64::from(spec.behavior.phase_ms());
            // A manually offset clip may be ahead of the world clock.
            let floor = if (actor.clip_clock_ms - clock - phase).abs() < 1e-4 {
                phase
            } else {
                0.
            };
            actor.clip_clock_ms = (actor.clip_clock_ms - delta).max(floor);
        }
    }
}
