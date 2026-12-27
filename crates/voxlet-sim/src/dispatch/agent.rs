//! Input that changes per-actor interaction state, bubble ownership or declared parameters.

use crate::{
    ActiveSpeechBubble, ActorAgentState, PacketEffect, ParamDiagnostic, Reporter, VoxletSimulation,
};

impl VoxletSimulation {
    pub(super) fn set_speech_bubble(
        &mut self,
        actor_id: String,
        text: String,
        emoji: Option<String>,
        duration_ms: u32,
        report: &mut Reporter<'_>,
    ) {
        if text.is_empty() || duration_ms == 0 {
            if actor_id == "*" {
                if report.enabled() {
                    if self.speech_bubbles.is_empty() {
                        report.global(PacketEffect::Unchanged);
                    }
                    for bubble in &self.speech_bubbles {
                        report.actor(&bubble.actor_id, PacketEffect::Changed);
                    }
                }
                self.speech_bubbles.clear();
            } else {
                let previous = self.speech_bubbles.len();
                self.speech_bubbles.retain(|b| b.actor_id != actor_id);
                if self.speech_bubbles.len() != previous {
                    report.actor(&actor_id, PacketEffect::Changed);
                } else if self.actor_lookup.contains_key(&actor_id) {
                    report.actor(&actor_id, PacketEffect::Unchanged);
                } else {
                    report.missing(&actor_id);
                }
            }
        } else {
            // A nonempty wildcard bubble belongs to the primary actor.
            let target = if actor_id == "*" {
                self.bundle.actors.first().map(|_| 0)
            } else {
                self.actor_lookup.get(&actor_id).copied()
            };
            if let Some(idx) = target {
                let resolved_id = if actor_id == "*" {
                    self.bundle.actors[idx].id.clone()
                } else {
                    actor_id
                };
                let world_pos = self.actor_head_world_pos(idx);
                let bubble = ActiveSpeechBubble {
                    actor_id: resolved_id,
                    text,
                    emoji,
                    remaining_ms: duration_ms,
                    world_pos,
                };
                report.bubble(self.speech_bubbles.last(), &bubble);
                self.speech_bubbles
                    .retain(|b| b.actor_id != bubble.actor_id);
                self.speech_bubbles.push(bubble);
            } else {
                report.missing(&actor_id);
            }
        }
    }

    pub(super) fn set_agent_param(
        &mut self,
        actor_id: &str,
        name: String,
        value: f32,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let declared = self
            .parameter_writes(actor_id, &name, value)
            .map_err(|(idx, reason)| {
                push_param_diagnostic(
                    &mut self.agent_states[idx],
                    &name,
                    reason,
                    value.is_finite().then_some(value),
                );
                format!("{} parameter {name}: {reason}", self.bundle.actors[idx].id)
            })?;
        if declared.is_empty() {
            let targets = self.actor_targets(actor_id);
            if targets.is_empty() {
                report.missing(actor_id);
            }
            for idx in targets {
                report.skipped(
                    &self.bundle.actors[self.actors[idx].spec_idx].id,
                    "invalid_parameter",
                );
            }
        }
        for (idx, bound) in declared {
            let agent = &mut self.agent_states[idx];
            let changed = bound && agent.param_overrides.insert(name.clone(), value) != Some(value);
            if changed {
                agent.param_version = agent.param_version.wrapping_add(1);
            }
            agent.params.insert(name.clone(), value);
            report.parameter(
                &self.bundle.actors[self.actors[idx].spec_idx].id,
                bound,
                changed,
            );
        }
        Ok(())
    }

    pub(super) fn clear_agent_param(
        &mut self,
        actor_id: &str,
        name: &str,
        report: &mut Reporter<'_>,
    ) {
        let targets = self.actor_targets(actor_id);
        if targets.is_empty() {
            report.missing(actor_id);
        }
        for idx in targets {
            let agent = &mut self.agent_states[idx];
            let changed = agent.param_overrides.remove(name).is_some();
            if changed {
                agent.param_version = agent.param_version.wrapping_add(1);
            }
            agent.params.remove(name);
            if report.enabled() {
                let bound = self.declared_parameter(idx, name).is_some();
                report.parameter(
                    &self.bundle.actors[self.actors[idx].spec_idx].id,
                    bound,
                    changed,
                );
            }
        }
    }
}

fn push_param_diagnostic(
    agent: &mut ActorAgentState,
    param: &str,
    reason: &str,
    rejected_value: Option<f32>,
) {
    if agent.param_diagnostics.len() >= 32 {
        agent.param_diagnostics.remove(0);
    }
    agent.param_diagnostics.push(ParamDiagnostic {
        param: param.to_owned(),
        reason: reason.to_owned(),
        rejected_value,
    });
}
