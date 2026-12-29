//! Both the permissive packet API and the reporting API use this single write path.

mod actors;
mod agent;

use crate::{
    camera, CameraState, EngineEvent, HostPacket, PacketEffect, PacketReceipt, ParticleBurst,
    ParticleEmitter, ParticleParams, Reporter, VoxletSimulation,
};
use glam::Vec3;

impl VoxletSimulation {
    pub fn receive_packet_json(&mut self, json_str: &str) -> Result<(), String> {
        let pkt: HostPacket = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        self.try_apply_packet(pkt)
    }

    pub fn apply_packet(&mut self, packet: HostPacket) {
        // Preserve the permissive API for typed callers and packets queued before load.
        let _ = self.try_apply_packet(packet);
    }

    pub fn try_apply_packet(&mut self, packet: HostPacket) -> Result<(), String> {
        self.dispatch_packet(packet, Reporter(None))
    }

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

    fn set_manual_camera(&mut self, camera: CameraState, report: &mut Reporter<'_>) {
        // Taking control also cancels a pending glide or an automatic tour,
        // even when the requested framing matches the current frame.
        if report.enabled() {
            report.global(PacketEffect::changed(
                self.tour_playing || self.camera_goal.is_some() || self.camera != camera,
            ));
        }
        self.tour_playing = false;
        self.camera_goal = None;
        self.camera = camera;
    }

