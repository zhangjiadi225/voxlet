//! Deterministic 3D voxel/pixel world simulation kernel (`voxlet-sim`).
//!
//! Cleanly partitioned into single-responsibility submodules:
//! - [`camera`]   — Oblique handscroll camera, preset glides, and automated scroll-tour tracks.
//! - [`director`] — Multi-actor spatial/temporal choreography triggers, bone overrides, and crowd reactions.
//! - [`ik`]       — Analytic 3D two-bone inverse kinematics solver.
//! - [`math`]     — Signed smoothstep, angle wrapping, and easing curves.
//! - [`packet`]   — Lightweight NSH-style `HostPacket` / `EngineEvent` protocol.
//! - [`skeleton`] — Quaternion `TRS` skeletal hierarchy & IK pose evaluator.
//! - [`spline`]   — Arc-length parameterized 3D navigation splines and multi-layer elevation sampling.

pub mod camera;
pub mod director;
pub mod ik;
pub mod math;
pub mod packet;
pub mod skeleton;
pub mod spline;

use std::collections::HashMap;

use glam::{Vec2, Vec3};
use voxlet_format::{ActorBehavior, CameraPreset, LoopMode, SurfaceMode, VoxletWorldBundle};

pub use crate::camera::CameraState;
use crate::camera::advance_camera_track;
use crate::director::evaluate_director_cues;
use crate::math::eval_cubic_bezier;
use crate::packet::{EngineEvent, HostPacket};
pub use crate::skeleton::{EvaluatedBrickInstance, EvaluatedCardInstance};
use crate::skeleton::{evaluate_actor_skeleton, sample_bone_frame_blend};
use crate::spline::{sample_environment_z, CompiledSpline};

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
    pub shatter_amount: f32,
    pub shatter_phase: f32,
    pub shatter_mode: u8, // 0 = shatter/explode, 1 = implode/singularity
}

#[derive(Debug, Clone)]
pub struct ActorPlaybackState {
    pub actor_id: String,
    pub clip_id: String,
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
}

#[derive(Debug, Clone)]
struct ActorRuntime {
    spec_idx: usize,
    position: Vec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    progress_u: f32,
    active_clip_id: String,
    override_clip_id: Option<String>,
    clip_clock_ms: f64,
    stop_hold_remaining_ms: f32,
    last_stop_idx: Option<usize>,
    transition_from_frame: Option<u32>,
    transition_elapsed_ms: f32,
}

pub struct VoxletSimulation {
    pub bundle: VoxletWorldBundle,
    brick_lookup: HashMap<String, usize>,
    card_lookup: HashMap<String, usize>,
    rig_lookup: HashMap<String, usize>,
    spline_lookup: HashMap<String, CompiledSpline>,
    actor_lookup: HashMap<String, usize>,
    actors: Vec<ActorRuntime>,
    pub camera: CameraState,
    camera_goal: Option<CameraState>,
    pub time_ms: u64,
    pub paused: bool,
    pub time_scale: f32,
    pub tour_playing: bool,
    pub night_blend: f32,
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
    active_cue_flags: Vec<bool>,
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
        let rig_lookup = bundle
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

            pos.z =
                sample_environment_z(&bundle.environment, pos.x, pos.y, pos.z, spec.surface_mode);

