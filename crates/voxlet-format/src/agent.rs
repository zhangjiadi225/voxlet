//! Parameterized Pixel Agent Behavioral State Machine & Interaction Schemas.
//!
//! Standalone JSON-serializable schema (does NOT alter positional bincode `.vxc` v2 layout).

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentBehaviorState {
    #[default]
    Idle,
    Thinking,
    Coding,
    Talking,
    Celebrate,
    Error,
    Sleeping,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct SecondaryMotionSpec {
    pub breathing_amp: f32,
    pub breathing_hz: f32,
    pub sway_amp_rad: f32,
    pub sway_hz: f32,
    pub squash_strength: f32,
    pub blink_interval_ms: u32,
}

impl Default for SecondaryMotionSpec {
    fn default() -> Self {
        Self {
            breathing_amp: 0.35,
            breathing_hz: 0.45,
            sway_amp_rad: 0.035,
            sway_hz: 0.32,
            squash_strength: 0.025,
            blink_interval_ms: 3600,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStateRule {
    pub state: AgentBehaviorState,
    pub clip_id: String,
    pub transition_ms: f32,
    pub motion_boost: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentStateMachineSpec {
    pub default_state: AgentBehaviorState,
    pub rules: Vec<AgentStateRule>,
    pub secondary_motion: SecondaryMotionSpec,
}

impl Default for AgentStateMachineSpec {
    fn default() -> Self {
        Self {
            default_state: AgentBehaviorState::Idle,
            rules: Vec::new(),
            secondary_motion: SecondaryMotionSpec::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechBubbleSpec {
    pub actor_id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    pub duration_ms: u32,
}