    fn dispatch_packet(
        &mut self,
        packet: HostPacket,
        mut report: Reporter<'_>,
    ) -> Result<(), String> {
        match packet {
            HostPacket::SetNightBlend { value } => {
                report.assign(&mut self.night_blend, value.clamp(0.0, 1.0));
            }
            HostPacket::SetCamera {
                target,
                yaw_rad,
                pitch_rad,
                ortho_height_voxels,
            } => {
                let target = Vec3::from_array(target);
                camera::validate_absolute(target, yaw_rad, pitch_rad, ortho_height_voxels)?;
                self.set_manual_camera(
                    CameraState {
                        target,
                        yaw_rad,
                        pitch_rad,
                        ortho_height_voxels,
                    },
                    &mut report,
                );
            }
            HostPacket::PanCamera { dx, dy } => {
                let mut camera = self.camera;
                camera.pan_planar(dx, dy, &self.bundle.environment);
                self.set_manual_camera(camera, &mut report);
            }
            HostPacket::ZoomCamera { factor } => {
                let mut camera = self.camera;
                camera.zoom(factor);
                self.set_manual_camera(camera, &mut report);
            }
            HostPacket::OrbitCamera { dyaw, dpitch } => {
                let mut camera = self.camera;
                camera.orbit(dyaw, dpitch);
                self.set_manual_camera(camera, &mut report);
            }
            HostPacket::SelectPreset { id } => {
                self.tour_playing = false;
                if let Some(p) = self.bundle.camera_presets.iter().find(|c| c.id == id) {
                    self.camera_goal = Some(CameraState::from(p));
                    self.pending_events
                        .push(EngineEvent::PresetReached { id: id.clone() });
                    report.global(PacketEffect::Queued);
                } else {
                    report.global(PacketEffect::Unresolved {
                        reason: "unknown_preset",
                    });
                }
            }
            HostPacket::SetTourPlaying { playing } => {
                report.global(PacketEffect::changed(
                    self.tour_playing != playing || (playing && self.camera_goal.is_some()),
                ));
                self.tour_playing = playing;
                if playing {
                    self.camera_goal = None;
                }
            }
            HostPacket::SetPaused { paused } => {
                report.assign(&mut self.paused, paused);
            }
            HostPacket::SetTimeScale { scale } => {
                let speed = self.timeline_speed(scale)?;
                report.assign(&mut self.time_scale, speed);
            }
            HostPacket::SeekTimeline { time_ms, group } => {
                self.seek_timeline(time_ms, group.as_deref(), &mut report)?;
            }
            HostPacket::SeekTimeMs { time_ms } => {
                self.reset_and_seek(time_ms);
            }
            HostPacket::SpawnActor {
                actor_id,
                template_id,
                position,
                yaw,
            } => {
                self.spawn_actor(&actor_id, &template_id, position, yaw)?;
                report.actor(&actor_id, PacketEffect::Changed);
            }
            HostPacket::DespawnActor { actor_id } => {
                self.despawn_actor(&actor_id)?;
                report.actor(&actor_id, PacketEffect::Changed);
            }
            HostPacket::SetActorTransform {
                actor_id,
                position,
                yaw,
                scale,
                duration_ms,
            } => {
                let effect =
                    self.place_actor(&actor_id, Some((position, yaw, scale)), duration_ms)?;
                report.actor(&actor_id, effect);
            }
            HostPacket::ResetActorTransform { actor_id } => {
                let effect = self.place_actor(&actor_id, None, 0)?;
                report.actor(&actor_id, effect);
            }
            HostPacket::PlayActorClip { actor_id, clip_id } => {
                self.play_actor_clip(&actor_id, &clip_id, &mut report);
            }
            HostPacket::SetActorPoseLayer { actor_id, layer } => {
                self.set_actor_pose_layers(&actor_id, layer.as_ref(), None, &mut report)?;
            }
            HostPacket::SetActorPoseLayers { actor_id, layers } => {
                self.set_actor_pose_layers(&actor_id, None, Some(&layers), &mut report)?;
            }
            HostPacket::SetActorJointSprings { actor_id, joints } => {
                self.set_actor_joint_springs(&actor_id, &joints, &mut report)?;
            }
            HostPacket::SetClipMarkers {
                actor_id,
                clip_id,
                markers,
            } => self.set_clip_markers(&actor_id, clip_id, markers, &mut report)?,
            HostPacket::PlayActorSequence {
                actor_id,
                clips,
                priority,
            } => self.play_actor_sequence(&actor_id, clips, priority, &mut report)?,
            HostPacket::SeekActorTimeMs {
                actor_id,
                clip_id,
                time_ms,
            } => {
                let changed = self.seek_actor_time_ms_changed(&actor_id, &clip_id, time_ms)?;
                report.actor(&actor_id, PacketEffect::changed(changed));
            }
            HostPacket::SeekActorClip {
                actor_id,
                clip_id,
                progress,
                frame_index,
            } => {
                self.seek_actor_clip(&actor_id, &clip_id, progress, frame_index);
            }
            HostPacket::SetBonePreview {
                actor_id,
                bone_id,
                rotation_quat,
            } => {
                let changed = self.set_bone_preview(&actor_id, bone_id, rotation_quat)?;
                report.actor(&actor_id, PacketEffect::changed(changed));
            }
            HostPacket::SetViewRotationPreview {
                actor_id,
                driver_id,
                input_deg,
                rotation_quat,
            } => {
                let changed = self.set_view_rotation_preview(
                    &actor_id,
                    &driver_id,
                    input_deg,
                    rotation_quat,
                )?;
                report.actor(&actor_id, PacketEffect::changed(changed));
            }
            HostPacket::SetParticleEmitter {
                enabled,
                rate,
                origin,
                speed,
                spread,
                lifetime_sec,
                gravity,
                size,
                color_rgba,
                end_color_rgba,
                emissive,
                drag,
                bounce,
            } => {
                let params = ParticleParams {
                    origin,
                    speed,
                    spread,
                    lifetime_sec,
                    gravity,
                    size,
                    color_rgba,
                    end_color_rgba,
                    emissive,
                    drag,
                    bounce,
                };
                report.assign(
                    &mut self.particle_emitter,
                    enabled.then_some(ParticleEmitter { rate, params }),
                );
            }
            HostPacket::SpawnParticleBurst {
                count,
                origin,
                speed,
                spread,
                lifetime_sec,
                gravity,
                size,
                color_rgba,
                end_color_rgba,
                emissive,
                drag,
                bounce,
            } => {
                let params = ParticleParams {
                    origin,
                    speed,
                    spread,
                    lifetime_sec,
                    gravity,
                    size,
                    color_rgba,
                    end_color_rgba,
                    emissive,
                    drag,
                    bounce,
                };
                let queued = self.particle_bursts.len();
                self.spawn_particle_burst(ParticleBurst { count, params });
                report.global(if self.particle_bursts.len() > queued {
                    PacketEffect::Queued
                } else {
                    PacketEffect::Skipped {
                        reason: "empty_burst",
                    }
                });
            }
            HostPacket::PlayActorParticles {
                actor_id,
                motion,
                duration_ms,
            } => {
                let clock = crate::actor_particles::Clock::Scene {
                    start: self.time_ms,
                    duration: duration_ms,
                };
                self.set_particle_motion(&actor_id, motion, clock, &mut report)?;
            }
            HostPacket::SetActorParticles {
                actor_id,
                motion,
                progress,
            } => {
                self.set_particle_motion(
                    &actor_id,
                    motion,
                    crate::actor_particles::Clock::Manual(progress),
                    &mut report,
                )?;
            }
            HostPacket::SetShatter { amount } => {
                self.shatter_mode = 0;
                self.shatter_pulse_ms = None;
                self.shatter_manual = amount.clamp(0.0, 1.0);
            }
            HostPacket::TriggerShatter => {
                self.shatter_mode = 0;
                self.shatter_pulse_ms = Some(0.0);
            }
            HostPacket::SetImplode { amount } => {
                self.shatter_mode = 1;
                self.shatter_pulse_ms = None;
                self.shatter_manual = amount.clamp(0.0, 1.0);
            }
            HostPacket::TriggerImplode => {
                self.shatter_mode = 1;
                self.shatter_pulse_ms = Some(0.0);
            }
            HostPacket::SetTransitionConfig {
                p1x,
                p1y,
                p2x,
                p2y,
                duration_ms,
                subframe_smooth,
                clip_morph,
                arc_strength,
            } => {
                self.curve_p1 = [p1x.clamp(0.0, 1.0), p1y.clamp(-0.5, 1.5)];
                self.curve_p2 = [p2x.clamp(0.0, 1.0), p2y.clamp(-0.5, 1.5)];
                self.transition_duration_ms = duration_ms.clamp(40.0, 2500.0);
                self.subframe_smooth = subframe_smooth;
                self.clip_morph = clip_morph;
                self.morph_arc_strength = arc_strength.clamp(0.0, 1.2);
            }
            HostPacket::SetPixelUpscale { upscale } => {
                report.assign(&mut self.pixel_upscale_override, Some(upscale.clamp(1, 8)));
            }
            HostPacket::SetSurfelStyle {
                outline,
                lod_bias,
                use_compute_skin,
            } => {
                self.surfel_outline_override = outline;
                self.surfel_lod_bias = lod_bias.clamp(0.25, 2.0);
                self.surfel_use_compute = use_compute_skin;
            }
            HostPacket::SetAgentState { actor_id, state } => {
                let targets = self.actor_targets(&actor_id);
                if targets.is_empty() {
                    report.missing(&actor_id);
                }
                for idx in targets {
                    let effect = self.apply_agent_state_to_actor(idx, state);
                    report.actor(&self.bundle.actors[idx].id, effect);
                }
            }
            HostPacket::SetLookAt { actor_id, x, y } => {
                let value = [x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)];
                for idx in self.actor_targets(&actor_id) {
                    self.actors[idx].agent.look_at = value;
                }
            }
            HostPacket::SetAudioLevel { actor_id, level } => {
                for idx in self.actor_targets(&actor_id) {
                    self.actors[idx].agent.audio_level = level.clamp(0.0, 1.0);
                }
            }
            HostPacket::SetSpeechBubble {
                actor_id,
                text,
                emoji,
                duration_ms,
            } => {
                self.set_speech_bubble(actor_id, text, emoji, duration_ms, &mut report);
            }
            HostPacket::SetRenderStyle {
                transparent_bg,
                parallax_strength,
                dof_strength,
                sprite_lighting,
            } => {
                self.transparent_bg = transparent_bg;
                self.parallax_strength = parallax_strength.clamp(0.0, 1.0);
                self.dof_strength = dof_strength.clamp(0.0, 1.0);
                self.sprite_lighting = sprite_lighting.clamp(0.0, 1.0);
            }
            HostPacket::SetSecondaryMotion {
                enabled,
                breathing_amp,
                sway_amp,
            } => {
                self.secondary_motion_enabled = enabled;
                self.secondary_motion.breathing_amp = breathing_amp.clamp(0.0, 4.0);
                self.secondary_motion.sway_amp_rad = sway_amp.clamp(0.0, 0.5);
            }
            HostPacket::PointerInteract {
                actor_id,
                dx,
                dy,
                impulse,
            } => {
                for idx in self.actor_targets(&actor_id) {
                    self.actors[idx].agent.apply_pointer(dx, dy, impulse);
                }
            }
            HostPacket::SetAgentStateMachine { spec } => {
                self.secondary_motion = spec.secondary_motion;
                if spec.rules.is_empty() {
                    self.state_machine = None;
                } else {
                    let default_state = spec.default_state;
                    self.state_machine = Some(spec);
                    for idx in 0..self.actors.len() {
                        self.apply_agent_state_to_actor(idx, default_state);
                    }
                }
            }
            HostPacket::SetEmotion {
                actor_id,
                emotion,
                intensity,
            } => {
                for idx in self.actor_targets(&actor_id) {
                    self.actors[idx].agent.set_emotion(&emotion, intensity);
                }
            }
            HostPacket::SetAgentParam {
                actor_id,
                name,
                value,
            } => {
                self.set_agent_param(&actor_id, name, value, &mut report)?;
            }
            HostPacket::ClearAgentParam { actor_id, name } => {
                self.clear_agent_param(&actor_id, &name, &mut report);
            }
            HostPacket::SetActorPalette { actor_id, remap } => {
                self.set_actor_palette(&actor_id, remap, &mut report)?
            }
            HostPacket::SetSocketPart {
                actor_id,
                socket_id,
                part_id,
            } => {
                self.set_socket_part(&actor_id, &socket_id, part_id.as_deref(), true, &mut report);
            }
            HostPacket::ClearSocketPart {
                actor_id,
                socket_id,
            } => self.set_socket_part(&actor_id, &socket_id, None, false, &mut report),
        }
        self.control_revision = self.control_revision.wrapping_add(1);
        Ok(())
    }
}
