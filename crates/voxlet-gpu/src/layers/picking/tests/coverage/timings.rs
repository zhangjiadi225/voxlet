//! Opt-in same-device timings. Include GPU completion in frame times and
//! exclude the comparison readback. Cursor times exclude the host bridge.
use super::*;
use std::time::Instant;

const SIDE: u32 = 960;
const SIZE: [u32; 2] = [SIDE; 2];

fn output_view(gpu: &VoxletGpuRenderer) -> wgpu::TextureView {
    crate::pipelines::texture(
        &gpu.device,
        SIZE,
        "timing",
        gpu.surface_format,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default())
}

fn percentiles(mut samples: Vec<f64>) -> [f64; 2] {
    samples.sort_by(f64::total_cmp);
    [50, 95].map(|p| samples[(samples.len() * p).div_ceil(100) - 1])
}

// Run each case in a fresh process with VOXLET_ACTORS=1 or 4. The same
// ordinary, unmasked drawing is used by the legacy and precise queries.
// Different depths avoid a tie in the older bounds-based picker.
fn plain_playback(pick: fn(&VoxletSimulation, &VoxletGpuRenderer, u64, &str) -> bool) {
    let n = std::env::var("VOXLET_ACTORS")
        .map(|s| s.parse::<usize>().unwrap())
        .unwrap_or(1);
    assert!(matches!(n, 1 | 4));
    let (mut bundle, _) = scene();
    let camera = &mut bundle.camera_presets[0];
    camera.target = [-2., 0., 14.];
    camera.pitch_rad = 0.;
    camera.yaw_rad = 0.;
    camera.ortho_height_voxels = 16.;
    bundle.actors = (0..n)
        .map(|i| {
            let mut actor = bundle.actors[0].clone();
            actor.id = format!("instance{i}");
            actor.initial_position[1] = -(i as f32);
            actor
        })
        .collect();
    let expected = bundle.actors.last().unwrap().id.clone();
    let bytes = bundle.encode_vxc().unwrap();
    let mut sim = VoxletSimulation::new(bundle);
    sim.transparent_bg = true;
    let start = Instant::now();
    let mut gpu = VoxletGpuRenderer::new_headless(1).unwrap();
    let view = output_view(&gpu);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let setup_ms = start.elapsed().as_secs_f64() * 1000.;
    let mut frames = Vec::with_capacity(120);
    let mut phases = [
        Vec::with_capacity(120),
        Vec::with_capacity(120),
        Vec::with_capacity(120),
    ];
    let mut clicks = Vec::with_capacity(120);
    let mut first_ms = 0.;
    for i in 0..130 {
        let start = Instant::now();
        let sample = sim.step_rendered(1000. / 60.);
        let simulated = Instant::now();
        let stats = gpu.render_to_view(&sim.bundle, &sample.frame, &view, SIDE, SIDE);
        let submitted = Instant::now();
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let complete = Instant::now();
        let ms = (complete - start).as_secs_f64() * 1000.;
        assert_eq!(stats.card_instances, n);
        let click_start = Instant::now();
        let hit = pick(&sim, &gpu, sample.frame.frame_id, &expected);
        let us = click_start.elapsed().as_secs_f64() * 1e6;
        assert!(hit, "missed {expected} on frame {i}");
        if i == 0 {
            first_ms = ms;
        } else if i >= 10 {
            frames.push(ms);
            clicks.push(us);
            for (times, elapsed) in phases.iter_mut().zip([
                simulated - start,
                submitted - simulated,
                complete - submitted,
            ]) {
                times.push(elapsed.as_secs_f64() * 1000.);
            }
        }
    }
    eprintln!(
        "adapter {:?}, source {:016x}",
        gpu.adapter_info,
        voxlet_format::fnv1a_64(&bytes)
    );
    eprintln!(
        "{n}x setup ms {setup_ms:.4} first ms {first_ms:.4} hot ms {:?} pick us {:?}",
        percentiles(frames),
        percentiles(clicks)
    );
    // These are wall-clock intervals. GPU execution can overlap submission.
    eprintln!(
        "simulation / submission / wait ms {:?}",
        phases.map(percentiles)
    );
}

