//! One inspection request contract for the browser, C and JNI bridges.
use super::VoxletEngineRuntime;
use serde::Deserialize;
use serde_json::{json, Value};
use voxlet_sim::observation::PlaybackTake;

#[derive(Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Request {
    Capabilities,
    Effect {
        command: voxlet_gpu::EffectCommand,
    },
    ObserveActors(voxlet_sim::ActorQuery),
    CheckActions {
        cursor: String,
        packets: Vec<super::HostPacket>,
    },
    Act {
        cursor: String,
        packets: Vec<super::HostPacket>,
    },
    CheckSessionEdit {
        cursor: String,
        actor_id: String,
        edit: super::session::Edit,
    },
    ApplySessionEdit {
        cursor: String,
        actor_id: String,
        edit: super::session::Edit,
    },
    PickLiveLayerAt {
        ndc_x: f32,
        ndc_y: f32,
    },
    LiveLayerHitRegions {
        ndc_x: f32,
        ndc_y: f32,
    },
    ActorPose {
        actor_id: String,
        #[serde(default)]
        surface_id: String,
    },
    ActorPoseForView {
        actor_id: String,
        #[serde(default)]
        surface_id: String,
        view: Option<Value>,
    },
    CaptureTake {
        actor_id: String,
        #[serde(default)]
        surface_id: String,
    },
    ReplayTake {
        actor_id: String,
        #[serde(default)]
        surface_id: String,
        take: Box<PlaybackTake>,
    },
}

impl VoxletEngineRuntime {
    /// A module can negotiate capabilities before a view exists. Every other
    /// request requires exclusive access to the view's live runtime.
    pub fn inspect_json(runtime: Option<&mut Self>, request: &str) -> String {
        let run = || -> Result<String, String> {
            let request: Request = serde_json::from_str(request).map_err(|_| "invalidResponse")?;
            if matches!(request, Request::Capabilities) {
                return Ok(Self::capabilities_json());
            }
            let rt = runtime.ok_or("noScene")?;
            match request {
                Request::Capabilities => unreachable!(),
                Request::Effect { command } => {
                    rt.apply_effect(command)?;
                    Ok(json!({"ok":true}).to_string())
                }
                Request::ObserveActors(query) => rt
                    .sim
                    .as_ref()
                    .ok_or("noScene")?
                    .observe_actors(rt.control_epoch, &query)
                    .map(|snapshot| snapshot.to_string()),
                Request::CheckActions { cursor, packets } => rt.act(&cursor, packets, true),
                Request::Act { cursor, packets } => rt.act(&cursor, packets, false),
                Request::CheckSessionEdit {
                    cursor,
                    actor_id,
                    edit,
                } => rt.session_edit(&cursor, actor_id, edit, true),
                Request::ApplySessionEdit {
                    cursor,
                    actor_id,
                    edit,
                } => rt.session_edit(&cursor, actor_id, edit, false),
                Request::PickLiveLayerAt { ndc_x, ndc_y } => {
                    Ok(rt.pick_live_layer_at_json(ndc_x, ndc_y))
                }
                Request::LiveLayerHitRegions { ndc_x, ndc_y } => {
                    rt.live_layer_hit_regions([ndc_x, ndc_y])
                }
                Request::ActorPose {
                    actor_id,
                    surface_id,
                } => Ok(rt.actor_pose_json(&actor_id, &surface_id)),
                Request::ActorPoseForView {
                    actor_id,
                    surface_id,
                    view,
                } => rt.view_pose_json(&actor_id, &surface_id, view),
                Request::CaptureTake {
                    actor_id,
                    surface_id,
                } => rt.capture_json(&actor_id, &surface_id),
                Request::ReplayTake {
                    actor_id,
                    surface_id,
                    take,
                } => {
                    let sim = rt.sim.as_mut().ok_or("noScene")?;
                    let frame = sim.replay_take(&actor_id, &take, |sim, sample| {
                        let resolved = sim.evaluated_main_view(sample);
                        let (main, poses) = match &resolved {
                            Some(view) => (&view.frame, &view.actors),
                            None => (&sample.frame, &sample.actors),
                        };
                        if !surface_id.is_empty()
                            && !main.surfel_instances.iter().any(|draw| {
                                sim.bundle
                                    .actors
                                    .get(draw.actor_index as usize)
                                    .is_some_and(|a| a.id == actor_id)
                                    && sim
                                        .bundle
                                        .surfels
                                        .get(draw.surfel_index as usize)
                                        .is_some_and(|s| s.id == surface_id)
                            })
                        {
                            return Err("unknownSurface".into());
                        }
                        if let Some(gpu) = &mut rt.gpu {
                            gpu.with_surface(&sim.bundle, main, |gpu| {
                                gpu.renderer.cancel_cross_form_morph();
                                if gpu.renderer.has_effects() {
                                    let size = [gpu.config.width, gpu.config.height];
                                    gpu.renderer.prepare_effects(&sim.bundle, main, poses, size);
                                }
                                Ok(())
                            })?
                            .ok_or("surfaceUnavailable")?;
                        }
                        Ok(())
                    })?;
                    rt.record_submission(frame);
                    rt.reset_pose_comparison();
                    rt.capture_json(&actor_id, &surface_id)
                }
            }
        };
        run().unwrap_or_else(|reason| json!({"ok":false, "reason":reason}).to_string())
    }

