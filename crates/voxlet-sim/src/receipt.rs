//! Opt-in reporting at the packet write sites. A successful write says nothing
//! about which clip a director or a camera will ultimately sample.

use super::{ActiveSpeechBubble, HostPacket, VoxletSimulation};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PacketEffect {
    Changed,
    Retriggered,
    Queued,
    Unchanged,
    Skipped {
        reason: &'static str,
    },
    /// The tolerant playback path stored the request but cannot certify it.
    Unresolved {
        reason: &'static str,
    },
    Unverified {
        reason: &'static str,
    },
}

impl PacketEffect {
    pub(super) fn changed(changed: bool) -> Self {
        if changed {
            Self::Changed
        } else {
            Self::Unchanged
        }
    }

    pub fn applied(self) -> bool {
        matches!(self, Self::Changed | Self::Retriggered | Self::Queued)
    }

    pub fn accepted(self) -> bool {
        self.applied() || self == Self::Unchanged
    }
}

#[derive(Debug, Serialize)]
pub struct PacketReceipt {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor_id: Option<String>,
    #[serde(flatten)]
    pub effect: PacketEffect,
}

/// The normal real-time path does not allocate a receipt list or clone IDs.
pub(super) struct Reporter<'a>(pub(super) Option<&'a mut Vec<PacketReceipt>>);

impl Reporter<'_> {
    pub(super) fn enabled(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn global(&mut self, effect: PacketEffect) {
        if let Some(out) = &mut self.0 {
            out.push(PacketReceipt {
                actor_id: None,
                effect,
            });
        }
    }

    pub(super) fn actor(&mut self, id: &str, effect: PacketEffect) {
        if let Some(out) = &mut self.0 {
            out.push(PacketReceipt {
                actor_id: Some(id.to_owned()),
                effect,
            });
        }
    }

    pub(super) fn missing(&mut self, id: &str) {
        self.skipped(
            id,
            if id == "*" {
                "no_targets"
            } else {
                "unknown_actor"
            },
        );
    }

    /// Replacing a bubble also moves it to the end of the visible list.
    pub(super) fn bubble(&mut self, last: Option<&ActiveSpeechBubble>, next: &ActiveSpeechBubble) {
        if !self.enabled() {
            return;
        }
        let same = last.is_some_and(|b| {
            b.actor_id == next.actor_id
                && b.text == next.text
                && b.emoji == next.emoji
                && b.remaining_ms == next.remaining_ms
                && b.world_pos == next.world_pos
        });
        self.actor(&next.actor_id, PacketEffect::changed(!same));
    }

    pub(super) fn skipped(&mut self, id: &str, reason: &'static str) {
        self.actor(id, PacketEffect::Skipped { reason });
    }

    pub(super) fn parameter(&mut self, id: &str, bound: bool, changed: bool) {
        let effect = if bound {
            PacketEffect::changed(changed)
        } else {
            PacketEffect::Unverified {
                reason: "unbound_parameter",
            }
        };
        self.actor(id, effect);
    }

    pub(super) fn assign<T: PartialEq>(&mut self, slot: &mut T, next: T) {
        if self.enabled() {
            self.global(PacketEffect::changed(*slot != next));
        }
        *slot = next;
    }
}

impl VoxletSimulation {
    /// Dispatch exactly once, preserving the legacy packet semantics. Results
    /// are in instance order for broadcasts. No clock advancement or event drain.
    pub fn try_apply_packet_with_receipt(
        &mut self,
        packet: HostPacket,
    ) -> Result<Vec<PacketReceipt>, String> {
        let mut results = Vec::new();
        self.dispatch_packet(packet, Reporter(Some(&mut results)))?;
        if results.is_empty() {
            results.push(PacketReceipt {
                actor_id: None,
                effect: PacketEffect::Unverified {
                    reason: "no_execution_receipt",
                },
            });
        }
        Ok(results)
    }

    pub(super) fn play_actor_clip(
        &mut self,
        actor_id: &str,
        clip_id: &str,
        report: &mut Reporter<'_>,
    ) {
        let targets = self.actor_targets(actor_id);
        if actor_id == "*" {
            self.bone_previews.clear();
        }
        if targets.is_empty() {
            report.missing(actor_id);
        }
        for idx in targets {
            // Patrols update the locomotion clip underneath a persistent
            // override. Only the requested clip identifies a repeated command.
            let repeat = report.enabled() && self.actors[idx].requested_clip() == clip_id;
            if actor_id == "*" && self.actors[idx].active_clip_id == clip_id {
                // Broadcast replay restarts the clock without a fresh blend.
                self.actors[idx].interrupt_animation(true);
                self.actors[idx].override_clip_id = Some(clip_id.to_owned());
                self.actors[idx].clip_clock_ms = 0.0;
            } else {
                self.start_actor_clip_transition(idx, clip_id);
            }
            if report.enabled() {
                let actor = &self.bundle.actors[self.actors[idx].spec_idx];
                let effect = match self.rig_lookup.get(&actor.rig_id) {
                    None => PacketEffect::Unresolved {
                        reason: "missing_rig",
                    },
                    Some(&ri) if !self.bundle.rigs[ri].clips.iter().any(|c| c.id == clip_id) => {
                        PacketEffect::Unresolved {
                            reason: "unknown_clip",
                        }
                    }
                    _ if repeat => PacketEffect::Retriggered,
                    _ => PacketEffect::Changed,
                };
                report.actor(&actor.id, effect);
            }
        }
    }

    pub(super) fn set_socket_part(
        &mut self,
        actor_id: &str,
        socket_id: &str,
        part_id: Option<&str>,
        explicit: bool,
        report: &mut Reporter<'_>,
    ) {
        let targets = self.actor_targets(actor_id);
        if targets.is_empty() {
            report.missing(actor_id);
        }
        for idx in targets {
            let actor = &self.bundle.actors[self.actors[idx].spec_idx];
            let Some(&ri) = self.rig_lookup.get(&actor.rig_id) else {
                report.skipped(&actor.id, "missing_rig");
                continue;
            };
            let Some((si, socket)) = self.bundle.rigs[ri]
                .sockets
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == socket_id)
            else {
                report.skipped(&actor.id, "unknown_socket");
                continue;
            };
            let selected = if explicit {
                part_id.filter(|p| !p.is_empty())
            } else {
                socket.default_part_id.as_deref()
            };
            let next = match selected {
                None => None,
                Some(id) => {
                    let Some(part) = socket.allowed_parts.iter().position(|p| p.id == id) else {
                        report.skipped(&actor.id, "unknown_part");
                        continue;
                    };
                    Some(part)
                }
            };
            // Explicitly clearing an inherited socket is a persistent change.
            let changed =
                self.socket_explicit[idx][si] != explicit || self.socket_parts[idx][si] != next;
            self.socket_parts[idx][si] = next;
            self.socket_explicit[idx][si] = explicit;
            report.actor(&actor.id, PacketEffect::changed(changed));
        }
    }
}
