//! Opt-in captures of one actual simulation evaluation. No shadow animation evaluator.
use super::{ik::TwoBoneIkSolution, skeleton::ClipSample, SimFrameSnapshot, VoxletSimulation};
use glam::{Mat4, Vec3, Vec4};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::Range;

mod sampling;

pub struct ObservedFrame {
    pub frame: SimFrameSnapshot,
    pub actors: Vec<ActorPose>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplayCamera {
    pub target: [f32; 3],
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub ortho_height_voxels: f32,
}

impl From<crate::CameraState> for ReplayCamera {
    fn from(c: crate::CameraState) -> Self {
        Self {
            target: c.target.to_array(),
            yaw_rad: c.yaw_rad,
            pitch_rad: c.pitch_rad,
            ortho_height_voxels: c.ortho_height_voxels,
        }
    }
}

/// The absolute stationary root, before director offsets and secondary motion.
/// A take captures a pose, never a movement that happened to be in flight.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakePlacement {
    pub position: [f32; 3],
    pub yaw: f32,
    pub scale: f32,
}

/// One actor's input to a deterministic frame. Retain the unwrapped clip clock
/// separately from the scene clock driving secondary motion and director cues.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlaybackTake {
    pub actor_id: Option<String>,
    pub clip: String,
    pub time_ms: f64,
    pub frame_time_ms: Option<u64>,
    /// Signed fraction left after rounding the scene clock to a whole millisecond.
    #[serde(
        default,
        deserialize_with = "crate::packet::supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub frame_remainder_ms: Option<f64>,
    pub camera: ReplayCamera,
    pub overrides: BTreeMap<String, f32>,
    pub variant: Option<String>,
    pub parallax_strength: Option<f32>,
    pub lod_bias: Option<f32>,
    pub secondary_motion: Option<bool>,
    /// Unmodified stationary actors use their authored, surface-adjusted root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<TakePlacement>,
    /// Absent in older captures, which always replay without an overlay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose_layer: Option<crate::packet::ActorPoseLayer>,
    /// Each recorded scene-clock layer includes its resolved start_ms.
    #[serde(
        default,
        deserialize_with = "crate::packet::supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub pose_layers: Option<Vec<crate::packet::TimedActorPoseLayer>>,
    /// Joint releases have a closed-form fixed-step solution from their origins.
    #[serde(
        default,
        deserialize_with = "crate::packet::supplied",
        skip_serializing_if = "Option::is_none"
    )]
    pub joint_springs: Option<Vec<crate::packet::JointSpring>>,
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

#[derive(Debug, Clone)]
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
    /// World transforms in the same order as sockets. View copies retain the
    /// logical anchors above while these reflect the visible rig, even when empty.
    pub socket_transforms: Vec<Mat4>,
    /// Bone index and the same solved joints used to draw the limb.
    pub ik: Vec<(usize, TwoBoneIkSolution)>,
    pub cards: Range<usize>,
    /// Visible drawings in the exact order submitted to the 2D compositor.
    pub layers: Range<usize>,
    pub bricks: Range<usize>,
    pub surfels: Range<usize>,
    /// Bone indices hidden by discrete visibility tracks (child transforms and sockets remain live).
    pub hidden_bones: Vec<usize>,
    pub resolved_params: Vec<crate::agent_rt::ResolvedParamValue>,
    pub variant_clip: Option<String>,
    pub variant_basis: Option<String>,
    pub(crate) effective_yaw: f32,
    pub(crate) placement: Option<TakePlacement>,
    pub(crate) frame_remainder_ms: f64,
    pub(crate) pose_layers: Option<std::sync::Arc<crate::animation::BoundPoseLayers>>,
    pub(crate) joint_springs: Option<std::sync::Arc<crate::animation::BoundJointSprings>>,
    pub(crate) view_input: Option<Box<crate::view::ActorViewInput>>,
}

impl ActorPose {
    /// World transform of a socket in this evaluation, before any part is drawn.
    pub fn socket_transform(&self, socket_index: usize) -> Option<Mat4> {
        let index = self.sockets.iter().position(|(i, _)| *i == socket_index)?;
        self.socket_transforms.get(index).copied()
    }
}