            actors.push(ActorRuntime {
                spec_idx: idx,
                position: pos,
                yaw,
                pitch: 0.0,
                roll: 0.0,
                progress_u,
                active_clip_id: clip_id,
                override_clip_id: None,
                clip_clock_ms,
                stop_hold_remaining_ms: 0.0,
                last_stop_idx: None,
                transition_from_frame: None,
                transition_elapsed_ms: 0.0,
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
                self.camera.pan_planar(dx, dy, &self.bundle.environment);
            }
            HostPacket::ZoomCamera { factor } => {
                self.tour_playing = false;
                self.camera_goal = None;
                self.camera.zoom(factor);
            }
            HostPacket::OrbitCamera { dyaw, dpitch } => {
                self.tour_playing = false;
                self.camera_goal = None;
                self.camera.orbit(dyaw, dpitch);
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
            HostPacket::PlayActorClip { actor_id, clip_id } => {
                let capture_frame = |st: &ActorRuntime,
                                     bundle: &VoxletWorldBundle,
                                     rig_lookup: &HashMap<String, usize>|
                 -> u32 {
                    let spec = &bundle.actors[st.spec_idx];
                    let Some(&ri) = rig_lookup.get(&spec.rig_id) else {
                        return 0;
                    };
                    let rig = &bundle.rigs[ri];
                    let clip = rig.clips.iter().find(|c| c.id == st.active_clip_id);
                    let Some(c) = clip else {
                        return 0;
                    };
                    let Some(bone) = rig.bones.first() else {
                        return 0;
                    };
                    sample_bone_frame_blend(c, &bone.id, st.clip_clock_ms).0
                };

                if actor_id == "*" {
                    for st in &mut self.actors {
                        if self.clip_morph && st.active_clip_id != clip_id {
                            let from_f = capture_frame(st, &self.bundle, &self.rig_lookup);
                            st.transition_from_frame = Some(from_f);
                            st.transition_elapsed_ms = 0.0;
                        }
                        st.override_clip_id = Some(clip_id.clone());
                        st.active_clip_id = clip_id.clone();
                        st.clip_clock_ms = 0.0;
                    }
                } else if let Some(&idx) = self.actor_lookup.get(&actor_id) {
                    if let Some(st) = self.actors.get_mut(idx) {
                        if self.clip_morph {
                            let from_f = capture_frame(st, &self.bundle, &self.rig_lookup);
                            st.transition_from_frame = Some(from_f);
                            st.transition_elapsed_ms = 0.0;
                        }
                        st.override_clip_id = Some(clip_id.clone());
                        st.active_clip_id = clip_id;
                        st.clip_clock_ms = 0.0;
                    }
                }
            }
            HostPacket::SeekActorClip {
                actor_id,
                clip_id,
                progress,
                frame_index,
            } => {
                let apply_seek = |st: &mut ActorRuntime,
                                  bundle: &VoxletWorldBundle,
                                  rig_lookup: &HashMap<String, usize>| {
                    let spec = &bundle.actors[st.spec_idx];
                    st.transition_from_frame = None;
                    st.transition_elapsed_ms = 0.0;
                    st.override_clip_id = Some(clip_id.clone());
                    st.active_clip_id = clip_id.clone();

                    let Some(&ri) = rig_lookup.get(&spec.rig_id) else {
                        st.clip_clock_ms = 0.0;
                        return;
                    };
                    let rig = &bundle.rigs[ri];
                    let clip = rig
                        .clips
                        .iter()
                        .find(|c| c.id == clip_id)
                        .or_else(|| rig.clips.first());
                    let Some(c) = clip else {
                        st.clip_clock_ms = 0.0;
                        return;
                    };
                    let dur = (c.duration_ms.max(16)) as f64;
                    if let Some(fi) = frame_index {
                        let kfs = c.tracks.first().map(|t| t.keyframes.as_slice()).unwrap_or(&[]);
                        if !kfs.is_empty() {
                            let idx = (fi as usize).min(kfs.len() - 1);
                            st.clip_clock_ms = (kfs[idx].t as f64) * dur;
                        } else {
                            st.clip_clock_ms = 0.0;
                        }
                    } else {
                        st.clip_clock_ms = (progress.clamp(0.0, 0.9999) as f64) * dur;
                    }
                };

                if actor_id == "*" {
                    for st in &mut self.actors {
                        apply_seek(st, &self.bundle, &self.rig_lookup);
                    }
                } else if let Some(&idx) = self.actor_lookup.get(&actor_id) {
                    if let Some(st) = self.actors.get_mut(idx) {
                        apply_seek(st, &self.bundle, &self.rig_lookup);
                    }
                }
            }
            HostPacket::SetShatter { amount } => {
                self.shatter_mode = 0;
                self.shatter_pulse_ms = None;
                self.shatter_manual = amount.clamp(0.0, 1.0);
            }
            HostPacket::TriggerShatter => {
                self.shatter_mode = 0;
                self.shatter_pulse_ms = Some(0.0);
            }
            HostPacket::SetImplode { amount } => {
                self.shatter_mode = 1;
                self.shatter_pulse_ms = None;
                self.shatter_manual = amount.clamp(0.0, 1.0);
            }
            HostPacket::TriggerImplode => {
                self.shatter_mode = 1;
                self.shatter_pulse_ms = Some(0.0);
            }
            HostPacket::SetTransitionConfig {
                p1x,
                p1y,
                p2x,
                p2y,
                duration_ms,
                subframe_smooth,
                clip_morph,
                arc_strength,
            } => {
                self.curve_p1 = [p1x.clamp(0.0, 1.0), p1y.clamp(-0.5, 1.5)];
                self.curve_p2 = [p2x.clamp(0.0, 1.0), p2y.clamp(-0.5, 1.5)];
                self.transition_duration_ms = duration_ms.clamp(40.0, 2500.0);
                self.subframe_smooth = subframe_smooth;
                self.clip_morph = clip_morph;
                self.morph_arc_strength = arc_strength.clamp(0.0, 1.2);
            }
        }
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
        let st = self.actors.first()?;
        let spec = self.bundle.actors.get(st.spec_idx)?;
        let &ri = self.rig_lookup.get(&spec.rig_id)?;
        let rig = self.bundle.rigs.get(ri)?;
        let clip_id = st
            .override_clip_id
            .as_deref()
            .unwrap_or(st.active_clip_id.as_str());
        let clip = rig
            .clips
            .iter()
            .find(|c| c.id == clip_id)
            .or_else(|| rig.clips.first())?;
        let dur_ms = clip.duration_ms.max(16);
        let dur = dur_ms as f64;
        let effective_clock = if clip.art_tick_hz > 0 {
            let step_ms = 1000.0 / (clip.art_tick_hz as f64);
            (st.clip_clock_ms / step_ms).floor() * step_ms
        } else {
            st.clip_clock_ms
        };
        let norm_t = match clip.mode {
            LoopMode::Loop => (effective_clock.rem_euclid(dur) / dur) as f32,
            LoopMode::PingPong => {
                let cyc = effective_clock.rem_euclid(dur * 2.0) / dur;
                (if cyc <= 1.0 { cyc } else { 2.0 - cyc }) as f32
            }
            LoopMode::Once | LoopMode::Hold => (effective_clock / dur).clamp(0.0, 1.0) as f32,
        };
        let kfs = clip
            .tracks
            .first()
            .map(|t| t.keyframes.as_slice())
            .unwrap_or(&[]);
        let frame_count = kfs.len().max(1) as u32;
        let mut local_frame_idx = 0u32;
        let mut global_frame_idx = 0u32;
        let mut prev_frame_idx = 0u32;
        let mut raw_blend = 0.0f32;
        if let Some(bone) = rig.bones.first() {
            let (p, n, u) = sample_bone_frame_blend(clip, &bone.id, st.clip_clock_ms);
            prev_frame_idx = p;
            global_frame_idx = p;
            raw_blend = u;
            if !kfs.is_empty() {
                for (i, kf) in kfs.iter().enumerate() {
                    if kf.t <= norm_t + 1e-5 {
                        local_frame_idx = i as u32;
                        global_frame_idx = kf.frame_index as u32;
                    }
                }
                if local_frame_idx as usize + 1 < kfs.len() {
                    let cur_t = kfs[local_frame_idx as usize].t;
                    let next_t = kfs[local_frame_idx as usize + 1].t;
                    let span = (next_t - cur_t).max(1e-6);
                    raw_blend = ((norm_t - cur_t) / span).clamp(0.0, 1.0);
                    prev_frame_idx = kfs[local_frame_idx as usize].frame_index as u32;
                    let _ = n;
                }
            }
        }
        let morph_active = st.transition_from_frame.is_some();
        let (final_prev, final_blend) = if let Some(from_f) = st.transition_from_frame {
            let u = (st.transition_elapsed_ms / self.transition_duration_ms.max(40.0)).clamp(0.0, 1.0);
            (
                from_f,
                eval_cubic_bezier(self.curve_p1[0], self.curve_p1[1], self.curve_p2[0], self.curve_p2[1], u),
            )
        } else if self.subframe_smooth {
            (prev_frame_idx, raw_blend.clamp(0.0, 1.0))
        } else {
            (global_frame_idx, 0.0)
        };

        Some(ActorPlaybackState {
            actor_id: spec.id.clone(),
            clip_id: clip.id.clone(),
            duration_ms: dur_ms,
            progress: norm_t.clamp(0.0, 1.0),
            clip_clock_ms: effective_clock.rem_euclid(dur),
            local_frame_idx,
            frame_count,
            global_frame_idx,
            prev_frame_idx: final_prev,
            frame_blend: final_blend,
            morph_active,
            paused: self.paused,
            time_scale: self.time_scale,
            shatter_amount: self.current_shatter_amount(),
            shatter_mode: self.shatter_mode,
        })
    }

