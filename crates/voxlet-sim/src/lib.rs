//! Deterministic 3D voxel/pixel world simulation, quaternion IK rigging, autonomous crowd AI,
//! and multi-actor Director choreography for Voxlet.

pub mod ik;
pub mod packet;
pub mod spline;

use std::collections::HashMap;

use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use voxlet_format::{
    ActorBehavior, BoneKeyframe, BoneVisual, CameraPreset, CardFacing, DirectorAction,
    DirectorTrigger, EasingKind, LoopMode, MotionClip3D, RigTemplate, SceneActorSpec, SurfaceMode,
    VoxletWorldBundle,
};

use crate::ik::solve_two_bone_ik;
use crate::packet::{EngineEvent, HostPacket};
use crate::spline::{sample_environment_z, CompiledSpline};

#[derive(Debug, Clone, Copy)]
pub struct CameraState {
    pub target: Vec3,
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub ortho_height_voxels: f32,
}

impl From<&CameraPreset> for CameraState {
    fn from(p: &CameraPreset) -> Self {
        Self {
            target: Vec3::from_array(p.target),
            yaw_rad: p.yaw_rad,
            pitch_rad: p.pitch_rad,
            ortho_height_voxels: p.ortho_height_voxels,
        }
    }
}

/// GPU-ready dynamic 3D voxel brick instance emitted per frame.
#[derive(Debug, Clone, Copy)]
pub struct EvaluatedBrickInstance {
    pub world_from_local: Mat4,
    pub local_from_world: Mat4,
    pub brick_index: u32,
    pub frame_index: u32,
    pub dims: [u16; 3],
    pub pivot: [f32; 3],
    pub outline_group: u16,
    pub twist_yaw: f32,
    pub bend: f32,
    /// Encodes up to 2 fast `(from -> to)` costume color remaps packed in `u32` (`from0, to0, from1, to1`).
    pub remap_pair0: [u8; 4],
    pub remap_pair1: [u8; 4],
}

/// GPU-ready 2.5D depth-tested pixel card instance emitted per frame.
#[derive(Debug, Clone, Copy)]
pub struct EvaluatedCardInstance {
    pub anchor_world: Vec3,
    pub size_voxels: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub card_index: u32,
    pub frame_index: u32,
    pub facing: CardFacing,
    pub wind_phase: f32,
    pub wind_amplitude: f32,
    pub outline_group: u16,
}

#[derive(Debug, Clone)]
pub struct SimFrameSnapshot {
    pub time_ms: u64,
    pub camera: CameraState,
    pub night_blend: f32,
    pub wind_dir: Vec2,
    pub wind_strength: f32,
    pub brick_instances: Vec<EvaluatedBrickInstance>,
    pub card_instances: Vec<EvaluatedCardInstance>,
    pub active_cues: Vec<String>,
}

#[derive(Debug, Clone)]
struct ActorState {
    spec_idx: usize,
    position: Vec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    progress_u: f32,
    active_clip_id: String,
    clip_clock_ms: f64,
    stop_hold_remaining_ms: f32,
    last_stop_idx: Option<usize>,
}

pub struct VoxletSimulation {
    pub bundle: VoxletWorldBundle,
    brick_lookup: HashMap<String, usize>,
    card_lookup: HashMap<String, usize>,
    rig_lookup: HashMap<String, usize>,
    spline_lookup: HashMap<String, CompiledSpline>,
    actor_lookup: HashMap<String, usize>,
    actors: Vec<ActorState>,
    pub camera: CameraState,
    camera_goal: Option<CameraState>,
    pub time_ms: u64,
    pub paused: bool,
    pub time_scale: f32,
    pub tour_playing: bool,
    pub night_blend: f32,
    active_cue_flags: Vec<bool>,
    pending_events: Vec<EngineEvent>,
}

fn apply_easing(kind: EasingKind, t: f32) -> f32 {
    let u = t.clamp(0.0, 1.0);
    match kind {
        EasingKind::Linear => u,
        EasingKind::EaseInOutSine => -(std::f32::consts::PI * u).cos() * 0.5 + 0.5,
        EasingKind::EaseOutCubic => 1.0 - (1.0 - u).powi(3),
        EasingKind::EaseInOutCubic => {
            if u < 0.5 {
                4.0 * u * u * u
            } else {
                1.0 - (-2.0 * u + 2.0).powi(3) * 0.5
            }
        }
        EasingKind::StepHold => 0.0,
    }
}

