//! Multi-actor Director choreography evaluator (spatial/temporal cue envelopes, bone overrides, crowd reactions).

use std::collections::HashMap;

use glam::{EulerRot, Quat, Vec3};
use voxlet_format::{DirectorAction, DirectorCueSpec, DirectorTrigger, SceneActorSpec};

use crate::math::smoothstep;
use crate::packet::EngineEvent;

pub struct EvaluatedDirectorFrame {
    pub bone_rot_overrides: HashMap<(usize, String), (f32, Quat)>,
    pub crowd_reactions: HashMap<usize, (String, Option<Vec3>)>,
    pub active_cues: Vec<String>,
}

fn compute_trigger_weight(
    trigger: &DirectorTrigger,
    time_ms: u64,
    actor_lookup: &HashMap<String, usize>,
    actor_positions: &[Vec3],
) -> f32 {
    match trigger {
        DirectorTrigger::ActorXWindow {
            actor_id,
            x_enter,
            x_peak_start,
            x_peak_end,
            x_exit,
        } => {
            let Some(&idx) = actor_lookup.get(actor_id) else {
                return 0.0;
            };
            let x = actor_positions[idx].x;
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
            let t = (time_ms % cyc) as f32;
            let (s, ps, pe, e) = (
                *start_ms as f32,
                *peak_start_ms as f32,
                *peak_end_ms as f32,
                *end_ms as f32,
            );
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

pub fn evaluate_director_cues(
    cues: &[DirectorCueSpec],
    actor_specs: &[SceneActorSpec],
    actor_lookup: &HashMap<String, usize>,
    actor_positions: &[Vec3],
    time_ms: u64,
    active_flags: &mut [bool],
    pending_events: &mut Vec<EngineEvent>,
) -> EvaluatedDirectorFrame {
    let mut bone_rot_overrides = HashMap::new();
    let mut crowd_reactions = HashMap::new();
    let mut active_cues = Vec::new();

    for (cue_idx, cue) in cues.iter().enumerate() {
        let weight = compute_trigger_weight(&cue.trigger, time_ms, actor_lookup, actor_positions);
        let is_active = weight > 0.05;
        if let Some(prev) = active_flags.get_mut(cue_idx) {
            if is_active != *prev {
                *prev = is_active;
                pending_events.push(EngineEvent::DirectorCueChanged {
                    cue_id: cue.id.clone(),
                    active: is_active,
                });
            }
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
                    if let Some(&a_idx) = actor_lookup.get(actor_id) {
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
                            .and_then(|id| actor_lookup.get(id))
                            .map(|&li| actor_positions[li]);
                        for (ai, spec) in actor_specs.iter().enumerate() {
                            if spec.role_tag.starts_with(role_tag_match) {
                                crowd_reactions.insert(ai, (reaction_clip_id.clone(), look_pos));
                            }
                        }
                    }
                }
            }
        }
    }

    EvaluatedDirectorFrame {
        bone_rot_overrides,
        crowd_reactions,
        active_cues,
    }
}
