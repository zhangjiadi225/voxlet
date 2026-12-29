//! Speculative evaluations share the loaded scene, compiled rigs and lookup
//! tables. Only a positive delta can change actor runtime and transient motion.
use super::{ObservedFrame, VoxletSimulation};
use crate::{preview::BonePreview, CameraState};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

/// State common to a tentative take and a rendered preview. The caller saves
/// the affected actors (one for a take, all for an advance, none for a redraw).
pub(super) struct FrameCheckpoint {
    time_ms: u64,
    clock_remainder_ms: f64,
    frame_id: u64,
    control_revision: u64,
    paused: bool,
    camera: CameraState,
    camera_goal: Option<CameraState>,
    tour_playing: bool,
    parallax_strength: f32,
    surfel_lod_bias: f32,
    secondary_motion_enabled: bool,
    bone_previews: HashMap<String, BonePreview>,
    active_cue_flags: Vec<bool>,
    active_contacts: Vec<bool>,
    pending: usize,
}

impl FrameCheckpoint {
    pub(super) fn capture(sim: &VoxletSimulation) -> Self {
        Self {
            time_ms: sim.time_ms,
            clock_remainder_ms: sim.clock_remainder_ms,
            frame_id: sim.frame_id,
            control_revision: sim.control_revision,
            paused: sim.paused,
            camera: sim.camera,
            camera_goal: sim.camera_goal,
            tour_playing: sim.tour_playing,
            parallax_strength: sim.parallax_strength,
            surfel_lod_bias: sim.surfel_lod_bias,
            secondary_motion_enabled: sim.secondary_motion_enabled,
            bone_previews: sim.bone_previews.clone(),
            active_cue_flags: sim.active_cue_flags.clone(),
            active_contacts: sim.active_contacts.clone(),
            pending: sim.pending_events.len(),
        }
    }

    pub(super) fn discard_notifications(&self, sim: &mut VoxletSimulation) {
        // Animation orders only the newly appended suffix. Preserve the
        // original queue, including notifications the host has yet to drain.
        sim.pending_events.truncate(self.pending);
        sim.active_contacts.clone_from(&self.active_contacts);
        sim.active_cue_flags.clone_from(&self.active_cue_flags);
    }

    pub(super) fn restore(self, sim: &mut VoxletSimulation) {
        self.discard_notifications(sim);
        sim.time_ms = self.time_ms;
        sim.clock_remainder_ms = self.clock_remainder_ms;
        sim.frame_id = self.frame_id;
        sim.control_revision = self.control_revision;
        sim.paused = self.paused;
        sim.camera = self.camera;
        sim.camera_goal = self.camera_goal;
        sim.tour_playing = self.tour_playing;
        sim.parallax_strength = self.parallax_strength;
        sim.surfel_lod_bias = self.surfel_lod_bias;
        sim.secondary_motion_enabled = self.secondary_motion_enabled;
        sim.bone_previews = self.bone_previews;
    }
}

impl VoxletSimulation {
    /// Sample one manual render from the current playhead without committing
    /// the step or consuming events and queued bursts. A positive delta uses
    /// the signed playback rate even while paused. Zero holds camera tweens.
    /// The returned frame ID predicts the next draw and must never be used as
    /// proof of a committed frame, e.g. for pointer hits or persisted effects.
    pub fn preview_rendered(&mut self, dt_ms: f32) -> ObservedFrame {
        let previous = FrameCheckpoint::capture(self);
        let sample = if dt_ms > 0. {
            let actors = self.actors.clone();
            let bubbles = self.speech_bubbles.clone();
            let shatter = (
                self.shatter_manual,
                self.shatter_pulse_ms,
                self.shatter_phase,
            );
            self.paused = false;
            let sample = self.step_rendered(dt_ms);
            self.actors = actors;
            self.speech_bubbles = bubbles;
            (
                self.shatter_manual,
                self.shatter_pulse_ms,
                self.shatter_phase,
            ) = shatter;
            sample
        } else {
            self.evaluate_rendered()
        };
        previous.restore(self);
        // snapshot_with_poses transfers the pending burst queue into the frame.
        self.particle_bursts
            .clone_from(&sample.frame.particle_bursts);
        sample
    }
}