fn wrap_angle(rad: f32) -> f32 {
    let two_pi = std::f32::consts::TAU;
    let mut a = (rad + std::f32::consts::PI).rem_euclid(two_pi);
    if a <= 0.0 {
        a += two_pi;
    }
    a - std::f32::consts::PI
}

fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    wrap_angle(a + wrap_angle(b - a) * t)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let denom = edge1 - edge0;
    if denom.abs() < 1e-5 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / denom).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl VoxletSimulation {
    pub fn new(bundle: VoxletWorldBundle) -> Self {
        let brick_lookup: HashMap<String, usize> = bundle
            .bricks
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.clone(), i))
            .collect();
        let card_lookup: HashMap<String, usize> = bundle
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.clone(), i))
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

        for (idx, spec) in bundle.actors.iter().enumerate() {
            actor_lookup.insert(spec.id.clone(), idx);
            let mut pos = Vec3::from_array(spec.initial_position);
            let mut yaw = spec.initial_yaw;
            let mut progress_u = 0.0f32;
            let clip_id: String;
            let clip_clock_ms: f64;

            match &spec.behavior {
                ActorBehavior::Stationary {
                    clip_id: cid,
                    phase_offset_ms,
                } => {
                    clip_id = cid.clone();
                    clip_clock_ms = *phase_offset_ms as f64;
                }
                ActorBehavior::SplinePatrol {
                    spline_id,
                    initial_progress_u,
                    lateral_offset,
                    walk_clip_id,
                    ..
                } => {
                    progress_u = *initial_progress_u;
                    clip_id = walk_clip_id.clone();
                    clip_clock_ms = (idx as f64 * 173.0) % 1200.0;
                    if let Some(sp) = spline_lookup.get(spline_id) {
                        let (p, y) = sp.sample(progress_u, *lateral_offset);
                        pos = p;
                        yaw = y;
                    }
                }
                ActorBehavior::FormationFollow {
                    spline_id,
                    progress_delta_u,
                    lateral_offset,
                    active_clip_id,
                    ..
                } => {
                    progress_u = progress_delta_u.rem_euclid(1.0);
                    clip_id = active_clip_id.clone();
                    clip_clock_ms = (idx as f64 * 211.0) % 900.0;
                    if let Some(sp) = spline_lookup.get(spline_id) {
                        let (p, y) = sp.sample(progress_u, *lateral_offset);
                        pos = p;
                        yaw = y;
                    }
                }
            }

            pos.z = sample_environment_z(&bundle.environment, pos.x, pos.y, pos.z, spec.surface_mode);

            actors.push(ActorState {
                spec_idx: idx,
                position: pos,
                yaw,
                pitch: 0.0,
                roll: 0.0,
                progress_u,
                active_clip_id: clip_id,
                clip_clock_ms,
                stop_hold_remaining_ms: 0.0,
                last_stop_idx: None,
            });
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
            bundle,
            brick_lookup,
            card_lookup,
            rig_lookup,
            spline_lookup,
            actor_lookup,
            actors,
            camera: initial_cam,
            camera_goal: None,
            time_ms: 0,
            paused: false,
            time_scale: 1.0,
            tour_playing: false,
            night_blend,
            active_cue_flags: vec![false; cue_count],
            pending_events: vec![ready_ev],
        }
    }

    pub fn receive_packet_json(&mut self, json_str: &str) -> Result<(), String> {
        let pkt: HostPacket = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        self.apply_packet(pkt);
        Ok(())
    }

    pub fn apply_packet(&mut self, packet: HostPacket) {
        match packet {
            HostPacket::SetNightBlend { value } => {
                self.night_blend = value.clamp(0.0, 1.0);
            }
            HostPacket::PanCamera { dx, dy } => {
                self.tour_playing = false;
                self.camera_goal = None;
                let (sin_y, cos_y) = self.camera.yaw_rad.sin_cos();
                // Move cleanly along camera screen right & depth axes
                let right = Vec3::new(cos_y, sin_y, 0.0);
                let forward = Vec3::new(-sin_y, cos_y, 0.0);
                self.camera.target += right * dx + forward * dy;
                self.clamp_camera_target();
            }
            HostPacket::ZoomCamera { factor } => {
                self.tour_playing = false;
                self.camera_goal = None;
                self.camera.ortho_height_voxels =
                    (self.camera.ortho_height_voxels * factor).clamp(24.0, 320.0);
            }
            HostPacket::OrbitCamera { dyaw, dpitch } => {
                self.tour_playing = false;
                self.camera_goal = None;
                self.camera.yaw_rad = wrap_angle(self.camera.yaw_rad + dyaw);
                self.camera.pitch_rad = (self.camera.pitch_rad + dpitch).clamp(0.20, 1.15);
            }
            HostPacket::SelectPreset { id } => {
                self.tour_playing = false;
                if let Some(p) = self.bundle.camera_presets.iter().find(|c| c.id == id) {
                    self.camera_goal = Some(CameraState::from(p));
                    self.pending_events
                        .push(EngineEvent::PresetReached { id: id.clone() });
                }
            }
            HostPacket::SetTourPlaying { playing } => {
                self.tour_playing = playing;
                if playing {
                    self.camera_goal = None;
                }
            }
            HostPacket::SetPaused { paused } => {
                self.paused = paused;
            }
            HostPacket::SetTimeScale { scale } => {
                self.time_scale = scale.clamp(0.1, 6.0);
            }
            HostPacket::SeekTimeMs { time_ms } => {
                self.reset_and_seek(time_ms);
            }
        }
    }

    pub fn drain_events(&mut self) -> Vec<EngineEvent> {
        std::mem::take(&mut self.pending_events)
    }

    fn clamp_camera_target(&mut self) {
        let min = Vec3::from_array(self.bundle.environment.world_min);
        let max = Vec3::from_array(self.bundle.environment.world_max);
        self.camera.target = self.camera.target.clamp(min, max);
    }

    /// Deterministically resets actor states and advances simulation to `target_ms` in fixed 50ms steps.
    pub fn reset_and_seek(&mut self, target_ms: u64) {
        let saved_cam = self.camera;
        let saved_night = self.night_blend;
        let saved_tour = self.tour_playing;
        let fresh = Self::new(self.bundle.clone());
        self.actors = fresh.actors;
        self.time_ms = 0;
        self.camera = saved_cam;
        self.night_blend = saved_night;
        self.tour_playing = saved_tour;

        let step = 50u64;
        let mut rem = target_ms;
        while rem > 0 {
            let dt = rem.min(step);
            self.step_internal(dt as f32);
            rem -= dt;
        }
    }

    pub fn step(&mut self, dt_ms: f32) -> SimFrameSnapshot {
        if !self.paused && dt_ms > 0.0 {
            let scaled = dt_ms * self.time_scale;
            self.step_internal(scaled);
        } else {
            self.update_camera_blend(dt_ms.max(16.0));
        }
        self.evaluate_snapshot()
    }

    fn update_camera_blend(&mut self, dt_ms: f32) {
        if self.tour_playing && self.bundle.scroll_tour.len() >= 2 {
            let total_dur = self.bundle.scroll_tour.last().unwrap().time_ms.max(1);
            let cur_t = (self.time_ms % (total_dur as u64)) as u32;
            let kfs = &self.bundle.scroll_tour;
            let mut idx = 0usize;
            for i in 0..kfs.len() - 1 {
                if cur_t >= kfs[i].time_ms && cur_t <= kfs[i + 1].time_ms {
                    idx = i;
                    break;
                }
            }
            let a = &kfs[idx];
            let b = &kfs[idx + 1];
            let span = (b.time_ms.saturating_sub(a.time_ms)).max(1) as f32;
            let u = ((cur_t.saturating_sub(a.time_ms)) as f32 / span).clamp(0.0, 1.0);
            let e = apply_easing(b.easing, u);
            self.camera.target = Vec3::from_array(a.target).lerp(Vec3::from_array(b.target), e);
            self.camera.yaw_rad = lerp_angle(a.yaw_rad, b.yaw_rad, e);
            self.camera.pitch_rad = a.pitch_rad + (b.pitch_rad - a.pitch_rad) * e;
            self.camera.ortho_height_voxels =
                a.ortho_height_voxels + (b.ortho_height_voxels - a.ortho_height_voxels) * e;
        } else if let Some(goal) = self.camera_goal {
            let alpha = 1.0 - (-dt_ms * 0.012).exp();
            self.camera.target = self.camera.target.lerp(goal.target, alpha);
            self.camera.yaw_rad = lerp_angle(self.camera.yaw_rad, goal.yaw_rad, alpha);
            self.camera.pitch_rad += (goal.pitch_rad - self.camera.pitch_rad) * alpha;
            self.camera.ortho_height_voxels +=
                (goal.ortho_height_voxels - self.camera.ortho_height_voxels) * alpha;
            if self.camera.target.distance_squared(goal.target) < 0.05
                && (self.camera.ortho_height_voxels - goal.ortho_height_voxels).abs() < 0.05
            {
                self.camera = goal;
                self.camera_goal = None;
            }
        }
    }

    fn step_internal(&mut self, dt_ms: f32) {
        self.time_ms = self.time_ms.saturating_add(dt_ms.round() as u64);
        let dt_sec = dt_ms * 0.001;
        self.update_camera_blend(dt_ms);

        // Pass 1: Update primary actors (Stationary + SplinePatrol)
        let mut leader_progress: HashMap<usize, f32> = HashMap::new();

        for actor_idx in 0..self.actors.len() {
            let spec = &self.bundle.actors[self.actors[actor_idx].spec_idx];
            let walk_ref_speed = self
                .rig_lookup
                .get(&spec.rig_id)
                .map(|&ri| self.bundle.rigs[ri].walk_reference_speed.max(1.0))
                .unwrap_or(12.0);

            match &spec.behavior {
                ActorBehavior::Stationary { clip_id, .. } => {
                    let st = &mut self.actors[actor_idx];
                    st.active_clip_id = clip_id.clone();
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

                        // Check if we crossed a scheduled market/scenic stop
                        let mut triggered_stop: Option<usize> = None;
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

                        if let Some(si) = triggered_stop {
                            let stop = &stops[si];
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
                            st.active_clip_id = walk_clip_id.clone();
                            let stride_ratio = (*speed_vps / walk_ref_speed).clamp(0.45, 2.4);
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

        // Pass 2: Update formation followers (e.g. towpath 纤夫 trackers pulling the Bian River cargo ship!)
        for actor_idx in 0..self.actors.len() {
            let spec = &self.bundle.actors[self.actors[actor_idx].spec_idx];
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
            st.active_clip_id = active_clip_id.clone();
            st.clip_clock_ms += dt_ms as f64;
        }

        // Buoyancy gentle sway for river vessels
        let t_sec = self.time_ms as f32 * 0.001;
        for st in &mut self.actors {
            let spec = &self.bundle.actors[st.spec_idx];
            if spec.surface_mode == SurfaceMode::WaterBuoyant {
                let phase = st.spec_idx as f32 * 1.7;
                st.roll = (t_sec * 1.35 + phase).sin() * 0.026;
                st.pitch = (t_sec * 0.95 + phase * 0.7).cos() * 0.015;
            }
        }
    }

    fn compute_cue_weight(&self, trigger: &DirectorTrigger) -> f32 {
        match trigger {
            DirectorTrigger::ActorXWindow {
                actor_id,
                x_enter,
                x_peak_start,
                x_peak_end,
                x_exit,
            } => {
                let Some(&idx) = self.actor_lookup.get(actor_id) else {
                    return 0.0;
                };
                let x = self.actors[idx].position.x;
                // Handle both left->right (`x_enter < x_exit`) and right->left (`x_enter > x_exit`) navigation!
                if x_enter <= x_exit {
                    if x <= *x_enter || x >= *x_exit {
                        0.0
                    } else if x < *x_peak_start {
                        smoothstep(*x_enter, *x_peak_start, x)
                    } else if x <= *x_peak_end {
                        1.0
                    } else {
                        1.0 - smoothstep(*x_peak_end, *x_exit, x)
                    }
                } else if x >= *x_enter || x <= *x_exit {
                    0.0
                } else if x > *x_peak_start {
                    smoothstep(*x_enter, *x_peak_start, x)
                } else if x >= *x_peak_end {
                    1.0
                } else {
                    1.0 - smoothstep(*x_peak_end, *x_exit, x)
                }
            }
            DirectorTrigger::TimeWindow {
                cycle_ms,
                start_ms,
                peak_start_ms,
                peak_end_ms,
                end_ms,
            } => {
                let cyc = (*cycle_ms).max(1) as u64;
                let t = (self.time_ms % cyc) as f32;
                let s = *start_ms as f32;
                let ps = *peak_start_ms as f32;
                let pe = *peak_end_ms as f32;
                let e = *end_ms as f32;
                if t <= s || t >= e {
                    0.0
                } else if t < ps {
                    smoothstep(s, ps, t)
                } else if t <= pe {
                    1.0
                } else {
                    1.0 - smoothstep(pe, e, t)
                }
            }
        }
    }

    pub fn evaluate_snapshot(&mut self) -> SimFrameSnapshot {
        // 1. Evaluate Director cues (bone overrides & crowd reactions)
        let mut bone_rot_overrides: HashMap<(usize, String), (f32, Quat)> = HashMap::new();
        let mut crowd_reactions: HashMap<usize, (String, Option<Vec3>)> = HashMap::new();
        let mut active_cues = Vec::new();

        for (cue_idx, cue) in self.bundle.director_cues.iter().enumerate() {
            let weight = self.compute_cue_weight(&cue.trigger);
            let is_active = weight > 0.05;
            if is_active != self.active_cue_flags[cue_idx] {
                self.active_cue_flags[cue_idx] = is_active;
                self.pending_events.push(EngineEvent::DirectorCueChanged {
                    cue_id: cue.id.clone(),
                    active: is_active,
                });
            }
            if !is_active {
                continue;
            }
            active_cues.push(cue.id.clone());

            for action in &cue.actions {
                match action {
                    DirectorAction::BoneRotationOverride {
                        actor_id,
                        bone_id,
                        target_euler_zyx,
                    } => {
                        if let Some(&a_idx) = self.actor_lookup.get(actor_id) {
                            let q = Quat::from_euler(
                                EulerRot::ZYX,
                                target_euler_zyx[0],
                                target_euler_zyx[1],
                                target_euler_zyx[2],
                            );
                            bone_rot_overrides.insert((a_idx, bone_id.clone()), (weight, q));
                        }
                    }
                    DirectorAction::CrowdReaction {
                        role_tag_match,
                        reaction_clip_id,
                        look_at_actor_id,
                    } => {
                        if weight >= 0.35 {
                            let look_pos = look_at_actor_id
                                .as_ref()
                                .and_then(|id| self.actor_lookup.get(id))
                                .map(|&li| self.actors[li].position);
                            for (ai, spec) in self.bundle.actors.iter().enumerate() {
                                if spec.role_tag.starts_with(role_tag_match) {
                                    crowd_reactions
                                        .insert(ai, (reaction_clip_id.clone(), look_pos));
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Evaluate all actors' hierarchical quaternion skeletons & analytic 2-bone IK
        let mut brick_instances = Vec::with_capacity(self.actors.len() * 8);
        let mut card_instances =
            Vec::with_capacity(self.bundle.placed_cards.len() + self.actors.len());

        // Static / environmental 2.5D pixel cards (willows, shop banners, mist)
        for pc in &self.bundle.placed_cards {
            let Some(&card_idx) = self.card_lookup.get(&pc.card_id) else {
                continue;
            };
            let card_asset = &self.bundle.cards[card_idx];
            let frame_count = card_asset.frames.len().max(1);
            let frame_idx = ((self.time_ms / 180) as usize + pc.outline_group as usize) % frame_count;
            card_instances.push(EvaluatedCardInstance {
                anchor_world: Vec3::from_array(pc.position),
                size_voxels: Vec2::from_array(pc.size_voxels),
                yaw: pc.yaw,
                pitch: pc.pitch,
                card_index: card_idx as u32,
                frame_index: frame_idx as u32,
                facing: card_asset.facing,
                wind_phase: pc.wind_phase,
                wind_amplitude: pc.wind_amplitude,
                outline_group: pc.outline_group,
            });
        }

        for (actor_idx, st) in self.actors.iter().enumerate() {
            let spec: &SceneActorSpec = &self.bundle.actors[st.spec_idx];
            let Some(&rig_idx) = self.rig_lookup.get(&spec.rig_id) else {
                continue;
            };
            let rig: &RigTemplate = &self.bundle.rigs[rig_idx];

            let (effective_clip_id, effective_yaw) =
                if let Some((react_clip, look_pos)) = crowd_reactions.get(&actor_idx) {
                    let y = if let Some(lp) = look_pos {
                        let d = *lp - st.position;
                        d.y.atan2(d.x)
                    } else {
                        st.yaw
                    };
                    (react_clip.as_str(), y)
                } else {
                    (st.active_clip_id.as_str(), st.yaw)
                };

            let clip = rig
                .clips
                .iter()
                .find(|c| c.id == effective_clip_id)
                .or_else(|| rig.clips.first());

            let actor_rot =
                Quat::from_euler(EulerRot::ZYX, effective_yaw, st.pitch, st.roll).normalize();
            let actor_root_mat = Mat4::from_scale_rotation_translation(
                Vec3::splat(spec.scale),
                actor_rot,
                st.position,
            );

            let remap0 = [
                spec.palette_remap.first().map(|p| p.0).unwrap_or(0),
                spec.palette_remap.first().map(|p| p.1).unwrap_or(0),
                spec.palette_remap.get(1).map(|p| p.0).unwrap_or(0),
                spec.palette_remap.get(1).map(|p| p.1).unwrap_or(0),
            ];
            let remap1 = [
                spec.palette_remap.get(2).map(|p| p.0).unwrap_or(0),
                spec.palette_remap.get(2).map(|p| p.1).unwrap_or(0),
                spec.palette_remap.get(3).map(|p| p.0).unwrap_or(0),
                spec.palette_remap.get(3).map(|p| p.1).unwrap_or(0),
            ];

            let mut bone_world_mats = Vec::with_capacity(rig.bones.len());
            let mut bone_world_rots = Vec::with_capacity(rig.bones.len());

            for (bi, bone) in rig.bones.iter().enumerate() {
                let sample = clip
                    .map(|c| sample_bone_track(c, &bone.id, st.clip_clock_ms))
                    .unwrap_or_default();

                let rest_rot = Quat::from_array(bone.rest_rotation_quat).normalize();
                let mut local_rot = (rest_rot * Quat::from_array(sample.rotation_quat)).normalize();

                if let Some(&(w, target_q)) =
                    bone_rot_overrides.get(&(actor_idx, bone.id.clone()))
                {
                    local_rot = local_rot.slerp(target_q, w).normalize();
                }

                let local_pos =
                    Vec3::from_array(bone.rest_offset) + Vec3::from_array(sample.translation);
                let local_scale =
                    Vec3::from_array(bone.rest_scale) * Vec3::from_array(sample.scale);
                let local_mat =
                    Mat4::from_scale_rotation_translation(local_scale, local_rot, local_pos);

                let (parent_mat, parent_rot) = match bone.parent_index {
                    Some(pi) if (pi as usize) < bi => {
                        (bone_world_mats[pi as usize], bone_world_rots[pi as usize])
                    }
                    _ => (actor_root_mat, actor_rot),
                };

                let world_mat = parent_mat * local_mat;
                let world_rot = (parent_rot * local_rot).normalize();
                bone_world_mats.push(world_mat);
                bone_world_rots.push(world_rot);

                let override_brick = spec
                    .visual_overrides
                    .iter()
                    .find(|ov| ov.bone_id == bone.id)
                    .map(|ov| ov.brick_id.as_str());

                match &bone.visual {
                    BoneVisual::Empty => {}
                    BoneVisual::Brick {
                        brick_id,
                        default_frame,
                    } => {
                        let target_id = override_brick.unwrap_or(brick_id.as_str());
                        let Some(&b_idx) = self.brick_lookup.get(target_id) else {
                            continue;
                        };
                        let brick = &self.bundle.bricks[b_idx];
                        let frame_count = brick.frames.len().max(1);
                        let f_idx = if sample.frame_index > 0 {
                            (sample.frame_index as usize).min(frame_count - 1)
                        } else {
                            (*default_frame as usize).min(frame_count - 1)
                        };
                        let inv = world_mat.inverse();
                        brick_instances.push(EvaluatedBrickInstance {
                            world_from_local: world_mat,
                            local_from_world: inv,
                            brick_index: b_idx as u32,
                            frame_index: f_idx as u32,
                            dims: brick.dims,
                            pivot: brick.pivot,
                            outline_group: spec.outline_group,
                            twist_yaw: sample.twist_yaw,
                            bend: sample.bend,
                            remap_pair0: remap0,
                            remap_pair1: remap1,
                        });
                    }
                    BoneVisual::PixelCard {
                        card_id,
                        size_voxels,
                    } => {
                        let Some(&c_idx) = self.card_lookup.get(card_id) else {
                            continue;
                        };
                        let card = &self.bundle.cards[c_idx];
                        let (_, _, world_pos) = world_mat.to_scale_rotation_translation();
                        let (e_yaw, e_pitch, _) = world_rot.to_euler(EulerRot::ZYX);
                        card_instances.push(EvaluatedCardInstance {
                            anchor_world: world_pos,
                            size_voxels: Vec2::from_array(*size_voxels) * spec.scale,
                            yaw: e_yaw,
                            pitch: e_pitch,
                            card_index: c_idx as u32,
                            frame_index: (sample.frame_index as u32)
                                .min(card.frames.len().saturating_sub(1) as u32),
                            facing: card.facing,
                            wind_phase: actor_idx as f32 * 0.9,
                            wind_amplitude: 0.6,
                            outline_group: spec.outline_group,
                        });
                    }
                    BoneVisual::IkLimb(ik_spec) => {
                        let (_, _, root_world) = world_mat.to_scale_rotation_translation();
                        let local_target = (Vec3::from_array(ik_spec.rest_target)
                            + Vec3::from_array(sample.ik_target_delta))
                            * spec.scale;
                        let target_world = root_world + world_rot * local_target;
                        let pole_world = world_rot * Vec3::from_array(ik_spec.pole_hint);

                        let sol = solve_two_bone_ik(
                            root_world,
                            target_world,
                            ik_spec.upper_len * spec.scale,
                            ik_spec.lower_len * spec.scale,
                            pole_world,
                        );

                        if let Some(&ub_idx) = self.brick_lookup.get(&ik_spec.upper_brick_id) {
                            let ub = &self.bundle.bricks[ub_idx];
                            let u_mat = Mat4::from_scale_rotation_translation(
                                Vec3::splat(spec.scale),
                                sol.upper_rot,
                                sol.root_pos,
                            );
                            brick_instances.push(EvaluatedBrickInstance {
                                world_from_local: u_mat,
                                local_from_world: u_mat.inverse(),
                                brick_index: ub_idx as u32,
                                frame_index: 0,
                                dims: ub.dims,
                                pivot: ub.pivot,
                                outline_group: spec.outline_group,
                                twist_yaw: 0.0,
                                bend: 0.0,
                                remap_pair0: remap0,
                                remap_pair1: remap1,
                            });
                        }

                        if let Some(&lb_idx) = self.brick_lookup.get(&ik_spec.lower_brick_id) {
                            let lb = &self.bundle.bricks[lb_idx];
                            let l_mat = Mat4::from_scale_rotation_translation(
                                Vec3::splat(spec.scale),
                                sol.lower_rot,
                                sol.mid_pos,
                            );
                            brick_instances.push(EvaluatedBrickInstance {
                                world_from_local: l_mat,
                                local_from_world: l_mat.inverse(),
                                brick_index: lb_idx as u32,
                                frame_index: 0,
                                dims: lb.dims,
                                pivot: lb.pivot,
                                outline_group: spec.outline_group,
                                twist_yaw: 0.0,
                                bend: 0.0,
                                remap_pair0: remap0,
                                remap_pair1: remap1,
                            });
                        }
                    }
                }
            }
        }

        SimFrameSnapshot {
            time_ms: self.time_ms,
            camera: self.camera,
            night_blend: self.night_blend,
            wind_dir: Vec2::from_array(self.bundle.environment.wind_direction),
            wind_strength: self.bundle.environment.wind_strength,
            brick_instances,
            card_instances,
            active_cues,
        }
    }
}

fn sample_bone_track(clip: &MotionClip3D, bone_id: &str, clock_ms: f64) -> BoneKeyframe {
    let Some(track) = clip.tracks.iter().find(|t| t.bone_id == bone_id) else {
        return BoneKeyframe::default();
    };
    if track.keyframes.is_empty() {
        return BoneKeyframe::default();
    }
    if track.keyframes.len() == 1 {
        return track.keyframes[0].clone();
    }

    let dur = (clip.duration_ms.max(16)) as f64;
    let effective_clock = if clip.art_tick_hz > 0 {
        let step_ms = 1000.0 / (clip.art_tick_hz as f64);
        (clock_ms / step_ms).floor() * step_ms
    } else {
        clock_ms
    };

    let norm_t = match clip.mode {
        LoopMode::Loop => (effective_clock.rem_euclid(dur) / dur) as f32,
        LoopMode::PingPong => {
            let cyc = effective_clock.rem_euclid(dur * 2.0) / dur;
            (if cyc <= 1.0 { cyc } else { 2.0 - cyc }) as f32
        }
        LoopMode::Once | LoopMode::Hold => (effective_clock / dur).clamp(0.0, 1.0) as f32,
    };

    let kfs = &track.keyframes;
    if norm_t <= kfs[0].t {
        return kfs[0].clone();
    }
    let last = kfs.last().unwrap();
    if norm_t >= last.t {
        return last.clone();
    }

    let mut prev = &kfs[0];
    let mut next = last;
    for i in 0..kfs.len() - 1 {
        if norm_t >= kfs[i].t && norm_t <= kfs[i + 1].t {
            prev = &kfs[i];
            next = &kfs[i + 1];
            break;
        }
    }

    let span = (next.t - prev.t).max(1e-6);
    let local_u = ((norm_t - prev.t) / span).clamp(0.0, 1.0);
    let e = apply_easing(next.easing, local_u);

    let tr = Vec3::from_array(prev.translation)
        .lerp(Vec3::from_array(next.translation), e)
        .to_array();
    let q0 = Quat::from_array(prev.rotation_quat).normalize();
    let q1 = Quat::from_array(next.rotation_quat).normalize();
    let rot = q0.slerp(q1, e).normalize().to_array();
    let sc = Vec3::from_array(prev.scale)
        .lerp(Vec3::from_array(next.scale), e)
        .to_array();
    let ik_d = Vec3::from_array(prev.ik_target_delta)
        .lerp(Vec3::from_array(next.ik_target_delta), e)
        .to_array();

    BoneKeyframe {
        t: norm_t,
        translation: tr,
        rotation_quat: rot,
        scale: sc,
        twist_yaw: prev.twist_yaw + (next.twist_yaw - prev.twist_yaw) * e,
        bend: prev.bend + (next.bend - prev.bend) * e,
        ik_target_delta: ik_d,
        frame_index: if local_u >= 0.999 {
            next.frame_index
        } else {
            prev.frame_index
        },
        easing: next.easing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_bone_ik_reaches_target_cleanly() {
        let root = Vec3::new(0.0, 0.0, 10.0);
        let target = Vec3::new(0.0, 4.0, 2.0);
        let sol = solve_two_bone_ik(root, target, 5.0, 5.0, Vec3::Y);
        assert!((sol.root_pos.distance(sol.mid_pos) - 5.0).abs() < 1e-3);
        assert!((sol.mid_pos.distance(sol.end_pos) - 5.0).abs() < 1e-3);
        assert!(sol.end_pos.distance(target) < 1e-2);
        // Knee bends forward (+Y) per pole_hint
        assert!(sol.mid_pos.y > 2.0);
    }
}