#[test]
#[ignore = "manual offscreen measurements"]
fn time_plain_actor_pick() {
    plain_playback(|sim, _, _, expected| {
        sim.pick_actor_at_ndc(0., 0., 1.).as_deref() == Some(expected)
    });
}

#[test]
#[ignore = "manual offscreen measurements"]
fn time_plain_layer_pick() {
    plain_playback(|sim, gpu, frame_id, expected| {
        gpu.pick_live_layer_at(&sim.bundle, frame_id, SIZE, [0.; 2])
            .unwrap()
            .is_some_and(|hit| hit.actor_id == expected && hit.part == "root")
    });
}

#[test]
#[ignore = "manual offscreen measurements"]
fn time_live_layer_controls_and_cursor_regions() {
    let Some(mut gpu) = crate::tests::new_headless_or_skip(1) else {
        return;
    };
    eprintln!("adapter {:?}", gpu.adapter_info);
    let view = output_view(&gpu);
    for n in [1, 4] {
        let (mut bundle, mut frame) = masked_scene();
        bundle.actors = (0..n)
            .map(|i| {
                let mut actor = bundle.actors[0].clone();
                actor.id = format!("instance{i}");
                actor
            })
            .collect();
        gpu.try_upload_bundle(&bundle).unwrap();
        let mut draw = frame.layer_instances[0];
        let mask = frame.layer_instances[1];
        for (name, masked, bent) in [
            ("plain", false, false),
            ("bend", false, true),
            ("mask", true, false),
            ("mask+bend", true, true),
        ] {
            draw.bend = bent.then_some([3., -2.]);
            draw.mask_bone = masked.then_some(1);
            frame.layer_instances.clear();
            for actor_index in 0..n {
                frame.layer_instances.push(EvaluatedLayer {
                    actor_index,
                    ..draw
                });
                if masked {
                    frame.layer_instances.push(EvaluatedLayer {
                        actor_index,
                        ..mask
                    });
                }
            }
            let mut times = [Vec::new(), Vec::new(), Vec::new()];
            for i in 0..45 {
                frame.frame_id += 1;
                let start = Instant::now();
                gpu.render_to_view(&bundle, &frame, &view, SIDE, SIDE);
                gpu.device
                    .poll(wgpu::PollType::wait_indefinitely())
                    .unwrap();
                let draw_ms = start.elapsed().as_secs_f64() * 1000.;
                let start = Instant::now();
                assert!(gpu
                    .pick_live_layer_at(&bundle, frame.frame_id, SIZE, [0.; 2])
                    .unwrap()
                    .is_some());
                let pick_us = start.elapsed().as_secs_f64() * 1e6;
                let start = Instant::now();
                let area = gpu
                    .live_layer_hit_regions(
                        &bundle,
                        frame.frame_id,
                        SIZE,
                        Some([164, 464, 196, 496]),
                    )
                    .unwrap();
                let region_ms = start.elapsed().as_secs_f64() * 1000.;
                assert_eq!(area.len(), 1);
                if i >= 5 {
                    times[0].push(draw_ms);
                    times[1].push(pick_us);
                    times[2].push(region_ms);
                }
            }
            let pairs = times.map(percentiles);
            let start = Instant::now();
            let full = gpu
                .live_layer_hit_regions(&bundle, frame.frame_id, SIZE, None)
                .unwrap();
            let full_ms = start.elapsed().as_secs_f64() * 1000.;
            // The mask covers [3,13) × [2,14) of 16². The 32² query straddles
            // its left edge, while bending the solid subject keeps its rim.
            let bounds = if masked {
                [3., 2., 13., 14.].map(|p| p / 16.)
            } else {
                [0., 0., 1., 1.]
            };
            assert_eq!(full, [bounds]);
            eprintln!("{n}x {name} (p50,p95) frame ms / pick us / 32x32 ms {pairs:.4?}, 960x960 ms {full_ms:.2}");
        }
    }
}
