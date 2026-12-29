use super::*;

#[test]
fn rejected_steps_leave_one_shot_layers_and_effect_lifetimes_intact() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = scene();
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    gpu.apply_effect_command(&sim.bundle, effects()).unwrap();
    let output = Output::new(&gpu);
    let start = sim.step_rendered(250.);
    output.play(&mut gpu, &sim.bundle, &start);
    let submission = gpu.live_layer_submission().unwrap();
    let end = sim.preview_rendered(12_000.);
    let advance = |gpu: &mut VoxletGpuRenderer| {
        gpu.advance_replay_frame(&sim.bundle, &end.frame, &end.actors)
    };

    gpu.set_view_effects(&[0.; crate::VIEW_EFFECT_STRIDE])
        .unwrap();
    assert!(!advance(&mut gpu));
    assert!(gpu.has_effects() && gpu.has_pending_view_effects());
    gpu.set_view_effects(&[]).unwrap();
    gpu.prepare_effects(&sim.bundle, &start.frame, &start.actors, SIZE);
    assert!(gpu.has_pending_view_effects());
    assert!(!advance(&mut gpu));
    assert!(gpu.has_effects() && gpu.has_pending_view_effects());
    assert_eq!(gpu.live_layer_submission(), Some(submission));

    output.play(&mut gpu, &sim.bundle, &start);
    let submission = gpu.live_layer_submission().unwrap();
    let mut changed = end.frame.clone();
    changed.pixel_upscale_override = Some(2);
    assert!(!gpu.advance_replay_frame(&sim.bundle, &changed, &end.actors));
    assert_eq!(gpu.pixel_upscale, 1);
    changed.pixel_upscale_override = None;
    changed.shatter_amount = 0.3;
    assert!(!gpu.advance_replay_frame(&sim.bundle, &changed, &end.actors));
    assert!(gpu.has_effects());
    assert!(advance(&mut gpu));
    assert!(!gpu.has_effects());
    assert_eq!(gpu.live_layer_submission(), Some(submission));

    sim.apply_packet(HostPacket::SetSpeechBubble {
        actor_id: "pet_0".into(),
        text: "Hi".into(),
        emoji: None,
        duration_ms: 500,
    });
    let bubble = sim.step_rendered(25.);
    assert!(!gpu.advance_replay_frame(&sim.bundle, &bubble.frame, &bubble.actors));
}

#[test]
#[ignore = "manual offscreen comparison"]
fn time_four_actor_replay_to_four_seconds() {
    use std::time::Instant;
    const N: u32 = 960;
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = performance::world();
    for (id, x) in [("left", -12.), ("right", 12.)] {
        let mut actor = world.actors[1].clone();
        actor.id = id.into();
        actor.initial_position[0] = x;
        world.actors.push(actor);
    }
    gpu.try_upload_bundle(&world).unwrap();
    let target = crate::pipelines::texture(
        &gpu.device,
        [N; 2],
        "replay",
        gpu.surface_format,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let view = target.create_view(&Default::default());
    let mut run = |skip: bool| {
        let mut sim = performance::stage(&world);
        gpu.apply_effect_command(&sim.bundle, effects()).unwrap();
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let start = Instant::now();
        // 160 original input steps and one final zero-time presentation.
        for i in 0..=160 {
            let sample = if i == 160 {
                sim.evaluate_rendered()
            } else {
                sim.step_rendered(25.)
            };
            if skip && i < 160 {
                assert!(gpu.advance_replay_frame(&sim.bundle, &sample.frame, &sample.actors));
            } else {
                gpu.prepare_effects(&sim.bundle, &sample.frame, &sample.actors, [N; 2]);
                gpu.render_to_view(&sim.bundle, &sample.frame, &view, N, N);
            }
        }
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.;
        assert_eq!(sim.time_ms, 4000);
        let rgba = readback_texture_rgba8(&gpu.device, &gpu.queue, &target, N, N).unwrap();
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        (ms, rgba)
    };
    // Warm both paths, then alternate order. Exclude readback and comparison.
    let mut times = [Vec::new(), Vec::new()];
    for i in 0..8 {
        let (a, expected) = run(i % 2 == 1);
        let (b, actual) = run(i % 2 == 0);
        assert!(actual == expected, "replay changed output on pair {i}");
        if i > 0 {
            times[i % 2].push(a);
            times[1 - i % 2].push(b);
        }
    }
    for (name, mut samples) in ["full", "skip"].into_iter().zip(times) {
        samples.sort_by(f64::total_cmp);
        eprintln!("{name} ms median {:.3}, samples {samples:.3?}", samples[3]);
    }
}
