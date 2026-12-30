//! Optional host readback. Only CPU pose data and the submitted projection
//! cross the boundary. There is no second evaluation or GPU pixel readback.
use super::VoxletEngineRuntime;
use glam::Mat4;
use serde_json::{json, Value};
use voxlet_format::VoxletWorldBundle;
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::{observation::ActorPose, SimFrameSnapshot};
use voxlet_sim::{observation::ObservedFrame, VoxletSimulation};

type Compose<'a> = dyn FnMut(&Value, &mut VoxletGpuRenderer) -> Result<(), String> + 'a;

pub(super) enum Step<'a> {
    Automatic,
    Manual,
    Observed(&'a mut Compose<'a>),
    Session,
}

/// A regular draw has no JSON payload. It still updates the pose cache.
pub(super) enum Presentation {
    Skipped,
    /// Replay consumed the interval without acquiring a new surface.
    Advanced,
    Submitted(Option<Value>),
}

pub(super) fn frame_json(
    bundle: &VoxletWorldBundle,
    frame: &SimFrameSnapshot,
    poses: &[ActorPose],
    projection: Mat4,
    load_generation: u64,
) -> Value {
    let actors: Vec<_> = poses.iter().map(|pose| {
        let rig = bundle.rigs.iter().find(|rig| rig.id == pose.rig_id);
        let bones: Vec<_> = rig.into_iter().flat_map(|rig| rig.bones.iter()).zip(&pose.bones)
            .map(|(bone, matrix)| json!({
                "id": bone.id,
                "position": matrix.w_axis.truncate().to_array(),
            })).collect();
        let sockets: Vec<_> = pose.sockets.iter().zip(&pose.socket_transforms)
            .filter_map(|((idx, logical), matrix)| {
                let socket = rig?.sockets.get(*idx)?;
                Some(json!({
                    "id": socket.id,
                    "position": matrix.w_axis.truncate().to_array(),
                    "logicalPosition": logical.to_array(),
                    "worldFromSocket": matrix.to_cols_array(),
                }))
            }).collect();
        json!({
            "id": pose.actor_id,
            "sockets": sockets,
            "clip": pose.resolved,
            "position": pose.root.w_axis.truncate().to_array(),
            "progress": pose.progress,
            "resolvedParams": pose.resolved_params,
            "bones": bones,
            "cards": frame.card_instances[pose.cards.clone()].iter().map(|card| card.frame_index).collect::<Vec<_>>()
        })
    }).collect();
    json!({
        "loadGeneration": load_generation,
        "frameId": frame.frame_id,
        "timeMs": frame.time_ms,
        "projection": projection.to_cols_array(),
        "inverseProjection": projection.inverse().to_cols_array(),
        "actors": actors,
    })
}

/// Headless observations have a virtual viewport, never a submitted hit surface.
/// With no explicit resize, use a square at the camera's logical height.
pub(super) fn headless_frame(
    sim: &VoxletSimulation,
    sample: &ObservedFrame,
    generation: u64,
    size: Option<[u32; 2]>,
    upscale: u32,
) -> Value {
    let view = sim.evaluated_main_view(sample);
    let (frame, actors) = match &view {
        Some(v) => (&v.frame, &v.actors),
        None => (&sample.frame, &sample.actors),
    };
    let side = frame.camera.ortho_height_voxels.max(16.).round() as u32;
    let projection = VoxletGpuRenderer::sample_projection(
        &sim.bundle,
        frame,
        size.unwrap_or([side; 2]),
        upscale,
    );
    let mut value = frame_json(&sim.bundle, frame, actors, projection, generation);
    value["headless"] = Value::Bool(true);
    value
}

impl super::EmbeddedSurfaceState {
    /// Resolve the view once per submission. Attached tracks and host primitives
    /// both consume the same sample, including camera-dependent joint drivers.
    pub(super) fn present_sample(
        &mut self,
        sim: &voxlet_sim::VoxletSimulation,
        sample: &voxlet_sim::observation::ObservedFrame,
        generation: u64,
        step: Step<'_>,
    ) -> Result<Presentation, String> {
        let view = sim.evaluated_main_view(sample);
        let (snapshot, actors) = match &view {
            Some(v) => (&v.frame, &v.actors),
            None => (&sample.frame, &sample.actors),
        };
        if matches!(step, Step::Session)
            && self
                .renderer
                .advance_replay_frame(&sim.bundle, snapshot, actors)
        {
            return Ok(Presentation::Advanced);
        }
        let result = self.with_surface(&sim.bundle, snapshot, |gpu| {
            let size = [gpu.config.width, gpu.config.height];
            let frame = if let Step::Observed(compose) = step {
                let projection =
                    gpu.renderer
                        .view_projection(&sim.bundle, snapshot, size[0], size[1]);
                let frame = frame_json(&sim.bundle, snapshot, actors, projection, generation);
                compose(&frame, &mut gpu.renderer)?;
                Some(frame)
            } else {
                None
            };
            if gpu.renderer.has_effects() {
                gpu.renderer
                    .prepare_effects(&sim.bundle, snapshot, actors, size);
            }
            Ok(frame)
        });
        // Every committed step consumed time, even if acquisition or host
        // composition failed before prepare_effects could run.
        if !matches!(result, Ok(Some(_))) && self.renderer.has_effects() {
            self.renderer
                .advance_unpresented_effects(snapshot.time_ms, actors);
        }
        Ok(result?.map_or(Presentation::Skipped, Presentation::Submitted))
    }
}