    pub fn reset_and_seek(&mut self, target_ms: u64) {
        let saved_cam = self.camera;
        let saved_night = self.night_blend;
        let saved_tour = self.tour_playing;
        let saved_overrides: Vec<Option<String>> =
            self.actors.iter().map(|a| a.override_clip_id.clone()).collect();
        let fresh = Self::new(self.bundle.clone());
        self.actors = fresh.actors;
        for (st, ov) in self.actors.iter_mut().zip(saved_overrides) {
            if let Some(cid) = ov {
                st.active_clip_id = cid.clone();
                st.override_clip_id = Some(cid);
            }
        }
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
            self.step_internal(dt_ms * self.time_scale);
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
        // Always advance shatter swirl, pulse & cross-clip morph transitions smoothly.
        if dt_ms > 0.0 {
            for st in &mut self.actors {
                if st.transition_from_frame.is_some() {
                    st.transition_elapsed_ms += dt_ms;
                    if st.transition_elapsed_ms >= self.transition_duration_ms {
                        st.transition_from_frame = None;
                        st.transition_elapsed_ms = 0.0;
                    }
                }
            }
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
        self.evaluate_snapshot()
    }

    fn step_internal(&mut self, dt_ms: f32) {
        self.time_ms = self.time_ms.saturating_add(dt_ms.round() as u64);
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
            let spec = &self.bundle.actors[self.actors[actor_idx].spec_idx];
            let walk_ref_speed = self
                .rig_lookup
                .get(&spec.rig_id)
                .map(|&ri| self.bundle.rigs[ri].walk_reference_speed.max(1.0))
                .unwrap_or(12.0);

            match &spec.behavior {
                ActorBehavior::Stationary { clip_id, .. } => {
                    let st = &mut self.actors[actor_idx];
                    st.active_clip_id = st
                        .override_clip_id
                        .clone()
                        .unwrap_or_else(|| clip_id.clone());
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

    pub fn evaluate_snapshot(&mut self) -> SimFrameSnapshot {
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

        let mut brick_instances = Vec::with_capacity(self.actors.len() * 8);
        let mut card_instances =
            Vec::with_capacity(self.bundle.placed_cards.len() + self.actors.len());

        for pc in &self.bundle.placed_cards {
            let Some(&card_idx) = self.card_lookup.get(&pc.card_id) else {
                continue;
            };
            let card_asset = &self.bundle.cards[card_idx];
            let frame_count = card_asset.frame_count().max(1);
            let frame_idx =
                ((self.time_ms / 180) as usize + pc.outline_group as usize) % frame_count;
            card_instances.push(EvaluatedCardInstance {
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
            });
        }

        for (actor_idx, st) in self.actors.iter().enumerate() {
            let spec = &self.bundle.actors[st.spec_idx];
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
                } else if let Some(ov_clip) = &st.override_clip_id {
                    (ov_clip.as_str(), st.yaw)
                } else {
                    (st.active_clip_id.as_str(), st.yaw)
                };

            let cards_before = card_instances.len();
            evaluate_actor_skeleton(
                actor_idx,
                spec,
                rig,
                st.position,
                effective_yaw,
                st.pitch,
                st.roll,
                effective_clip_id,
                st.clip_clock_ms,
                &self.bundle.bricks,
                &self.bundle.cards,
                &self.brick_lookup,
                &self.card_lookup,
                &dir_frame.bone_rot_overrides,
                &mut brick_instances,
                &mut card_instances,
            );

            // Apply cross-clip Cubic-Bezier pixel morph OR intra-clip linear dual-frame GPU crossfade
            let [p1x, p1y] = self.curve_p1;
            let [p2x, p2y] = self.curve_p2;
            for ci in &mut card_instances[cards_before..] {
                if let Some(from_f) = st.transition_from_frame {
                    let u = (st.transition_elapsed_ms / self.transition_duration_ms.max(40.0))
                        .clamp(0.0, 1.0);
                    ci.prev_frame_index = from_f;
                    ci.frame_blend = eval_cubic_bezier(p1x, p1y, p2x, p2y, u);
                    ci.morph_arc_strength = self.morph_arc_strength;
                    ci.is_cross_clip_morph = true;
                } else if !self.subframe_smooth {
                    ci.frame_index = ci.prev_frame_index;
                    ci.frame_blend = 0.0;
                    ci.morph_arc_strength = 0.0;
                    ci.is_cross_clip_morph = false;
                } else {
                    ci.frame_blend = ci.frame_blend.clamp(0.0, 1.0);
                    ci.morph_arc_strength = 0.0;
                    ci.is_cross_clip_morph = false;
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
            active_cues: dir_frame.active_cues,
            shatter_amount: self.current_shatter_amount(),
            shatter_phase: self.shatter_phase,
            shatter_mode: self.shatter_mode,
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
}