impl ObservedFrame {
    /// Position of a packed point before screen-space effects, applying sparse
    /// morph targets in local space BEFORE the joint palette emitted for this draw.
    pub fn world_point(
        &self,
        bundle: &voxlet_format::VoxletWorldBundle,
        draw_index: usize,
        point_index: usize,
    ) -> Option<Vec3> {
        self.world_point_morphed(bundle, draw_index, point_index)
            .map(|(pos, _, _)| pos)
    }

    /// World position, transformed normal, and effective radius of a packed point
    /// after applying active sparse morph deltas and skinning in canonical order.
    pub fn world_point_morphed(
        &self,
        bundle: &voxlet_format::VoxletWorldBundle,
        draw_index: usize,
        point_index: usize,
    ) -> Option<(Vec3, Vec3, f32)> {
        let draw = self.frame.surfel_instances.get(draw_index)?;
        let asset = bundle.surfels.get(draw.surfel_index as usize)?;
        draw.sample_world(
            asset,
            &self.frame.surfel_skin_matrices,
            &self.frame.surfel_morph_weights,
            point_index,
        )
    }
}

impl crate::EvaluatedSurfelInstance {
    /// Reference for visual queries and mixed surface transitions. Transform the tangent plane
    /// with the same skin Jacobian as the draw shader, including nonuniform scales and mirrors.
    pub fn sample_world(
        &self,
        asset: &voxlet_format::SurfelAsset,
        matrices: &[[[f32; 4]; 3]],
        morph_weights: &[f32],
        point_index: usize,
    ) -> Option<(Vec3, Vec3, f32)> {
        let w = self.morph_weight_offset as usize;
        let weights = morph_weights.get(w..w.checked_add(self.morph_weight_count as usize)?)?;
        let (p, n, radius) = asset.eval_local_morphed(point_index, weights)?;
        let local = Vec3::from_array(p).extend(1.);
        let normal = Vec3::from_array(n);
        let offset = self.matrix_offset as usize;
        let palette = matrices.get(offset..offset.checked_add(self.matrix_count as usize)?)?;
        let mut rows = [Vec4::ZERO; 3];
        let mut joint_delta = Vec3::ZERO;
        let mut gradient = Vec3::ZERO;
        if self.is_skinned {
            let skin = asset.unpack_skin_influence(point_index)?;
            for (joint, weight) in skin.joints.into_iter().zip(skin.weights) {
                if weight > 0. {
                    let m = palette.get(joint as usize)?;
                    for (row, v) in rows.iter_mut().zip(m) {
                        *row += weight * Vec4::from_array(*v);
                    }
                }
            }
            if skin.weights[0] > 0. && skin.weights[1] > 0. && self.weight_ramp != Vec4::ZERO {
                let t = self.weight_ramp.dot(local).clamp(0., 1.);
                gradient = self.weight_ramp.truncate() * (6. * t * (1. - t));
                let position = |j: u16| {
                    Vec3::from_array(palette[j as usize].map(|r| Vec4::from_array(r).dot(local)))
                };
                joint_delta = position(skin.joints[1]) - position(skin.joints[0]);
            }
        } else {
            rows = palette.first()?.map(Vec4::from_array);
        }
        let pos = Vec3::from_array(rows.map(|r| r.dot(local)));
        let [x, y, z] = rows.map(Vec4::truncate);
        let linear = |v: Vec3| Vec3::new(x.dot(v), y.dot(v), z.dot(v));
        let tangent = |v| (linear(v) + joint_delta * gradient.dot(v)) * radius;
        let axis = if normal.z.abs() < 0.92 {
            Vec3::Z
        } else {
            Vec3::X
        };
        let t = axis.cross(normal).normalize_or_zero();
        let u = tangent(t);
        let v = tangent(normal.cross(t));
        let raw = u.cross(v) * if x.cross(y).dot(z) < 0. { -1. } else { 1. };
        let nrm = if raw.length_squared() > 1e-12 {
            raw.normalize()
        } else {
            linear(normal).normalize_or_zero()
        };
        let r = u.length().max(v.length());
        (pos.is_finite() && nrm.is_finite() && r.is_finite()).then_some((pos, nrm, r))
    }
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
    /// Check the actual rig and camera, not just the claimed clip on a recording.
    /// Legacy directional naming remains playable, but cannot certify a different action.
    pub fn matches_action(&self, pose: &ActorPose, action: &str, camera_yaw: f32) -> bool {
        let Some(actor) = self.bundle.actors.get(pose.actor_index) else {
            return false;
        };
        if actor.id != pose.actor_id || actor.rig_id != pose.rig_id || pose.requested != action {
            return false;
        }
        let Some(&index) = self.rig_lookup.get(&actor.rig_id) else {
            return false;
        };
        let rig = &self.bundle.rigs[index];
        let rel = crate::math::wrap_angle(pose.effective_yaw - camera_yaw);
        if let Some((i, basis)) = crate::skeleton::resolve_direction_variant(rig, action, rel) {
            pose.resolved.as_ref() == Some(&rig.clips[i].id)
                && pose.variant_clip == pose.resolved
                && pose.variant_basis.as_ref() == Some(&basis)
        } else {
            pose.resolved.as_deref() == Some(action)
                && pose.variant_clip.is_none()
                && pose.variant_basis.is_none()
        }
    }