impl VoxletEngineRuntime {
    pub(super) fn record_submission(&mut self, sample: ObservedFrame) {
        self.main_submission = self
            .gpu
            .as_ref()
            .and_then(|gpu| gpu.renderer.live_layer_submission());
        self.observed = Some(sample);
        self.invalidated_actors.clear();
    }

    // Native hosts can also edit the simulation or draw another camera
    // directly. Neither operation necessarily advances the main frame ID.
    pub(super) fn live_layer_frame_id(
        &self,
        sim: &VoxletSimulation,
        renderer: &VoxletGpuRenderer,
    ) -> Result<u64, &'static str> {
        let sample = self.observed.as_ref().ok_or("noFrame")?;
        let submission = self.main_submission.ok_or("noFrame")?;
        if renderer.live_layer_submission() != Some(submission) || !sim.matches_roster(sample) {
            return Err("staleSample");
        }
        Ok(sample.frame.frame_id)
    }

    /// Pending actor edits and camera changes have not appeared on screen yet.
    /// Keep using the submitted layer pass until a draw actually replaces it.
    pub fn pick_live_layer_at_json(&self, ndc_x: f32, ndc_y: f32) -> String {
        let pick = || -> Result<Value, &'static str> {
            let sim = self.sim.as_ref().ok_or("noScene")?;
            let ndc = [ndc_x, ndc_y];
            if !ndc.iter().all(|v| (-1.0..=1.0).contains(v)) {
                return Err("invalidPoint");
            }
            let gpu = self.gpu.as_ref().ok_or("noFrame")?;
            let frame_id = self.live_layer_frame_id(sim, &gpu.renderer)?;
            let hit = gpu
                .renderer
                .pick_live_particle_at(
                    &sim.bundle,
                    frame_id,
                    [gpu.config.width, gpu.config.height],
                    ndc,
                )
                .map_err(|_| "staleSample")?;
            // A fully hidden actor still owns live layers. Falling back to its
            // bounding box on a miss would make the whole drawing interactive.
            let has_live_layers = hit.is_some() || has_live_layers(&sim.bundle);
            Ok(json!({
                "ok": true, "loadGeneration": self.load_generation, "frameId": frame_id,
                "hasLiveLayers": has_live_layers, "hit": hit,
            }))
        };
        pick()
            .unwrap_or_else(|reason| json!({"ok":false,"reason":reason}))
            .to_string()
    }

    /// A small neighbourhood allows pointer motion between polls without
    /// scanning or serializing the full canvas for every desktop update.
    pub(super) fn live_layer_hit_regions(&self, ndc: [f32; 2]) -> Result<String, String> {
        let sim = self.sim.as_ref().ok_or("noScene")?;
        if !ndc.iter().all(|v| (-1.0..=1.0).contains(v)) {
            return Err("invalidPoint".into());
        }
        let gpu = self.gpu.as_ref().ok_or("noFrame")?;
        let frame_id = self.live_layer_frame_id(sim, &gpu.renderer)?;
        let size = [gpu.config.width, gpu.config.height];
        let regions = gpu
            .renderer
            .live_layer_hit_regions(&sim.bundle, frame_id, size, Some(cursor_bounds(ndc, size)))
            .map_err(|_| "staleSample")?;
        Ok(json!({
            "ok":true, "loadGeneration":self.load_generation, "frameId":frame_id,
            "hasLiveLayers":has_live_layers(&sim.bundle), "regions":regions
        })
        .to_string())
    }

    fn parse_effect_command(&self, input: &str) -> Result<voxlet_gpu::EffectCommand, String> {
        if input.len() > self.limits.max_uncompressed_bytes {
            return Err("effect command exceeds the input budget".into());
        }
        serde_json::from_str(input).map_err(|e| e.to_string())
    }

    pub fn check_effect_command(&self, input: &str) -> Result<(), String> {
        self.parse_effect_command(input)?
            .check_bindings(&self.sim.as_ref().ok_or("noScene")?.bundle)
    }

    pub fn send_effect_command(&mut self, input: &str) -> Result<(), String> {
        self.apply_effect(self.parse_effect_command(input)?)
    }

    /// Sample the next output without advancing recorded clocks, transitions,
    /// event queues or effect history. JSON null asks the caller for a disposable
    /// replay. An acquired frame that was lost instead returns {frame:null}.
    pub fn preview_observed_json(&mut self, dt_ms: f32) -> Result<String, String> {
        if !dt_ms.is_finite() || dt_ms < 0. {
            return Err("preview requires finite non-negative milliseconds".into());
        }
        let sim = self.sim.as_mut().ok_or("noScene")?;
        let sample = sim.preview_rendered(dt_ms);
        let mut frame = if let Some(gpu) = self.gpu.as_mut() {
            let view = sim.evaluated_main_view(&sample);
            let (frame, actors) = match &view {
                Some(v) => (&v.frame, &v.actors),
                None => (&sample.frame, &sample.actors),
            };
            if !gpu.renderer.can_preview(frame) {
                return Ok("null".into());
            }
            let Some(output) = gpu.acquire_output()? else {
                return Ok(json!({"frame":null}).to_string());
            };
            let target = output
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let size = [gpu.config.width, gpu.config.height];
            let projection = gpu
                .renderer
                .view_projection(&sim.bundle, frame, size[0], size[1]);
            gpu.renderer
                .preview_to_view(&sim.bundle, frame, actors, &target, size)
                .map_err(|error| error.to_string())?;
            gpu.renderer.queue.present(output);
            // The speculative ID can be reused by the next real step. Never
            // allow pending input to hit the previous drawing behind this preview.
            self.observed = None;
            self.main_submission = None;
            frame_json(&sim.bundle, frame, actors, projection, self.load_generation)
        } else {
            headless_frame(
                sim,
                &sample,
                self.load_generation,
                self.headless_size,
                self.pixel_upscale,
            )
        };
        frame["preview"] = Value::Bool(true);
        Ok(json!({"frame":frame}).to_string())
    }

    pub(super) fn apply_effect(&mut self, cmd: voxlet_gpu::EffectCommand) -> Result<(), String> {
        let sim = self.sim.as_ref().ok_or("effects require a loaded scene")?;
        let gpu = self
            .gpu
            .as_mut()
            .ok_or("effects require an attached renderer")?;
        gpu.renderer.apply_effect_command(&sim.bundle, cmd)?;
        self.session_revision = self.session_revision.wrapping_add(1);
        Ok(())
    }

    /// Prepare effects synchronously from the exact pose to be drawn. If the surface
    /// is being recreated, no callback is run and the frame is returned as null.
    pub fn step_observed_json(
        &mut self,
        dt_ms: f32,
        mut compose: impl FnMut(&Value, &mut VoxletGpuRenderer) -> Result<(), String>,
    ) -> Result<String, String> {
        if !dt_ms.is_finite() || dt_ms < 0.0 {
            return Err("observed step requires finite non-negative milliseconds".into());
        }
        let frame = self.render_step(dt_ms, Step::Observed(&mut compose))?;
        let events = self
            .sim
            .as_mut()
            .map(|sim| sim.drain_events())
            .unwrap_or_default();
        Ok(json!({ "frame": frame, "events": events }).to_string())
    }
}

