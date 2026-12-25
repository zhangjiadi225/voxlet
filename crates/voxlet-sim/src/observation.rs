//! Opt-in captures of one actual simulation evaluation. No shadow animation evaluator.
use super::{HostPacket, SimFrameSnapshot, VoxletSimulation};
use glam::Mat4;
use std::ops::Range;

pub struct ObservedFrame {
    pub frame: SimFrameSnapshot,
    pub actors: Vec<ActorPose>,
}

#[derive(Debug)]
pub struct ActorPose {
    pub actor_index: usize,
    pub actor_id: String,
    pub rig_id: String,
    /// Effective request after director and agent overrides.
    pub requested: String,
    /// Includes directional selection. Missing when ordinary playback fell back to clip zero.
    pub resolved: Option<String>,
    pub progress: f32,
    pub clock_ms: f64,
    pub transitioning: bool,
    pub root: Mat4,
    /// Same order as RigTemplate.bones, including empty joints.
    pub bones: Vec<Mat4>,
    pub cards: Range<usize>,
    pub bricks: Range<usize>,
    pub surfels: Range<usize>,
}

impl ObservedFrame {
    pub fn actor(&self, id: &str) -> Result<&ActorPose, String> {
        let pose = self
            .actors
            .iter()
            .find(|a| a.actor_id == id)
            .ok_or_else(|| format!("no visual evaluation for {id} at {} ms", self.frame.time_ms))?;
        if pose.resolved.is_none() {
            return Err(format!("{id}: unresolved clip {}", pose.requested));
        }
        Ok(pose)
    }
}

impl VoxletSimulation {
    /// Require one known actor and clip before changing state. This leaves the legacy
    /// permissive packet protocol alone for callers that rely on fallback behavior.
    pub fn start_observation(&mut self, actor_id: &str, clip_id: &str) -> Result<(), String> {
        if actor_id == "*" {
            return Err("an observation requires a single actor ID".into());
        }
        let spec = self
            .bundle
            .actors
            .iter()
            .find(|a| a.id == actor_id)
            .ok_or_else(|| format!("unknown actor {actor_id}"))?;
        let rig = self
            .bundle
            .rigs
            .iter()
            .find(|r| r.id == spec.rig_id)
            .ok_or("missing rig")?;
        if !rig.clips.iter().any(|c| c.id == clip_id) {
            return Err(format!("no clip {clip_id} on rig {}", rig.id));
        }
        self.apply_packet(HostPacket::SeekActorClip {
            actor_id: actor_id.into(),
            clip_id: clip_id.into(),
            progress: 0.,
            frame_index: None,
        });
        Ok(())
    }

    /// Advances this simulation. Use a fresh simulation when replaying exported assets.
    pub fn step_observed(&mut self, dt_ms: f32) -> ObservedFrame {
        let mut actors = Vec::with_capacity(self.actors.len());
        let frame = self.advance(dt_ms, Some(&mut actors));
        ObservedFrame { frame, actors }
    }
}
