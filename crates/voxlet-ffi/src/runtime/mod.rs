#[cfg(not(target_arch = "wasm32"))]
pub mod compiler;
mod control;
mod media;
mod observation;
mod particles;
mod pose;
mod session;
mod take;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

// Each mount starts at load generation zero. Prevent an outstanding decision
// from one renderer from being replayed on a sibling or replacement renderer.
static NEXT_CONTROL_EPOCH: AtomicUsize = AtomicUsize::new(1);

use serde_json::{json, Value};
use voxlet_format::{
    BoneVisual, IndexedDeltaAccessor, PixelCardAsset, RigTemplate, SceneActorSpec, SurfelAsset,
    VoxletLimits, VoxletWorldBundle,
};
use voxlet_gpu::morph::extract_snapshot_morph_points;
use voxlet_gpu::{GpuError, VoxletGpuRenderer};
use voxlet_sim::packet::HostPacket;
use voxlet_sim::{observation::ObservedFrame, skeleton::card_keys};
use voxlet_sim::{SimFrameSnapshot, VoxletSimulation};

use self::observation::{Presentation, Step};
use self::particles::{compute_frame_particles, compute_surfel_particles, count_frame_pixel_delta};
use self::pose::{PoseCacheKey, PoseComparison, SurfaceCatalog};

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
        self.with_surface(bundle, snap, |_| Ok(())).map(|_| ())
    }

    fn acquire_output(&mut self) -> Result<Option<wgpu::SurfaceTexture>, String> {
        use wgpu::CurrentSurfaceTexture as Frame;

        match self.surface.get_current_texture() {
            Frame::Success(frame) | Frame::Suboptimal(frame) => Ok(Some(frame)),
            Frame::Timeout | Frame::Occluded => Ok(None),
            Frame::Outdated => {
                self.surface.configure(&self.renderer.device, &self.config);
                Ok(None)
            }
            Frame::Lost => Err("surface lost, reattach the rendering surface".into()),
            Frame::Validation => Err("surface acquisition failed validation".into()),
        }
    }

    fn with_surface<T>(
        &mut self,
        bundle: &VoxletWorldBundle,
        snap: &SimFrameSnapshot,
        prepare: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        // Only a committed step can spend a one-shot host batch. A failed
        // speculative preview must leave the next real submission untouched.
        let frame = match self.acquire_output() {
            Ok(Some(frame)) => frame,
            missed => {
                self.renderer.set_view_effects(&[])?;
                return missed.map(|_| None);
            }
        };
        let output = match prepare(self) {
            Ok(output) => output,
            Err(reason) => {
                // A failed host callback must never leak an old batch into the next frame.
                self.renderer.set_view_effects(&[])?;
                return Err(reason);
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer
            .render_to_view(bundle, snap, &view, self.config.width, self.config.height);
        self.renderer.queue.present(frame);
        Ok(Some(output))
    }
}

pub struct VoxletEngineRuntime {
    pub limits: VoxletLimits,
    pub sim: Option<VoxletSimulation>,
    media: Option<voxlet_sim::media::MediaSessionSim>,
    pub gpu: Option<EmbeddedSurfaceState>,
    pub pixel_upscale: u32,
    headless_size: Option<[u32; 2]>,
    pub last_error: Option<String>,
    card_accessor: Mutex<Option<IndexedDeltaAccessor>>,
    frame_deltas: Vec<u32>,
    particle_cache: HashMap<u32, Value>,
    load_generation: u64,
    control_epoch: u64,
    // Zero-time presentations and effect changes can consume history without
    // spending an actor decision. Recorders need to detect both.
    pub(crate) session_revision: u32,
    surfaces: SurfaceCatalog,
    observed: Option<ObservedFrame>,
    main_submission: Option<u64>,
    // Invalidate inspection without removing actors from the last presented
    // frame. Cross-asset morphs still need its complete set of draw ranges.
    invalidated_actors: HashSet<String>,
    comparison: HashMap<PoseCacheKey, PoseComparison>,
    last_bundle_bytes: usize,
    inspect_actor_id: Option<String>,
    pending_packets: Vec<HostPacket>,
}

fn serialize_rig_clips(rig: &RigTemplate, include_times: bool) -> Vec<Value> {
    rig.clips
        .iter()
        .map(|c| {
            let keys = card_keys(rig, c);
            let keyframe_indices: Vec<_> = keys.iter().map(|k| k.frame_index as u32).collect();
            let start_frame = keyframe_indices.first().copied().unwrap_or(0);
            let mut clip = json!({
                "id": c.id,
                "durationMs": c.duration_ms,
                "loopMode": c.mode,
                "frameCount": keyframe_indices.len(),
                "startFrame": start_frame,
                "keyframeIndices": keyframe_indices,
            });
            if include_times && !keys.is_empty() {
                clip["keyframeTimesMs"] = json!(keys
                    .iter()
                    .map(|k| (f64::from(k.t) * f64::from(c.duration_ms)).round() as u32)
                    .collect::<Vec<_>>());
            }
            clip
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
            headless_size: None,
            last_error: None,
            card_accessor: Mutex::new(None),
            frame_deltas: Vec::new(),
            particle_cache: HashMap::new(),
            load_generation: 0,
            control_epoch: 0,
            session_revision: 0,
            surfaces: SurfaceCatalog::default(),
            observed: None,
            main_submission: None,
            invalidated_actors: HashSet::new(),
            comparison: HashMap::new(),
            last_bundle_bytes: 0,
            inspect_actor_id: None,
            pending_packets: Vec::new(),
        }
    }

    pub fn resolve_inspected_actor<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
    ) -> Option<&'a SceneActorSpec> {
        match &self.inspect_actor_id {
            Some(id) => bundle.actors.iter().find(|actor| actor.id == *id),
            None => bundle.actors.first(),
        }
    }

    fn resolve_inspected_rig<'a>(&self, bundle: &'a VoxletWorldBundle) -> Option<&'a RigTemplate> {
        if bundle.actors.is_empty() && self.inspect_actor_id.is_none() {
            return bundle.rigs.first();
        }
        let actor = self.resolve_inspected_actor(bundle)?;
        bundle.rigs.iter().find(|rig| rig.id == actor.rig_id)
    }

    pub fn resolve_inspected_card<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
    ) -> Option<&'a PixelCardAsset> {
        if bundle.actors.is_empty() && self.inspect_actor_id.is_none() {
            return bundle.cards.first();
        }
        self.resolve_inspected_rig(bundle)?
            .bones
            .iter()
            .find_map(|bone| match &bone.visual {
                BoneVisual::PixelCard { card_id, .. } => {
                    bundle.cards.iter().find(|c| c.id == *card_id)
                }
                _ => None,
            })
    }

    pub fn resolve_inspected_surfel<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
    ) -> Option<&'a SurfelAsset> {
        if bundle.actors.is_empty() && self.inspect_actor_id.is_none() {
            return bundle.surfels.first();
        }
        let actor = self.resolve_inspected_actor(bundle)?;
        let binding = bundle
            .surfel_bindings
            .iter()
            .find(|b| b.rig_id == actor.rig_id)?;
        bundle.surfels.iter().find(|s| s.id == binding.surfel_id)
    }

    fn refresh_inspection(&mut self) {
        self.particle_cache.clear();
        self.reset_pose_comparison();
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
            for clip in &rig.clips {
                for pair in card_keys(rig, clip).windows(2) {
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
        self.load_generation = self.load_generation.wrapping_add(1);
        self.control_epoch = NEXT_CONTROL_EPOCH.fetch_add(1, Ordering::Relaxed) as u64;
        self.surfaces = SurfaceCatalog::new(&bundle);
        self.observed = None;
        self.main_submission = None;
        self.invalidated_actors.clear();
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

    /// A particle pass must not inherit an actor, ground plane or animation cues.
    /// Use the normal bundle upload path so renderer and simulation reset together.
    pub fn load_empty_stage(&mut self) -> Result<(), String> {
        let bundle = VoxletWorldBundle {
            meta: voxlet_format::BundleMetadata {
                id: "empty".into(),
                title: "Empty".into(),
                author: String::new(),
                description: String::new(),
            },
            palette: Default::default(),
            environment: Default::default(),
            chunks: vec![],
            bricks: vec![],
            cards: vec![],
            placed_cards: vec![],
            rigs: vec![],
            splines: vec![],
            actors: vec![],
            director_cues: vec![],
            camera_presets: vec![],
            scroll_tour: vec![],
            surfels: vec![],
            surfel_bindings: vec![],
        };
        self.load_vxc_bytes(&bundle.encode_vxc().map_err(|e| e.to_string())?)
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
        let has_layers = |bundle: &VoxletWorldBundle| {
            bundle.rigs.iter().any(|rig| {
                rig.extensions
                    .as_ref()
                    .is_some_and(|ext| ext.live_layers.is_some())
            })
        };
        let mut source = None;
        let mut direct = false;
        let previous = self.replace_bundle(bytes, |rt, bundle| {
            // Live drawings have no particle endpoint. Keep the newly loaded
            // camera and pose intact, even if the old scene was paused.
            direct =
                has_layers(bundle) || rt.sim.as_ref().is_some_and(|sim| has_layers(&sim.bundle));
            if direct {
                return rt.upload_bundle(bundle);
            }
            if let (Some(gpu), Some(sim)) = (&rt.gpu, &mut rt.sim) {
                // Morph from the actual presented pose, including its view-relative
                // corrections. A pending packet may have changed the live camera.
                let snap = match &rt.observed {
                    Some(sample) => sim.main_view_frame(sample).into_owned(),
                    None => sim.evaluate_snapshot(),
                };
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
        if direct {
            return Ok(());
        }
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
            let observed = self.observed.insert(new_sim.evaluate_rendered());
            let dst = new_sim.main_view_frame(observed);
            let dst_snap = dst.as_ref();
            if let (Some(gpu), Some((src_snap, endpoint))) = (&mut self.gpu, source) {
                let started = endpoint.is_some_and(|src| {
                    gpu.renderer.begin_surfel_cross_form_morph(
                        src,
                        &new_sim.bundle,
                        dst_snap,
                        dur,
                        style,
                    )
                });
                // Ambiguous actor or surface selection requires the general path.
                if !started {
                    let points = extract_snapshot_morph_points(&prev.bundle, &src_snap, 24_000);
                    if !points.is_empty() {
                        gpu.renderer.begin_cross_form_morph(
                            &points,
                            &new_sim.bundle,
                            dst_snap,
                            dur,
                            style,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    /// Read the latest completed submission without advancing the scene.
    pub fn performance_json(&self) -> String {
        let (Some(sim), Some(gpu)) = (&self.sim, &self.gpu) else {
            return String::new();
        };
        let renderer = &gpu.renderer;
        json!({
            "loadGeneration": self.load_generation,
            "residentSurfels": sim.bundle.surfels.iter().map(|s| s.point_count()).sum::<usize>(),
            "submittedSurfels": renderer.last_render_stats().map(|s| s.active_surfels),
            "estimatedGpuBytes": renderer.estimated_scene_bytes(),
        })
        .to_string()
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
        let rig = self.resolve_inspected_rig(bundle);
        let clips = rig
            .map(|r| serialize_rig_clips(r, true))
            .unwrap_or_default();
        let surfaces = rig.map_or(&[][..], |r| self.surfaces.for_rig(&r.id));
        let actors: Vec<Value> = bundle
            .actors
            .iter()
            .map(|actor| {
                let actor_rig = bundle.rigs.iter().find(|rig| rig.id == actor.rig_id);
                let actor_clips = actor_rig
                    .map(|r| serialize_rig_clips(r, false))
                    .unwrap_or_default();
                let has_card = actor_rig.is_some_and(|r| {
                    r.bones
                        .iter()
                        .any(|b| matches!(b.visual, BoneVisual::PixelCard { .. }))
                });
                json!({
                    "id": actor.id,
                    "rigId": actor.rig_id,
                    "roleTag": actor.role_tag,
                    "controllable": actor.behavior.is_stationary(),
                    "syncGroup": actor.behavior.sync_group(),
                    "phaseMs": actor.behavior.phase_ms(),
                    "initialClipId": actor.initial_clip_id(),
                    "spawned": sim.is_runtime_actor(&actor.id),
                    "hasCard": has_card,
                    "layerCanvas": actor_rig.and_then(|r| r.extensions.as_ref())
                        .and_then(|ext| ext.live_layers.as_ref()).map(|layers| layers.canvas),
                    "surfaces": self.surfaces.for_rig(&actor.rig_id),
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
                    "explicit": s.explicit,
                    "defaultPartId": rig.and_then(|r| r.sockets.iter().find(|slot| slot.id == s.id))
                        .and_then(|slot| slot.default_part_id.as_deref()),
                    "options": options,
                })
            })
            .collect();
        let total_scene_frames: u32 = bundle.cards.iter().map(|c| c.frame_count() as u32).sum();
        let surfel_points: usize = bundle.surfels.iter().map(|s| s.point_count()).sum();
        let surfel_vram_bytes: usize = bundle
            .surfels
            .iter()
            .map(|s| s.estimated_vram_bytes())
            .sum();
        let surfel_skinned = bundle.surfels.iter().any(|s| s.is_skinned());
        let surfel_outline = self
            .resolve_inspected_surfel(bundle)
            .map(|s| s.outline_enabled)
            .unwrap_or(false);

        let camera = |c: voxlet_sim::CameraState| {
            json!({
                "target": c.target.to_array(),
                "yaw_rad": c.yaw_rad,
                "pitch_rad": c.pitch_rad,
                "ortho_height_voxels": c.ortho_height_voxels,
            })
        };
        json!({
            "bundleId": bundle.meta.id,
            "camera": camera(sim.camera),
            "cameraGoal": sim.camera_goal().map(camera),
            "timeline": {
                "timeMs": sim.time_ms, "scale": sim.time_scale,
                "paused": sim.paused, "tour": sim.tour_playing,
            },
            "loadGeneration": self.load_generation,
            "hasCard": total_frames > 0,
            "surfaces": surfaces,
            "uniquePointCount": surfel_points,
            "instancePointCount": self.surfaces.instance_points,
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
            "materialPalette": sim.actor_palette(actor_id),
            "resolvedParams": sim.resolved_actor_params(actor_id),
            "cameraPresets": bundle.camera_presets.iter()
                .map(|p| json!({"id": p.id, "name": p.name})).collect::<Vec<_>>(),
        })
        .to_string()
    }

    pub fn actor_overrides_json(&self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".into();
        };
        json!({ "loadGeneration": self.load_generation, "actors": sim.actor_edits() }).to_string()
    }

    pub fn layer_frame_rgba(&self, actor: &str, part: &str, frame: u32) -> Vec<u8> {
        self.sim
            .as_ref()
            .and_then(|sim| sim.layer_frame_rgba(actor, part, frame as usize))
            .unwrap_or_default()
    }

    pub fn live_layers_json(&self, actor_id: &str) -> String {
        let Some(sim) = &self.sim else {
            return "[]".into();
        };
        json!(sim.live_layers_at(actor_id, self.actor_sample(actor_id))).to_string()
    }

    /// Replace one temporary edit. JSON null restores animation for this part,
    /// or all parts of this actor when part is "*". Never queue across loads.
    pub fn set_layer_override_json(
        &mut self,
        actor_id: &str,
        part: &str,
        edit_json: &str,
    ) -> Result<(), String> {
        let sim = self.sim.as_mut().ok_or("No scene loaded")?;
        let edit = serde_json::from_str(edit_json).map_err(|e| e.to_string())?;
        sim.set_layer_override(actor_id, part, edit)?;
        self.invalidate_actor_sample(actor_id.to_owned());
        Ok(())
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
        let Some(sim) = &self.sim else {
            return "null".to_string();
        };
        let Some(card) = self.resolve_inspected_card(&sim.bundle) else {
            if let Some(surfel) = self.resolve_inspected_surfel(&sim.bundle) {
                // Compatibility: the legacy cloud histogram describes the
                // bound asset, independent of the requested drawing index.
                if let Some(cached) = self.particle_cache.get(&0) {
                    return cached.to_string();
                }
                let computed = compute_surfel_particles(surfel);
                self.particle_cache.insert(0, computed.clone());
                return computed.to_string();
            }
            return "null".to_string();
        };
        if let Some(cached) = self.particle_cache.get(&frame_index) {
            return cached.to_string();
        }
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

    fn actor_sample(&self, actor_id: &str) -> Option<&ObservedFrame> {
        self.observed.as_ref().filter(|_| {
            !self.invalidated_actors.contains("*") && !self.invalidated_actors.contains(actor_id)
        })
    }

    pub fn playback_telemetry_json(&mut self) -> String {
        let Some(sim) = &self.sim else {
            return "{}".to_string();
        };
        let Some(actor) = self.resolve_inspected_actor(&sim.bundle) else {
            return "{}".to_string();
        };
        let observed = self
            .actor_sample(&actor.id)
            .filter(|sample| sample.actors.iter().any(|p| p.actor_id == actor.id));
        let Some(pb) = sim.actor_playback_at(&actor.id, observed) else {
            return "{}".to_string();
        };

        json!({
            "loadGeneration": self.load_generation,
            "sampleId": observed.map_or(0, |sample| sample.frame.frame_id),
            "actorId": pb.actor_id,
            "clipId": pb.clip_id,
            "requestedClipId": pb.requested_clip_id,
            "resolvedClipId": pb.resolved_clip_id,
            "clockClipId": pb.clock_clip_id,
            "requestedTimeMs": pb.sample.requested_ms,
            "sceneTimeMs": sim.time_ms,
            "sampledTimeMs": pb.sample.sampled_ms,
            "direction": pb.sample.direction,
            "transition": pb.transition.map(|t| json!({
                "fromClipId": t.from_clip_id, "toClipId": t.to_clip_id, "weight": t.weight,
            })),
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
            "actorParticles": pb.actor_particles,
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
        let packet = serde_json::from_str::<HostPacket>(json_packet).map_err(|e| e.to_string())?;
        if self.sim.is_none() {
            if matches!(
                packet,
                HostPacket::SpawnActor { .. }
                    | HostPacket::DespawnActor { .. }
                    | HostPacket::SetActorTransform { .. }
                    | HostPacket::ResetActorTransform { .. }
                    | HostPacket::SetClipMarkers { .. }
                    | HostPacket::PlayActorSequence { .. }
                    | HostPacket::SetActorPoseLayer { .. }
                    | HostPacket::SetActorPoseLayers { .. }
                    | HostPacket::SetActorJointSprings { .. }
            ) {
                return Err("runtime commands require a loaded scene".into());
            }
            if matches!(
                packet,
                HostPacket::SeekActorTimeMs { .. } | HostPacket::SeekTimeline { .. }
            ) {
                return Err("an exact seek requires a loaded scene".into());
            }
            if self.pending_packets.len() >= 64 {
                self.pending_packets.remove(0);
            }
            self.pending_packets.push(packet);
            return Ok(());
        }
        self.apply_host_packet(packet, false).map(|_| ())
    }

    fn apply_host_packet(
        &mut self,
        packet: HostPacket,
        report: bool,
    ) -> Result<Vec<voxlet_sim::PacketReceipt>, String> {
        let sim = self.sim.as_mut().ok_or("no loaded scene")?;
        let topology = match &packet {
            HostPacket::SpawnActor { .. } if sim.bundle.actors.len() >= self.limits.max_actors => {
                return Err("scene actor limit reached".into())
            }
            HostPacket::SpawnActor { actor_id, .. } => Some((actor_id.clone(), false)),
            HostPacket::DespawnActor { actor_id } => Some((actor_id.clone(), true)),
            _ => None,
        };
        let invalidate = match &packet {
            HostPacket::SeekTimeMs { .. }
            | HostPacket::SeekTimeline { .. }
            | HostPacket::SetAgentStateMachine { .. }
            | HostPacket::SetTransitionConfig { .. }
            | HostPacket::SetSecondaryMotion { .. } => Some("*".to_owned()),
            HostPacket::SetActorTransform { duration_ms, .. } if *duration_ms > 0 => None,
            HostPacket::SetActorTransform { actor_id, .. }
            | HostPacket::ResetActorTransform { actor_id, .. }
            | HostPacket::SeekActorTimeMs { actor_id, .. }
            | HostPacket::SeekActorClip { actor_id, .. }
            | HostPacket::PlayActorClip { actor_id, .. }
            | HostPacket::PlayActorSequence { actor_id, .. }
            | HostPacket::SetActorPoseLayer { actor_id, .. }
            | HostPacket::SetActorPoseLayers { actor_id, .. }
            | HostPacket::SetActorJointSprings { actor_id, .. }
            | HostPacket::SetBonePreview { actor_id, .. }
            | HostPacket::SetViewRotationPreview { actor_id, .. }
            | HostPacket::SetAgentState { actor_id, .. }
            | HostPacket::SetAgentParam { actor_id, .. }
            | HostPacket::ClearAgentParam { actor_id, .. }
            | HostPacket::SetActorPalette { actor_id, .. }
            | HostPacket::ClearSocketPart { actor_id, .. }
            | HostPacket::SetSocketPart { actor_id, .. } => Some(actor_id.clone()),
            _ => None,
        };
        // The renderer owns the cross-asset effect. Pausing mid-switch must
        // still allow an explicit seek to show the target scene in full.
        let seek = matches!(
            packet,
            HostPacket::SeekTimeMs { .. }
                | HostPacket::SeekTimeline { .. }
                | HostPacket::SeekActorTimeMs { .. }
                | HostPacket::SeekActorClip { .. }
        );
        let receipts = if report || matches!(packet, HostPacket::PlayActorSequence { .. }) {
            sim.try_apply_packet_with_receipt(packet)?
        } else {
            sim.try_apply_packet(packet)?;
            Vec::new()
        };
        if !receipts.is_empty()
            && receipts
                .iter()
                .all(|r| matches!(r.effect, voxlet_sim::PacketEffect::Skipped { .. }))
        {
            return Ok(receipts);
        }
        if let Some((id, removed)) = topology {
            // Draw ranges index the old actor array. Never inspect them after a removal.
            self.surfaces = SurfaceCatalog::new(&sim.bundle);
            self.observed = None;
            self.main_submission = None;
            self.invalidated_actors.clear();
            self.comparison.clear();
            if removed {
                if let Some(gpu) = &mut self.gpu {
                    gpu.renderer.forget_actor_effects(&id);
                }
            }
            if self.inspect_actor_id.as_deref() == Some(&id) {
                if removed {
                    self.inspect_actor_id = None;
                }
                self.refresh_inspection();
            }
            return Ok(receipts);
        }
        if let Some(target) = invalidate {
            if let Some(gpu) = self.gpu.as_mut().filter(|_| seek) {
                // Legacy frame seeks silently ignore an unknown actor.
                if gpu.renderer.is_cross_form_morph_active()
                    && (target == "*" || sim.bundle.actors.iter().any(|a| a.id == target))
                {
                    gpu.renderer.cancel_cross_form_morph();
                }
            }
            self.invalidate_actor_sample(target);
        }
        Ok(receipts)
    }

    fn invalidate_actor_sample(&mut self, target: String) {
        if self.observed.is_none() && self.comparison.is_empty() {
            return;
        }
        if target == "*" {
            self.reset_pose_comparison();
            if self.observed.is_some() {
                self.invalidated_actors.insert(target);
            }
            return;
        }
        if let Some(sim) = &self.sim {
            sim.include_interaction_dependents(target, &mut self.invalidated_actors);
        }
        self.comparison
            .retain(|k, _| !self.invalidated_actors.contains(&k.actor_id));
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
            ..Default::default()
        }))
        .map_err(|e| format!("no compatible GPU adapter for surface: {e}"))?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("voxlet-embedded-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.has_srgb_suffix())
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
            color_space: wgpu::SurfaceColorSpace::Auto,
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
                gpu.renderer.invalidate_live_layer_frame();
                gpu.config.width = w;
                gpu.config.height = h;
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
            }
        } else {
            self.headless_size = Some([width.max(16), height.max(16)]);
        }
    }

    pub fn step_and_render(&mut self, dt_ms: f32) -> Result<(), String> {
        self.render_step(dt_ms, Step::Automatic).map(|_| ())
    }

    pub fn step_deterministic(&mut self, dt_ms: f32) -> Result<String, String> {
        self.render_step(dt_ms, Step::Manual)?;
        Ok(self.drain_events_json().unwrap_or_else(|| "[]".to_string()))
    }

    /// Advance one intermediate step on a dedicated replay engine. A renderer
    /// that needs an actual draw to preserve history still presents normally.
    pub fn advance_session(&mut self, dt_ms: f32) -> Result<String, String> {
        if !dt_ms.is_finite() || dt_ms < 0. {
            return Err("session step requires finite non-negative milliseconds".into());
        }
        self.render_step(dt_ms, Step::Session)?;
        let events = self.sim.as_mut().ok_or("noScene")?.drain_events();
        serde_json::to_string(&events).map_err(|e| e.to_string())
    }

    fn render_step(&mut self, dt_ms: f32, step: Step<'_>) -> Result<Option<Value>, String> {
        let Some(sim) = &mut self.sim else {
            return Ok(None);
        };
        let manual = !matches!(step, Step::Automatic);
        self.session_revision = self.session_revision.wrapping_add(1);
        let sample = if !manual {
            sim.step_rendered(dt_ms)
        } else if dt_ms > 0.0 {
            let was_paused = sim.paused;
            sim.paused = false;
            let sample = sim.step_rendered(dt_ms);
            sim.paused = was_paused;
            sample
        } else {
            sim.evaluate_rendered()
        };

        let result = if let Some(gpu) = &mut self.gpu {
            if dt_ms > 0.0 && (manual || !sim.paused) {
                gpu.renderer.advance_cross_form_morph(
                    dt_ms,
                    sim.curve_p1,
                    sim.curve_p2,
                    sim.morph_arc_strength,
                );
            }
            gpu.present_sample(sim, &sample, self.load_generation, step)
        } else {
            // Only an explicit observation pays for the CPU pose and projection.
            let frame = matches!(step, Step::Observed(_)).then(|| {
                observation::headless_frame(
                    sim,
                    &sample,
                    self.load_generation,
                    self.headless_size,
                    self.pixel_upscale,
                )
            });
            Ok(Presentation::Submitted(frame))
        };
        self.finish_rendered(sample, result)
    }

    fn finish_rendered(
        &mut self,
        sample: ObservedFrame,
        result: Result<Presentation, String>,
    ) -> Result<Option<Value>, String> {
        match result {
            Ok(Presentation::Submitted(frame)) => {
                self.record_submission(sample);
                return Ok(frame);
            }
            // Keep the previous submission and avoid processing this interval twice.
            Ok(Presentation::Advanced) => return Ok(None),
            Ok(Presentation::Skipped) | Err(_) => {}
        }
        // Keep the last submitted pose and its invalidations. The clock has
        // advanced, so compute still owns this interval even without a drawable.
        if let Some(sim) = &mut self.sim {
            if let Some(gpu) = &mut self.gpu {
                gpu.renderer.advance_unpresented_particles(
                    &sim.bundle,
                    &sample.frame,
                    [gpu.config.width, gpu.config.height],
                );
            } else {
                for burst in sample.frame.particle_bursts {
                    sim.spawn_particle_burst(burst);
                }
            }
        }
        result.map(|_| None)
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