fn has_live_layers(bundle: &VoxletWorldBundle) -> bool {
    bundle.rigs.iter().any(|rig| {
        rig.extensions
            .as_ref()
            .is_some_and(|ext| ext.live_layers.is_some())
            && bundle.actors.iter().any(|a| a.rig_id == rig.id)
    })
}

fn cursor_bounds([x, y]: [f32; 2], [width, height]: [u32; 2]) -> [u32; 4] {
    let span = |v: f32, size: u32| {
        let pixel = (((0.5 + v * 0.5) * size as f32) as u32).min(size.saturating_sub(1));
        [pixel.saturating_sub(16), pixel.saturating_add(16).min(size)]
    };
    let [left, right] = span(x, width);
    let [top, bottom] = span(-y, height);
    [left, top, right, bottom]
}

#[cfg(test)]
#[test]
fn cursor_crops_are_half_open_in_physical_draw_pixels() {
    assert_eq!(cursor_bounds([0., 0.], [960, 480]), [464, 224, 496, 256]);
    assert_eq!(cursor_bounds([-1., 1.], [960, 480]), [0, 0, 16, 16]);
    assert_eq!(cursor_bounds([1., -1.], [960, 480]), [943, 463, 960, 480]);
    assert_eq!(cursor_bounds([0., 0.], [1, 1]), [0, 0, 1, 1]);
}
