//! Deterministic 3D voxel/pixel world simulation kernel (`voxlet-sim`).
//!
//! Runtime modules:
//! - [`camera`]   — Oblique handscroll camera, preset glides, and automated scroll-tour tracks.
//! - [`director`] — Multi-actor spatial/temporal choreography triggers, bone overrides, and crowd reactions.
//! - [`ik`]       — Analytic 3D two-bone inverse kinematics solver.
//! - [`math`]     — Signed smoothstep, angle wrapping, and easing curves.
//! - [`packet`]   — Host commands and engine events. The private dispatch module
//!   applies a command once and can report the outcome for each actor.
//! - [`skeleton`] — Quaternion `TRS` skeletal hierarchy & IK pose evaluator.
//! - [`spline`]   — Arc-length parameterized 3D navigation splines and multi-layer elevation sampling.

pub mod actor_edits;
mod actor_particles;
pub use actor_particles::{ActorParticleFrame, ActorParticleSample};
mod actor_runtime;
pub mod agent_rt;
mod animation;
pub mod camera;
mod control;
pub use control::{ActorQuery, NearbyActors};
pub mod director;
mod dispatch;
pub mod ik;
mod interactions;
pub mod layers;
pub mod math;
pub mod media;
pub mod observation;
pub mod packet;
pub mod palette;
pub mod particle_rig;
mod preview;
mod receipt;
mod scene_edit;
pub mod skeleton;
pub mod spline;
pub mod staging;
pub mod timeline;
mod transport;
pub mod view;

use observation::ActorPose;
use std::collections::HashMap;

use glam::{Vec2, Vec3};
use voxlet_format::{
    ActorBehavior, AgentBehaviorState, AgentStateMachineSpec, BoneVisual, CameraPreset,
    SecondaryMotionSpec, SurfaceMode, VoxletWorldBundle,
};

use crate::agent_rt::{
    compute_card_deform_context, compute_secondary_motion_offset, step_actor_spring,
};
pub use crate::agent_rt::{
    resolve_clip_for_agent_state, ActiveEmotionBurst, ActiveSpeechBubble, ActorAgentState,
    ParamDiagnostic, ParamValueSource, ResolvedParamValue,
};
use crate::camera::advance_camera_track;
pub use crate::camera::CameraState;
use crate::director::evaluate_director_cues;
use crate::math::eval_cubic_bezier;
use crate::packet::{EngineEvent, HostPacket};
use crate::receipt::Reporter;
pub use crate::receipt::{PacketEffect, PacketReceipt};
use crate::skeleton::{
    card_keys, clip_time, evaluate_compiled_actor_skeleton, frame_blend, rotation_keys,
    CompiledRig, RigReach,
};
pub use crate::skeleton::{
    mat4_to_affine3x4, quantize_azimuth_sector, select_directional_clip_or_frame,
    CardDeformContext, ClipCrossFade, EvaluatedBrickInstance, EvaluatedCardInstance,
    EvaluatedSurfelInstance,
};
use crate::spline::{sample_environment_z, CompiledSpline};
pub use crate::view::{EvaluatedViewFrame, ViewCoverage, ViewDriverDiag, ViewSpec};

