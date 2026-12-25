mod particles;

use std::collections::HashMap;

use serde_json::{json, Value};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::VoxletSimulation;

use self::particles::{compute_frame_particles, count_frame_pixel_delta};

pub struct EmbeddedSurfaceState {
    pub instance: wgpu::Instance,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub renderer: VoxletGpuRenderer,
}

pub struct VoxletEngineRuntime {
    pub limits: VoxletLimits,
    pub sim: Option<VoxletSimulation>,
    pub gpu: Option<EmbeddedSurfaceState>,
    pub pixel_upscale: u32,
    pub last_error: Option<String>,
    frame_deltas: Vec<u32>,
    particle_cache: HashMap<u32, Value>,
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
            gpu: None,
            pixel_upscale: pixel_upscale.max(1),
            last_error: None,
            frame_deltas: Vec::new(),
            particle_cache: HashMap::new(),
        }
    }

    pub fn load_vxc_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let bundle =
            VoxletWorldBundle::decode_vxc(bytes, &self.limits).map_err(|e| e.to_string())?;
        if let Some(gpu) = &mut self.gpu {
            gpu.renderer.upload_bundle(&bundle);
        }
        self.particle_cache.clear();
        self.frame_deltas.clear();
        if let Some(card) = bundle.cards.first() {
            let frames = &card.rgba_frames;
            self.frame_deltas.resize(frames.len(), 0);
            if let Some(rig) = bundle.rigs.first() {
                for clip in &rig.clips {
                    let Some(kfs) = clip.tracks.first().map(|t| &t.keyframes) else {
                        continue;
                    };
                    for i in 1..kfs.len() {
                        let pf = kfs[i - 1].frame_index as usize;
                        let cf = kfs[i].frame_index as usize;
                        if pf < frames.len() && cf < frames.len() {
                            self.frame_deltas[cf] =
                                count_frame_pixel_delta(&frames[pf], &frames[cf]);
                        }
                    }
                }
            } else {
                for i in 1..frames.len() {
                    self.frame_deltas[i] = count_frame_pixel_delta(&frames[i - 1], &frames[i]);
                }
            }
        }
        self.sim = Some(VoxletSimulation::new(bundle));
        Ok(())
    }

    pub fn inspection_meta_json(&self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".to_string();
        };
        let bundle = &sim.bundle;
        let actor_id = bundle.actors.first().map(|a| a.id.as_str()).unwrap_or("");
        let (card_w, card_h, total_frames) = bundle
            .cards
            .first()
            .map(|c| (c.width as u32, c.height as u32, c.frame_count() as u32))
            .unwrap_or((0, 0, 0));
        let clips: Vec<Value> = bundle
            .rigs
            .first()
            .map(|rig| {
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
            })
            .unwrap_or_default();

        json!({
            "bundleId": bundle.meta.id,
            "title": bundle.meta.title,
            "cardWidth": card_w,
            "cardHeight": card_h,
            "totalFrames": total_frames,
            "actorId": actor_id,
            "clips": clips,
            "frameDeltas": self.frame_deltas,
        })
        .to_string()
    }

    pub fn frame_rgba_bytes(&self, frame_index: u32) -> Vec<u8> {
        let Some(sim) = &self.sim else {
            return Vec::new();
        };
        let Some(card) = sim.bundle.cards.first() else {
            return Vec::new();
        };
        card.rgba_frames
            .get(frame_index as usize)
            .cloned()
            .unwrap_or_default()
    }

    pub fn frame_particles_json(&mut self, frame_index: u32) -> String {
        if let Some(cached) = self.particle_cache.get(&frame_index) {
            return cached.to_string();
        }
        let Some(sim) = &self.sim else {
            return "null".to_string();
        };
        let Some(card) = sim.bundle.cards.first() else {
            return "null".to_string();
        };
        let delta = self
            .frame_deltas
            .get(frame_index as usize)
            .copied()
            .unwrap_or(0);
        let computed = card
            .rgba_frames
            .get(frame_index as usize)
            .map(|f| compute_frame_particles(card.width as usize, card.height as usize, f, delta))
            .unwrap_or_else(|| json!(null));
        if computed.is_object() {
            self.particle_cache.insert(frame_index, computed.clone());
        }
        computed.to_string()
    }

    pub fn playback_telemetry_json(&mut self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".to_string();
        };
        let Some(pb) = sim.primary_actor_playback() else {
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
            renderer.upload_bundle(&sim.bundle);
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

        let frame = match gpu.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
                return Ok(());
            }
            Err(e) => return Err(format!("surface acquire failed: {e}")),
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        gpu.renderer.render_to_view(
            &sim.bundle,
            &snap,
            &view,
            gpu.config.width,
            gpu.config.height,
        );
        frame.present();
        Ok(())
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
