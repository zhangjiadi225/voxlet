//! Domain-agnostic pixel agent behavioral runtime, speech bubbles, and secondary motion.

mod defaults;

use crate::{PacketEffect, VoxletSimulation};
pub use defaults::resolve_clip_for_agent_state;
pub(crate) use defaults::resting_clip;
use defaults::state_motion_multipliers;

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use glam::Vec3;
use serde::{Deserialize, Serialize};
use voxlet_format::{AgentBehaviorState, SecondaryMotionSpec};

use crate::skeleton::CardDeformContext;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveSpeechBubble {
    pub actor_id: String,
    pub text: String,
    pub emoji: Option<String>,
    pub remaining_ms: u32,
    pub world_pos: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveEmotionBurst {
    pub actor_id: String,
    pub emotion: String,
    pub progress: f32,
    pub intensity: f32,
    pub world_pos: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamDiagnostic {
    pub param: String,
    pub reason: String,
    pub rejected_value: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamValueSource {
    Default,
    ActionTrack,
    HostOverride,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedParamValue {
    pub id: String,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub allow_host: bool,
    pub kind: voxlet_format::RigParamKind,
    pub source: ParamValueSource,
}

#[derive(Debug, Clone)]
pub struct ActorAgentState {
    pub state: AgentBehaviorState,
    pub look_at: [f32; 2],
    pub audio_level: f32,
    pub spring_pos: [f32; 3],
    pub spring_vel: [f32; 3],
    pub emotion: Option<(String, f32)>,
    pub emotion_burst_remaining_ms: f32,
    pub emotion_burst_duration_ms: f32,
    pub params: HashMap<String, f32>,
    pub param_overrides: HashMap<String, f32>,
    pub param_version: u64,
    pub param_diagnostics: Vec<ParamDiagnostic>,
    pub motion_boost: f32,
}

impl Default for ActorAgentState {
    fn default() -> Self {
        Self {
            state: AgentBehaviorState::default(),
            look_at: [0.0; 2],
            audio_level: 0.0,
            spring_pos: [0.0; 3],
            spring_vel: [0.0; 3],
            emotion: None,
            emotion_burst_remaining_ms: 0.0,
            emotion_burst_duration_ms: 0.0,
            params: HashMap::new(),
            param_overrides: HashMap::new(),
            param_version: 0,
            param_diagnostics: Vec::new(),
            motion_boost: 1.0,
        }
    }
}

impl VoxletSimulation {
    pub(super) fn apply_agent_state_to_actor(
        &mut self,
        idx: usize,
        state: AgentBehaviorState,
    ) -> PacketEffect {
        let spec = &self.bundle.actors[self.actors[idx].spec_idx];
        let (next_clip, rule_transition_ms, motion_boost) =
            if let Some(&ri) = self.rig_lookup.get(&spec.rig_id) {
                let rig = &self.bundle.rigs[ri];
                let matched_rule = self.state_machine.as_ref().and_then(|sm| {
                    sm.rules
                        .iter()
                        .find(|r| r.state == state && rig.clips.iter().any(|c| c.id == r.clip_id))
                });
                if let Some(rule) = matched_rule {
                    (
                        Some(rule.clip_id.clone()),
                        (rule.transition_ms > 0.0).then_some(rule.transition_ms),
                        rule.motion_boost.clamp(0.25, 3.0),
                    )
                } else {
                    (resolve_clip_for_agent_state(rig, state), None, 1.0)
                }
            } else {
                (None, None, 1.0)
            };

        let mut effect = PacketEffect::Unchanged;
        if let Some(agent) = self.agent_states.get_mut(idx) {
            effect =
                PacketEffect::changed(agent.state != state || agent.motion_boost != motion_boost);
            agent.state = state;
            agent.motion_boost = motion_boost;
            if let Some(emo) = defaults::default_emotion(state) {
                if effect == PacketEffect::Unchanged {
                    effect = PacketEffect::Retriggered;
                }
                agent.set_emotion(emo, 1.0);
            }
        }

        if let Some(cid) = next_clip {
            if self.actors[idx].active_clip_id != cid {
                self.start_actor_clip_transition_with_duration(idx, &cid, rule_transition_ms);
                effect = PacketEffect::Changed;
            }
        }
        effect
    }
}

impl ActorAgentState {
    pub(super) fn set_emotion(&mut self, emotion: &str, intensity: f32) {
        if emotion.is_empty() || !intensity.is_finite() || intensity <= 0.0 {
            self.emotion = None;
            self.emotion_burst_remaining_ms = 0.0;
            self.emotion_burst_duration_ms = 0.0;
        } else {
            self.emotion = Some((emotion.to_owned(), intensity.clamp(0.0, 1.0)));
            self.emotion_burst_duration_ms = 1400.0;
            self.emotion_burst_remaining_ms = self.emotion_burst_duration_ms;
        }
    }

    pub(super) fn apply_pointer(&mut self, dx: f32, dy: f32, impulse: bool) {
        if impulse {
            self.spring_vel[0] = (self.spring_vel[0] + dx * 6.0).clamp(-35.0, 35.0);
            self.spring_vel[1] = (self.spring_vel[1] + dy * 6.0).clamp(-35.0, 35.0);
            self.spring_vel[2] =
                (self.spring_vel[2] + 12.0 + dx.hypot(dy) * 2.0).clamp(-20.0, 35.0);
        } else {
            self.spring_pos[0] = (self.spring_pos[0] + dx * 0.5).clamp(-6.0, 6.0);
            self.spring_pos[1] = (self.spring_pos[1] + dy * 0.5).clamp(-6.0, 6.0);
            self.spring_pos[2] = (self.spring_pos[2] + dy * 0.15).clamp(-0.5, 6.0);
            self.spring_vel[0] = (self.spring_vel[0] + dx * 1.5).clamp(-25.0, 25.0);
            self.spring_vel[1] = (self.spring_vel[1] + dy * 1.5).clamp(-25.0, 25.0);
        }
    }
}

/// Advances a damped spring returning `spring_pos` smoothly to `[0, 0, 0]` with floor clamp `z >= -0.5`.
pub fn step_actor_spring(st: &mut ActorAgentState, dt_sec: f32) {
    if dt_sec <= 0.0 {
        return;
    }
    const STIFFNESS: f32 = 45.0;
    const DAMPING: f32 = 7.5;
    const MAX_SUBSTEP: f32 = 0.02;

    let mut rem = dt_sec.min(0.25);
    while rem > 1e-6 {
        let h = rem.min(MAX_SUBSTEP);
        for i in 0..3 {
            let acc = -STIFFNESS * st.spring_pos[i] - DAMPING * st.spring_vel[i];
            st.spring_vel[i] += acc * h;
            st.spring_pos[i] += st.spring_vel[i] * h;
        }
        if st.spring_pos[2] < -0.5 {
            st.spring_pos[2] = -0.5;
            if st.spring_vel[2] < 0.0 {
                st.spring_vel[2] = 0.0;
            }
        }
        rem -= h;
    }

    for i in 0..3 {
        if st.spring_pos[i].abs() < 1e-5 && st.spring_vel[i].abs() < 1e-5 {
            st.spring_pos[i] = 0.0;
            st.spring_vel[i] = 0.0;
        }
    }
}

/// Computes additive `(translation_delta, yaw_delta, roll_delta, scale_mul)` from breathing bob/squash,
/// state energy, look-at tilt, audio lip-sync bounce, and pointer spring displacement.
///
/// When `enabled == false`, ambient breathing/sway are suppressed while non-zero `look_at`,
/// `audio_level`, and `spring_pos` still apply.
pub fn compute_secondary_motion_offset(
    time_sec: f32,
    actor_idx: usize,
    agent: &ActorAgentState,
    spec: &SecondaryMotionSpec,
    enabled: bool,
) -> (Vec3, f32, f32, Vec3) {
    let mut trans = Vec3::from_array(agent.spring_pos);
    let mut yaw_delta = 0.0f32;
    let mut roll_delta = 0.0f32;
    let mut scale_mul = Vec3::ONE;

    let (freq_mul, state_amp_mul) = state_motion_multipliers(agent.state);
    let boost = agent.motion_boost.clamp(0.25, 3.0);
    let amp_mul = state_amp_mul * boost;

    if enabled {
        let phase = actor_idx as f32 * 1.37;
        let breath_wave = (time_sec * spec.breathing_hz * freq_mul * TAU + phase).sin();
        let bob = (breath_wave * 0.5 + 0.5) * spec.breathing_amp * amp_mul;
        trans.z += bob;

        let sway_wave = (time_sec * spec.sway_hz * freq_mul * TAU + phase * 0.7).sin();
        roll_delta += sway_wave * spec.sway_amp_rad * amp_mul;

        let squash = (breath_wave * spec.squash_strength * amp_mul).clamp(-0.06, 0.06);
        scale_mul = Vec3::new(1.0 - squash * 0.5, 1.0 - squash * 0.5, 1.0 + squash);
    }

    let look_x = agent.look_at[0].clamp(-1.0, 1.0);
    let look_y = agent.look_at[1].clamp(-1.0, 1.0);
    if look_x.abs() > 1e-4 || look_y.abs() > 1e-4 {
        yaw_delta += look_x * 0.24;
        roll_delta -= look_x * 0.06;
        trans.z += look_y * 0.35;
    }

    let audio = agent.audio_level.clamp(0.0, 1.0);
    if audio > 1e-3 {
        let lip_wave = (time_sec * 14.0 * TAU).sin().abs();
        let bounce = audio * (0.35 + 0.65 * lip_wave);
        trans.z += bounce * 0.65;
        let s = (bounce * 0.055).clamp(0.0, 0.06);
        scale_mul.x *= 1.0 - s * 0.45;
        scale_mul.y *= 1.0 - s * 0.45;
        scale_mul.z *= 1.0 + s;
    }

    scale_mul = scale_mul.clamp(Vec3::splat(0.92), Vec3::splat(1.08));
    (trans, yaw_delta, roll_delta, scale_mul)
}

/// Computes real-time 2D FFD deformation & periodic natural blink channels for an actor's pixel cards.
pub fn compute_card_deform_context(
    time_ms: u64,
    actor_idx: usize,
    agent: &ActorAgentState,
    spec: &SecondaryMotionSpec,
    wind_strength: f32,
    enabled: bool,
    clip_is_sleep_art: bool,
) -> CardDeformContext {
    let time_sec = time_ms as f32 * 0.001;
    let phase = actor_idx as f32 * 1.37;
    let (freq_mul, state_amp_mul) = state_motion_multipliers(agent.state);
    let boost = agent.motion_boost.clamp(0.25, 3.0);
    let amp_mul = state_amp_mul * boost;

    // 1. ffd_bend (-1..=1): driven by look_at[0] and spring drag velocity (BoneKeyframe::bend added per bone)
    let look_x = agent.look_at[0].clamp(-1.0, 1.0);
    let spring_drag = (-agent.spring_vel[0] * 0.03).clamp(-0.7, 0.7);
    let bend = (look_x * 0.45 + spring_drag).clamp(-1.0, 1.0);

    // 2. ffd_squash (-1..=1): driven by breathing squash, audio lip-sync pulse, and spring vertical bounce
    let breath_squash = if enabled {
        let breath_wave = (time_sec * spec.breathing_hz * freq_mul * TAU + phase).sin();
        (breath_wave * spec.squash_strength * 8.0 * amp_mul).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let audio = agent.audio_level.clamp(0.0, 1.0);
    let audio_squash = if audio > 1e-3 {
        let lip_wave = (time_sec * 14.0 * TAU).sin().abs();
        audio * (0.25 + 0.45 * lip_wave)
    } else {
        0.0
    };
    let spring_bounce = (agent.spring_vel[2] * 0.025 + agent.spring_pos[2] * 0.08).clamp(-0.6, 0.6);
    let squash = (breath_squash + audio_squash + spring_bounce).clamp(-1.0, 1.0);

    // 3. ffd_hair_wave (-1..=1): continuous time-based secondary hair/cloth wave scaled by sway, wind, and motion_boost
    let hair_wave = if enabled {
        let wind_factor = 1.0 + wind_strength.clamp(0.0, 3.0) * 0.45;
        let sway_norm = (spec.sway_amp_rad / 0.035).clamp(0.0, 3.0);
        let sway_hz = spec.sway_hz.max(0.1);
        let primary = (time_sec * sway_hz * 2.2 * freq_mul * TAU + phase * 1.1).sin();
        let harmonic = (time_sec * sway_hz * 4.7 * freq_mul * TAU + phase * 2.3).sin() * 0.3;
        ((primary + harmonic) * 0.35 * sway_norm * wind_factor * boost).clamp(-1.0, 1.0)
    } else {
        0.0
    };

    // 4. ffd_blink (0..=1): periodic 140ms close-open blink pulse; sustained 0.85 when Sleeping
    //    unless the active clip already provides dedicated sleep/nap frames with drawn closed eyes.
    let blink = if !enabled {
        0.0
    } else if agent.state == AgentBehaviorState::Sleeping {
        if clip_is_sleep_art {
            0.0
        } else {
            0.85
        }
    } else if spec.blink_interval_ms == 0 {
        0.0
    } else {
        const BLINK_DURATION_MS: u64 = 140;
        let interval = (spec.blink_interval_ms as u64).max(BLINK_DURATION_MS);
        let phase_offset = (actor_idx as u64).wrapping_mul(537);
        let local_ms = time_ms.wrapping_add(phase_offset) % interval;
        let blink_start = interval.saturating_sub(BLINK_DURATION_MS);
        if local_ms >= blink_start {
            let u = ((local_ms - blink_start) as f32 / BLINK_DURATION_MS as f32).clamp(0.0, 1.0);
            (u * PI).sin().clamp(0.0, 1.0)
        } else {
            0.0
        }
    };

    CardDeformContext {
        bend,
        squash,
        hair_wave,
        blink,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::packet::HostPacket;
    use voxlet_format::RigTemplate;
    use voxlet_format::{
        ActorBehavior, AgentStateMachineSpec, AgentStateRule, BoneKeyframe, BoneTrack, BoneVisual,
        BundleMetadata, CameraPreset, CardFacing, EasingKind, EnvironmentSpec, LoopMode,
        MaterialPalette, MotionClip3D, PixelCardAsset, PlacedPixelCard, RigBoneSpec,
        SceneActorSpec, SurfaceMode, VoxletWorldBundle,
    };

    fn make_test_rig(clip_ids: &[&str]) -> RigTemplate {
        RigTemplate {
            id: "test_rig".into(),
            bones: vec![RigBoneSpec {
                id: "root".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::Empty,
            }],
            clips: clip_ids
                .iter()
                .map(|id| MotionClip3D {
                    id: (*id).into(),
                    duration_ms: 1000,
                    mode: LoopMode::Loop,
                    art_tick_hz: 0,
                    tracks: Vec::new(),
                })
                .collect(),
            walk_reference_speed: 12.0,
            sockets: Vec::new(),
            extensions: None,
        }
    }

    pub(crate) fn make_test_bundle() -> VoxletWorldBundle {
        let mut bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "agent_test".into(),
                title: "Agent Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette {
                name: "default".into(),
                slots: Vec::new(),
            },
            environment: EnvironmentSpec::default(),
            chunks: Vec::new(),
            bricks: Vec::new(),
            cards: Vec::new(),
            placed_cards: Vec::new(),
            rigs: vec![make_test_rig(&["idle_breath", "work_typing", "happy_jump"])],
            splines: Vec::new(),
            actors: vec![SceneActorSpec {
                id: "pet_0".into(),
                role_tag: "agent".into(),
                rig_id: "test_rig".into(),
                initial_position: [0.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 1,
                palette_remap: Vec::new(),
                visual_overrides: Vec::new(),
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle_breath".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: Vec::new(),
            camera_presets: vec![CameraPreset {
                id: "hero".into(),
                name: "Hero".into(),
                target: [0.0, 0.0, 9.0],
                yaw_rad: 0.0,
                pitch_rad: 0.25,
                ortho_height_voxels: 48.0,
            }],
            scroll_tour: Vec::new(),
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        };
        bundle.environment.world_min = [-100.0, -100.0, -10.0];
        bundle.environment.world_max = [100.0, 100.0, 100.0];
        bundle
    }

    #[test]
    fn resolve_clip_for_agent_state_matches_and_falls_back() {
        let rig = make_test_rig(&["neutral_pose", "work_desk", "think_loop", "celebrate_spin"]);
        assert_eq!(
            resolve_clip_for_agent_state(&rig, AgentBehaviorState::Coding).as_deref(),
            Some("work_desk")
        );
        assert_eq!(
            resolve_clip_for_agent_state(&rig, AgentBehaviorState::Thinking).as_deref(),
            Some("think_loop")
        );
        assert_eq!(
            resolve_clip_for_agent_state(&rig, AgentBehaviorState::Celebrate).as_deref(),
            Some("celebrate_spin")
        );
        // No matching keyword for Error -> falls back to first clip
        assert_eq!(
            resolve_clip_for_agent_state(&rig, AgentBehaviorState::Error).as_deref(),
            Some("neutral_pose")
        );
        // Empty rig -> None
        let empty = make_test_rig(&[]);
        assert_eq!(
            resolve_clip_for_agent_state(&empty, AgentBehaviorState::Idle),
            None
        );
    }

    #[test]
    fn pointer_spring_decays_to_rest() {
        let mut st = ActorAgentState {
            spring_pos: [2.5, -1.5, 1.0],
            spring_vel: [8.0, -4.0, -15.0],
            ..Default::default()
        };
        for _ in 0..180 {
            step_actor_spring(&mut st, 1.0 / 60.0);
            assert!(st.spring_pos[2] >= -0.5);
        }
        assert!(st.spring_pos[0].abs() < 0.02);
        assert!(st.spring_pos[1].abs() < 0.02);
        assert!(st.spring_pos[2].abs() < 0.02);
        assert!(st.spring_vel[0].abs() < 0.05);
        assert!(st.spring_vel[1].abs() < 0.05);
        assert!(st.spring_vel[2].abs() < 0.05);
    }

    #[test]
    fn speech_bubble_expires_and_pick_actor_works() {
        let mut sim = VoxletSimulation::new(make_test_bundle());
        sim.apply_packet(HostPacket::SetAgentState {
            actor_id: "pet_0".into(),
            state: AgentBehaviorState::Coding,
        });
        assert_eq!(sim.current_agent_state("pet_0"), AgentBehaviorState::Coding);
        assert_eq!(
            sim.actor_playback("pet_0").map(|p| p.clip_id),
            Some("work_typing".to_string())
        );

        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "pet_0".into(),
            text: "Building...".into(),
            emoji: Some("🦀".into()),
            duration_ms: 100,
        });
        assert_eq!(sim.active_speech_bubbles().len(), 1);
        assert_eq!(sim.active_speech_bubbles()[0].text, "Building...");

        let snap = sim.step(40.0);
        assert_eq!(snap.speech_bubbles.len(), 1);
        assert_eq!(snap.speech_bubbles[0].remaining_ms, 60);

        let snap2 = sim.step(80.0);
        assert!(snap2.speech_bubbles.is_empty());
        assert!(sim.active_speech_bubbles().is_empty());

        // Center of view hits pet_0; far corner misses.
        assert_eq!(
            sim.pick_actor_at_ndc(0.0, 0.0, 1.0).as_deref(),
            Some("pet_0")
        );
        assert_eq!(sim.pick_actor_at_ndc(0.95, 0.95, 1.0), None);
    }

    #[test]
    fn speech_bubble_wildcard_resolves_primary_and_clears_all() {
        let mut bundle = make_test_bundle();
        bundle.actors.push(SceneActorSpec {
            id: "pet_1".into(),
            role_tag: "agent".into(),
            rig_id: "test_rig".into(),
            initial_position: [12.0, 0.0, 0.0],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 2,
            palette_remap: Vec::new(),
            visual_overrides: Vec::new(),
            behavior: ActorBehavior::Stationary {
                clip_id: "idle_breath".into(),
                phase_offset_ms: 0,
            },
        });
        let mut sim = VoxletSimulation::new(bundle);

        // Wildcard targets primary actor (index 0 -> "pet_0")
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "*".into(),
            text: "Hello primary".into(),
            emoji: Some("✨".into()),
            duration_ms: 1000,
        });
        assert_eq!(sim.active_speech_bubbles().len(), 1);
        assert_eq!(sim.active_speech_bubbles()[0].actor_id, "pet_0");
        assert_eq!(sim.active_speech_bubbles()[0].text, "Hello primary");

        // Second wildcard bubble replaces primary actor's bubble instead of duplicating it
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "*".into(),
            text: "Updated primary".into(),
            emoji: None,
            duration_ms: 800,
        });
        assert_eq!(sim.active_speech_bubbles().len(), 1);
        assert_eq!(sim.active_speech_bubbles()[0].text, "Updated primary");

        // Add second actor's bubble, then clear ALL with wildcard + empty text
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "pet_1".into(),
            text: "Hi from pet_1".into(),
            emoji: None,
            duration_ms: 800,
        });
        assert_eq!(sim.active_speech_bubbles().len(), 2);

        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "*".into(),
            text: String::new(),
            emoji: None,
            duration_ms: 800,
        });
        assert!(sim.active_speech_bubbles().is_empty());

        // Clear ALL with wildcard + duration_ms == 0
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "pet_1".into(),
            text: "Still here".into(),
            emoji: None,
            duration_ms: 500,
        });
        assert_eq!(sim.active_speech_bubbles().len(), 1);
        sim.apply_packet(HostPacket::SetSpeechBubble {
            actor_id: "*".into(),
            text: "ignored".into(),
            emoji: None,
            duration_ms: 0,
        });
        assert!(sim.active_speech_bubbles().is_empty());
    }

    #[test]
    fn state_machine_executes_rules_transition_ms_motion_boost_and_params() {
        let mut sim = VoxletSimulation::new(make_test_bundle());
        let sm = AgentStateMachineSpec {
            default_state: AgentBehaviorState::Thinking,
            rules: vec![
                AgentStateRule {
                    state: AgentBehaviorState::Thinking,
                    clip_id: "work_typing".into(),
                    transition_ms: 120.0,
                    motion_boost: 0.6,
                },
                AgentStateRule {
                    state: AgentBehaviorState::Celebrate,
                    clip_id: "happy_jump".into(),
                    transition_ms: 160.0,
                    motion_boost: 2.5,
                },
                AgentStateRule {
                    state: AgentBehaviorState::Coding,
                    clip_id: "missing_clip".into(),
                    transition_ms: 100.0,
                    motion_boost: 2.0,
                },
            ],
            secondary_motion: SecondaryMotionSpec {
                breathing_amp: 0.5,
                breathing_hz: 0.6,
                sway_amp_rad: 0.05,
                sway_hz: 0.4,
                squash_strength: 0.03,
                blink_interval_ms: 1200,
            },
        };

        sim.apply_packet(HostPacket::SetAgentStateMachine { spec: sm });
        assert!(sim.state_machine.is_some());
        assert_eq!(sim.secondary_motion.blink_interval_ms, 1200);
        assert_eq!(
            sim.current_agent_state("pet_0"),
            AgentBehaviorState::Thinking
        );
        assert_eq!(
            sim.actor_playback("pet_0").map(|p| p.clip_id),
            Some("work_typing".into())
        );
        assert!((sim.actor_agent_state("pet_0").unwrap().motion_boost - 0.6).abs() < 1e-4);

        // Automatic "idea" emotion burst on Thinking
        let snap_think = sim.evaluate_snapshot();
        assert_eq!(snap_think.emotion_bursts.len(), 1);
        assert_eq!(snap_think.emotion_bursts[0].emotion, "idea");

        // Finish Thinking transition first
        sim.step(130.0);
        assert!(!sim.actor_playback("pet_0").unwrap().morph_active);

        // Transition to Celebrate with rule transition_ms = 160ms (global default is 480ms)
        sim.apply_packet(HostPacket::SetAgentState {
            actor_id: "pet_0".into(),
            state: AgentBehaviorState::Celebrate,
        });
        assert_eq!(
            sim.actor_playback("pet_0").map(|p| p.clip_id),
            Some("happy_jump".into())
        );
        assert!((sim.actor_agent_state("pet_0").unwrap().motion_boost - 2.5).abs() < 1e-4);
        assert!(sim.actor_playback("pet_0").unwrap().morph_active);
        let snap_cel = sim.evaluate_snapshot();
        assert_eq!(snap_cel.emotion_bursts.len(), 1);
        assert_eq!(snap_cel.emotion_bursts[0].emotion, "sparkle");

        // At 80ms (< 160ms) morph is still active; at +90ms (= 170ms >= 160ms) it completes
        sim.step(80.0);
        assert!(sim.actor_playback("pet_0").unwrap().morph_active);
        sim.step(90.0);
        assert!(!sim.actor_playback("pet_0").unwrap().morph_active);

        // Missing rule clip falls back to resolve_clip_for_agent_state and resets motion_boost to 1.0
        sim.apply_packet(HostPacket::SetAgentState {
            actor_id: "pet_0".into(),
            state: AgentBehaviorState::Coding,
        });
        assert_eq!(
            sim.actor_playback("pet_0").map(|p| p.clip_id),
            Some("work_typing".into())
        );
        assert!((sim.actor_agent_state("pet_0").unwrap().motion_boost - 1.0).abs() < 1e-4);

        // Error state triggers automatic "error" emotion burst
        sim.apply_packet(HostPacket::SetAgentState {
            actor_id: "pet_0".into(),
            state: AgentBehaviorState::Error,
        });
        let snap_err = sim.evaluate_snapshot();
        assert_eq!(snap_err.emotion_bursts[0].emotion, "error");

        // SetAgentParam stores per-actor Rive-style parameters
        sim.apply_packet(HostPacket::SetAgentParam {
            actor_id: "pet_0".into(),
            name: "focus".into(),
            value: 0.85,
        });
        sim.apply_packet(HostPacket::SetAgentParam {
            actor_id: "*".into(),
            name: "is_alert".into(),
            value: 1.0,
        });
        assert_eq!(sim.agent_param("pet_0", "focus"), Some(0.85));
        assert_eq!(sim.agent_param("pet_0", "is_alert"), Some(1.0));
    }

    #[test]
    fn set_emotion_triggers_and_decays_emotion_burst() {
        let mut sim = VoxletSimulation::new(make_test_bundle());
        sim.apply_packet(HostPacket::SetEmotion {
            actor_id: "pet_0".into(),
            emotion: "love".into(),
            intensity: 0.75,
        });

        let snap0 = sim.evaluate_snapshot();
        assert_eq!(snap0.emotion_bursts.len(), 1);
        assert_eq!(snap0.emotion_bursts[0].actor_id, "pet_0");
        assert_eq!(snap0.emotion_bursts[0].emotion, "love");
        assert!((snap0.emotion_bursts[0].progress - 0.0).abs() < 1e-4);
        assert!((snap0.emotion_bursts[0].intensity - 0.75).abs() < 1e-4);

        let snap_mid = sim.step(700.0);
        assert_eq!(snap_mid.emotion_bursts.len(), 1);
        assert!((snap_mid.emotion_bursts[0].progress - 0.5).abs() < 1e-3);

        let snap_end = sim.step(700.0);
        assert!(snap_end.emotion_bursts.is_empty());
    }

    #[test]
    fn ffd_channels_and_periodic_blink_driver() {
        let mut bundle = make_test_bundle();
        bundle.cards.push(PixelCardAsset {
            id: "pet_card".into(),
            width: 8,
            height: 8,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: vec![vec![1u8; 64]],
            rgba_frames: Vec::new(),
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        });
        bundle.placed_cards.push(PlacedPixelCard {
            card_id: "pet_card".into(),
            position: [20.0, 0.0, 0.0],
            size_voxels: [8.0, 8.0],
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            wind_phase: 0.0,
            wind_amplitude: 0.0,
            outline_group: 9,
        });
        bundle.rigs[0].bones[0].visual = BoneVisual::PixelCard {
            card_id: "pet_card".into(),
            size_voxels: [10.0, 12.0],
        };
        bundle.rigs[0].clips[0].tracks.push(BoneTrack {
            bone_id: "root".into(),
            keyframes: vec![BoneKeyframe {
                t: 0.0,
                bend: 0.25,
                easing: EasingKind::Linear,
                ..Default::default()
            }],
        });

        let mut sim = VoxletSimulation::new(bundle);
        assert!(
            !sim.secondary_motion_enabled,
            "ambient secondary motion should default to off to preserve rigid sprites"
        );
        let snap_default = sim.step(100.0);
        assert_eq!(snap_default.card_instances[1].ffd_hair_wave, 0.0);
        assert_eq!(snap_default.card_instances[1].ffd_blink, 0.0);
        assert_eq!(snap_default.card_instances[1].ffd_squash, 0.0);

        sim.secondary_motion_enabled = true;
        sim.secondary_motion.blink_interval_ms = 1000;

        // Apply look_at, audio_level, and pointer impulse to exercise FFD bend/squash/hair_wave
        sim.apply_packet(HostPacket::SetLookAt {
            actor_id: "pet_0".into(),
            x: 0.6,
            y: 0.0,
        });
        sim.apply_packet(HostPacket::SetAudioLevel {
            actor_id: "pet_0".into(),
            level: 0.8,
        });

        let snap_open = sim.step(100.0);
        assert_eq!(snap_open.card_instances.len(), 2);
        // Placed static card defaults all FFD channels to 0.0
        let static_card = snap_open.card_instances[0];
        assert_eq!(static_card.ffd_bend, 0.0);
        assert_eq!(static_card.ffd_squash, 0.0);
        assert_eq!(static_card.ffd_hair_wave, 0.0);
        assert_eq!(static_card.ffd_blink, 0.0);

        // Actor card has combined BoneKeyframe::bend (0.25) + look_at bend, non-zero squash & hair_wave, eyes open at t=200ms
        let actor_card = snap_open.card_instances[1];
        assert!(actor_card.ffd_bend > 0.45 && actor_card.ffd_bend <= 1.0);
        assert!(actor_card.ffd_squash > 0.1 && actor_card.ffd_squash <= 1.0);
        assert!(actor_card.ffd_hair_wave.abs() > 0.01 && actor_card.ffd_hair_wave.abs() <= 1.0);
        assert_eq!(actor_card.ffd_blink, 0.0);

        // Advance into the 140ms blink pulse window [860ms, 1000ms) -> midpoint 930ms peaks near 1.0
        let snap_blink = sim.step(730.0);
        assert!(
            snap_blink.card_instances[1].ffd_blink > 0.95,
            "expected blink pulse near 1.0 at t=930ms, got {}",
            snap_blink.card_instances[1].ffd_blink
        );

        // After 1000ms eyes re-open
        let snap_reopen = sim.step(100.0);
        assert_eq!(snap_reopen.card_instances[1].ffd_blink, 0.0);

        // Sleeping state sustains ffd_blink == 0.85 when rig has no dedicated sleep clip
        sim.apply_packet(HostPacket::SetAgentState {
            actor_id: "pet_0".into(),
            state: AgentBehaviorState::Sleeping,
        });
        let snap_sleep = sim.step(50.0);
        assert!((snap_sleep.card_instances[1].ffd_blink - 0.85).abs() < 1e-4);

        // When a dedicated sleep clip is active, procedural ffd_blink stays 0.0
        // so hand-drawn closed-eye sleep frames are not double-compressed.
        let mut sleep_bundle = make_test_bundle();
        sleep_bundle.cards.push(PixelCardAsset {
            id: "pet_card".into(),
            width: 8,
            height: 8,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: vec![vec![1u8; 64]],
            rgba_frames: Vec::new(),
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        });
        sleep_bundle.rigs[0].bones[0].visual = BoneVisual::PixelCard {
            card_id: "pet_card".into(),
            size_voxels: [10.0, 12.0],
        };
        sleep_bundle.rigs[0].clips.push(MotionClip3D {
            id: "sleep".into(),
            duration_ms: 1400,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: Vec::new(),
        });
        let mut sleep_sim = VoxletSimulation::new(sleep_bundle);
        sleep_sim.secondary_motion_enabled = true;
        sleep_sim.apply_packet(HostPacket::SetAgentState {
            actor_id: "pet_0".into(),
            state: AgentBehaviorState::Sleeping,
        });
        let snap_dedicated_sleep = sleep_sim.step(50.0);
        assert_eq!(snap_dedicated_sleep.card_instances[0].ffd_blink, 0.0);

        // Disabling secondary motion forces ffd_blink and ffd_hair_wave to 0.0
        sim.apply_packet(HostPacket::SetSecondaryMotion {
            enabled: false,
            breathing_amp: 0.35,
            sway_amp: 0.04,
        });
        let snap_disabled = sim.step(50.0);
        assert_eq!(snap_disabled.card_instances[1].ffd_blink, 0.0);
        assert_eq!(snap_disabled.card_instances[1].ffd_hair_wave, 0.0);
    }
}
