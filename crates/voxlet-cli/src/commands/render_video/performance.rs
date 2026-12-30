//! One recorded manual step produces exactly one output frame. The encoder
//! clock is independent of the simulation clock, which may pause or rewind.
//! Bundles own all geometry. This file carries control inputs only.

use super::{storyboard, DispatchCtx};
use serde::Deserialize;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use voxlet_format::VoxletLimits;
use voxlet_gpu::{EffectCommand, VIEW_EFFECT_STRIDE};
use voxlet_sim::{observation::ObservedFrame, packet::HostPacket};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Performance {
    version: u32,
    pub fps: u32,
    pub width: u32,
    pub height: u32,
    #[serde(default = "native_scale")]
    pub upscale: u32,
    #[serde(default)]
    pub transparent: bool,
    pub frames: Vec<Step>,
}

fn native_scale() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Step {
    dt_ms: f32,
    #[serde(default)]
    packets: Vec<HostPacket>,
    #[serde(default)]
    effects: Vec<EffectCommand>,
    #[serde(default)]
    view_effects: Vec<f32>,
}

impl Performance {
    pub fn load(path: &Path) -> Result<Self, String> {
        Self::read(path).map_err(|e| format!("invalid performance '{}': {e}", path.display()))
    }

    fn read(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        let limits = VoxletLimits::default();
        let budget = limits.max_uncompressed_bytes as u64;
        if !meta.is_file() || meta.len() > budget {
            return Err(format!(
                "expected a regular JSON file of at most {budget} bytes"
            ));
        }
        let recording: Self = serde_json::from_reader(BufReader::new(file.take(budget + 1)))
            .map_err(|e| e.to_string())?;
        if recording.version != 1 {
            return Err(format!("unsupported version {}", recording.version));
        }
        if recording.frames.is_empty() || !(1..=120).contains(&recording.fps) {
            return Err("expected at least one frame and fps in 1..=120".into());
        }
        // The native renderer requests wgpu's default device limits. Refuse
        // invalid dimensions before creating textures or publishing outputs.
        let max = wgpu::Limits::default().max_texture_dimension_2d;
        if !(16..=max).contains(&recording.width)
            || !(16..=max).contains(&recording.height)
            || !(1..=8).contains(&recording.upscale)
        {
            return Err(format!(
                "expected dimensions in 16..={max} and upscale in 1..=8"
            ));
        }
        for (i, frame) in recording.frames.iter().enumerate() {
            if !frame.dt_ms.is_finite() || frame.dt_ms < 0. {
                return Err(format!("frames[{i}].dtMs must be finite and nonnegative"));
            }
            if !frame.view_effects.len().is_multiple_of(VIEW_EFFECT_STRIDE)
                || frame.view_effects.len() / VIEW_EFFECT_STRIDE > limits.max_instances_per_frame
            {
                return Err(format!(
                    "frames[{i}].viewEffects has invalid instance count or stride"
                ));
            }
        }
        Ok(recording)
    }

    pub fn duration_ms(&self) -> u64 {
        let fps = u64::from(self.fps);
        (self.frames.len() as u64 * 1000 + fps / 2) / fps
    }
}