    fn view_pose_json(
        &mut self,
        actor_id: &str,
        surface_id: &str,
        view: Option<Value>,
    ) -> Result<String, String> {
        let view = match view {
            Some(view) => view,
            None => {
                if self.sim.is_none() {
                    return Err("noScene".into());
                }
                // A camera command can arrive between two draws. Derive this
                // view from the same frozen sample as the bones and parameters.
                let sample = &self.observed.as_ref().ok_or("noSample")?.frame;
                let c = sample.camera;
                json!({
                    "view_id":"main", "camera_version":sample.camera_version,
                    "target":c.target.to_array(), "yaw_rad":c.yaw_rad, "pitch_rad":c.pitch_rad,
                    "ortho_height_voxels":c.ortho_height_voxels,
                    "parallax_strength":sample.parallax_strength, "lod_bias":sample.surfel_lod_bias,
                })
            }
        };
        Ok(self.actor_pose_for_view_json(actor_id, surface_id, &view.to_string()))
    }

    fn capture_json(&mut self, actor_id: &str, surface_id: &str) -> Result<String, String> {
        let sim = self.sim.as_ref().ok_or("noScene")?;
        if self
            .gpu
            .as_ref()
            .is_some_and(|g| g.renderer.is_cross_form_morph_active())
        {
            return Err("transitionActive".into());
        }
        if !sim.bundle.actors.iter().any(|a| a.id == actor_id) {
            return Err("unknownActor".into());
        }
        let take = sim.capture_take(self.actor_sample(actor_id).ok_or("noSample")?, actor_id)?;
        let pose = self.view_pose_json(actor_id, surface_id, None)?;
        let pose: Value = serde_json::from_str(&pose).map_err(|_| "invalidResponse")?;
        if pose["ok"] != true {
            return Err(pose["reason"].as_str().unwrap_or("invalidResponse").into());
        }
        Ok(json!({"ok":true,"take":take,"pose":pose}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_export_retains_the_exact_requested_clock() {
        // Browser encoders request non-integral milliseconds. Each replay is
        // checked against this exact value before the canvas can be captured.
        for frame in 0..54 {
            let requested_ms = f64::from(frame) * 1000.0 / 30.0;
            let raw = json!({
                "op": "replayTake", "actorId": "model",
                "take": {
                    "clip": "turn", "timeMs": requested_ms,
                    "camera": { "target": [0,0,2], "yaw_rad": 0, "pitch_rad": 0, "ortho_height_voxels": 22 },
                    "overrides": {}, "variant": null
                }
            }).to_string();
            let Request::ReplayTake { take, .. } = serde_json::from_str(&raw).unwrap() else {
                unreachable!()
            };
            assert_eq!(take.time_ms, requested_ms, "frame {frame}");
        }
    }
}
