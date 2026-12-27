//! Optional host readback. Only CPU pose data and the submitted projection
//! cross the boundary. There is no second evaluation or GPU pixel readback.
use super::VoxletEngineRuntime;
use glam::Mat4;
use serde_json::{json, Value};
use voxlet_format::VoxletWorldBundle;
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::{observation::ActorPose, SimFrameSnapshot};

pub(super) type Compose<'a> = dyn FnMut(&Value, &mut VoxletGpuRenderer) -> Result<(), String> + 'a;

/// A regular draw has no JSON payload. It still updates the pose cache.
pub(super) enum Presentation {
    Skipped,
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

impl super::EmbeddedSurfaceState {
    /// Resolve the view once per submission. Attached tracks and host primitives
    /// both consume the same sample, including camera-dependent joint drivers.
    pub(super) fn present_sample(
        &mut self,
        sim: &voxlet_sim::VoxletSimulation,
        sample: &voxlet_sim::observation::ObservedFrame,
        generation: u64,
        observe: Option<&mut Compose<'_>>,
    ) -> Result<Presentation, String> {
        let view = sim.evaluated_main_view(sample);
        let (snapshot, actors) = match &view {
            Some(v) => (&v.frame, &v.actors),
            None => (&sample.frame, &sample.actors),
        };
        self.with_surface(&sim.bundle, snapshot, |gpu| {
            let size = [gpu.config.width, gpu.config.height];
            let frame = if let Some(compose) = observe {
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
        })
        .map(|frame| frame.map_or(Presentation::Skipped, Presentation::Submitted))
    }
}

impl VoxletEngineRuntime {
    pub fn send_effect_command(&mut self, input: &str) -> Result<(), String> {
        if input.len() > self.limits.max_uncompressed_bytes {
            return Err("effect command exceeds the input budget".into());
        }
        let cmd = serde_json::from_str(input).map_err(|e| e.to_string())?;
        self.apply_effect(cmd)
    }

    pub(super) fn apply_effect(&mut self, cmd: voxlet_gpu::EffectCommand) -> Result<(), String> {
        let sim = self.sim.as_ref().ok_or("effects require a loaded scene")?;
        let gpu = self
            .gpu
            .as_mut()
            .ok_or("effects require an attached renderer")?;
        gpu.renderer.apply_effect_command(&sim.bundle, cmd)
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
        let frame = self.render_step(dt_ms, true, Some(&mut compose))?;
        let events = self
            .sim
            .as_mut()
            .map(|sim| sim.drain_events())
            .unwrap_or_default();
        Ok(json!({ "frame": frame, "events": events }).to_string())
    }
}
