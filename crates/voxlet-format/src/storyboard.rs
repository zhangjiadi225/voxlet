//! Declarative Storyboard Director Sequence Schema for Multi-Track Orchestration & Video Export.
//!
//! Standalone JSON-serializable schema (does NOT alter positional bincode `.vxc` v2 layout).

use serde::{Deserialize, Serialize};

use crate::agent::AgentBehaviorState;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectPreset {
    #[default]
    Landscape16x9,
    Portrait9x16,
    Square1x1,
    Custom,
}

impl AspectPreset {
    pub fn resolve_dimensions(self, base_w: u32, base_h: u32) -> (u32, u32) {
        let round_even = |v: f32| -> u32 {
            let n = v.round().max(16.0) as u32;
            n + (n % 2)
        };
        match self {
            Self::Landscape16x9 => {
                let h = base_h.max(16);
                (round_even(h as f32 * 16.0 / 9.0), round_even(h as f32))
            }
            Self::Portrait9x16 => {
                let w = base_w.min(base_h).max(16);
                (round_even(w as f32), round_even(w as f32 * 16.0 / 9.0))
            }
            Self::Square1x1 => {
                let s = base_w.min(base_h).max(16);
                (round_even(s as f32), round_even(s as f32))
            }
            Self::Custom => (round_even(base_w as f32), round_even(base_h as f32)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StoryboardEventKind {
    PlayClip {
        actor_id: String,
        clip_id: String,
    },
    CameraPreset {
        id: String,
    },
    NightBlend {
        value: f32,
    },
    PixelUpscale {
        upscale: u32,
    },
    AgentState {
        actor_id: String,
        state: AgentBehaviorState,
    },
    SpeechBubble {
        actor_id: String,
        text: String,
        #[serde(default)]
        emoji: Option<String>,
        duration_ms: u32,
    },
    TriggerShatter,
    TriggerImplode,
    SetShatter {
        amount: f32,
    },
    CrossFormMorph {
        target_bundle_path: String,
        duration_ms: f32,
        style: u8,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryboardEvent {
    pub time_ms: u64,
    pub event: StoryboardEventKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StoryboardSequence {
    pub id: String,
    pub title: String,
    pub fps: u32,
    pub duration_ms: u64,
    pub aspect: AspectPreset,
    pub transparent_bg: bool,
    pub events: Vec<StoryboardEvent>,
}

impl Default for StoryboardSequence {
    fn default() -> Self {
        Self {
            id: "untitled".into(),
            title: "Untitled Storyboard".into(),
            fps: 30,
            duration_ms: 4000,
            aspect: AspectPreset::Landscape16x9,
            transparent_bg: false,
            events: Vec::new(),
        }
    }
}
