use super::{ClipMarker, EngineEvent, LoopMode};
use voxlet_format::MotionClip3D;

// A long pause followed by a single large positive delta can cross billions
// of loop boundaries. Bound the event buffer without truncating the clock.
const MAX_PENDING: usize = 4096;

pub(crate) fn can_emit(events: &mut Vec<EngineEvent>) -> bool {
    if events.len() < MAX_PENDING {
        return true;
    }
    if !events
        .iter()
        .rev()
        .any(|e| matches!(e, EngineEvent::AnimationOverflow))
    {
        events.push(EngineEvent::AnimationOverflow);
    }
    false
}

pub(super) fn event_time(event: &EngineEvent) -> f64 {
    match event {
        EngineEvent::ClipMarker { at_ms, .. } | EngineEvent::ClipEnded { at_ms, .. } => *at_ms,
        _ => f64::INFINITY,
    }
}

pub(super) struct ClipSpan<'a> {
    pub actor_id: &'a str,
    pub clip: &'a MotionClip3D,
    pub sequence_index: Option<usize>,
    /// Unwrapped clip clock. The interval is open on the left, closed on the right.
    pub from: f64,
    pub to: f64,
    pub scene_start: f64,
    pub ratio: f64,
}

impl ClipSpan<'_> {
    fn at_ms(&self, clock_ms: u64) -> f64 {
        self.scene_start + (clock_ms as f64 - self.from) * self.ratio
    }

    pub fn emit_end(&self, clock_ms: u64, next: Option<&String>, events: &mut Vec<EngineEvent>) {
        if can_emit(events) {
            events.push(EngineEvent::ClipEnded {
                actor_id: self.actor_id.into(),
                clip_id: self.clip.id.clone(),
                clock_ms,
                sequence_index: self.sequence_index,
                next_clip_id: next.cloned(),
                at_ms: self.at_ms(clock_ms),
            });
        }
    }

    pub fn emit_markers(
        &self,
        markers: &[ClipMarker],
        entering: bool,
        leaving: bool,
        events: &mut Vec<EngineEvent>,
    ) {
        if markers.is_empty() {
            return;
        }
        let duration = u64::from(self.clip.duration_ms.max(16));
        let ping_pong = self.clip.mode == LoopMode::PingPong;
        let leg = |clock: f64| match self.clip.mode {
            LoopMode::Once | LoopMode::Hold => 0,
            _ => (clock / duration as f64) as u64,
        };
        // The exact seek API also limits unwrapped milliseconds to the safe
        // integer range. Never wrap an offset after an extreme input delta.
        const MAX_EXACT: u64 = (1 << 53) - 1;
        let last_leg = leg(self.to.min(MAX_EXACT as f64));
        for index in leg(self.from)..=last_leg {
            let base = index * duration;
            let backwards = ping_pong && index % 2 == 1;
            // On the return leg reverse time, keeping authored order within
            // simultaneous groups in both directions.
            let mut groups = markers.chunk_by(|a, b| a.time_ms == b.time_ms);
            while let Some(group) = if backwards {
                groups.next_back()
            } else {
                groups.next()
            } {
                let authored = u64::from(group[0].time_ms);
                let offset = if backwards {
                    duration - authored
                } else {
                    authored
                };
                // A turn belongs to the arriving leg. A loop's origin is a
                // different marker from its endpoint, unless this clip exits.
                if offset == 0 && index > 0 && (ping_pong || (leaving && base as f64 == self.to)) {
                    continue;
                }
                let clock = base + offset;
                if clock as f64 > self.to {
                    break;
                }
                if clock as f64 <= self.from && !(clock == 0 && entering) {
                    continue;
                }
                for marker in group {
                    if !can_emit(events) {
                        return;
                    }
                    events.push(EngineEvent::ClipMarker {
                        actor_id: self.actor_id.into(),
                        clip_id: self.clip.id.clone(),
                        name: marker.name.clone(),
                        clip_time_ms: marker.time_ms,
                        clock_ms: clock,
                        direction: if backwards { -1 } else { 1 },
                        sequence_index: self.sequence_index,
                        at_ms: self.at_ms(clock),
                    });
                }
            }
        }
    }
}
