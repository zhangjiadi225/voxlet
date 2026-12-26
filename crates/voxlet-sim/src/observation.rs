//! Opt-in captures of one actual simulation evaluation. No shadow animation evaluator.
use super::{ik::TwoBoneIkSolution, skeleton::ClipSample, SimFrameSnapshot, VoxletSimulation};
use glam::{Mat4, Vec3, Vec4};
use std::ops::Range;

pub struct ObservedFrame {
    pub frame: SimFrameSnapshot,
    pub actors: Vec<ActorPose>,
}

#[derive(Debug, Clone)]
pub struct Transition {
    pub from_clip_id: String,
    pub to_clip_id: String,
    pub weight: f32,
    pub(crate) frame_blend: f32,
}

impl Transition {
    pub(crate) fn new(from: &str, to: &str, frame_blend: f32) -> Self {
        Self {
            from_clip_id: from.into(),
            to_clip_id: to.into(),
            // A configured card curve can overshoot. Joint interpolation
            // uses only the clamped weight.
            weight: frame_blend.clamp(0., 1.),
            frame_blend,
        }
    }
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
    /// Unwrapped local clock, retained for existing observation consumers.
    pub clock_ms: f64,
    pub sampled: Option<ClipSample>,
    pub transition: Option<Transition>,
    pub transitioning: bool,
    pub root: Mat4,
    /// Same order as RigTemplate.bones, including empty joints.
    pub bones: Vec<Mat4>,
    /// Socket index and world anchor, including unequipped sockets.
    pub sockets: Vec<(usize, Vec3)>,
    /// Bone index and the same solved joints used to draw the limb.
    pub ik: Vec<(usize, TwoBoneIkSolution)>,
    pub cards: Range<usize>,
    pub bricks: Range<usize>,
    pub surfels: Range<usize>,
}

impl ObservedFrame {
    /// Position of a packed point before screen-space effects, using exactly
    /// the joint palette and matrix range emitted for this draw.
    pub fn world_point(
        &self,
        bundle: &voxlet_format::VoxletWorldBundle,
        draw_index: usize,
        point_index: usize,
    ) -> Option<Vec3> {
        let draw = self.frame.surfel_instances.get(draw_index)?;
        let asset = bundle.surfels.get(draw.surfel_index as usize)?;
        let point = asset.unpack_point(*asset.points.get(point_index)?);
        let local = Vec3::from_array(point.pos).extend(1.);
        let offset = draw.matrix_offset as usize;
        let end = offset.checked_add(draw.matrix_count as usize)?;
        let palette = self.frame.surfel_skin_matrices.get(offset..end)?;
        let transform = |i: usize| {
            let rows = palette.get(i)?;
            Some(Vec3::from_array(
                rows.map(|row| Vec4::from_array(row).dot(local)),
            ))
        };
        let pos = if draw.is_skinned {
            let skin = asset.unpack_skin_influence(point_index)?;
            let mut blended = Vec3::ZERO;
            for (joint, weight) in skin.joints.into_iter().zip(skin.weights) {
                if weight > 0. {
                    blended += transform(joint as usize)? * weight;
                }
            }
            blended
        } else {
            transform(0)?
        };
        pos.is_finite().then_some(pos)
    }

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
        self.seek_actor_time_ms(actor_id, clip_id, 0)
    }

    pub(super) fn seek_target(
        &self,
        actor_id: &str,
        clip_id: &str,
        time_ms: u64,
    ) -> Result<usize, String> {
        if actor_id == "*" {
            return Err("an exact seek requires a single actor ID".into());
        }
        if time_ms > (1_u64 << 53) - 1 {
            return Err("time_ms must be exactly representable by the playback clock".into());
        }
        let &idx = self
            .actor_lookup
            .get(actor_id)
            .ok_or_else(|| format!("unknown actor {actor_id}"))?;
        let spec = &self.bundle.actors[self.actors[idx].spec_idx];
        let rig = &self.bundle.rigs[*self.rig_lookup.get(&spec.rig_id).ok_or("missing rig")?];
        if !rig.clips.iter().any(|c| c.id == clip_id) {
            return Err(format!("no clip {clip_id} on rig {}", rig.id));
        }
        Ok(idx)
    }

    pub fn seek_actor_time_ms(
        &mut self,
        actor_id: &str,
        clip_id: &str,
        time_ms: u64,
    ) -> Result<(), String> {
        let idx = self.seek_target(actor_id, clip_id, time_ms)?;
        self.bone_previews.remove(&idx);
        self.actors[idx].seek(clip_id, time_ms as f64);
        Ok(())
    }

    /// Advances this simulation. Use a fresh simulation when replaying exported assets.
    pub fn step_observed(&mut self, dt_ms: f32) -> ObservedFrame {
        let mut actors = Vec::with_capacity(self.actors.len());
        let frame = self.advance(dt_ms, Some(&mut actors), true);
        ObservedFrame { frame, actors }
    }

    /// Embedded playback keeps normal culling. Moving the evaluated pose data
    /// out of the draw pass avoids a second simulation step or event drain.
    pub fn step_rendered(&mut self, dt_ms: f32) -> ObservedFrame {
        let mut actors = Vec::new();
        let frame = self.advance(dt_ms, Some(&mut actors), false);
        ObservedFrame { frame, actors }
    }

    /// Deterministic zero-delta capture should not even advance a camera tween.
    pub fn evaluate_rendered(&mut self) -> ObservedFrame {
        let mut actors = Vec::new();
        let frame = self.snapshot_with_poses(Some(&mut actors), false);
        ObservedFrame { frame, actors }
    }
}
