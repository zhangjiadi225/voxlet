#[cfg(not(target_arch = "wasm32"))]
pub mod compiler;
mod media;
mod particles;

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};
use voxlet_format::{
    BoneVisual, IndexedDeltaAccessor, PixelCardAsset, RigTemplate, SceneActorSpec, SurfelAsset,
    VoxletLimits, VoxletWorldBundle,
};
use voxlet_gpu::morph::extract_snapshot_morph_points;
use voxlet_gpu::{GpuError, VoxletGpuRenderer};
use voxlet_sim::packet::HostPacket;
use voxlet_sim::{SimFrameSnapshot, VoxletSimulation};

use self::particles::{compute_frame_particles, compute_surfel_particles, count_frame_pixel_delta};

pub struct EmbeddedSurfaceState {
    pub instance: wgpu::Instance,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub renderer: VoxletGpuRenderer,
}

impl EmbeddedSurfaceState {
    pub fn render_snapshot(
        &mut self,
        bundle: &VoxletWorldBundle,
        snap: &SimFrameSnapshot,
    ) -> Result<(), String> {
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.renderer.device, &self.config);
                return Ok(());
            }
            Err(e) => return Err(format!("surface acquire failed: {e}")),
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer.render_to_view(
            bundle,
            snap,
            &view,
            self.config.width,
            self.config.height,
        );
        frame.present();
        Ok(())
    }
}

pub struct VoxletEngineRuntime {
    pub limits: VoxletLimits,
    pub sim: Option<VoxletSimulation>,
    media: Option<voxlet_sim::media::MediaSessionSim>,
    pub gpu: Option<EmbeddedSurfaceState>,
    pub pixel_upscale: u32,
    pub last_error: Option<String>,
    card_accessor: Mutex<Option<IndexedDeltaAccessor>>,
    frame_deltas: Vec<u32>,
    particle_cache: HashMap<u32, Value>,
    last_bundle_bytes: usize,
    inspect_actor_id: Option<String>,
    pending_packets: Vec<HostPacket>,
}

fn serialize_rig_clips(rig: &RigTemplate) -> Vec<Value> {
    rig.clips
        .iter()
        .map(|c| {
            let keyframe_indices: Vec<u32> = c
                .tracks
                .first()
                .map(|t| t.keyframes.iter().map(|k| k.frame_index as u32).collect())
                .unwrap_or_default();
            let start_frame = keyframe_indices.first().copied().unwrap_or(0);
            json!({
                "id": c.id,
                "durationMs": c.duration_ms,
                "frameCount": keyframe_indices.len().max(1),
                "startFrame": start_frame,
                "keyframeIndices": keyframe_indices,
            })
        })
        .collect()
}

impl VoxletEngineRuntime {
    pub fn new(max_memory_mb: u32, pixel_upscale: u32) -> Self {
        let mut limits = VoxletLimits::default();
        if max_memory_mb > 0 {
            limits.max_uncompressed_bytes = (max_memory_mb as usize) * 1024 * 1024;
        }
        Self {
            limits,
            sim: None,
            media: None,
            gpu: None,
            pixel_upscale: pixel_upscale.max(1),
            last_error: None,
            card_accessor: Mutex::new(None),
            frame_deltas: Vec::new(),
            particle_cache: HashMap::new(),
            last_bundle_bytes: 0,
            inspect_actor_id: None,
            pending_packets: Vec::new(),
        }
    }

