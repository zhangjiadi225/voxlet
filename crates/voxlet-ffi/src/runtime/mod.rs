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
        serde_json::to_string(sim.active_speech_bubbles()).unwrap_or_else(|_| "[]".to_string())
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
            return Err("no bundle loaded".into());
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
mod tests {
    use super::*;
    use voxlet_format::{
        ActorBehavior, BoneKeyframe, BoneTrack, BundleMetadata, CameraPreset, CardFacing,
        EnvironmentSpec, LoopMode, MaterialPalette, MotionClip3D, RigBoneSpec, SurfaceMode,
    };

    fn solid_rgba_frame(width: usize, height: usize, rgba: [u8; 4]) -> Vec<u8> {
        let mut buf = Vec::with_capacity(width * height * 4);
        for _ in 0..(width * height) {
            buf.extend_from_slice(&rgba);
        }
        buf
    }

    fn build_two_actor_bundle() -> VoxletWorldBundle {
        let red_frame0 = solid_rgba_frame(2, 2, [255, 0, 0, 255]);
        let mut red_frame1 = red_frame0.clone();
        red_frame1[0..4].copy_from_slice(&[0, 0, 255, 255]); // 1 pixel changed

        let green_frame0 = solid_rgba_frame(4, 3, [0, 255, 0, 255]);
        let mut green_frame1 = green_frame0.clone();
        for p in 0..4 {
            green_frame1[p * 4..(p + 1) * 4].copy_from_slice(&[255, 255, 0, 255]); // 4 pixels changed
        }
        let green_frame2 = solid_rgba_frame(4, 3, [0, 0, 0, 0]); // all 12 pixels cleared

        let card_a = PixelCardAsset {
            id: "card_a".into(),
            width: 2,
            height: 2,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: vec![],
            rgba_frames: vec![red_frame0, red_frame1],
            card_palette: vec![],
            indexed_delta_frames: vec![],
        };
        let card_b = PixelCardAsset {
            id: "card_b".into(),
            width: 4,
            height: 3,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: vec![],
            rgba_frames: vec![green_frame0, green_frame1, green_frame2],
            card_palette: vec![],
            indexed_delta_frames: vec![],
        };

        let rig_a = RigTemplate {
            id: "rig_a".into(),
            bones: vec![RigBoneSpec {
                id: "body_a".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::PixelCard {
                    card_id: "card_a".into(),
                    size_voxels: [10.0, 10.0],
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle_a".into(),
                duration_ms: 800,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "body_a".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            frame_index: 0,
                            ..Default::default()
                        },
                        BoneKeyframe {
                            t: 0.5,
                            frame_index: 1,
                            ..Default::default()
                        },
                    ],
                }],
            }],
            walk_reference_speed: 10.0,
            sockets: vec![],
        };

        let rig_b = RigTemplate {
            id: "rig_b".into(),
            bones: vec![RigBoneSpec {
                id: "body_b".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::PixelCard {
                    card_id: "card_b".into(),
                    size_voxels: [16.0, 12.0],
                },
            }],
            clips: vec![
                MotionClip3D {
                    id: "dance_b".into(),
                    duration_ms: 1200,
                    mode: LoopMode::Loop,
                    art_tick_hz: 0,
                    tracks: vec![BoneTrack {
                        bone_id: "body_b".into(),
                        keyframes: vec![
                            BoneKeyframe {
                                t: 0.0,
                                frame_index: 0,
                                ..Default::default()
                            },
                            BoneKeyframe {
                                t: 0.33,
                                frame_index: 1,
                                ..Default::default()
                            },
                            BoneKeyframe {
                                t: 0.66,
                                frame_index: 2,
                                ..Default::default()
                            },
                        ],
                    }],
                },
                MotionClip3D {
                    id: "wave_b".into(),
                    duration_ms: 600,
                    mode: LoopMode::Loop,
                    art_tick_hz: 0,
                    tracks: vec![BoneTrack {
                        bone_id: "body_b".into(),
                        keyframes: vec![
                            BoneKeyframe {
                                t: 0.0,
                                frame_index: 1,
                                ..Default::default()
                            },
                            BoneKeyframe {
                                t: 0.5,
                                frame_index: 2,
                                ..Default::default()
                            },
                        ],
                    }],
                },
            ],
            walk_reference_speed: 10.0,
            sockets: vec![],
        };

        VoxletWorldBundle {
            meta: BundleMetadata {
                id: "two-actor-test".into(),
                title: "Two Actor Inspection Test".into(),
                author: "Voxlet".into(),
                description: "Synthetic multi-actor test bundle".into(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: vec![],
            bricks: vec![],
            cards: vec![card_a, card_b],
            placed_cards: vec![],
            rigs: vec![rig_a, rig_b],
            surfels: vec![],
            surfel_bindings: vec![],
            splines: vec![],
            actors: vec![
                SceneActorSpec {
                    id: "actor_a".into(),
                    role_tag: "lead".into(),
                    rig_id: "rig_a".into(),
                    initial_position: [-12.0, 0.0, 0.0],
                    initial_yaw: 0.0,
                    scale: 1.0,
                    surface_mode: SurfaceMode::Ground,
                    outline_group: 1,
                    palette_remap: vec![],
                    visual_overrides: vec![],
                    behavior: ActorBehavior::Stationary {
                        clip_id: "idle_a".into(),
                        phase_offset_ms: 0,
                    },
                },
                SceneActorSpec {
                    id: "actor_b".into(),
                    role_tag: "companion".into(),
                    rig_id: "rig_b".into(),
                    initial_position: [12.0, 0.0, 0.0],
                    initial_yaw: 0.0,
                    scale: 1.0,
                    surface_mode: SurfaceMode::Ground,
                    outline_group: 2,
                    palette_remap: vec![],
                    visual_overrides: vec![],
                    behavior: ActorBehavior::Stationary {
                        clip_id: "dance_b".into(),
                        phase_offset_ms: 0,
                    },
                },
            ],
            director_cues: vec![],
            camera_presets: vec![CameraPreset::default()],
            scroll_tour: vec![],
        }
    }

    #[test]
    fn switching_inspection_target_updates_meta_frames_particles_and_telemetry() {
        let bytes = build_two_actor_bundle()
            .encode_vxc()
            .expect("encode synthetic 2-actor bundle");
        let mut rt = VoxletEngineRuntime::new(64, 1);
        rt.load_vxc_bytes(&bytes).expect("load bundle");

        // Initial inspection targets actor_a (primary actor)
        let meta_a: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
        assert_eq!(meta_a["actorId"], "actor_a");
        assert_eq!(meta_a["cardWidth"], 2);
        assert_eq!(meta_a["cardHeight"], 2);
        assert_eq!(meta_a["totalFrames"], 2);
        assert_eq!(meta_a["clips"].as_array().unwrap().len(), 1);
        assert_eq!(meta_a["clips"][0]["id"], "idle_a");
        assert_eq!(meta_a["frameDeltas"], json!([0, 1]));
        assert_eq!(meta_a["actors"].as_array().unwrap().len(), 2);
        assert_eq!(meta_a["sceneStats"]["actors"], 2);
        assert_eq!(meta_a["sceneStats"]["cards"], 2);
        assert_eq!(meta_a["sceneStats"]["totalFrames"], 5);

        let rgba_a0 = rt.frame_rgba_bytes(0);
        assert_eq!(rgba_a0.len(), 2 * 2 * 4);
        assert_eq!(&rgba_a0[0..4], &[255, 0, 0, 255]);

        let particles_a0: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
        assert_eq!(particles_a0["width"], 2);
        assert_eq!(particles_a0["height"], 2);
        assert_eq!(particles_a0["activeCount"], 4);
        assert_eq!(particles_a0["dominantColors"][0]["hex"], "#ff0000");

        let telem_a: Value = serde_json::from_str(&rt.playback_telemetry_json()).unwrap();
        assert_eq!(telem_a["actorId"], "actor_a");
        assert_eq!(telem_a["clipId"], "idle_a");

        // Switch target to actor_b
        rt.set_actor_inspection_target("actor_b");

        let meta_b: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
        assert_eq!(meta_b["actorId"], "actor_b");
        assert_eq!(meta_b["cardWidth"], 4);
        assert_eq!(meta_b["cardHeight"], 3);
        assert_eq!(meta_b["totalFrames"], 3);
        assert_eq!(meta_b["clips"].as_array().unwrap().len(), 2);
        assert_eq!(meta_b["clips"][0]["id"], "dance_b");
        assert_eq!(meta_b["clips"][1]["id"], "wave_b");
        assert_eq!(meta_b["frameDeltas"], json!([0, 4, 12]));
        assert_eq!(meta_b["actors"].as_array().unwrap().len(), 2);
        assert_eq!(meta_b["sceneStats"]["totalFrames"], 5);

        let rgba_b0 = rt.frame_rgba_bytes(0);
        assert_eq!(rgba_b0.len(), 4 * 3 * 4);
        assert_eq!(&rgba_b0[0..4], &[0, 255, 0, 255]);

        // Particle cache must have been invalidated when switching actors
        let particles_b0: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
        assert_eq!(particles_b0["width"], 4);
        assert_eq!(particles_b0["height"], 3);
        assert_eq!(particles_b0["activeCount"], 12);
        assert_eq!(particles_b0["dominantColors"][0]["hex"], "#00ff00");

        let particles_b1: Value = serde_json::from_str(&rt.frame_particles_json(1)).unwrap();
        assert_eq!(particles_b1["deltaFromPrev"], 4);

        let telem_b: Value = serde_json::from_str(&rt.playback_telemetry_json()).unwrap();
        assert_eq!(telem_b["actorId"], "actor_b");
        assert_eq!(telem_b["clipId"], "dance_b");

        // Resetting target back to empty restores primary actor_a cleanly
        rt.set_actor_inspection_target("");
        let meta_reset: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
        assert_eq!(meta_reset["actorId"], "actor_a");
        assert_eq!(meta_reset["cardWidth"], 2);
        assert_eq!(meta_reset["frameDeltas"], json!([0, 1]));
        assert_eq!(rt.frame_rgba_bytes(0).len(), 2 * 2 * 4);
    }

    #[test]
    fn step_deterministic_advances_exact_dt_while_paused_without_overdraining_speech_bubbles() {
        let bytes = build_two_actor_bundle()
            .encode_vxc()
            .expect("encode synthetic bundle");
        let mut rt = VoxletEngineRuntime::new(64, 1);
        rt.load_vxc_bytes(&bytes).expect("load bundle");

        rt.receive_packet(r#"{"cmd":"setPaused","paused":true}"#)
            .expect("pause sim");
        rt.receive_packet(
            r#"{"cmd":"setSpeechBubble","actor_id":"actor_a","text":"Hello deterministic!","emoji":"✨","duration_ms":1000}"#,
        )
        .expect("set speech bubble");

        // Frame 0 (dt_ms = 0.0): evaluates snapshot without advancing time or draining speech bubbles
        let ev0_json = rt
            .step_deterministic(0.0)
            .expect("deterministic evaluate at t=0");
        let ev0: Value = serde_json::from_str(&ev0_json).expect("valid events JSON");
        assert!(ev0.is_array());
        {
            let sim = rt.sim.as_ref().unwrap();
            assert!(sim.paused, "paused state must be preserved");
            assert_eq!(sim.time_ms, 0);
            assert_eq!(sim.active_speech_bubbles().len(), 1);
            assert_eq!(sim.active_speech_bubbles()[0].remaining_ms, 1000);
        }

        // Fixed integer steps (25ms each): exact advancement while paused, never over-draining bubbles
        let mut prev_rem = 1000u32;
        for step_idx in 1..=3u64 {
            let ev_json = rt
                .step_deterministic(25.0)
                .expect("deterministic step 25ms");
            assert_eq!(ev_json, "[]");
            let sim = rt.sim.as_ref().unwrap();
            assert!(sim.paused, "paused state must remain true after step");
            assert_eq!(sim.time_ms, step_idx * 25);
            let bubbles = sim.active_speech_bubbles();
            assert_eq!(bubbles.len(), 1);
            let drained = prev_rem - bubbles[0].remaining_ms;
            assert!(
                drained <= 25,
                "speech bubble drained by {drained}ms > dt_ms (25ms)"
            );
            assert_eq!(drained, 25);
            prev_rem = bubbles[0].remaining_ms;
        }

        // 30fps step (33.333ms): advances time while paused and drains by at most dt_ms
        let dt_30fps = 1000.0_f32 / 30.0;
        let prev_time = rt.sim.as_ref().unwrap().time_ms;
        rt.step_deterministic(dt_30fps)
            .expect("deterministic step 30fps");
        let sim = rt.sim.as_ref().unwrap();
        assert!(sim.paused);
        assert_eq!(sim.time_ms - prev_time, dt_30fps.round() as u64);
        let drained = prev_rem - sim.active_speech_bubbles()[0].remaining_ms;
        assert!(
            (drained as f32) <= dt_30fps,
            "speech bubble drained by {drained}ms > dt_ms ({dt_30fps}ms)"
        );
    }

    #[test]
    fn indexed_inspection_preserves_clip_order_alpha_and_rgb_thresholds() {
        #[cfg(not(target_arch = "wasm32"))]
        {
            fn require_send_sync<T: Send + Sync>() {}
            require_send_sync::<VoxletEngineRuntime>();
        }
        let mut bundle = build_two_actor_bundle();
        let card = &mut bundle.cards[0];
        card.rgba_frames.clear();
        card.card_palette = vec![
            [0; 4],
            [100, 10, 10, 128],
            [136, 10, 10, 255],
            [137, 10, 10, 255],
            [100, 10, 10, 127],
        ];
        card.indexed_delta_frames = vec![vec![0; 4]; 50];
        card.indexed_delta_frames[0] = vec![1, 1, 4, 1];
        card.indexed_delta_frames[24] = vec![1 ^ 2, 1 ^ 3, 4, 1 ^ 4];
        let expected = card.decode_all_true_color_frames_rgba();
        // Compare 0 -> 24 -> 1, then overwrite the last delta with a repeated frame.
        bundle.rigs[0].clips[0].tracks[0].keyframes = [0, 24, 1, 49, 49, 999]
            .into_iter()
            .enumerate()
            .map(|(i, frame_index)| BoneKeyframe {
                t: i as f32 / 5.0,
                frame_index,
                ..Default::default()
            })
            .collect();
        bundle.cards[1].encode_indexed_delta(255);
        let mut rt = VoxletEngineRuntime::new(64, 1);
        rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
        let mut deltas = vec![0; 50];
        // RGB changes of 36 and hidden RGB changes are ignored. 37 and crossing alpha 128 count.
        deltas[24] = 2;
        deltas[1] = 2;
        assert_eq!(rt.frame_deltas, deltas);
        for i in [49, 1, 24, 0, 23, 25] {
            assert_eq!(rt.frame_rgba_bytes(i), expected[i as usize]);
        }
        assert!(rt.frame_rgba_bytes(50).is_empty());
        assert_eq!(rt.frame_particles_json(50), "null");
        let particles: Value = serde_json::from_str(&rt.frame_particles_json(24)).unwrap();
        assert_eq!(particles["deltaFromPrev"], 2);
        assert_eq!(particles["activeCount"], 2);
        rt.set_actor_inspection_target("actor_b");
        assert_eq!(rt.frame_deltas, [0, 4, 12]);
        assert_eq!(rt.frame_particles_json(24), "null");
        rt.set_actor_inspection_target("actor_a");
        assert_eq!(rt.frame_deltas, deltas);
        assert_eq!(rt.frame_rgba_bytes(24), expected[24]);

        bundle.rigs.clear();
        bundle.actors.clear();
        rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
        deltas[1] = 0;
        assert_eq!(rt.frame_deltas, deltas);
    }

    #[test]
    fn rejected_upload_keeps_actor_selection_and_cached_frames_without_a_surface() {
        let mut rt = VoxletEngineRuntime::new(64, 1);
        let mut bundle = build_two_actor_bundle();
        bundle.cards[1].encode_indexed_delta(255);
        rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
        rt.set_actor_inspection_target("actor_b");
        let meta = rt.inspection_meta_json();
        let rgba = rt.frame_rgba_bytes(1);
        let particles = rt.frame_particles_json(1);
        bundle.meta.id = "rejected".into();
        bundle.actors.truncate(1);
        let result = rt.replace_bundle(&bundle.encode_vxc().unwrap(), |_, _| {
            Err(GpuError::PoolTooLarge {
                bytes: 8192,
                limit: 4096,
            })
        });
        assert!(result.is_err_and(|err| err.contains("8192")));
        assert_eq!(rt.inspection_meta_json(), meta);
        assert_eq!(rt.frame_rgba_bytes(1), rgba);
        assert_eq!(rt.frame_particles_json(1), particles);
    }

    #[test]
    fn oversized_gpu_upload_retains_loaded_scene_and_inspection() {
        let mut renderer = match VoxletGpuRenderer::new_headless(1) {
            Ok(renderer) => renderer,
            Err(GpuError::NoAdapter) => {
                eprintln!("skipping headless GPU test: no compatible wgpu adapter available");
                return;
            }
            Err(err) => panic!("headless renderer failed: {err}"),
        };
        let mut rt = VoxletEngineRuntime::new(64, 1);
        let mut bundle = build_two_actor_bundle();
        bundle.cards[1].encode_indexed_delta(255);
        // Use the same replacement path with a headless renderer in place of a window surface.
        rt.replace_bundle(&bundle.encode_vxc().unwrap(), |_, b| {
            renderer.try_upload_bundle(b)
        })
        .unwrap();
        rt.set_actor_inspection_target("actor_b");
        let meta = rt.inspection_meta_json();
        let rgba = rt.frame_rgba_bytes(1);
        let particles = rt.frame_particles_json(1);
        let sim = rt.sim.as_mut().unwrap();
        let snapshot = sim.evaluate_snapshot();
        let (before, _) = renderer
            .render_rgba8_frame(&sim.bundle, &snapshot, 128, 96)
            .unwrap();

        bundle.meta.id = "too-large".into();
        bundle.actors.truncate(1);
        // Even a short encoded frame must be padded to its declared dimensions.
        bundle.cards[0].width = u16::MAX;
        bundle.cards[0].height = u16::MAX;
        let result = rt.replace_bundle(&bundle.encode_vxc().unwrap(), |_, b| {
            renderer.try_upload_bundle(b)
        });
        assert!(result.is_err_and(|err| err.contains("exceeding the device limit")));
        assert_eq!(rt.inspection_meta_json(), meta);
        assert_eq!(rt.frame_rgba_bytes(1), rgba);
        assert_eq!(rt.frame_particles_json(1), particles);
        let scene = &rt.sim.as_ref().unwrap().bundle;
        let (after, _) = renderer
            .render_rgba8_frame(scene, &snapshot, 128, 96)
            .unwrap();
        assert_eq!(after, before);
    }

    #[test]
    fn indexed_delta_card_inspection_and_socket_metadata_serialize_cleanly() {
        use voxlet_format::{RigSocketSpec, SocketPartOption, VoxelBrickAsset, VoxelBrickFrame};

        let frame0 = solid_rgba_frame(2, 2, [220, 40, 60, 255]);
        let mut frame1 = frame0.clone();
        frame1[0..4].copy_from_slice(&[20, 180, 240, 255]); // 1 pixel changed
        frame1[4..8].copy_from_slice(&[0, 0, 0, 0]); // 1 pixel cleared

        let mut indexed_card = PixelCardAsset {
            id: "indexed_hero".into(),
            width: 2,
            height: 2,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: vec![],
            rgba_frames: vec![frame0.clone(), frame1.clone()],
            card_palette: vec![],
            indexed_delta_frames: vec![],
        };
        indexed_card.encode_indexed_delta(255);
        assert!(indexed_card.is_indexed_palette());
        assert!(indexed_card.rgba_frames.is_empty());

        let hat_brick = VoxelBrickAsset {
            id: "wizard_hat".into(),
            dims: [2, 2, 2],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "default".into(),
                voxels: vec![1u8; 8],
                sparse_surface: None,
            }],
        };

        let rig = RigTemplate {
            id: "hero_rig".into(),
            bones: vec![RigBoneSpec {
                id: "body".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::PixelCard {
                    card_id: "indexed_hero".into(),
                    size_voxels: [10.0, 10.0],
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 400,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "body".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            frame_index: 0,
                            ..Default::default()
                        },
                        BoneKeyframe {
                            t: 0.5,
                            frame_index: 1,
                            ..Default::default()
                        },
                    ],
                }],
            }],
            walk_reference_speed: 10.0,
            sockets: vec![RigSocketSpec {
                id: "head_top".into(),
                label: "Headgear".into(),
                bone_id: "body".into(),
                category: "hat".into(),
                local_offset: [0.0, 0.0, 8.0],
                local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                local_scale: [1.0, 1.0, 1.0],
                default_part_id: Some("wizard".into()),
                allowed_parts: vec![SocketPartOption {
                    id: "wizard".into(),
                    label: "Wizard Hat".into(),
                    visual: BoneVisual::Brick {
                        brick_id: "wizard_hat".into(),
                        default_frame: 0,
                    },
                }],
            }],
        };

        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "indexed-socket-test".into(),
                title: "Indexed & Socket Test".into(),
                author: "Voxlet".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: vec![],
            bricks: vec![hat_brick],
            cards: vec![indexed_card],
            placed_cards: vec![],
            rigs: vec![rig],
            surfels: vec![],
            surfel_bindings: vec![],
            splines: vec![],
            actors: vec![SceneActorSpec {
                id: "hero_0".into(),
                role_tag: "lead".into(),
                rig_id: "hero_rig".into(),
                initial_position: [0.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 1,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: vec![],
            camera_presets: vec![CameraPreset::default()],
            scroll_tour: vec![],
        };

        let bytes = bundle.encode_vxc().expect("encode indexed+socket bundle");
        let mut rt = VoxletEngineRuntime::new(64, 1);
        rt.load_vxc_bytes(&bytes).expect("load indexed+socket bundle");

        assert!(rt.card_accessor.lock().unwrap().is_some());

        let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
        assert_eq!(meta["cardCodec"], "indexed-delta-256");
        assert_eq!(meta["cardPaletteColors"], 3); // slot 0 transparent + 2 opaque colors
        assert_eq!(meta["totalFrames"], 2);
        assert_eq!(meta["frameDeltas"], json!([0, 2]));
        assert_eq!(
            meta["sockets"],
            json!([{
                "id": "head_top",
                "label": "Headgear",
                "boneId": "body",
                "category": "hat",
                "activePartId": "wizard",
                "options": [{ "id": "wizard", "label": "Wizard Hat" }]
            }])
        );

        // On-demand RGBA inspection matches original lossless frames
        assert_eq!(rt.frame_rgba_bytes(0), frame0);
        assert_eq!(rt.frame_rgba_bytes(1), frame1);

        let p0: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
        assert_eq!(p0["activeCount"], 4);
        assert_eq!(p0["dominantColors"][0]["hex"], "#dc283c");

        let p1: Value = serde_json::from_str(&rt.frame_particles_json(1)).unwrap();
        assert_eq!(p1["activeCount"], 3);
        assert_eq!(p1["deltaFromPrev"], 2);

        // Detaching socket part updates sockets metadata live
        rt.receive_packet(
            r#"{"cmd":"setSocketPart","actor_id":"hero_0","socket_id":"head_top","part_id":null}"#,
        )
        .expect("detach socket part");
        let meta_after: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
        assert_eq!(meta_after["sockets"][0]["activePartId"], Value::Null);
    }

    #[test]
    fn surfel_bundle_inspection_particles_and_style_packet_work() {
        use voxlet_format::{SurfelAsset, SurfelLodLevel, SurfelRigBinding, UnpackedSurfel};

        let bounds_min = [-2.0, -2.0, 0.0];
        let bounds_max = [2.0, 2.0, 4.0];
        let radius_scale = 1.0;
        let pts = vec![
            SurfelAsset::pack_point(
                bounds_min,
                bounds_max,
                radius_scale,
                &UnpackedSurfel {
                    pos: [0.0, 0.0, 1.0],
                    radius: 0.4,
                    rgb: [40, 180, 240],
                    metallic: 0.2,
                    normal: [0.0, -1.0, 0.0],
                    roughness: 0.35,
                    emissive: 0.0,
                },
            ),
            SurfelAsset::pack_point(
                bounds_min,
                bounds_max,
                radius_scale,
                &UnpackedSurfel {
                    pos: [1.0, 0.0, 2.5],
                    radius: 0.4,
                    rgb: [40, 180, 240],
                    metallic: 0.2,
                    normal: [0.0, 0.0, 1.0],
                    roughness: 0.35,
                    emissive: 0.0,
                },
            ),
        ];
        let surfel = SurfelAsset {
            id: "hero_shell".into(),
            bounds_min,
            bounds_max,
            radius_scale,
            surface_area: 16.0,
            points: pts,
            skin: None,
            lod_levels: vec![SurfelLodLevel {
                count: 2,
                radius_multiplier: 1.0,
            }],
            outline_enabled: false,
            double_sided: false,
            unlit_shading: false,
        };
        let rig = RigTemplate {
            id: "hero_rig".into(),
            bones: vec![RigBoneSpec {
                id: "root".into(),
                parent_index: None,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Empty,
            }],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![],
            }],
            walk_reference_speed: 10.0,
            sockets: vec![],
        };
        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "surfel-rt-test".into(),
                title: "Surfel Runtime Test".into(),
                author: "Voxlet".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: vec![],
            bricks: vec![],
            cards: vec![],
            placed_cards: vec![],
            rigs: vec![rig],
            surfels: vec![surfel],
            surfel_bindings: vec![SurfelRigBinding {
                rig_id: "hero_rig".into(),
                surfel_id: "hero_shell".into(),
                root_bone_id: Some("root".into()),
                inverse_bind_matrices: vec![],
            }],
            splines: vec![],
            actors: vec![SceneActorSpec {
                id: "hero_0".into(),
                role_tag: "hero".into(),
                rig_id: "hero_rig".into(),
                initial_position: [0.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Free3D,
                outline_group: 1,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle".into(),
                    phase_offset_ms: 0,
                },
            }],
            director_cues: vec![],
            camera_presets: vec![CameraPreset::default()],
            scroll_tour: vec![],
        };

        let bytes = bundle.encode_vxc().expect("encode surfel v4 bundle");
        let mut rt = VoxletEngineRuntime::new(64, 1);
        rt.load_vxc_bytes(&bytes).expect("load surfel v4 bundle");

        let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
        assert_eq!(meta["sceneStats"]["surfels"], 1);
        assert_eq!(meta["sceneStats"]["surfelPoints"], 2);
        assert_eq!(meta["sceneStats"]["surfelVramBytes"], 32);
        assert_eq!(meta["sceneStats"]["surfelSkinned"], false);

        let particles: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
        assert_eq!(particles["kind"], "surfel");
        assert_eq!(particles["activeCount"], 2);
        assert_eq!(particles["dominantColors"][0]["hex"], "#28b4f0");

        rt.receive_packet(
            r#"{"cmd":"setSurfelStyle","outline":true,"lod_bias":1.25,"use_compute_skin":true}"#,
        )
        .expect("apply setSurfelStyle");
        let snap = rt.sim.as_mut().unwrap().evaluate_snapshot();
        assert_eq!(snap.surfel_instances.len(), 1);
        assert!(snap.surfel_instances[0].outline_enabled);
        assert!((snap.surfel_lod_bias - 1.25).abs() < 1e-4);
        assert!(snap.surfel_use_compute);

        // Verify morph_to_vxc_bytes preserves secondary_motion_enabled (both default false and opt-in true).
        assert!(!rt.sim.as_ref().unwrap().secondary_motion_enabled);
        rt.morph_to_vxc_bytes(&bytes, 400.0, 0)
            .expect("morph preserving default disabled secondary motion");
        assert!(!rt.sim.as_ref().unwrap().secondary_motion_enabled);

        rt.receive_packet(
            r#"{"cmd":"setSecondaryMotion","enabled":true,"breathing_amp":0.42,"sway_amp":0.05}"#,
        )
        .expect("enable secondary motion");
        rt.morph_to_vxc_bytes(&bytes, 400.0, 0)
            .expect("morph preserving enabled secondary motion");
        let morphed_sim = rt.sim.as_ref().unwrap();
        assert!(morphed_sim.secondary_motion_enabled);
        assert!((morphed_sim.secondary_motion.breathing_amp - 0.42).abs() < 1e-4);
        assert!((morphed_sim.secondary_motion.sway_amp_rad - 0.05).abs() < 1e-4);
    }
}