/// World-space spawn parameters. Gravity is signed Z acceleration, spread is
/// the cone half-angle in radians (PI produces a full sphere).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleParams {
    pub origin: [f32; 3],
    pub speed: f32,
    pub spread: f32,
    pub lifetime_sec: f32,
    pub gravity: f32,
    pub size: f32,
    pub color_rgba: [u8; 4],
    pub end_color_rgba: [u8; 4],
    pub emissive: f32,
    pub drag: f32,
    pub bounce: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleEmitter {
    pub rate: f32,
    pub params: ParticleParams,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParticleBurst {
    pub count: u32,
    pub params: ParticleParams,
}

#[derive(Debug, Clone)]
pub struct SimFrameSnapshot {
    /// Per-simulation sequence. A second view of this snapshot must not step particles again.
    pub frame_id: u64,
    /// Revision of the roster and its rig bindings, shared by every view.
    pub roster_revision: u64,
    /// Alternate cameras share a logical frame but retain independent LOD histories.
    pub view_id: String,
    pub camera_version: u64,
    pub dt_sec: f32,
    pub particle_emitter: Option<ParticleEmitter>,
    pub particle_bursts: Vec<ParticleBurst>,
    pub actor_particles: Vec<ActorParticleFrame>,
    pub time_ms: u64,
    pub staging: Option<staging::StagedFrame>,
    pub camera: CameraState,
    pub night_blend: f32,
    pub wind_dir: Vec2,
    pub wind_strength: f32,
    pub brick_instances: Vec<EvaluatedBrickInstance>,
    pub card_instances: Vec<EvaluatedCardInstance>,
    pub layer_instances: Vec<layers::EvaluatedLayer>,
    pub surfel_instances: Vec<EvaluatedSurfelInstance>,
    pub surfel_skin_matrices: Vec<[[f32; 4]; 3]>,
    pub surfel_morph_weights: Vec<f32>,
    pub surfel_lod_bias: f32,
    pub surfel_use_compute: bool,
    pub active_cues: Vec<String>,
    pub shatter_amount: f32,
    pub shatter_phase: f32,
    pub shatter_mode: u8, // 0 = shatter/explode, 1 = implode/singularity
    pub pixel_upscale_override: Option<u32>,
    pub transparent_bg: bool,
    pub parallax_strength: f32,
    pub dof_strength: f32,
    pub sprite_lighting: f32,
    pub speech_bubbles: Vec<ActiveSpeechBubble>,
    pub emotion_bursts: Vec<ActiveEmotionBurst>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorSocketSnapshot {
    pub id: String,
    pub label: String,
    pub bone_id: String,
    pub category: String,
    pub active_part_id: Option<String>,
    /// An explicit clear differs from inheriting the template.
    pub explicit: bool,
    pub options: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct ActorPlaybackState {
    pub actor_id: String,
    pub clip_id: String,
    pub requested_clip_id: String,
    pub resolved_clip_id: Option<String>,
    /// Logical time owner. A declared directional clip only supplies drawings.
    pub clock_clip_id: Option<String>,
    pub sample: skeleton::ClipSample,
    pub transition: Option<observation::Transition>,
    pub duration_ms: u32,
    pub progress: f32,
    pub clip_clock_ms: f64,
    pub local_frame_idx: u32,
    pub frame_count: u32,
    pub global_frame_idx: u32,
    pub prev_frame_idx: u32,
    pub frame_blend: f32,
    pub morph_active: bool,
    pub paused: bool,
    pub time_scale: f32,
    pub shatter_amount: f32,
    pub shatter_mode: u8,
    pub actor_particles: Option<ActorParticleSample>,
}

#[derive(Debug, Clone, Default)]
struct ActorRuntime {
    agent: ActorAgentState,
    particle_motion: Option<(voxlet_format::ParticleMotion, actor_particles::Clock)>,
    socket_parts: Vec<Option<usize>>,
    socket_explicit: Vec<bool>,
    layer_overrides: layers::Edits,
    // Stable through compaction. Breathing, swaying and blinking must not follow draw slots.
    motion_seed: usize,
    movement: Option<Box<scene_edit::Movement>>,
    scale: f32,
    spawned: bool,
    visual_overrides: Vec<Option<usize>>,
    palette_override: Vec<(u8, u8)>,
    visual_radius: f32,
    position: Vec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    progress_u: f32,
    active_clip_id: String,
    override_clip_id: Option<String>,
    clip_clock_ms: f64,
    animation: Option<Box<animation::ActorAnimation>>,
    pose_layers: Option<std::sync::Arc<animation::BoundPoseLayers>>,
    joint_springs: Option<std::sync::Arc<animation::BoundJointSprings>>,
    stop_hold_remaining_ms: f32,
    last_stop_idx: Option<usize>,
    transition_from_clip_id: Option<String>,
    transition_from_clock_ms: f64,
    transition_from_frames: HashMap<String, u32>,
    transition_from_frame: Option<u32>,
    transition_elapsed_ms: f32,
    transition_duration_ms: f32,
}

pub struct VoxletSimulation {
    pub bundle: VoxletWorldBundle,
    brick_lookup: HashMap<String, usize>,
    brick_materials: Vec<std::sync::OnceLock<Vec<u8>>>,
    card_lookup: HashMap<String, usize>,
    surfel_lookup: HashMap<String, usize>,
    weight_ramps: Vec<glam::Vec4>,
    rig_lookup: HashMap<String, usize>,
    compiled_rigs: Vec<CompiledRig>,
    interaction_plan: Vec<voxlet_format::interactions::Binding>,
    spline_lookup: HashMap<String, CompiledSpline>,
    actor_lookup: HashMap<String, usize>,
    // Runtime slots follow bundle.actors in draw and broadcast order.
    actors: Vec<ActorRuntime>,
    // Sparse, transient edits are scoped to a clip and invalidated on a scene edit.
    // Use stable IDs so a despawn never reassigns another actor's preview.
    bone_previews: HashMap<String, preview::BonePreview>,
    pub camera: CameraState,
    camera_goal: Option<CameraState>,
    pub time_ms: u64,
    // Remainder after rounding the scene clock. Keep sub-millisecond steps
    // aligned with actor clocks instead of rounding every tick independently.
    clock_remainder_ms: f64,
    pub paused: bool,
    pub time_scale: f32,
    pub tour_playing: bool,
    pub night_blend: f32,
    frame_id: u64,
    control_revision: u64,
    roster_revision: u64,
    particle_emitter: Option<ParticleEmitter>,
    particle_bursts: Vec<ParticleBurst>,
    shatter_manual: f32,
    shatter_pulse_ms: Option<f32>,
    shatter_phase: f32,
    shatter_mode: u8,
    pub curve_p1: [f32; 2],
    pub curve_p2: [f32; 2],
    pub transition_duration_ms: f32,
    pub subframe_smooth: bool,
    pub clip_morph: bool,
    pub morph_arc_strength: f32,
    pub pixel_upscale_override: Option<u32>,
    pub transparent_bg: bool,
    pub parallax_strength: f32,
    pub dof_strength: f32,
    pub sprite_lighting: f32,
    pub surfel_outline_override: Option<bool>,
    pub surfel_lod_bias: f32,
    pub surfel_use_compute: bool,
    pub secondary_motion_enabled: bool,
    pub secondary_motion: SecondaryMotionSpec,
    pub state_machine: Option<AgentStateMachineSpec>,
    speech_bubbles: Vec<ActiveSpeechBubble>,
    active_cue_flags: Vec<bool>,
    active_contacts: Vec<bool>,
    pending_events: Vec<EngineEvent>,
}

impl VoxletSimulation {
    pub fn new(bundle: VoxletWorldBundle) -> Self {
        let brick_lookup = bundle
            .bricks
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.clone(), i))
            .collect();
        let card_lookup = bundle
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.clone(), i))
            .collect();
        let weight_ramps = bundle
            .surfels
            .iter()
            .map(skeleton::ramp::from_asset)
            .collect();
        let surfel_lookup = bundle
            .surfels
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), i))
            .collect();
        let rig_lookup: HashMap<String, usize> = bundle
            .rigs
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.clone(), i))
            .collect();
        let spline_lookup: HashMap<String, CompiledSpline> = bundle
            .splines
            .iter()
            .map(|s| (s.id.clone(), CompiledSpline::from_spec(s)))
            .collect();

        let mut actor_lookup = HashMap::with_capacity(bundle.actors.len());
        let mut actors = Vec::with_capacity(bundle.actors.len());
        let compiled_rigs: Vec<_> = bundle
            .rigs
            .iter()
            .map(|rig| CompiledRig::new(rig, &bundle.surfel_bindings))
            .collect();
        let mut reaches: Vec<Option<RigReach>> = (0..bundle.rigs.len()).map(|_| None).collect();

        for (idx, spec) in bundle.actors.iter().enumerate() {
            actor_lookup.insert(spec.id.clone(), idx);
            let mut actor = ActorRuntime::new(idx, spec, &bundle.environment, &spline_lookup);
            if let Some(&ri) = rig_lookup.get(&spec.rig_id) {
                let rig = &bundle.rigs[ri];
                actor.visual_overrides = CompiledRig::overrides(rig, spec);
                actor.init_sockets(rig);
                if bundle.actors.len() > 2 {
                    let reach = reaches[ri].get_or_insert_with(|| {
                        RigReach::new(
                            &bundle,
                            rig,
                            &compiled_rigs[ri],
                            &brick_lookup,
                            &card_lookup,
                            &surfel_lookup,
                        )
                    });
                    actor.visual_radius =
                        reach.actor_radius(spec, &actor.visual_overrides, &bundle, &brick_lookup);
                }
            }
            actors.push(actor);
        }

        let initial_cam = bundle
            .camera_presets
            .first()
            .map(CameraState::from)
            .unwrap_or_else(|| CameraState::from(&CameraPreset::default()));
        let night_blend = bundle.environment.night_blend;
        let cue_count = bundle.director_cues.len();
        let ready_ev = EngineEvent::Ready {
            bundle_id: bundle.meta.id.clone(),
            chunks: bundle.chunks.len(),
            bricks: bundle.bricks.len(),
            actors: bundle.actors.len(),
        };

        Self {
            brick_materials: vec![Default::default(); bundle.bricks.len()],
            active_contacts: vec![false; bundle.environment.interactions.contacts.len()],
            interaction_plan: bundle
                .environment
                .interactions
                .plan(&bundle, &Default::default())
                .unwrap_or_default(),
            bundle,
            brick_lookup,
            card_lookup,
            surfel_lookup,
            weight_ramps,
            rig_lookup,
            compiled_rigs,
            spline_lookup,
            actor_lookup,
            actors,
            bone_previews: HashMap::new(),
            camera: initial_cam,
            camera_goal: None,
            time_ms: 0,
            clock_remainder_ms: 0.,
            paused: false,
            time_scale: 1.0,
            tour_playing: false,
            night_blend,
            frame_id: 0,
            control_revision: 0,
            roster_revision: 0,
            particle_emitter: None,
            particle_bursts: Vec::new(),
            shatter_manual: 0.0,
            shatter_pulse_ms: None,
            shatter_phase: 0.0,
            shatter_mode: 0,
            curve_p1: [0.22, 1.0],
            curve_p2: [0.36, 1.0],
            transition_duration_ms: 480.0,
            subframe_smooth: true,
            clip_morph: true,
            morph_arc_strength: 0.42,
            pixel_upscale_override: None,
            transparent_bg: false,
            parallax_strength: 0.0,
            dof_strength: 0.0,
            sprite_lighting: 0.0,
            surfel_outline_override: None,
            surfel_lod_bias: 1.0,
            surfel_use_compute: false,
            secondary_motion_enabled: false,
            secondary_motion: SecondaryMotionSpec::default(),
            state_machine: None,
            speech_bubbles: Vec::new(),
            active_cue_flags: vec![false; cue_count],
            pending_events: vec![ready_ev],
        }
    }

    /// Disabling emission leaves already spawned particles alive until expiry.
    pub fn set_particle_emitter(&mut self, emitter: Option<ParticleEmitter>) {
        self.particle_emitter = emitter;
    }

    pub fn spawn_particle_burst(&mut self, burst: ParticleBurst) {
        if burst.count > 0 && burst.params.lifetime_sec > 0.0 {
            self.particle_bursts.push(burst);
        }
    }

    /// Check before stepping. The next snapshot takes ownership of queued bursts
    /// even if the call advancing the clock sent no particle commands itself.
    pub fn has_particle_input(&self) -> bool {
        self.particle_emitter.is_some() || !self.particle_bursts.is_empty()
    }

    #[inline]
    fn effective_transition_duration_ms(&self, st: &ActorRuntime) -> f32 {
        if st.transition_duration_ms > 0.0 {
            st.transition_duration_ms
        } else {
            self.transition_duration_ms.max(40.0)
        }
    }

    fn transition_weight(&self, st: &ActorRuntime) -> f32 {
        let [p1x, p1y] = self.curve_p1;
        let [p2x, p2y] = self.curve_p2;
        let u = st.transition_elapsed_ms / self.effective_transition_duration_ms(st);
        eval_cubic_bezier(p1x, p1y, p2x, p2y, u.clamp(0., 1.))
    }

    fn start_actor_clip_transition(&mut self, actor_idx: usize, next_clip_id: &str) {
        self.start_actor_clip_transition_with_duration(actor_idx, next_clip_id, None);
    }

    fn start_actor_clip_transition_with_duration(
        &mut self,
        actor_idx: usize,
        next_clip_id: &str,
        duration_override_ms: Option<f32>,
    ) {
        let Some(st) = self.actors.get_mut(actor_idx) else {
            return;
        };
        self.bone_previews.remove(&self.bundle.actors[actor_idx].id);
        st.interrupt_animation(true);
        let effective_dur = duration_override_ms
            .filter(|&d| d > 0.0)
            .map(|d| d.clamp(16.0, 5000.0))
            .unwrap_or_else(|| self.transition_duration_ms.max(40.0));
        if self.clip_morph {
            let current_dur = if st.transition_duration_ms > 0.0 {
                st.transition_duration_ms
            } else {
                self.transition_duration_ms.max(40.0)
            };
            let mid_early = st.transition_from_clip_id.is_some()
                && st.transition_elapsed_ms > 0.0
                && st.transition_elapsed_ms < current_dur * 0.5;
            if !mid_early {
                let spec = &self.bundle.actors[actor_idx];
                let mut primary_frame: Option<u32> = None;
                if let Some(&ri) = self.rig_lookup.get(&spec.rig_id) {
                    let rig = &self.bundle.rigs[ri];
                    if let Some(ci) = rig.clips.iter().position(|c| c.id == st.active_clip_id) {
                        let t = clip_time(&rig.clips[ci], st.clip_clock_ms).progress;
                        let primary_bone = rig
                            .bones
                            .iter()
                            .position(|b| matches!(b.visual, BoneVisual::PixelCard { .. }))
                            .unwrap_or(0);
                        for (bi, bone) in rig.bones.iter().enumerate() {
                            let is_card = matches!(bone.visual, BoneVisual::PixelCard { .. });
                            if bi == 0 || is_card {
                                let pf = frame_blend(self.compiled_rigs[ri].keys(rig, ci, bi), t).0;
                                if bi == primary_bone {
                                    primary_frame = Some(pf);
                                }
                                if is_card {
                                    if let Some(previous) =
                                        st.transition_from_frames.get_mut(&bone.id)
                                    {
                                        *previous = pf;
                                    } else {
                                        st.transition_from_frames.insert(bone.id.clone(), pf);
                                    }
                                }
                            }
                        }
                    }
                }
                st.transition_from_clip_id = Some(st.active_clip_id.clone());
                st.transition_from_clock_ms = st.clip_clock_ms;
                // Valid transitions refresh every card bone in-place. A missing
                // source clip must fall back to sampling, never an older snapshot.
                if primary_frame.is_none() {
                    st.transition_from_frames.clear();
                }
                st.transition_from_frame = primary_frame.or(Some(0));
                st.transition_elapsed_ms = 0.0;
            }
            st.transition_duration_ms = effective_dur;
        } else {
            st.clear_transition();
        }
        st.override_clip_id = Some(next_clip_id.to_string());
        st.active_clip_id = next_clip_id.to_string();
        st.clip_clock_ms = 0.0;
    }

    fn actor_visual_bounds(&self, actor_idx: usize) -> (f32, f32) {
        let Some(st) = self.actors.get(actor_idx) else {
            return (10.0, 18.0);
        };
        let spec = &self.bundle.actors[actor_idx];
        let mut max_half_w = 0.0f32;
        let mut max_h = 0.0f32;
        if let Some(&ri) = self.rig_lookup.get(&spec.rig_id) {
            let rig = &self.bundle.rigs[ri];
            for bone in &rig.bones {
                match &bone.visual {
                    BoneVisual::PixelCard { size_voxels, .. } => {
                        max_half_w = max_half_w.max(size_voxels[0] * 0.5 * st.scale);
                        max_h = max_h.max((bone.rest_offset[2] + size_voxels[1]) * st.scale);
                    }
                    BoneVisual::Brick { brick_id, .. } => {
                        if let Some(&bi) = self.brick_lookup.get(brick_id) {
                            let dims = self.bundle.bricks[bi].dims;
                            let bw = dims[0].max(dims[1]) as f32 * 0.5 * st.scale;
                            let bh = (bone.rest_offset[2] + dims[2] as f32) * st.scale;
                            max_half_w = max_half_w.max(bw);
                            max_h = max_h.max(bh);
                        }
                    }
                    BoneVisual::Empty | BoneVisual::IkLimb(_) => {}
                }
            }
            for &(i, _) in &self.compiled_rigs[ri].bindings {
                let binding = &self.bundle.surfel_bindings[i];
                if let Some(&si) = self.surfel_lookup.get(&binding.surfel_id) {
                    let s = &self.bundle.surfels[si];
                    let sw = (s.bounds_max[0] - s.bounds_min[0])
                        .max(s.bounds_max[1] - s.bounds_min[1])
                        * 0.5
                        * st.scale;
                    let sh = s.bounds_max[2].max(s.bounds_max[2] - s.bounds_min[2]) * st.scale;
                    max_half_w = max_half_w.max(sw);
                    max_h = max_h.max(sh);
                }
            }
        }
        if max_half_w <= 0.1 {
            max_half_w = 10.0 * st.scale;
        }
        if max_h <= 0.1 {
            max_h = 18.0 * st.scale;
        }
        (max_half_w, max_h)
    }

    fn refresh_bubble_positions(&mut self) {
        for i in 0..self.speech_bubbles.len() {
            if let Some(&idx) = self.actor_lookup.get(&self.speech_bubbles[i].actor_id) {
                let position = self.actor_head_world_pos(idx);
                self.speech_bubbles[i].world_pos = position;
            }
        }
    }

    fn actor_head_world_pos(&self, actor_idx: usize) -> [f32; 3] {
        let Some(st) = self.actors.get(actor_idx) else {
            return [0.0, 0.0, 0.0];
        };
        let (_, height) = self.actor_visual_bounds(actor_idx);
        let spring_z = st.agent.spring_pos;
        [
            st.position.x + spring_z[0],
            st.position.y + spring_z[1],
            st.position.z + height + spring_z[2],
        ]
    }

    fn interaction_poses(&self) -> Option<observation::ObservedFrame> {
        (!self.interaction_plan.is_empty()).then(|| self.peek_world())
    }

    /// Picks the closest actor hit in normalized device coordinates (`ndc_x, ndc_y` in `[-1, 1]`).
    pub fn pick_actor_at_ndc(&self, ndc_x: f32, ndc_y: f32, aspect: f32) -> Option<String> {
        self.pick_actor_if(ndc_x, ndc_y, aspect, |_| true)
    }

    fn pick_actor_if(
        &self,
        ndc_x: f32,
        ndc_y: f32,
        aspect: f32,
        eligible: impl Fn(&str) -> bool,
    ) -> Option<String> {
        let (target, right, up, forward, half_w, half_h) = self.camera.ortho_basis(aspect);
        let mut best: Option<(f32, f32, &str)> = None;
        let frame = self.interaction_poses();
        for (idx, st) in self.actors.iter().enumerate() {
            let id = &self.bundle.actors[idx].id;
            if !eligible(id) {
                continue;
            }
            let (actor_hw, actor_h) = self.actor_visual_bounds(idx);
            let spring = Vec3::from_array(st.agent.spring_pos);
            let root = frame
                .as_ref()
                .and_then(|f| f.actors.get(idx))
                .filter(|p| p.actor_index == idx)
                .map_or(st.position + spring, |p| p.root.w_axis.truncate());
            let center = root + Vec3::new(0.0, 0.0, actor_h * 0.5);
            let rel = center - target;
            let px = rel.dot(right) / half_w;
            let py = rel.dot(up) / half_h;
            let rx = (actor_hw / half_w).max(0.04);
            let ry = ((actor_h * 0.55) / half_h).max(0.04);
            let dx = (ndc_x - px).abs();
            let dy = (ndc_y - py).abs();
            if dx <= rx && dy <= ry {
                let depth = rel.dot(forward);
                let dist2 = (dx / rx) * (dx / rx) + (dy / ry) * (dy / ry);
                let replace = match best {
                    None => true,
                    Some((best_depth, best_dist2, _)) => {
                        depth < best_depth - 0.5
                            || ((depth - best_depth).abs() <= 0.5 && dist2 < best_dist2)
                    }
                };
                if replace {
                    best = Some((depth, dist2, id));
                }
            }
        }
        best.map(|(_, _, id)| id.to_string())
    }

    pub fn active_speech_bubbles(&self) -> &[ActiveSpeechBubble] {
        &self.speech_bubbles
    }

    pub fn current_agent_state(&self, actor_id: &str) -> AgentBehaviorState {
        self.actor_agent_state(actor_id)
            .map(|agent| agent.state)
            .unwrap_or_default()
    }

    pub fn actor_agent_state(&self, actor_id: &str) -> Option<&ActorAgentState> {
        let idx = *self.actor_lookup.get(actor_id)?;
        Some(&self.actors.get(idx)?.agent)
    }

    pub fn agent_param(&self, actor_id: &str, name: &str) -> Option<f32> {
        self.actor_agent_state(actor_id)
            .and_then(|a| a.params.get(name).copied())
    }

    fn declared_parameter(&self, idx: usize, name: &str) -> Option<&voxlet_format::RigParamSpec> {
        let actor = &self.bundle.actors[idx];
        self.rig_lookup
            .get(&actor.rig_id)
            .and_then(|&ri| self.bundle.rigs[ri].extensions.as_ref())
            .and_then(|ext| ext.params.iter().find(|p| p.id == name))
    }

    // Validate the complete broadcast before changing any actor's previous override.
    fn parameter_writes(
        &self,
        actor_id: &str,
        name: &str,
        value: f32,
    ) -> Result<Vec<(usize, bool)>, (usize, &'static str)> {
        use voxlet_format::RigParamKind;
        let mut writes = Vec::new();
        for idx in self.actor_targets(actor_id) {
            let param = self.declared_parameter(idx, name);
            if let Some(p) = param {
                if !value.is_finite() {
                    return Err((idx, "non_finite"));
                }
                if !p.allow_host {
                    return Err((idx, "host_write_disabled"));
                }
                if value < p.min || value > p.max {
                    return Err((idx, "out_of_range"));
                }
                if (p.kind == RigParamKind::Bool && value != 0. && value != 1.)
                    || (p.kind == RigParamKind::Discrete && value.fract() != 0.)
                {
                    return Err((idx, "invalid_kind"));
                }
            }
            // Legacy unbound values are retained for agent clients only.
            if !name.is_empty() && value.is_finite() {
                writes.push((idx, param.is_some()));
            }
        }
        Ok(writes)
    }

    fn actor_targets(&self, actor_id: &str) -> std::ops::Range<usize> {
        if actor_id == "*" {
            0..self.actors.len()
        } else {
            self.actor_lookup.get(actor_id).map_or(0..0, |&i| i..i + 1)
        }
    }

    pub fn actor_param_version(&self, actor_id: &str) -> u64 {
        self.actor_agent_state(actor_id)
            .map_or(0, |a| a.param_version)
    }

    pub fn actor_param_diagnostics(&self, actor_id: &str) -> &[ParamDiagnostic] {
        self.actor_agent_state(actor_id)
            .map_or(&[], |a| a.param_diagnostics.as_slice())
    }

    pub fn resolved_actor_params(&self, actor_id: &str) -> Vec<ResolvedParamValue> {
        if self.bundle.environment.interactions.references(actor_id) {
            return self
                .peek_world()
                .actors
                .into_iter()
                .find(|p| p.actor_id == actor_id)
                .map(|p| p.resolved_params)
                .unwrap_or_default();
        }
        self.base_actor_params(actor_id)
    }

    fn base_actor_params(&self, actor_id: &str) -> Vec<ResolvedParamValue> {
        let Some(&idx) = self.actor_lookup.get(actor_id) else {
            return Vec::new();
        };
        let Some(st) = self.actors.get(idx) else {
            return Vec::new();
        };
        let Some(spec) = self.bundle.actors.get(idx) else {
            return Vec::new();
        };
        let Some(&ri) = self.rig_lookup.get(&spec.rig_id) else {
            return Vec::new();
        };
        let rig = &self.bundle.rigs[ri];
        let Some(ext) = &rig.extensions else {
            return Vec::new();
        };
        let clip_id = st.requested_clip();
        let clip_progress = rig
            .clips
            .iter()
            .find(|c| c.id == clip_id)
            .map_or(0.0, |c| clip_time(c, st.clip_clock_ms).progress);
        let overrides = &st.agent.param_overrides;
        skeleton::resolve_rig_params(ext, clip_id, clip_progress, overrides, None).1
    }

    pub fn actor_sockets(&self, actor_id: &str) -> Vec<ActorSocketSnapshot> {
        let Some(&idx) = self.actor_lookup.get(actor_id) else {
            return Vec::new();
        };
        let Some(st) = self.actors.get(idx) else {
            return Vec::new();
        };
        let Some(spec) = self.bundle.actors.get(idx) else {
            return Vec::new();
        };
        let Some(&ri) = self.rig_lookup.get(&spec.rig_id) else {
            return Vec::new();
        };
        let Some(rig) = self.bundle.rigs.get(ri) else {
            return Vec::new();
        };
        rig.sockets
            .iter()
            .enumerate()
            .map(|(si, s)| {
                let active_part_id =
                    st.socket_parts[si].map(|part| s.allowed_parts[part].id.clone());
                ActorSocketSnapshot {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    bone_id: s.bone_id.clone(),
                    category: s.category.clone(),
                    active_part_id,
                    explicit: st.socket_explicit[si],
                    options: s
                        .allowed_parts
                        .iter()
                        .map(|p| (p.id.clone(), p.label.clone()))
                        .collect(),
                }
            })
            .collect()
    }

    /// A preset's destination while the displayed camera is still gliding.
    pub fn camera_goal(&self) -> Option<CameraState> {
        self.camera_goal
    }

    pub fn current_shatter_amount(&self) -> f32 {
        if let Some(ms) = self.shatter_pulse_ms {
            let [p1x, p1y] = self.curve_p1;
            let [p2x, p2y] = self.curve_p2;
            if ms < 900.0 {
                let u = (ms / 900.0).clamp(0.0, 1.0);
                eval_cubic_bezier(p1x, p1y, p2x, p2y, u).clamp(0.0, 1.25)
            } else if ms < 1550.0 {
                1.0
            } else {
                let u = ((ms - 1550.0) / 1250.0).clamp(0.0, 1.0);
                let s = eval_cubic_bezier(p1x, p1y, p2x, p2y, u).clamp(0.0, 1.25);
                (1.0 - s).clamp(0.0, 1.25)
            }
        } else {
            self.shatter_manual.clamp(0.0, 1.0)
        }
    }

    pub fn drain_events(&mut self) -> Vec<EngineEvent> {
        std::mem::take(&mut self.pending_events)
    }

    pub fn primary_actor_playback(&self) -> Option<ActorPlaybackState> {
        let spec = self.bundle.actors.first()?;
        self.actor_playback(&spec.id)
    }

    pub fn actor_playback(&self, actor_id: &str) -> Option<ActorPlaybackState> {
        self.actor_playback_at(actor_id, None)
    }

    /// Use the actual evaluated clip when a frame is available, including
    /// directional variants and temporary director reactions.
    pub fn actor_playback_at(
        &self,
        actor_id: &str,
        observed: Option<&observation::ObservedFrame>,
    ) -> Option<ActorPlaybackState> {
        let &idx = self.actor_lookup.get(actor_id)?;
        let st = self.actors.get(idx)?;
        let spec = self.bundle.actors.get(idx)?;
        let &ri = self.rig_lookup.get(&spec.rig_id)?;
        let rig = self.bundle.rigs.get(ri)?;
        let sampled;
        let observed =
            if observed.is_none() && self.bundle.environment.interactions.references(actor_id) {
                sampled = self.peek_world();
                Some(&sampled)
            } else {
                observed
            };
        // Full-frame packet readbacks normally preserve instance order. Culled
        // frames may omit actors, so never trust the vector position alone.
        let pose = observed
            .filter(|o| o.frame.roster_revision == self.roster_revision)
            .and_then(|o| {
                let matches_actor = |p: &&ActorPose| {
                    p.actor_index == idx && p.actor_id == actor_id && p.rig_id == spec.rig_id
                };
                o.actors
                    .get(idx)
                    .filter(matches_actor)
                    .or_else(|| o.actors.iter().find(matches_actor))
            });
        let resolved = match pose {
            Some(pose) => pose.resolved.as_deref(),
            None => rig
                .clips
                .iter()
                .find(|c| c.id == st.requested_clip())
                .map(|c| c.id.as_str()),
        };
        let clip = resolved
            .and_then(|id| rig.clips.iter().find(|c| c.id == id))
            .or_else(|| rig.clips.first())?;
        // A declared variant changes the drawing keys, while the requested clip
        // continues to own the playhead, loop period, and normalized progress.
        let clock_clip = pose
            .filter(|p| p.variant_clip.is_some())
            .and_then(|p| rig.clips.iter().find(|c| c.id == p.requested))
            .unwrap_or(clip);
        let sample = pose
            .and_then(|pose| pose.sampled)
            .unwrap_or_else(|| clip_time(clock_clip, st.clip_clock_ms));
        let transition = if let Some(pose) = pose {
            pose.transition.clone()
        } else {
            st.transition_from_clip_id.as_ref().map(|from| {
                observation::Transition::new(from, &clip.id, self.transition_weight(st))
            })
        };
        let keys = card_keys(rig, clip);
        let local = keys
            .partition_point(|kf| kf.t <= sample.progress)
            .saturating_sub(1);
        let global = keys.get(local).map_or(0, |k| k.frame_index as u32);
        // Retain the legacy card telemetry between image keys, including
        // the fraction through a held frame and the reset at an interior key.
        let (prev, blend) = if let Some(next) = keys.get(local + 1) {
            let start = keys[local].t;
            let span = (next.t - start).max(1e-6);
            (global, ((sample.progress - start) / span).clamp(0., 1.))
        } else {
            let (prev, _, blend) = frame_blend(keys, sample.progress);
            (prev, blend)
        };
        let (prev_frame_idx, frame_blend) = if let Some(transition) = &transition {
            // A directional transition can have a different source drawing per view.
            let drawn = observed.zip(pose).and_then(|(frame, pose)| {
                let from = st.transition_from_clip_id.as_ref()?;
                let ext = rig.extensions.as_ref()?;
                if !ext
                    .direction_variants
                    .iter()
                    .any(|spec| &spec.logical_clip == from)
                {
                    return None;
                }
                let cards = frame.frame.card_instances.get(pose.cards.clone())?;
                Some(cards.first()?.prev_frame_index)
            });
            (
                drawn.or(st.transition_from_frame).unwrap_or(prev),
                transition.frame_blend,
            )
        } else if self.subframe_smooth {
            (prev, blend)
        } else {
            (global, 0.)
        };
        Some(ActorPlaybackState {
            actor_id: spec.id.clone(),
            clip_id: clip.id.clone(),
            requested_clip_id: st.requested_clip().into(),
            resolved_clip_id: resolved.map(str::to_owned),
            clock_clip_id: resolved.map(|_| clock_clip.id.clone()),
            sample,
            morph_active: transition.is_some(),
            transition,
            duration_ms: clock_clip.duration_ms.max(16),
            progress: sample.progress,
            clip_clock_ms: sample.legacy_phase_ms,
            local_frame_idx: local as u32,
            frame_count: keys.len() as u32,
            global_frame_idx: global,
            prev_frame_idx,
            frame_blend,
            paused: self.paused,
            time_scale: self.time_scale,
            shatter_amount: self.current_shatter_amount(),
            shatter_mode: self.shatter_mode,
            actor_particles: st.particle_sample(self.time_ms),
        })
    }

    /// Replay from the authored starting poses using the already compiled scene.
    /// Instance controls and clip selections survive. Placement, transitions,
    /// bone previews and transient palette overrides restart at their defaults.
    pub fn reset_and_seek(&mut self, target_ms: u64) {
        self.control_revision = self.control_revision.wrapping_add(1);
        self.bone_previews.clear();
        for (idx, (actor, spec)) in self.actors.iter_mut().zip(&self.bundle.actors).enumerate() {
            actor.reset_playback(idx, spec, &self.bundle.environment, &self.spline_lookup);
        }
        self.time_ms = 0;
        self.clock_remainder_ms = 0.;

        let step = 50u64;
        let mut rem = target_ms;
        while rem > 0 {
            let dt = rem.min(step);
            self.step_internal(dt as f32);
            rem -= dt;
        }
        self.refresh_bubble_positions();
    }

    pub fn step(&mut self, dt_ms: f32) -> SimFrameSnapshot {
        if self.has_view_drivers() {
            let base = self.step_rendered(dt_ms);
            self.main_view_frame(&base).into_owned()
        } else {
            self.advance(dt_ms, None, false)
        }
    }

    fn advance(
        &mut self,
        dt_ms: f32,
        poses: Option<&mut Vec<ActorPose>>,
        include_offscreen: bool,
    ) -> SimFrameSnapshot {
        let mut elapsed_ms = 0.0;
        if !self.paused && dt_ms > 0.0 {
            self.control_revision = self.control_revision.wrapping_add(1);
            if self.time_scale < 0.0 {
                self.rewind_timeline(f64::from(dt_ms) * -f64::from(self.time_scale));
            } else {
                elapsed_ms = dt_ms * self.time_scale;
                self.step_internal(elapsed_ms);
            }
        } else {
            advance_camera_track(
                &mut self.camera,
                &mut self.camera_goal,
                self.tour_playing,
                &self.bundle.scroll_tour,
                self.time_ms,
                dt_ms.max(16.0),
            );
        }
        // Always advance shatter swirl, pulse, cross-clip morph, spring physics, emotion bursts & speech bubbles smoothly.
        if dt_ms > 0.0 {
            let dt_sec = dt_ms * 0.001;
            for actor in &mut self.actors {
                let agent = &mut actor.agent;
                step_actor_spring(agent, dt_sec);
                if agent.emotion_burst_remaining_ms > 0.0 {
                    agent.emotion_burst_remaining_ms =
                        (agent.emotion_burst_remaining_ms - dt_ms).max(0.0);
                }
            }
            let decay_ms = dt_ms.round().max(1.0) as u32;
            for bubble in &mut self.speech_bubbles {
                bubble.remaining_ms = bubble.remaining_ms.saturating_sub(decay_ms);
            }
            self.speech_bubbles.retain(|b| b.remaining_ms > 0);
            self.refresh_bubble_positions();

            self.advance_animations(elapsed_ms, dt_ms);
            if let Some(elapsed) = self.shatter_pulse_ms {
                let next = elapsed + dt_ms;
                if next >= 2800.0 {
                    self.shatter_pulse_ms = None;
                    self.shatter_manual = 0.0;
                } else {
                    self.shatter_pulse_ms = Some(next);
                }
            }
            if self.current_shatter_amount() > 0.001 {
                self.shatter_phase += dt_ms * 0.001;
            }
        }
        let mut snapshot = self.snapshot_with_poses(poses, include_offscreen);
        snapshot.dt_sec = elapsed_ms * 0.001;
        snapshot
    }

    fn step_internal(&mut self, dt_ms: f32) {
        let elapsed = self.clock_remainder_ms + f64::from(dt_ms);
        let whole_ms = elapsed.round();
        self.time_ms = self.time_ms.saturating_add(whole_ms as u64);
        self.clock_remainder_ms = elapsed - whole_ms;
        let dt_sec = dt_ms * 0.001;
        advance_camera_track(
            &mut self.camera,
            &mut self.camera_goal,
            self.tour_playing,
            &self.bundle.scroll_tour,
            self.time_ms,
            dt_ms,
        );

        let mut leader_progress: HashMap<usize, f32> = HashMap::new();

        for actor_idx in 0..self.actors.len() {
            self.actors[actor_idx].remember_clip_clock();
            let spec = &self.bundle.actors[actor_idx];
            let walk_ref_speed = self
                .rig_lookup
                .get(&spec.rig_id)
                .map(|&ri| self.bundle.rigs[ri].walk_reference_speed.max(1.0))
                .unwrap_or(12.0);

            match &spec.behavior {
                ActorBehavior::Stationary { clip_id, .. }
                | ActorBehavior::Synced { clip_id, .. } => {
                    let st = &mut self.actors[actor_idx];
                    st.advance_placement(dt_ms);
                    st.active_clip_id
                        .clone_from(st.override_clip_id.as_ref().unwrap_or(clip_id));
                    st.clip_clock_ms += dt_ms as f64;
                }
                ActorBehavior::SplinePatrol {
                    spline_id,
                    speed_vps,
                    lateral_offset,
                    walk_clip_id,
                    stops,
                    ..
                } => {
                    let Some(sp) = self.spline_lookup.get(spline_id) else {
                        continue;
                    };
                    let st = &mut self.actors[actor_idx];
                    if st.stop_hold_remaining_ms > 0.0 {
                        st.stop_hold_remaining_ms = (st.stop_hold_remaining_ms - dt_ms).max(0.0);
                        st.clip_clock_ms += dt_ms as f64;
                    } else {
                        let prev_u = st.progress_u;
                        let du = (*speed_vps * dt_sec) / sp.total_length;
                        let raw_next_u = prev_u + du;
                        let next_u = if sp.closed_loop {
                            raw_next_u.rem_euclid(1.0)
                        } else {
                            raw_next_u.clamp(0.0, 1.0)
                        };

                        let mut triggered_stop = None;
                        for (si, stop) in stops.iter().enumerate() {
                            if st.last_stop_idx == Some(si) {
                                continue;
                            }
                            let crossed = if next_u >= prev_u {
                                prev_u < stop.progress_u && stop.progress_u <= next_u
                            } else {
                                prev_u < stop.progress_u || stop.progress_u <= next_u
                            };
                            if crossed {
                                triggered_stop = Some(si);
                                break;
                            }
                        }

                        let stride_ratio = (*speed_vps / walk_ref_speed).clamp(0.45, 2.4);
                        if let Some(si) = triggered_stop {
                            let stop = &stops[si];
                            st.record_patrol_arrival(stop.progress_u, du, dt_ms, stride_ratio);
                            st.progress_u = stop.progress_u;
                            st.stop_hold_remaining_ms = stop.hold_ms as f32;
                            st.last_stop_idx = Some(si);
                            st.active_clip_id = stop.clip_id.clone();
                            st.clip_clock_ms = 0.0;
                            let (pos, path_yaw) = sp.sample(st.progress_u, *lateral_offset);
                            st.position.x = pos.x;
                            st.position.y = pos.y;
                            st.yaw = stop.face_yaw.unwrap_or(path_yaw);
                        } else {
                            if (next_u - prev_u).abs() > 0.02 {
                                st.last_stop_idx = None;
                            }
                            st.progress_u = next_u;
                            st.active_clip_id.clone_from(walk_clip_id);
                            st.clip_clock_ms += (dt_ms * stride_ratio) as f64;
                            let (pos, path_yaw) = sp.sample(st.progress_u, *lateral_offset);
                            st.position.x = pos.x;
                            st.position.y = pos.y;
                            st.yaw = path_yaw;
                        }
                    }
                    st.position.z = sample_environment_z(
                        &self.bundle.environment,
                        st.position.x,
                        st.position.y,
                        st.position.z,
                        spec.surface_mode,
                    );
                    leader_progress.insert(actor_idx, st.progress_u);
                }
                ActorBehavior::FormationFollow { .. } => {}
            }
        }

        for actor_idx in 0..self.actors.len() {
            let spec = &self.bundle.actors[actor_idx];
            let ActorBehavior::FormationFollow {
                leader_actor_id,
                spline_id,
                progress_delta_u,
                lateral_offset,
                active_clip_id,
            } = &spec.behavior
            else {
                continue;
            };
            let Some(&leader_idx) = self.actor_lookup.get(leader_actor_id) else {
                continue;
            };
            let Some(sp) = self.spline_lookup.get(spline_id) else {
                continue;
            };
            let base_u = leader_progress
                .get(&leader_idx)
                .copied()
                .unwrap_or(self.actors[leader_idx].progress_u);
            let u = if sp.closed_loop {
                (base_u + *progress_delta_u).rem_euclid(1.0)
            } else {
                (base_u + *progress_delta_u).clamp(0.0, 1.0)
            };
            let (pos, path_yaw) = sp.sample(u, *lateral_offset);
            let st = &mut self.actors[actor_idx];
            st.progress_u = u;
            st.position.x = pos.x;
            st.position.y = pos.y;
            st.position.z = sample_environment_z(
                &self.bundle.environment,
                pos.x,
                pos.y,
                pos.z,
                spec.surface_mode,
            );
            st.yaw = path_yaw;
            st.active_clip_id.clone_from(active_clip_id);
            st.clip_clock_ms += dt_ms as f64;
        }

        let t_sec = self.time_ms as f32 * 0.001;
        for (st, spec) in self.actors.iter_mut().zip(&self.bundle.actors) {
            if spec.surface_mode == SurfaceMode::WaterBuoyant {
                let phase = st.motion_seed as f32 * 1.7;
                st.roll = (t_sec * 1.35 + phase).sin() * 0.026;
                st.pitch = (t_sec * 0.95 + phase * 0.7).cos() * 0.015;
            }
        }
    }

    pub fn evaluate_snapshot(&mut self) -> SimFrameSnapshot {
        if self.has_view_drivers() {
            let base = self.evaluate_rendered();
            self.main_view_frame(&base).into_owned()
        } else {
            self.snapshot_with_poses(None, false)
        }
    }

    fn snapshot_with_poses(
        &mut self,
        poses: Option<&mut Vec<ActorPose>>,
        include_offscreen: bool,
    ) -> SimFrameSnapshot {
        let positions: Vec<Vec3> = self.actors.iter().map(|a| a.position).collect();
        let dir_frame = evaluate_director_cues(
            &self.bundle.director_cues,
            &self.bundle.actors,
            &self.actor_lookup,
            &positions,
            self.time_ms,
            &mut self.active_cue_flags,
            &mut self.pending_events,
        );
        self.bone_previews.retain(|id, preview| {
            preview.clip_id == self.actors[self.actor_lookup[id]].requested_clip()
        });
        self.frame_id = self.frame_id.wrapping_add(1);
        let bursts = std::mem::take(&mut self.particle_bursts);
        // Record edges from the same probes used to drive this frame. Read-only
        // observations never consume an edge, even during a paused edit.
        let mut changes = Vec::new();
        let frame = self.compose_snapshot(
            poses,
            include_offscreen,
            dir_frame,
            bursts,
            &mut |i, active| {
                if self.active_contacts[i] != active {
                    changes.push((i, active));
                }
            },
        );
        for (contact_index, active) in changes {
            self.active_contacts[contact_index] = active;
            if animation::can_emit(&mut self.pending_events) {
                let contact = &self.bundle.environment.interactions.contacts[contact_index];
                self.pending_events.push(EngineEvent::ContactChanged {
                    contact_index,
                    active,
                    at_ms: self.time_ms,
                    source_id: contact.source.actor.clone(),
                    target_id: contact.target.actor.clone(),
                    actor_id: contact.response.actor.clone(),
                });
            }
        }
        frame
    }

    fn compose_snapshot(
        &self,
        mut poses: Option<&mut Vec<ActorPose>>,
        include_offscreen: bool,
        dir_frame: director::EvaluatedDirectorFrame,
        particle_bursts: Vec<ParticleBurst>,
        contact: &mut dyn FnMut(usize, bool),
    ) -> SimFrameSnapshot {
        let mut layer_instances = Vec::new();
        let mut actor_particles = Vec::new();
        let mut brick_instances = Vec::with_capacity(self.actors.len() * 8);
        let mut card_instances =
            Vec::with_capacity(self.bundle.placed_cards.len() + self.actors.len());
        let mut surfel_instances = Vec::with_capacity(self.actors.len());
        let mut surfel_skin_matrices: Vec<[[f32; 4]; 3]> = Vec::new();
        let mut surfel_morph_weights: Vec<f32> = Vec::new();

        for pc in &self.bundle.placed_cards {
            let Some(&card_idx) = self.card_lookup.get(&pc.card_id) else {
                continue;
            };
            let card_asset = &self.bundle.cards[card_idx];
            let frame_count = card_asset.frame_count().max(1);
            let frame_idx =
                ((self.time_ms / 180) as usize + pc.outline_group as usize) % frame_count;
            card_instances.push(EvaluatedCardInstance {
                backdrop: None,
                anchor_world: Vec3::from_array(pc.position),
                size_voxels: Vec2::from_array(pc.size_voxels),
                yaw: pc.yaw,
                pitch: pc.pitch,
                roll: pc.roll,
                card_index: card_idx as u32,
                frame_index: frame_idx as u32,
                prev_frame_index: frame_idx as u32,
                frame_blend: 0.0,
                morph_arc_strength: 0.0,
                is_cross_clip_morph: false,
                facing: card_asset.facing,
                wind_phase: pc.wind_phase,
                wind_amplitude: pc.wind_amplitude,
                outline_group: pc.outline_group,
                ffd_bend: 0.0,
                ffd_squash: 0.0,
                ffd_hair_wave: 0.0,
                ffd_blink: 0.0,
            });
        }

        let mut rotations = rotation_keys(&dir_frame.bone_rot_overrides);
        for (id, preview) in &self.bone_previews {
            let idx = self.actor_lookup[id];
            // Read-only observations cannot prune obsolete previews.
            if preview.clip_id != self.actors[idx].requested_clip() {
                continue;
            }
            if let preview::PreviewTarget::Absolute { bone_id, rotation } = &preview.target {
                rotations.insert((idx, bone_id.as_str()), (1.0, *rotation));
            }
        }
        let shatter_amount = self.current_shatter_amount();
        // A world observation can query actors outside this camera. Ordinary
        // playback still omits distant draws and the GPU keeps its own frustum.
        let cull_visuals = !include_offscreen && self.actors.len() > 2 && shatter_amount <= 0.001;
        let (target, right, up, _, _, _) = self.camera.ortho_basis(1.0);
        let height = self.camera.ortho_height_voxels.max(16.0);
        let wind = Vec2::from_array(self.bundle.environment.wind_direction);
        let wind_reach = (wind.length() + 0.12) * self.bundle.environment.wind_strength.abs();

        let mut links = interactions::Frame::default();
        for (actor_idx, pass) in interactions::passes(&self.interaction_plan, self.actors.len()) {
            let st = &self.actors[actor_idx];
            let effect = links.effect(actor_idx);
            let shift = effect.map_or(Vec3::ZERO, |e| e.shift);
            let spec = &self.bundle.actors[actor_idx];
            let Some(&rig_idx) = self.rig_lookup.get(&spec.rig_id) else {
                continue;
            };
            let rig = &self.bundle.rigs[rig_idx];

            let (effective_clip_id, effective_yaw) =
                if let Some((react_clip, look_pos)) = dir_frame.crowd_reactions.get(&actor_idx) {
                    let y = look_pos
                        .map(|lp| {
                            let d = lp - st.position;
                            d.y.atan2(d.x)
                        })
                        .unwrap_or(st.yaw);
                    (react_clip.as_str(), y)
                } else {
                    (st.requested_clip(), st.yaw)
                };

            let response = effect.and_then(|e| e.action);
            let (effective_clip_id, clip_clock_ms) =
                response.unwrap_or((effective_clip_id, st.clip_clock_ms));
            let cross_fade = st
                .transition_from_clip_id
                .as_deref()
                .filter(|_| response.is_none())
                .map(|prev_clip_id| ClipCrossFade {
                    prev_clip_id,
                    prev_clock_ms: st.transition_from_clock_ms,
                    weight: self.transition_weight(st),
                    prev_frames: &st.transition_from_frames,
                    arc_strength: self.morph_arc_strength,
                });
            let has_cross_fade = cross_fade.is_some();

            let apply_idle_motion = self.secondary_motion_enabled
                && self.bundle.actors.len() <= 8
                && rig
                    .extensions
                    .as_ref()
                    .and_then(|e| e.live_layers.as_ref())
                    .is_none();
            let agent = &st.agent;
            let (trans_delta, yaw_delta, roll_delta, scale_mul) = compute_secondary_motion_offset(
                self.time_ms as f32 * 0.001,
                st.motion_seed,
                agent,
                &self.secondary_motion,
                apply_idle_motion,
            );
            let deform = compute_card_deform_context(
                self.time_ms,
                st.motion_seed,
                agent,
                &self.secondary_motion,
                self.bundle.environment.wind_strength,
                apply_idle_motion,
                agent_rt::resting_clip(effective_clip_id),
            );

            // Cull only visual emission. Movement, cues, springs, clocks and overlays
            // have independent lifetimes, including while an actor is off camera.
            let world_pos = st.position + trans_delta + shift;
            let backdrop = self
                .bundle
                .environment
                .staging
                .as_ref()
                .and_then(|stage| stage.projection(&spec.id));
            let particles = st
                .particle_sample(self.time_ms)
                .filter(|p| p.progress > 0. && p.progress < 1.);
            if cull_visuals
                && particles.is_none()
                && pass.is_none()
                && backdrop.is_none()
                && st
                    .pose_layers
                    .as_ref()
                    .is_none_or(|layers| !layers.active_at(self.time_ms))
                && rig.extensions.is_none()
                && agent.emotion_burst_remaining_ms <= 0.0
                && !self.speech_bubbles.iter().any(|b| b.actor_id == spec.id)
            {
                let actor_r =
                    st.visual_radius * st.scale.abs() * scale_mul.abs().max_element().max(1.0)
                        + wind_reach;
                let rel = world_pos - target;
                if rel.dot(right).abs() > height * 3.0 + actor_r + 64.0
                    || rel.dot(up).abs() > height * 1.5 + actor_r + 64.0
                {
                    continue;
                }
            }
            let cards_before = card_instances.len();
            let bricks_before = brick_instances.len();
            let surfels_before = surfel_instances.len();
            let layers_before = layer_instances.len();
            let mut probe = pass.map(|_| interactions::Probe::default());
            evaluate_compiled_actor_skeleton(
                actor_idx,
                st.motion_seed,
                spec,
                rig,
                &self.compiled_rigs[rig_idx],
                &st.visual_overrides,
                world_pos,
                effective_yaw + yaw_delta,
                st.pitch,
                st.roll + roll_delta,
                st.scale,
                scale_mul,
                effective_clip_id,
                clip_clock_ms,
                st.pose_layers.as_ref(),
                st.joint_springs.as_ref(),
                self.time_ms,
                self.camera.yaw_rad,
                deform,
                &agent.param_overrides,
                effect.map(|e| &e.params),
                probe.as_mut(),
                &self.bundle.bricks,
                &self.bundle.cards,
                &self.bundle.surfels,
                &self.bundle.surfel_bindings,
                &self.brick_lookup,
                &self.card_lookup,
                &self.surfel_lookup,
                &self.weight_ramps,
                self.surfel_outline_override,
                &rotations,
                cross_fade,
                &st.socket_parts,
                if st.palette_override.is_empty() {
                    &spec.palette_remap
                } else {
                    &st.palette_override
                },
                &mut brick_instances,
                &mut card_instances,
                &mut surfel_instances,
                &mut surfel_skin_matrices,
                &mut surfel_morph_weights,
                self.subframe_smooth,
                self.bone_previews
                    .get(&spec.id)
                    .filter(|p| p.clip_id == st.requested_clip())
                    .and_then(|p| match &p.target {
                        preview::PreviewTarget::ViewSample { driver, .. } => Some(driver),
                        _ => None,
                    }),
                None,
                (!st.layer_overrides.is_empty()).then_some(&st.layer_overrides),
                &mut layer_instances,
                poses.as_deref_mut(),
            );
            if let (Some((node, after)), Some(sample)) = (pass, probe) {
                links.measure(
                    &self.bundle.environment.interactions,
                    node,
                    after,
                    sample,
                    st.clip_clock_ms,
                    contact,
                );
                continue;
            }

            if let Some(pose) = poses
                .as_deref_mut()
                .and_then(|list| list.last_mut())
                .filter(|p| p.actor_index == actor_idx)
            {
                pose.frame_remainder_ms = self.clock_remainder_ms;
                if spec.behavior.is_stationary() {
                    pose.placement = Some(observation::TakePlacement {
                        position: (st.position + shift).to_array(),
                        yaw: st.yaw,
                        scale: st.scale,
                    });
                }
            }

            if backdrop.is_some() {
                for card in &mut card_instances[cards_before..] {
                    card.backdrop = backdrop;
                }
            }
            if let Some(particles) = particles {
                actor_particles.push(ActorParticleFrame {
                    actor_index: actor_idx,
                    motion: particles.motion,
                    progress: particles.progress,
                    cards: cards_before..card_instances.len(),
                    bricks: bricks_before..brick_instances.len(),
                    surfels: surfels_before..surfel_instances.len(),
                    layers: layers_before..layer_instances.len(),
                });
            }
            if !has_cross_fade {
                skeleton::finish_cards(&mut card_instances[cards_before..], self.subframe_smooth);
            }
        }

        let mut emotion_bursts = Vec::new();
        for (actor_idx, actor) in self.actors.iter().enumerate() {
            let agent = &actor.agent;
            if agent.emotion_burst_remaining_ms > 0.0 && agent.emotion_burst_duration_ms > 0.0 {
                if let Some((emotion, intensity)) = &agent.emotion {
                    let progress = (1.0
                        - agent.emotion_burst_remaining_ms / agent.emotion_burst_duration_ms)
                        .clamp(0.0, 1.0);
                    let actor_id = self.bundle.actors[actor_idx].id.clone();
                    emotion_bursts.push(ActiveEmotionBurst {
                        actor_id,
                        emotion: emotion.clone(),
                        progress,
                        intensity: *intensity,
                        world_pos: self.actor_head_world_pos(actor_idx),
                    });
                }
            }
        }

        let staging = self.sample_staging(&links);
        SimFrameSnapshot {
            frame_id: self.frame_id,
            roster_revision: self.roster_revision,
            view_id: String::new(),
            camera_version: 0,
            dt_sec: 0.0,
            particle_emitter: self.particle_emitter,
            particle_bursts,
            actor_particles,
            time_ms: self.time_ms,
            camera: self.camera,
            night_blend: staging
                .as_ref()
                .and_then(|s| s.lighting)
                .map_or(self.night_blend, |k| k.night),
            staging,
            wind_dir: Vec2::from_array(self.bundle.environment.wind_direction),
            wind_strength: self.bundle.environment.wind_strength,
            brick_instances,
            layer_instances,
            card_instances,
            surfel_instances,
            surfel_skin_matrices,
            surfel_morph_weights,
            surfel_lod_bias: self.surfel_lod_bias,
            surfel_use_compute: self.surfel_use_compute,
            active_cues: dir_frame.active_cues,
            shatter_amount,
            shatter_phase: self.shatter_phase,
            shatter_mode: self.shatter_mode,
            pixel_upscale_override: self.pixel_upscale_override,
            transparent_bg: self.transparent_bg,
            parallax_strength: self.parallax_strength,
            dof_strength: self.dof_strength,
            sprite_lighting: self.sprite_lighting,
            speech_bubbles: self.speech_bubbles.clone(),
            emotion_bursts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ik::solve_two_bone_ik;
    use crate::math::smoothstep;

    #[test]
    fn two_bone_ik_and_signed_smoothstep_invariants() {
        let root = Vec3::new(0.0, 0.0, 10.0);
        let target = Vec3::new(0.0, 4.0, 2.0);
        let sol = solve_two_bone_ik(root, target, 5.0, 5.0, Vec3::Y);
        assert!((sol.root_pos.distance(sol.mid_pos) - 5.0).abs() < 1e-3);
        assert!((sol.mid_pos.distance(sol.end_pos) - 5.0).abs() < 1e-3);
        assert!(sol.end_pos.distance(target) < 1e-2);
        assert!(sol.mid_pos.y > 2.0);

        // Descending window (`edge0 = 52 > edge1 = 26`): midpoint `x = 39` must yield 0.5
        assert!((smoothstep(52.0, 26.0, 39.0) - 0.5).abs() < 1e-4);

        // Cubic-Bezier easing invariants (linear + spring overshoot)
        for x in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            assert!((eval_cubic_bezier(0.0, 0.0, 1.0, 1.0, x) - x).abs() < 1e-3);
        }
        assert!(eval_cubic_bezier(0.22, 1.0, 0.36, 1.0, 0.25) > 0.45);
        assert!(eval_cubic_bezier(0.34, 1.45, 0.64, 1.0, 0.55) > 1.0);
    }

    #[test]
    fn clearing_state_machine_with_empty_rules_resets_to_none() {
        use voxlet_format::{
            AgentStateRule, BundleMetadata, EnvironmentSpec, MaterialPalette, MotionClip3D,
            RigBoneSpec, RigTemplate, SceneActorSpec,
        };

        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "sm_clear_test".into(),
                title: "SM Clear Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks: Vec::new(),
            cards: Vec::new(),
            placed_cards: Vec::new(),
            rigs: vec![RigTemplate {
                id: "rig".into(),
                bones: vec![RigBoneSpec {
                    id: "root".into(),
                    parent_index: None,
                    rest_offset: [0.0, 0.0, 0.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Empty,
                }],
                clips: vec![
                    MotionClip3D {
                        id: "idle".into(),
                        duration_ms: 1000,
                        mode: voxlet_format::LoopMode::Loop,
                        art_tick_hz: 0,
                        tracks: Vec::new(),
                    },
                    MotionClip3D {
                        id: "work_code".into(),
                        duration_ms: 1000,
                        mode: voxlet_format::LoopMode::Loop,
                        art_tick_hz: 0,
                        tracks: Vec::new(),
                    },
                    MotionClip3D {
                        id: "happy_dance".into(),
                        duration_ms: 1000,
                        mode: voxlet_format::LoopMode::Loop,
                        art_tick_hz: 0,
                        tracks: Vec::new(),
                    },
                ],
                walk_reference_speed: 10.0,
                sockets: Vec::new(),
                extensions: None,
            }],
            splines: Vec::new(),
            actors: vec![SceneActorSpec {
                id: "agent_0".into(),
                role_tag: "agent".into(),
                rig_id: "rig".into(),
                initial_position: [0.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 1,
                palette_remap: Vec::new(),
                visual_overrides: Vec::new(),
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: Vec::new(),
            camera_presets: vec![CameraPreset::default()],
            scroll_tour: Vec::new(),
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        };

        let mut sim = VoxletSimulation::new(bundle);
        sim.apply_packet(HostPacket::SetAgentStateMachine {
            spec: AgentStateMachineSpec {
                default_state: AgentBehaviorState::Thinking,
                rules: vec![AgentStateRule {
                    state: AgentBehaviorState::Thinking,
                    clip_id: "happy_dance".into(),
                    transition_ms: 100.0,
                    motion_boost: 1.8,
                }],
                secondary_motion: SecondaryMotionSpec {
                    blink_interval_ms: 1500,
                    ..SecondaryMotionSpec::default()
                },
            },
        });
        assert!(sim.state_machine.is_some());
        assert_eq!(
            sim.current_agent_state("agent_0"),
            AgentBehaviorState::Thinking
        );
        assert_eq!(
            sim.actor_playback("agent_0").map(|p| p.clip_id),
            Some("happy_dance".into())
        );

        // Sending empty rules clears the custom state machine while still applying secondary_motion.
        sim.apply_packet(HostPacket::SetAgentStateMachine {
            spec: AgentStateMachineSpec {
                default_state: AgentBehaviorState::Idle,
                rules: Vec::new(),
                secondary_motion: SecondaryMotionSpec {
                    blink_interval_ms: 2600,
                    ..SecondaryMotionSpec::default()
                },
            },
        });
        assert!(sim.state_machine.is_none());
        assert_eq!(sim.secondary_motion.blink_interval_ms, 2600);
        // Existing state/clip stays intact until a new state is requested.
        assert_eq!(
            sim.current_agent_state("agent_0"),
            AgentBehaviorState::Thinking
        );

        // Subsequent SetAgentState falls back to default keyword resolution (`work_code`).
        sim.apply_packet(HostPacket::SetAgentState {
            actor_id: "agent_0".into(),
            state: AgentBehaviorState::Coding,
        });
        assert_eq!(
            sim.actor_playback("agent_0").map(|p| p.clip_id),
            Some("work_code".into())
        );
    }
}