    pub fn resolve_inspected_actor<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
    ) -> Option<&'a SceneActorSpec> {
        self.inspect_actor_id
            .as_deref()
            .and_then(|id| bundle.actors.iter().find(|actor| actor.id == id))
            .or_else(|| bundle.actors.first())
    }

    fn resolve_inspected_rig<'a>(&self, bundle: &'a VoxletWorldBundle) -> Option<&'a RigTemplate> {
        self.resolve_inspected_actor(bundle)
            .and_then(|actor| bundle.rigs.iter().find(|rig| rig.id == actor.rig_id))
            .or_else(|| bundle.rigs.first())
    }

    pub fn resolve_inspected_card<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
    ) -> Option<&'a PixelCardAsset> {
        self.resolve_inspected_actor(bundle)
            .and_then(|actor| bundle.rigs.iter().find(|rig| rig.id == actor.rig_id))
            .and_then(|rig| {
                rig.bones.iter().find_map(|bone| match &bone.visual {
                    BoneVisual::PixelCard { card_id, .. } => {
                        bundle.cards.iter().find(|card| card.id == *card_id)
                    }
                    _ => None,
                })
            })
            .or_else(|| bundle.cards.first())
    }

    pub fn resolve_inspected_surfel<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
    ) -> Option<&'a SurfelAsset> {
        self.resolve_inspected_actor(bundle)
            .and_then(|actor| {
                bundle
                    .surfel_bindings
                    .iter()
                    .find(|binding| binding.rig_id == actor.rig_id)
            })
            .and_then(|binding| bundle.surfels.iter().find(|s| s.id == binding.surfel_id))
            .or_else(|| bundle.surfels.first())
    }

    fn refresh_inspection(&mut self) {
        self.particle_cache.clear();
        self.card_accessor = Mutex::new(None);
        self.frame_deltas.clear();
        let Some(sim) = &self.sim else { return };
        let Some(card) = self.resolve_inspected_card(&sim.bundle) else {
            return;
        };
        let mut accessor = IndexedDeltaAccessor::new(card);
        let mut indexed = accessor.as_mut().map(|state| state.frames(card));
        let count = if indexed.is_some() {
            card.frame_count()
        } else {
            card.rgba_frames.len()
        };
        let mut deltas = vec![0; count];
        let mut compare = |prev: usize, current: usize| {
            if prev >= count || current >= count {
                return;
            }
            let (a, b) = if let Some(frames) = &mut indexed {
                let Some(pair) = frames.decode_rgba_pair(prev, current) else {
                    return;
                };
                pair
            } else {
                (
                    card.rgba_frames[prev].as_slice(),
                    card.rgba_frames[current].as_slice(),
                )
            };
            deltas[current] = count_frame_pixel_delta(a, b);
        };
        if let Some(rig) = self.resolve_inspected_rig(&sim.bundle) {
            // Each clip defines its own sequence of predecessors, including repeats and jumps.
            for track in rig.clips.iter().filter_map(|clip| clip.tracks.first()) {
                for pair in track.keyframes.windows(2) {
                    compare(pair[0].frame_index as usize, pair[1].frame_index as usize);
                }
            }
        } else {
            for i in 1..count {
                compare(i - 1, i);
            }
        }
        self.frame_deltas = deltas;
        self.card_accessor = Mutex::new(accessor);
    }

    fn with_inspected_frame<T>(
        &self,
        card: &PixelCardAsset,
        index: usize,
        read: impl FnOnce(&[u8]) -> T,
    ) -> Option<T> {
        if !card.is_indexed_palette() {
            return Some(read(card.rgba_frames.get(index)?));
        }
        let mut state = self.card_accessor.lock().ok()?;
        let mut frames = state.as_mut()?.frames(card);
        Some(read(frames.decode_rgba(index)?))
    }

    fn upload_bundle(&mut self, bundle: &VoxletWorldBundle) -> Result<(), GpuError> {
        if let Some(gpu) = &mut self.gpu {
            gpu.renderer.try_upload_bundle(bundle)?;
            gpu.renderer.cancel_cross_form_morph();
        }
        Ok(())
    }

    // The previous simulation remains available for a fallback morph. No inspection state
    // or scene metadata changes until the renderer accepts the complete replacement.
    fn replace_bundle(
        &mut self,
        bytes: &[u8],
        upload: impl FnOnce(&mut Self, &VoxletWorldBundle) -> Result<(), GpuError>,
    ) -> Result<Option<VoxletSimulation>, String> {
        let bundle =
            VoxletWorldBundle::decode_vxc(bytes, &self.limits).map_err(|e| e.to_string())?;
        upload(self, &bundle).map_err(|e| e.to_string())?;
        self.last_bundle_bytes = bytes.len();
        if self
            .inspect_actor_id
            .as_deref()
            .is_some_and(|id| !bundle.actors.iter().any(|a| a.id == id))
        {
            self.inspect_actor_id = None;
        }
        let previous = self.sim.replace(VoxletSimulation::new(bundle));
        self.refresh_inspection();
        Ok(previous)
    }

    pub fn load_vxc_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.replace_bundle(bytes, Self::upload_bundle)?;
        if let Some(sim) = &mut self.sim {
            for packet in self.pending_packets.drain(..) {
                sim.apply_packet(packet);
            }
        }
        Ok(())
    }

    pub fn set_pixel_upscale(&mut self, upscale: u32) {
        let clamped = upscale.clamp(1, 8);
        self.pixel_upscale = clamped;
        if let Some(gpu) = &mut self.gpu {
            gpu.renderer.set_pixel_upscale(clamped);
        }
        if let Some(sim) = &mut self.sim {
            sim.apply_packet(HostPacket::SetPixelUpscale { upscale: clamped });
        }
    }

    /// Loads a new `.vxc` bundle while smoothly morphing all world-space points
    /// (2D↔2D, 3D↔3D, or 2D↔3D) from the previous scene into the new one.
    pub fn morph_to_vxc_bytes(
        &mut self,
        bytes: &[u8],
        duration_ms: f32,
        style: u8,
    ) -> Result<(), String> {
        let mut source = None;
        let previous = self.replace_bundle(bytes, |rt, bundle| {
            if let (Some(gpu), Some(sim)) = (&rt.gpu, &mut rt.sim) {
                let snap = sim.evaluate_snapshot();
                let endpoint = if bundle.surfels.is_empty() {
                    None
                } else {
                    gpu.renderer
                        .capture_primary_surfel_endpoint(&sim.bundle, &snap)
                };
                source = Some((snap, endpoint));
            }
            rt.upload_bundle(bundle)
        })?;
        let Some(prev) = previous else { return Ok(()) };

        if let Some(new_sim) = &mut self.sim {
            new_sim.curve_p1 = prev.curve_p1;
            new_sim.curve_p2 = prev.curve_p2;
            new_sim.transition_duration_ms = prev.transition_duration_ms;
            new_sim.subframe_smooth = prev.subframe_smooth;
            new_sim.clip_morph = prev.clip_morph;
            new_sim.morph_arc_strength = prev.morph_arc_strength;
            new_sim.pixel_upscale_override = prev.pixel_upscale_override;
            new_sim.secondary_motion_enabled = prev.secondary_motion_enabled;
            new_sim.secondary_motion = prev.secondary_motion;

            let target_preset_id = new_sim.bundle.camera_presets.first().map(|p| p.id.clone());
            new_sim.camera = prev.camera;
            if let Some(preset_id) = target_preset_id {
                new_sim.apply_packet(HostPacket::SelectPreset { id: preset_id });
            }

            let dur = duration_ms.clamp(80.0, 4000.0);
            let dst_snap = new_sim.evaluate_snapshot();
            if let (Some(gpu), Some((src_snap, endpoint))) = (&mut self.gpu, source) {
                let started = endpoint.is_some_and(|src| {
                    gpu.renderer.begin_surfel_cross_form_morph(
                        src,
                        &new_sim.bundle,
                        &dst_snap,
                        dur,
                        style,
                    )
                });
                // Extended joints or absent bindings can still rule out the dedicated path.
                if !started {
                    let points = extract_snapshot_morph_points(&prev.bundle, &src_snap, 24_000);
                    if !points.is_empty() {
                        gpu.renderer.begin_cross_form_morph(
                            &points,
                            &new_sim.bundle,
                            &dst_snap,
                            dur,
                            style,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    pub fn inspection_meta_json(&self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".to_string();
        };
        let bundle = &sim.bundle;
        let actor_id = self
            .resolve_inspected_actor(bundle)
            .map(|a| a.id.as_str())
            .unwrap_or("");
        let (card_w, card_h, total_frames, card_codec, card_palette_colors) = self
            .resolve_inspected_card(bundle)
            .map(|c| {
                (
                    c.width as u32,
                    c.height as u32,
                    c.frame_count() as u32,
                    c.codec_name(),
                    c.card_palette.len(),
                )
            })
            .unwrap_or((0, 0, 0, "none", 0));
        let clips: Vec<Value> = self
            .resolve_inspected_rig(bundle)
            .map(serialize_rig_clips)
            .unwrap_or_default();
        let actors: Vec<Value> = bundle
            .actors
            .iter()
            .map(|actor| {
                let actor_clips: Vec<Value> = bundle
                    .rigs
                    .iter()
                    .find(|rig| rig.id == actor.rig_id)
                    .map(serialize_rig_clips)
                    .unwrap_or_default();
                json!({
                    "id": actor.id,
                    "rigId": actor.rig_id,
                    "roleTag": actor.role_tag,
                    "clipCount": actor_clips.len(),
                    "clips": actor_clips,
                })
            })
            .collect();
        let sockets: Vec<Value> = sim
            .actor_sockets(actor_id)
            .into_iter()
            .map(|s| {
                let options: Vec<Value> = s
                    .options
                    .into_iter()
                    .map(|(id, label)| json!({ "id": id, "label": label }))
                    .collect();
                json!({
                    "id": s.id,
                    "label": s.label,
                    "boneId": s.bone_id,
                    "category": s.category,
                    "activePartId": s.active_part_id,
                    "options": options,
                })
            })
            .collect();
        let total_scene_frames: u32 = bundle.cards.iter().map(|c| c.frame_count() as u32).sum();
        let surfel_points: usize = bundle.surfels.iter().map(|s| s.point_count()).sum();
        let surfel_vram_bytes: usize = bundle.surfels.iter().map(|s| s.estimated_vram_bytes()).sum();
        let surfel_skinned = bundle.surfels.iter().any(|s| s.is_skinned());
        let surfel_outline = self
            .resolve_inspected_surfel(bundle)
            .map(|s| s.outline_enabled)
            .unwrap_or(false);

        json!({
            "bundleId": bundle.meta.id,
            "title": bundle.meta.title,
            "cardWidth": card_w,
            "cardHeight": card_h,
            "totalFrames": total_frames,
            "actorId": actor_id,
            "clips": clips,
            "frameDeltas": self.frame_deltas,
            "actors": actors,
            "sceneStats": {
                "chunks": bundle.chunks.len(),
                "bricks": bundle.bricks.len(),
                "cards": bundle.cards.len(),
                "surfels": bundle.surfels.len(),
                "surfelPoints": surfel_points,
                "surfelVramBytes": surfel_vram_bytes,
                "surfelSkinned": surfel_skinned,
                "surfelOutline": surfel_outline,
                "actors": bundle.actors.len(),
                "totalFrames": total_scene_frames,
                "bundleBytes": self.last_bundle_bytes,
            },
            "cardCodec": card_codec,
            "cardPaletteColors": card_palette_colors,
            "sockets": sockets,
        })
        .to_string()
    }

    pub fn frame_rgba_bytes(&self, frame_index: u32) -> Vec<u8> {
        let Some(sim) = &self.sim else {
            return Vec::new();
        };
        let Some(card) = self.resolve_inspected_card(&sim.bundle) else {
            return Vec::new();
        };
        self.with_inspected_frame(card, frame_index as usize, <[u8]>::to_vec)
            .unwrap_or_default()
    }

    pub fn frame_particles_json(&mut self, frame_index: u32) -> String {
        if let Some(cached) = self.particle_cache.get(&frame_index) {
            return cached.to_string();
        }
        let Some(sim) = &self.sim else {
            return "null".to_string();
        };
        let Some(card) = self.resolve_inspected_card(&sim.bundle) else {
            if let Some(surfel) = self.resolve_inspected_surfel(&sim.bundle) {
                let computed = compute_surfel_particles(surfel);
                self.particle_cache.insert(frame_index, computed.clone());
                return computed.to_string();
            }
            return "null".to_string();
        };
        let delta = self
            .frame_deltas
            .get(frame_index as usize)
            .copied()
            .unwrap_or(0);
        let computed = self
            .with_inspected_frame(card, frame_index as usize, |frame| {
                compute_frame_particles(card.width as usize, card.height as usize, frame, delta)
            })
            .unwrap_or(Value::Null);
        if computed.is_object() {
            self.particle_cache.insert(frame_index, computed.clone());
        }
        computed.to_string()
    }

    pub fn set_actor_inspection_target(&mut self, actor_id: &str) {
        let trimmed = actor_id.trim();
        self.inspect_actor_id = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.refresh_inspection();
    }

    pub fn pick_actor_at_ndc(&self, ndc_x: f32, ndc_y: f32, aspect: f32) -> Option<String> {
        let sim = self.sim.as_ref()?;
        sim.pick_actor_at_ndc(ndc_x, ndc_y, aspect)
    }

    pub fn speech_bubbles_json(&self) -> String {
        let Some(sim) = &self.sim else {
            return "[]".to_string();
        };
        let aspect = self
            .gpu
            .as_ref()
            .map(|g| g.config.width.max(1) as f32 / g.config.height.max(1) as f32)
            .unwrap_or(16.0 / 9.0);
        let parallax = sim.parallax_strength;
        let enriched: Vec<Value> = sim
            .active_speech_bubbles()
            .iter()
            .map(|b| {
                let uv = voxlet_gpu::project_world_to_screen_uv(
                    &sim.camera,
                    aspect,
                    parallax,
                    b.world_pos,
                );
                let has_non_ascii = !b.text.is_ascii();
                let mut obj = json!({
                    "actor_id": b.actor_id,
                    "text": b.text,
                    "emoji": b.emoji,
                    "remaining_ms": b.remaining_ms,
                    "world_pos": b.world_pos,
                    "has_non_ascii": has_non_ascii,
                });
                if let Some([sx, sy]) = uv {
                    obj["screen_x"] = json!(sx);
                    obj["screen_y"] = json!(sy);
                }
                obj
            })
            .collect();
        serde_json::to_string(&enriched).unwrap_or_else(|_| "[]".to_string())
    }

    pub fn playback_telemetry_json(&mut self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".to_string();
        };
        let pb = self
            .inspect_actor_id
            .as_deref()
            .and_then(|id| sim.actor_playback(id))
            .or_else(|| sim.primary_actor_playback());
        let Some(pb) = pb else {
            return "{}".to_string();
        };

        json!({
            "actorId": pb.actor_id,
            "clipId": pb.clip_id,
            "durationMs": pb.duration_ms,
            "progress": pb.progress,
            "clipClockMs": pb.clip_clock_ms,
            "localFrameIdx": pb.local_frame_idx,
            "frameCount": pb.frame_count,
            "globalFrameIdx": pb.global_frame_idx,
            "prevFrameIdx": pb.prev_frame_idx,
            "frameBlend": pb.frame_blend,
            "morphActive": pb.morph_active,
            "paused": pb.paused,
            "timeScale": pb.time_scale,
            "shatterAmount": pb.shatter_amount,
            "shatterMode": pb.shatter_mode,
            "particles": null,
        })
        .to_string()
    }

    pub fn receive_packet(&mut self, json_packet: &str) -> Result<(), String> {
        if let Some(media) = &mut self.media {
            match serde_json::from_str(json_packet) {
                Ok(packet) => return media.apply_packet(packet).map_err(String::from),
                Err(e) if self.sim.is_none() => return Err(e.to_string()),
                Err(_) => {} // A world can coexist with an independent media timeline.
            }
        }
        let Some(sim) = &mut self.sim else {
            let packet =
                serde_json::from_str::<HostPacket>(json_packet).map_err(|e| e.to_string())?;
            if self.pending_packets.len() >= 64 {
                self.pending_packets.remove(0);
            }
            self.pending_packets.push(packet);
            return Ok(());
        };
        sim.receive_packet_json(json_packet)
    }

    pub fn attach_surface(
        &mut self,
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| "no compatible GPU adapter for surface".to_string())?;

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("voxlet-embedded-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
            },
            None,
        ))
        .map_err(|e| e.to_string())?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        let alpha_mode = caps
            .alpha_modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::CompositeAlphaMode::PreMultiplied)
            .or_else(|| caps.alpha_modes.first().copied())
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(16),
            height: height.max(16),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let mut renderer =
            VoxletGpuRenderer::with_device(device, queue, format, self.pixel_upscale);
        if let Some(sim) = &self.sim {
            renderer
                .try_upload_bundle(&sim.bundle)
                .map_err(|e| e.to_string())?;
        }

        self.gpu = Some(EmbeddedSurfaceState {
            instance,
            surface,
            config,
            renderer,
        });
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(gpu) = &mut self.gpu {
            let w = width.max(16);
            let h = height.max(16);
            if gpu.config.width != w || gpu.config.height != h {
                gpu.config.width = w;
                gpu.config.height = h;
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
            }
        }
    }

    pub fn step_and_render(&mut self, dt_ms: f32) -> Result<(), String> {
        let Some(sim) = &mut self.sim else {
            return Ok(());
        };
        let snap = sim.step(dt_ms);
        let Some(gpu) = &mut self.gpu else {
            return Ok(());
        };
        if !sim.paused && dt_ms > 0.0 {
            gpu.renderer.advance_cross_form_morph(
                dt_ms,
                sim.curve_p1,
                sim.curve_p2,
                sim.morph_arc_strength,
            );
        }
        gpu.render_snapshot(&sim.bundle, &snap)
    }

    pub fn step_deterministic(&mut self, dt_ms: f32) -> Result<String, String> {
        let Some(sim) = &mut self.sim else {
            return Ok("[]".to_string());
        };
        let snapshot = if dt_ms > 0.0 {
            let was_paused = sim.paused;
            sim.paused = false;
            let snap = sim.step(dt_ms);
            sim.paused = was_paused;
            snap
        } else {
            sim.evaluate_snapshot()
        };
        if let Some(gpu) = &mut self.gpu {
            if dt_ms > 0.0 {
                gpu.renderer.advance_cross_form_morph(
                    dt_ms,
                    sim.curve_p1,
                    sim.curve_p2,
                    sim.morph_arc_strength,
                );
            }
            gpu.render_snapshot(&sim.bundle, &snapshot)?;
        }
        Ok(self.drain_events_json().unwrap_or_else(|| "[]".to_string()))
    }

    pub fn drain_events_json(&mut self) -> Option<String> {
        let sim = self.sim.as_mut()?;
        let events = sim.drain_events();
        if events.is_empty() {
            None
        } else {
            serde_json::to_string(&events).ok()
        }
    }
}

#[cfg(test)]
mod tests;