    /// For a sample from this simulation, actor slots remain valid until the next roster edit.
    pub fn matches_roster(&self, frame: &ObservedFrame) -> bool {
        frame.frame.roster_revision == self.roster_revision
    }

    /// Capture a completed draw, excluding any transient preview or clip blend.
    /// A directional clip must have a declared mapping. Legacy name matching is
    /// still allowed for playback, but is not proof of the intended action.
    pub fn capture_take(
        &self,
        frame: &ObservedFrame,
        actor_id: &str,
    ) -> Result<PlaybackTake, String> {
        use crate::agent_rt::ParamValueSource;
        if !self.matches_roster(frame) {
            return Err("staleSample".into());
        }
        let pose = frame
            .actors
            .iter()
            .find(|p| p.actor_id == actor_id)
            .ok_or("noSample")?;
        let actual = pose.resolved.as_ref().ok_or("noActiveClip")?;
        if pose.transitioning || pose.transition.is_some() {
            return Err("transitionActive".into());
        }
        if self.bone_previews.contains_key(actor_id)
            || self
                .actors
                .get(pose.actor_index)
                .is_some_and(|actor| !actor.layer_overrides.is_empty())
        {
            return Err("previewActive".into());
        }
        if !self.matches_action(pose, &pose.requested, frame.frame.camera.yaw_rad) {
            return Err("undeclaredVariant".into());
        }
        let placement = if let Some(root) = pose.placement {
            let (_, position, yaw, scale) = self.actor_placement(actor_id, None)?;
            ((root.position, root.yaw, root.scale) != (position.to_array(), yaw, scale))
                .then_some(root)
        } else {
            None
        };
        let (pose_layer, pose_layers) = pose
            .pose_layers
            .as_ref()
            .map(|p| p.specs())
            .unwrap_or_default();
        Ok(PlaybackTake {
            placement,
            actor_id: Some(actor_id.into()),
            clip: pose.requested.clone(),
            time_ms: pose.clock_ms,
            frame_time_ms: Some(frame.frame.time_ms),
            frame_remainder_ms: (pose.frame_remainder_ms != 0.
                && (pose_layers.is_some() || pose.joint_springs.is_some()))
            .then_some(pose.frame_remainder_ms),
            camera: frame.frame.camera.into(),
            overrides: pose
                .resolved_params
                .iter()
                .filter(|p| p.source == ParamValueSource::HostOverride)
                .map(|p| (p.id.clone(), p.value))
                .collect(),
            variant: Some(actual.clone()),
            parallax_strength: Some(frame.frame.parallax_strength),
            lod_bias: Some(frame.frame.surfel_lod_bias),
            secondary_motion: Some(self.secondary_motion_enabled),
            pose_layer,
            pose_layers,
            joint_springs: pose.joint_springs.as_ref().map(|joints| joints.specs()),
        })
    }

