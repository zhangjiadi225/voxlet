//! Per-instance clip subscriptions and interruptible playlists. The logical action
//! clock owns marker timing, even when the rendered drawing is held or culled.
mod crossings;
pub(super) use crossings::can_emit;
mod layer;
mod spring;
pub(crate) use layer::BoundPoseLayers;
pub(crate) use spring::BoundJointSprings;
#[cfg(test)]
mod tests;

use super::{
    packet::ClipMarker, ActorRuntime, EngineEvent, PacketEffect, Reporter, VoxletSimulation,
};
use crossings::ClipSpan;
use std::collections::BTreeMap;
use voxlet_format::{ActorBehavior, LoopMode};

#[derive(Clone, Debug, Default)]
pub(super) struct ActorAnimation {
    tracks: BTreeMap<String, Vec<ClipMarker>>,
    sequence: Option<Sequence>,
    // A completed patrol action keeps its unwrapped clock without reserving priority.
    hold_final_clock: bool,
    previous_ms: f64,
    entering: bool,
    approach: Option<PatrolApproach>,
}

impl ActorAnimation {
    fn owns_clock(&self) -> bool {
        self.sequence.is_some() || self.hold_final_clock
    }
}

#[derive(Clone, Copy, Debug)]
struct PatrolApproach {
    scene_ms: f64,
    clock_ms: f64,
}

#[derive(Clone, Debug)]
struct Sequence {
    clips: Vec<String>,
    index: usize,
    priority: u8,
}

impl ActorRuntime {
    /// Current entry index, total entries, and replacement priority.
    pub(super) fn sequence_status(&self) -> Option<(usize, usize, u8)> {
        let sequence = self.animation.as_ref()?.sequence.as_ref()?;
        Some((sequence.index, sequence.clips.len(), sequence.priority))
    }

    pub(super) fn has_sequence(&self) -> bool {
        self.sequence_status().is_some()
    }

    /// Even a seek to the current sample can discard a playlist or a pending origin.
    pub(super) fn seek_interrupts_animation(&self) -> bool {
        self.animation.as_ref().is_some_and(|state| {
            state.owns_clock()
                || (state.entering
                    && self.clip_clock_ms == 0.
                    && state
                        .tracks
                        .get(self.requested_clip())
                        .and_then(|track| track.first())
                        .is_some_and(|m| m.time_ms == 0))
        })
    }

    /// A play command re-arms the origin, while a seek is only a sample.
    pub(super) fn interrupt_animation(&mut self, entering: bool) {
        if let Some(animation) = &mut self.animation {
            animation.sequence = None;
            animation.hold_final_clock = false;
            animation.entering = entering;
            if animation.tracks.is_empty() {
                self.animation = None;
            }
        }
    }

    pub(super) fn remember_clip_clock(&mut self) {
        if let Some(a) = &mut self.animation {
            a.previous_ms = self.clip_clock_ms;
            a.approach = None;
        }
    }

    /// Movement snaps to the stop and resets the clock. Retain only the
    /// interval actually traveled before that reset for passive subscribers.
    pub(super) fn record_patrol_arrival(
        &mut self,
        stop_u: f32,
        du: f32,
        dt_ms: f32,
        stride_ratio: f32,
    ) {
        let Some(state) = &mut self.animation else {
            return;
        };
        if state.owns_clock() || du <= 0. {
            return;
        }
        let mut distance = stop_u - self.progress_u;
        if distance < 0. {
            distance += 1.;
        }
        let traveled_ms = dt_ms * (distance / du).clamp(0., 1.);
        state.approach = Some(PatrolApproach {
            scene_ms: traveled_ms.into(),
            clock_ms: (traveled_ms * stride_ratio).into(),
        });
    }

    fn advance_transition(&mut self, dt_ms: f32, default_duration: f32) {
        if self.transition_from_clip_id.is_none() {
            return;
        }
        let duration = if self.transition_duration_ms > 0.0 {
            self.transition_duration_ms
        } else {
            default_duration
        };
        self.transition_elapsed_ms += dt_ms;
        if self.transition_elapsed_ms >= duration {
            self.transition_from_clip_id = None;
            self.transition_from_clock_ms = 0.;
            self.transition_from_frame = None;
            self.transition_elapsed_ms = 0.;
            self.transition_duration_ms = 0.;
        }
    }
}