impl DispatchCtx<'_> {
    pub(super) fn replay(&mut self, step: Step) -> Result<ObservedFrame, String> {
        for (idx, packet) in step.packets.into_iter().enumerate() {
            let removed = match &packet {
                HostPacket::SpawnActor { .. }
                    if self.sim.bundle.actors.len() >= VoxletLimits::default().max_actors =>
                {
                    return Err(format!("packets[{idx}]: scene actor limit reached"));
                }
                HostPacket::DespawnActor { actor_id } => Some(actor_id.clone()),
                _ => None,
            };
            storyboard::apply_checked(self.sim, packet)
                .map_err(|e| format!("packets[{idx}]: {e}"))?;
            if let Some(actor_id) = removed {
                self.renderer.forget_actor_effects(&actor_id);
            }
        }
        // Resolve endpoints against this frame's actual cast, including any
        // actors spawned above. A standalone preflight cannot see this state.
        for (idx, command) in step.effects.into_iter().enumerate() {
            self.renderer
                .apply_effect_command(&self.sim.bundle, command)
                .map_err(|e| format!("effects[{idx}]: {e}"))?;
        }
        self.renderer
            .set_view_effects(&step.view_effects)
            .map_err(|e| format!("viewEffects: {e}"))?;

        // Match the live stepDeterministic path, including fractional deltas,
        // explicit stepping while paused and camera-dependent rig drivers.
        let sample = if step.dt_ms > 0. {
            let paused = self.sim.paused;
            self.sim.paused = false;
            let sample = self.sim.step_rendered(step.dt_ms);
            self.renderer.advance_cross_form_morph(
                step.dt_ms,
                self.sim.curve_p1,
                self.sim.curve_p2,
                self.sim.morph_arc_strength,
            );
            self.sim.paused = paused;
            sample
        } else {
            self.sim.evaluate_rendered()
        };
        let frame = self.main_view(sample);
        self.sim.drain_events();
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::render_video::{parse_args, run, VideoClock};
    use serde_json::json;
    use std::fs;
    use voxlet_compiler::media::storage::ScratchDir;
    use voxlet_gpu::VoxletGpuRenderer;
    use voxlet_sim::VoxletSimulation;

    #[test]
    fn recorded_frame_count_and_deltas_are_independent_of_encode_duration() {
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let path = dir.path().join("show.json");
        let mut data = json!({
            "version":1, "fps":60,"width":63,"height":55,
            "frames":[{"dtMs":0},{"dtMs":16.6666666667},{"dtMs":0},{"dtMs":50.25}]
        });
        fs::write(&path, data.to_string()).unwrap();
        let recording = Performance::load(&path).unwrap();
        assert_eq!(recording.duration_ms(), 67);
        assert_eq!(recording.frames.len(), 4);
        assert_eq!(recording.frames[1].dt_ms, 1000.0_f32 / 60.);
        assert_eq!(recording.upscale, 1);
        assert!(!recording.transparent);
        for (pointer, invalid) in [
            ("/version", json!(2)),
            ("/fps", json!(0)),
            ("/height", json!(u32::MAX)),
            ("/frames", json!([])),
            ("/frames/1/dtMs", json!(-1)),
            ("/frames/0", json!({"dtMs":0,"viewEffects":[0,1]})),
            ("/frames/0", json!({"dtMs":0,"packets":[{"cmd":"bad"}]})),
            ("/frames/0", json!({"dtMs":0,"effects":[{"op":"grade"}]})),
            ("/frames/0", json!({"dtMs":0,"image":[]})),
        ] {
            let value = data.pointer_mut(pointer).unwrap();
            let original = std::mem::replace(value, invalid);
            fs::write(&path, data.to_string()).unwrap();
            assert!(Performance::load(&path).is_err(), "{pointer}");
            *data.pointer_mut(pointer).unwrap() = original;
        }
        let mut args: Vec<_> = [
            "stage.vxc",
            "--out",
            "frames",
            "--performance",
            "show.json",
            "--effects",
            "fx.json",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert!(parse_args(&args).is_ok());
        args.extend(["--storyboard".into(), "board.json".into()]);
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn replay_matches_manual_fractional_steps_and_exact_camera_while_paused() {
        let mut renderer = match VoxletGpuRenderer::new_headless(1) {
            Ok(gpu) => gpu,
            Err(voxlet_gpu::GpuError::NoAdapter) => return,
            Err(e) => panic!("{e}"),
        };
        let bundle = super::super::tests::pixel_scene();
        let mut sim = VoxletSimulation::new(bundle);
        let mut context = DispatchCtx {
            sim: &mut sim,
            renderer: &mut renderer,
            clock: VideoClock::Exact,
            storyboard_dir: None,
        };
        let step = serde_json::from_value(json!({
            "dtMs":16.66666667,
            "packets":[{"cmd":"setPaused","paused":true},
                {"cmd":"setCamera","target":[1,2,3],"yaw_rad":0.24,"pitch_rad":0.33,"ortho_height_voxels":90},
                {"cmd":"setActorParticles","actor_id":"*","motion":"eclipse","progress":0.42}],
        })).unwrap();
        let selected = context.replay(step).unwrap();
        assert_eq!(selected.frame.time_ms, 17);
        assert!(context.sim.paused);
        assert_eq!(selected.frame.camera.target.to_array(), [1., 2., 3.]);
        assert_eq!(selected.frame.actor_particles[0].progress, 0.42);
        for _ in 0..2 {
            let step = serde_json::from_value(json!({"dtMs":16.66666667})).unwrap();
            context.replay(step).unwrap();
        }
        assert_eq!(context.sim.time_ms, 50);
        let seek = serde_json::from_value(
            json!({"dtMs":0,"packets":[{"cmd":"seekTimeline","time_ms":12}]}),
        )
        .unwrap();
        assert_eq!(context.replay(seek).unwrap().frame.time_ms, 12);
    }

    #[test]
    fn records_reapply_effects_preserve_view_batches_and_publish_only_complete_frames() {
        if matches!(
            VoxletGpuRenderer::new_headless(1),
            Err(voxlet_gpu::GpuError::NoAdapter)
        ) {
            return;
        }
        let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let scene = dir.path().join("demo.vxc");
        let path = dir.path().join("show.json");
        let effects = dir.path().join("init.json");
        let dest = dir.path().join("frames");
        fs::write(
            &scene,
            super::super::tests::pixel_scene().encode_vxc().unwrap(),
        )
        .unwrap();
        fs::write(&effects, r#"[{"op":"grade","grade":{"brightness":0.5}}]"#).unwrap();
        let mut data = json!({
            "version":1, "fps":60,"width":63,"height":55,
            "frames":[
                {"dtMs":0},
                {"dtMs":0,"viewEffects":[0.5,0.5,0.5,0,0,0.5,1,0,0,1,0,1,1,0,0,std::f32::consts::TAU]},
                {"dtMs":0},
                {"dtMs":0,"effects":[{"op":"grade","grade":null}]},
            ]
        });
        fs::write(&path, data.to_string()).unwrap();
        let args = vec![
            scene.display().to_string(),
            "--performance".into(),
            path.display().to_string(),
            "--out".into(),
            dest.display().to_string(),
            "--effects".into(),
            effects.display().to_string(),
        ];
        run(&args).unwrap();
        let frame = |i: usize| fs::read(dest.join(format!("frame_{i:05}.png"))).unwrap();
        let original = frame(0);
        let first = image::load_from_memory(&original).unwrap();
        assert_eq!((first.width(), first.height()), (63, 55));
        assert_ne!(original, frame(1));
        assert_eq!(original, frame(2));
        assert_ne!(original, frame(3));
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 4);
        data["frames"][0]["effects"] = json!([{"op":"grade","grade":null}]);
        data["frames"][3]["packets"] = json!([{
            "cmd":"setActorParticles","actor_id":"missing","motion":"wind","progress":0.5
        }]);
        fs::write(&path, data.to_string()).unwrap();
        let err = run(&args).unwrap_err();
        assert!(
            err.contains("frames[3]") && err.contains("packets[0]"),
            "{err}"
        );
        assert_eq!(original, frame(0));
    }
}
