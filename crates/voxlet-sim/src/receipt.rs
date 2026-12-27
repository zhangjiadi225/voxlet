//! Opt-in reporting at the packet write sites. A successful write says nothing
//! about which clip a director or a camera will ultimately sample.

use super::ActiveSpeechBubble;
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