impl VoxletSimulation {
    pub(super) fn marker_target(
        &self,
        actor_id: &str,
        clip_id: &str,
        markers: Option<&[ClipMarker]>,
    ) -> Result<usize, String> {
        let (idx, clip) = self.actor_clip_target(actor_id, clip_id)?;
        for marker in markers.unwrap_or_default() {
            if marker.name.trim().is_empty() || marker.time_ms > clip.duration_ms.max(16) {
                return Err(format!(
                    "invalid marker on {clip_id}: give a name and an in-range time_ms"
                ));
            }
        }
        Ok(idx)
    }

    pub(super) fn set_clip_markers(
        &mut self,
        actor_id: &str,
        clip_id: String,
        markers: Option<Vec<ClipMarker>>,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let idx = self.marker_target(actor_id, &clip_id, markers.as_deref())?;
        let slot = &mut self.actors[idx].animation;
        let changed = match markers {
            Some(mut markers) => {
                markers.sort_by_key(|m| m.time_ms);
                let state = slot.get_or_insert_with(Default::default);
                let changed = state.tracks.get(&clip_id) != Some(&markers);
                state.tracks.insert(clip_id, markers);
                changed
            }
            None => {
                let removed = slot
                    .as_mut()
                    .is_some_and(|a| a.tracks.remove(&clip_id).is_some());
                if slot
                    .as_ref()
                    .is_some_and(|a| a.tracks.is_empty() && !a.owns_clock())
                {
                    *slot = None;
                }
                removed
            }
        };
        report.actor(actor_id, PacketEffect::changed(changed));
        Ok(())
    }

    pub(super) fn sequence_target(
        &self,
        actor_id: &str,
        clips: &[String],
    ) -> Result<usize, String> {
        let (first, rest) = clips
            .split_first()
            .ok_or("a sequence must contain at least one clip")?;
        let (idx, _) = self.actor_clip_target(actor_id, first)?;
        for clip in rest {
            self.actor_clip_target(actor_id, clip)?;
        }
        Ok(idx)
    }

    pub(super) fn play_actor_sequence(
        &mut self,
        actor_id: &str,
        clips: Vec<String>,
        priority: u8,
        report: &mut Reporter<'_>,
    ) -> Result<(), String> {
        let idx = self.sequence_target(actor_id, &clips)?;
        let actor = &self.actors[idx];
        if actor
            .sequence_status()
            .is_some_and(|(_, _, active)| active > priority)
        {
            report.skipped(actor_id, "lower_priority");
            return Ok(());
        }
        let repeated = actor.requested_clip() == clips[0];
        self.start_actor_clip_transition(idx, &clips[0]);
        let state = self.actors[idx]
            .animation
            .get_or_insert_with(Default::default);
        state.sequence = Some(Sequence {
            clips,
            index: 0,
            priority,
        });
        state.entering = true;
        report.actor(
            actor_id,
            if repeated {
                PacketEffect::Retriggered
            } else {
                PacketEffect::Changed
            },
        );
        Ok(())
    }

    /// Prevent a newly created instance with the same ID from inheriting old notifications.
    pub(super) fn forget_animation(&mut self, actor_id: &str) {
        self.pending_events.retain(|event| !matches!(event,
            EngineEvent::ClipMarker { actor_id: id, .. } | EngineEvent::ClipEnded { actor_id: id, .. }
            if id == actor_id
        ));
    }

    pub(super) fn advance_animations(&mut self, elapsed_ms: f32, dt_ms: f32) {
        let first_event = self.pending_events.len();
        let default_duration = self.transition_duration_ms.max(40.);
        for idx in 0..self.actors.len() {
            let actor = &mut self.actors[idx];
            if actor.animation.is_none() || elapsed_ms <= 0. {
                if !actor.has_sequence() {
                    actor.advance_transition(dt_ms, default_duration);
                }
                continue;
            }
            // Take the playlist out while using the ordinary play path. A transition
            // inside this playlist must not interrupt its remaining entries.
            let mut state = actor.animation.take().expect("subscribed actor");
            self.advance_actor_animation(idx, &mut state, elapsed_ms.into(), dt_ms);
            if state.owns_clock() || !state.tracks.is_empty() {
                self.actors[idx].animation = Some(state);
            }
        }
        // Equal-time notifications keep actor order and, for a given actor,
        // the outgoing markers, completion, and entering markers in that order.
        self.pending_events[first_event..]
            .sort_by(|a, b| crossings::event_time(a).total_cmp(&crossings::event_time(b)));
    }

