//! Commands targeting actor instances. Report the effect where each write happens.

use crate::{
    agent_rt::compute_secondary_motion_offset,
    math,
    skeleton::{self, card_keys},
    PacketEffect, Reporter, VoxletSimulation,
};
use voxlet_format::BoneVisual;

impl VoxletSimulation {
    pub(super) fn seek_actor_clip(
        &mut self,
        actor_id: &str,
        clip_id: &str,
        progress: f32,
        frame_index: Option<u32>,
    ) {
        if actor_id == "*" {
            self.bone_previews.clear();
        } else if let Some(idx) = self.actor_lookup.get(actor_id) {
            self.bone_previews.remove(idx);
        }
        for idx in self.actor_targets(actor_id) {
            let st = &mut self.actors[idx];
            let spec = &self.bundle.actors[st.spec_idx];
            st.seek(clip_id, 0.);

            let Some(&ri) = self.rig_lookup.get(&spec.rig_id) else {
                continue;
            };
            let rig = &self.bundle.rigs[ri];
            let clip = rig
                .clips
                .iter()
                .find(|c| c.id == clip_id)
                .or_else(|| rig.clips.first());
            let Some(c) = clip else {
                continue;
            };
            let dur = (c.duration_ms.max(16)) as f64;
            if let Some(fi) = frame_index {
                let kfs = if rig
                    .bones
                    .iter()
                    .any(|b| matches!(b.visual, BoneVisual::PixelCard { .. }))
                {
                    // An indexed seek addresses the drawings shown on the timeline.
                    // Their normalized times still run on the logical clip's clock.
                    let mut drawing = c;
                    if rig
                        .extensions
                        .as_ref()
                        .is_some_and(|ext| !ext.direction_variants.is_empty())
                    {
                        let idx = st.spec_idx;
                        let yaw = st.yaw
                            + self.agent_states.get(idx).map_or(0., |agent| {
                                compute_secondary_motion_offset(
                                    self.time_ms as f32 * 0.001,
                                    st.motion_seed,
                                    agent,
                                    &self.secondary_motion,
                                    false,
                                )
                                .1
                            });
                        let rel = math::wrap_angle(yaw - self.camera.yaw_rad);
                        if let Some((index, _)) =
                            skeleton::resolve_direction_variant(rig, clip_id, rel)
                        {
                            drawing = &rig.clips[index];
                        }
                    }
                    card_keys(rig, drawing)
                } else {
                    // Retain legacy indexed seeking for non-card callers.
                    c.tracks.first().map_or(&[][..], |t| t.keyframes.as_slice())
                };
                if !kfs.is_empty() {
                    let idx = (fi as usize).min(kfs.len() - 1);
                    st.clip_clock_ms = (kfs[idx].t as f64) * dur;
                } else {
                    st.clip_clock_ms = 0.0;
                }
            } else {
                st.clip_clock_ms = (progress.clamp(0.0, 0.9999) as f64) * dur;
            }
        }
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