    /// Apply exactly one set of playback inputs. Roll back the small mutable
    /// state if direction selection, surface validation or rendering fails.
    /// Never copy the scene's point buffers or advance any other actor's clock.
    pub fn replay_take(
        &mut self,
        actor_id: &str,
        take: &PlaybackTake,
        present: impl FnOnce(&Self, &ObservedFrame) -> Result<(), String>,
    ) -> Result<ObservedFrame, String> {
        const MAX_TIME: u64 = (1 << 53) - 1;
        let scene_time = take.frame_time_ms.unwrap_or(take.time_ms as u64);
        let remainder = take.frame_remainder_ms.unwrap_or_default();
        if !(0.0..=MAX_TIME as f64).contains(&take.time_ms)
            || scene_time > MAX_TIME
            || !(-0.5..0.5).contains(&remainder)
            || (scene_time == 0 && remainder < 0.)
            || (take.frame_remainder_ms.is_some() && take.frame_time_ms.is_none())
        {
            return Err("invalidTime".into());
        }
        if take
            .actor_id
            .as_deref()
            .is_some_and(|name| name != actor_id)
        {
            return Err("actorMismatch".into());
        }
        let idx = self.seek_target(actor_id, &take.clip, take.time_ms as u64)?;
        if take.pose_layers.as_ref().is_some_and(|layers| {
            !layers.is_empty()
                && (take.frame_time_ms.is_none() || layers.iter().any(|l| l.start_ms.is_none()))
        }) {
            return Err("poseLayers needs frameTimeMs and each start_ms".into());
        }
        let (_, pose_layers) = self.pose_layers_target(
            actor_id,
            take.pose_layer.as_ref(),
            take.pose_layers.as_deref(),
        )?;
        let joints = take.joint_springs.as_deref().unwrap_or_default();
        if !joints.is_empty()
            && (take.frame_time_ms.is_none() || joints.iter().any(|j| j.start_ms.is_none()))
        {
            return Err("jointSprings needs frameTimeMs and each start_ms".into());
        }
        let (_, joint_springs) = self.joint_springs_target(actor_id, joints)?;
        let stationary = self.bundle.actors[idx].behavior.is_stationary();
        let placement = if stationary || take.placement.is_some() {
            let transform = take.placement.map(|p| (p.position, p.yaw, Some(p.scale)));
            Some(self.actor_placement(actor_id, transform)?)
        } else {
            None
        };
        let camera = crate::HostPacket::SetCamera {
            target: take.camera.target,
            yaw_rad: take.camera.yaw_rad,
            pitch_rad: take.camera.pitch_rad,
            ortho_height_voxels: take.camera.ortho_height_voxels,
        };
        self.validate_packet(&camera)?;
        let parallax = take.parallax_strength.unwrap_or(self.parallax_strength);
        let lod = take.lod_bias.unwrap_or(self.surfel_lod_bias);
        if !(0.0..=1.0).contains(&parallax) || !(0.25..=2.0).contains(&lod) {
            return Err("invalidView".into());
        }
        for (name, value) in &take.overrides {
            let writes = self
                .parameter_writes(actor_id, name, *value)
                .map_err(|(_, reason)| reason)?;
            if writes.as_slice() != [(idx, true)] {
                return Err(format!("unknown parameter {name}"));
            }
        }
        let previous = sampling::FrameCheckpoint::capture(self);
        let actor = self.actors[idx].clone();
        self.try_apply_packet(camera)?;
        self.paused = true;
        self.time_ms = scene_time;
        self.clock_remainder_ms = remainder;
        self.parallax_strength = parallax;
        self.surfel_lod_bias = lod;
        self.secondary_motion_enabled = take
            .secondary_motion
            .unwrap_or(self.secondary_motion_enabled);
        self.bone_previews.remove(actor_id);
        self.actors[idx].layer_overrides.clear();
        if let Some((_, position, yaw, scale)) = placement {
            let state = &mut self.actors[idx];
            state.position = position;
            state.yaw = yaw;
            state.scale = scale;
            state.movement = None;
        }
        self.actors[idx].seek(&take.clip, take.time_ms);
        self.actors[idx].pose_layers = pose_layers;
        self.actors[idx].joint_springs = joint_springs;
        for name in actor.agent.param_overrides.keys() {
            if !take.overrides.contains_key(name) {
                self.apply_packet(crate::HostPacket::ClearAgentParam {
                    actor_id: actor_id.into(),
                    name: name.clone(),
                });
            }
        }
        for (name, &value) in &take.overrides {
            self.apply_packet(crate::HostPacket::SetAgentParam {
                actor_id: actor_id.into(),
                name: name.clone(),
                value,
            });
        }
        self.refresh_bubble_positions();
        let mut actors = Vec::new();
        let frame = self.snapshot_with_poses(Some(&mut actors), true);
        previous.discard_notifications(self);
        let observed = ObservedFrame { frame, actors };
        let result = self.capture_take(&observed, actor_id).and_then(|actual| {
            if actual.clip != take.clip
                || (take.variant.is_some() && take.variant != actual.variant)
            {
                return Err("variantMismatch".into());
            }
            present(self, &observed)
        });
        if let Err(reason) = result {
            self.actors[idx] = actor;
            previous.restore(self);
            self.particle_bursts = observed.frame.particle_bursts;
            self.refresh_bubble_positions();
            return Err(reason);
        }
        Ok(observed)
    }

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
        self.actor_clip_target(actor_id, clip_id)
            .map(|(idx, _)| idx)
    }

    pub(super) fn actor_clip_target(
        &self,
        actor_id: &str,
        clip_id: &str,
    ) -> Result<(usize, &voxlet_format::MotionClip3D), String> {
        let &idx = self
            .actor_lookup
            .get(actor_id)
            .filter(|_| actor_id != "*")
            .ok_or_else(|| format!("unknown actor {actor_id}"))?;
        let spec = &self.bundle.actors[idx];
        let rig = &self.bundle.rigs[*self.rig_lookup.get(&spec.rig_id).ok_or("missing rig")?];
        let clip = rig
            .clips
            .iter()
            .find(|c| c.id == clip_id)
            .ok_or_else(|| format!("no clip {clip_id} on rig {}", rig.id))?;
        Ok((idx, clip))
    }

    pub fn seek_actor_time_ms(
        &mut self,
        actor_id: &str,
        clip_id: &str,
        time_ms: u64,
    ) -> Result<(), String> {
        self.seek_actor_time_ms_changed(actor_id, clip_id, time_ms)?;
        self.control_revision = self.control_revision.wrapping_add(1);
        Ok(())
    }

    pub(super) fn seek_actor_time_ms_changed(
        &mut self,
        actor_id: &str,
        clip_id: &str,
        time_ms: u64,
    ) -> Result<bool, String> {
        let idx = self.seek_target(actor_id, clip_id, time_ms)?;
        let removed_preview = self.bone_previews.remove(actor_id).is_some();
        let actor = &mut self.actors[idx];
        let changed = removed_preview
            || actor.seek_interrupts_animation()
            || actor.override_clip_id.as_deref() != Some(clip_id)
            || actor.active_clip_id != clip_id
            || actor.transition_from_clip_id.is_some()
            || actor.clip_clock_ms != time_ms as f64;
        actor.seek(clip_id, time_ms as f64);
        Ok(changed)
    }

    /// Evaluate the current world once for inspection from one or more cameras.
    /// Keep the current frame ID. Only a real playback evaluation may consume
    /// queued bursts, expire previews, or publish director edge events.
    pub fn peek_world(&self) -> ObservedFrame {
        let positions: Vec<_> = self.actors.iter().map(|a| a.position).collect();
        let cues = crate::director::evaluate_director_cues(
            &self.bundle.director_cues,
            &self.bundle.actors,
            &self.actor_lookup,
            &positions,
            self.time_ms,
            &mut [],
            &mut Vec::new(),
        );
        let mut actors = Vec::with_capacity(self.actors.len());
        let frame =
            self.compose_snapshot(Some(&mut actors), true, cues, Vec::new(), &mut |_, _| {});
        ObservedFrame { frame, actors }
    }

    /// Read the current camera's resolved poses without advancing playback.
    pub fn peek_observed(&self) -> ObservedFrame {
        let base = self.peek_world();
        if !self.has_view_drivers() {
            return base;
        }
        let view = self.evaluate_view(
            &base,
            &crate::ViewSpec {
                view_id: String::new(),
                camera: self.camera,
                camera_version: base.frame.camera_version,
                parallax_strength: self.parallax_strength,
                lod_bias: self.surfel_lod_bias,
            },
        );
        ObservedFrame {
            frame: view.frame,
            actors: view.actors,
        }
    }

    /// Live bone and view previews apply to the current pose only.
    pub fn has_pose_preview(&self) -> bool {
        self.bone_previews.iter().any(|(id, preview)| {
            preview.clip_id == self.actors[self.actor_lookup[id]].requested_clip()
        })
    }

    /// Explicit clip selections retained by reset_and_seek, independent of
    /// the instantaneous clip clock, transitions and director reactions.
    pub fn clip_overrides(&self) -> impl Iterator<Item = (&str, &str)> {
        self.actors
            .iter()
            .zip(&self.bundle.actors)
            .filter_map(|(actor, spec)| {
                Some((spec.id.as_str(), actor.override_clip_id.as_deref()?))
            })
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