    fn advance_actor_animation(
        &mut self,
        idx: usize,
        state: &mut ActorAnimation,
        elapsed: f64,
        dt_ms: f32,
    ) {
        let mut from = state.previous_ms;
        let mut scene_start = self.time_ms as f64 + self.clock_remainder_ms - elapsed;
        let default_duration = self.transition_duration_ms.max(40.);
        // Patrols normally scale animation by stride. An explicit playlist owns
        // its playhead independently of the path, while movement continues.
        let mut approach = state.approach.take();
        let (mut remaining, scene_span) = if let Some(walk) = approach {
            (walk.clock_ms, walk.scene_ms)
        } else if state.owns_clock() {
            (elapsed, elapsed)
        } else {
            ((self.actors[idx].clip_clock_ms - from).max(0.), elapsed)
        };
        let ratio = if remaining > 0. {
            scene_span / remaining
        } else {
            1.
        };
        loop {
            let actor = &mut self.actors[idx];
            let spec = &self.bundle.actors[idx];
            let requested = match (&spec.behavior, approach) {
                (ActorBehavior::SplinePatrol { walk_clip_id, .. }, Some(_)) => {
                    actor.override_clip_id.as_deref().unwrap_or(walk_clip_id)
                }
                _ => actor.requested_clip(),
            };
            let Some(clip) = self.rig_lookup.get(&spec.rig_id).and_then(|&ri| {
                self.bundle.rigs[ri]
                    .clips
                    .iter()
                    .find(|c| c.id == requested)
            }) else {
                // A legacy unverified request can select a missing clip.
                actor.advance_transition(dt_ms, default_duration);
                break;
            };
            let track = state.tracks.get(&clip.id);
            let sequence = state.sequence.as_ref();
            let next = sequence.and_then(|s| s.clips.get(s.index + 1));
            let duration = u64::from(clip.duration_ms.max(16));
            let period = if clip.mode == LoopMode::PingPong {
                duration * 2
            } else {
                duration
            };
            let natural_end = matches!(clip.mode, LoopMode::Once | LoopMode::Hold);
            let end = from + remaining;
            let finished =
                (natural_end || next.is_some()) && from < period as f64 && end >= period as f64;
            let change = next.is_some() && finished;
            let to = if change { period as f64 } else { end };
            let advance = to - from;
            if state.owns_clock() {
                actor.active_clip_id.clone_from(&clip.id);
                actor.clip_clock_ms = to;
            }
            let blend_ms = if sequence.is_some() {
                (f64::from(dt_ms) * advance / elapsed) as f32
            } else {
                dt_ms
            };
            if approach.is_none() {
                actor.advance_transition(blend_ms, default_duration);
            }
            if track.is_some() || sequence.is_some() {
                let span = ClipSpan {
                    actor_id: &spec.id,
                    clip,
                    sequence_index: sequence.map(|s| s.index),
                    from,
                    to,
                    scene_start,
                    ratio,
                };
                if let Some(markers) = track {
                    span.emit_markers(
                        markers,
                        state.entering,
                        change || approach.is_some(),
                        &mut self.pending_events,
                    );
                }
                if finished {
                    span.emit_end(period, next, &mut self.pending_events);
                }
            }
            if let Some(walk) = approach.take() {
                // The movement owner holds the arrival pose at clock zero
                // for the rest of this update. Its next tick advances normally.
                state.entering = true;
                scene_start += walk.scene_ms;
                from = 0.;
                remaining = 0.;
                continue;
            }
            state.entering = change;
            if !change {
                if finished && sequence.is_some() {
                    state.hold_final_clock =
                        matches!(spec.behavior, ActorBehavior::SplinePatrol { .. });
                    state.sequence = None;
                }
                break;
            }
            remaining = (remaining - advance).max(0.);
            scene_start += advance;
            from = 0.;
            let sequence = state.sequence.as_mut().expect("queued clip");
            sequence.index += 1;
            self.start_actor_clip_transition(idx, &sequence.clips[sequence.index]);
        }
    }
}
