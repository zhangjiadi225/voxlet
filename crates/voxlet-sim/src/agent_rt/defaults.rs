//! Default responses for hosts that use the built-in agent states. Explicit
//! matching state-machine rules take precedence over the clip-name fallback.

use voxlet_format::{AgentBehaviorState, RigTemplate};

/// Maps a high-level agent behavioral state to the best matching clip on `rig` via
/// the original clip-name conventions, falling back to the rig's first clip.
pub fn resolve_clip_for_agent_state(
    rig: &RigTemplate,
    state: AgentBehaviorState,
) -> Option<String> {
    if rig.clips.is_empty() {
        return None;
    }
    let keywords: &[&str] = match state {
        AgentBehaviorState::Coding => &["cod", "work", "type"],
        AgentBehaviorState::Thinking => &["think", "idle", "ponder"],
        AgentBehaviorState::Talking => &["talk", "speak", "happy", "idle"],
        AgentBehaviorState::Celebrate => &["happy", "celebrat", "jump", "dance", "wave"],
        AgentBehaviorState::Error => &["pout", "err", "sad", "shock"],
        AgentBehaviorState::Sleeping => &["sleep", "rest", "idle"],
        AgentBehaviorState::Idle => &["idle"],
    };
    for kw in keywords {
        if let Some(clip) = rig
            .clips
            .iter()
            .find(|c| c.id.to_ascii_lowercase().contains(kw))
        {
            return Some(clip.id.clone());
        }
    }
    rig.clips.first().map(|c| c.id.clone())
}

pub(super) fn default_emotion(state: AgentBehaviorState) -> Option<&'static str> {
    match state {
        AgentBehaviorState::Celebrate => Some("sparkle"),
        AgentBehaviorState::Error => Some("error"),
        AgentBehaviorState::Thinking => Some("idea"),
        _ => None,
    }
}

pub(crate) fn resting_clip(clip: &str) -> bool {
    let id = clip.as_bytes();
    id.windows(5).any(|w| w.eq_ignore_ascii_case(b"sleep"))
        || id.windows(3).any(|w| w.eq_ignore_ascii_case(b"nap"))
}

pub(super) fn state_motion_multipliers(state: AgentBehaviorState) -> (f32, f32) {
    match state {
        AgentBehaviorState::Celebrate => (2.1, 1.5),
        AgentBehaviorState::Talking => (1.25, 1.15),
        AgentBehaviorState::Coding => (1.15, 1.0),
        AgentBehaviorState::Thinking => (0.85, 0.9),
        AgentBehaviorState::Error => (0.75, 0.8),
        AgentBehaviorState::Sleeping => (0.45, 0.65),
        AgentBehaviorState::Idle => (1.0, 1.0),
    }
}
