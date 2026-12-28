use super::*;
use voxlet_format::staging::{Projection, Reveal, Staging};
use voxlet_format::VoxletLimits;

fn staged_bundle() -> VoxletWorldBundle {
    let mut world = make_surfel_bundle(skinned_sphere(2048));
    world.surfel_bindings[0].root_bone_id = Some("root".into());
    world.camera_presets[0].yaw_rad = 0.;
    world.camera_presets[0].pitch_rad = 0.;
    world.environment.staging = Some(
        serde_json::from_value(serde_json::json!({
            "duration_ms":2000,
            "surfaces":[{
                "actor":"hero", "part":"root", "trail":0.24,
                "reveal":{"kind":"path","points":[[-8,0,10],[-3,0,10],[8,0,10]]},
                "keys":[{"ms":0,"progress":0},{"ms":1000,"progress":1},{"ms":2000,"progress":0}]
            }]
        }))
        .unwrap(),
    );
    world
}

fn seek(sim: &mut VoxletSimulation, time_ms: u64) {
    sim.try_apply_packet(HostPacket::SeekTimeline {
        time_ms,
        group: None,
    })
    .unwrap();
}

fn covered(pixels: &[u8]) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 128)
        .count()
}

#[test]
fn staging_path_mask_and_noise_cut_depth_in_both_draw_modes() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = staged_bundle();
    let path = world.environment.staging.as_ref().unwrap().surfaces[0]
        .reveal
        .clone();
    for reveal in [
        path,
        Reveal::Axis {
            from: [-8., 0., 10.],
            to: [8., 0., 10.],
        },
        Reveal::Radial {
            center: [-8., 0., 10.],
            radius: 22.,
        },
        Reveal::Mask {
            size: [2, 1],
            values: vec![0, 255],
        },
        Reveal::Noise { seed: 35 },
    ] {
        world.environment.staging.as_mut().unwrap().surfaces[0].reveal = reveal.clone();
        let bytes = world.encode_vxc().unwrap();
        let decoded = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
        let mut sim = VoxletSimulation::new(decoded);
        sim.secondary_motion_enabled = false;
        sim.transparent_bg = true;
        gpu.try_upload_bundle(&sim.bundle).unwrap();
        for compute in [false, true] {
            let mut sample = |ms| {
                seek(&mut sim, ms);
                let mut snapshot = sim.evaluate_snapshot();
                snapshot.surfel_use_compute = compute;
                gpu.render_rgba8_frame(&sim.bundle, &snapshot, 128, 128)
                    .unwrap()
                    .0
            };
            assert_eq!(covered(&sample(0)), 0);
            let full = covered(&sample(1000));
            let half = sample(500);
            let partial = covered(&half);
            assert!(
                full > 1500 && partial > 10 && partial * 100 < full * 95,
                "{reveal:?} {compute}: {partial}/{full}"
            );
            eprintln!("{reveal:?} compute={compute}, partial={partial}, full={full}");
            assert_eq!(covered(&sample(1500)), partial);
            if matches!(
                reveal,
                Reveal::Path { .. } | Reveal::Axis { .. } | Reveal::Mask { .. }
            ) {
                let left = half
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| i % 128 < 64 && p[3] > 128)
                    .count();
                assert!(left * 10 > partial * 8, "wrong reveal direction");
            }
        }
    }
}

#[test]
fn staging_live_reveal_keeps_material_and_light_animation() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = staged_bundle();
    world.rigs[0].extensions = Some(voxlet_format::RigExtensions {
        params: vec![voxlet_format::RigParamSpec {
            id: "amount".into(),
            kind: voxlet_format::RigParamKind::Scalar,
            unit: String::new(),
            default_value: 0.,
            min: 0.,
            max: 1.,
            allow_action: true,
            allow_host: true,
        }],
        ..Default::default()
    });
    let stage = world.environment.staging.as_mut().unwrap();
    stage.lighting = serde_json::from_value(serde_json::json!([
        {"ms":0,"night":0,"intensity":1},
        {"ms":1000,"night":1,"intensity":0.25}
    ]))
    .unwrap();
    let track = &mut stage.surfaces[0];
    track.param = Some("amount".into());
    track.keys[1].emission = 0.2;
    track.keys[1].glow = 1.;
    track.keys[1].flow = 1.;
    let mut sim = VoxletSimulation::new(world);
    sim.transparent_bg = true;
    sim.secondary_motion_enabled = false;
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    seek(&mut sim, 500);
    let before = sim.evaluate_snapshot();
    assert_eq!(before.night_blend, 0.5);
    assert_eq!(
        before.staging.as_ref().unwrap().lighting.unwrap().intensity,
        0.625
    );
    assert_eq!(
        covered(
            &gpu.render_rgba8_frame(&sim.bundle, &before, 128, 128)
                .unwrap()
                .0
        ),
        0
    );
    sim.try_apply_packet(HostPacket::SetAgentParam {
        actor_id: "hero".into(),
        name: "amount".into(),
        value: 0.7,
    })
    .unwrap();
    let mut after = sim.evaluate_snapshot();
    let lit = gpu
        .render_rgba8_frame(&sim.bundle, &after, 128, 128)
        .unwrap()
        .0;
    let key = &mut after
        .staging
        .as_mut()
        .unwrap()
        .surfaces
        .get_mut(&(0, 0))
        .unwrap()
        .1;
    assert_eq!(key.progress, 0.7);
    assert_eq!(key.glow, 0.5);
    key.glow = 0.;
    key.emission = 0.;
    key.flow = 0.;
    let dim = gpu
        .render_rgba8_frame(&sim.bundle, &after, 128, 128)
        .unwrap()
        .0;
    assert!(covered(&lit) > 500);
    assert_eq!(covered(&lit), covered(&dim));
    assert_ne!(lit, dim);
}

#[test]
fn staging_backdrop_screen_is_fixed_panorama_wraps_with_yaw() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    for projection in [Projection::Screen, Projection::Panorama] {
        let mut world = make_card_test_bundle();
        world.actors[0].initial_position = [1000., 20., 0.];
        for (i, px) in world.cards[0].rgba_frames[0]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            *px = [((i % 16) * 15) as u8, ((i / 16) * 15) as u8, 90, 255];
        }
        world.environment.staging = Some(Staging {
            backdrop: Some(voxlet_format::staging::Backdrop {
                actor: "pet_0".into(),
                projection,
            }),
            ..Default::default()
        });
        let mut sim = VoxletSimulation::new(world);
        sim.transparent_bg = true;
        gpu.try_upload_bundle(&sim.bundle).unwrap();
        let mut snap = sim.evaluate_snapshot();
        let mut render = |yaw| {
            snap.camera.yaw_rad = yaw;
            gpu.render_rgba8_frame(&sim.bundle, &snap, 128, 96)
                .unwrap()
                .0
        };
        let zero = render(0.);
        let quarter = render(std::f32::consts::FRAC_PI_2);
        let full = render(std::f32::consts::TAU);
        assert_eq!(covered(&zero), 128 * 96);
        assert_eq!(zero == quarter, projection == Projection::Screen);
        assert_eq!(zero, full);
    }
}

#[test]
fn staging_many_tracks_preserve_budget_and_lod_identity() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = staged_bundle();
    let tracks = &mut world.environment.staging.as_mut().unwrap().surfaces;
    tracks[0].reveal = Reveal::Path {
        points: vec![[-8., 0., 10.], [8., 0., 10.]],
    };
    for i in 1..27 {
        let mut actor = world.actors[0].clone();
        actor.id = format!("copy{i}");
        let mut track = tracks[0].clone();
        track.actor.clone_from(&actor.id);
        track.keys.truncate(1);
        world.actors.push(actor);
        tracks.push(track);
    }
    world.validate_limits(&VoxletLimits::default()).unwrap();
    gpu.try_upload_bundle(&world).unwrap();
    gpu.set_max_surfel_points_per_frame(633);
    let mut sim = VoxletSimulation::new(world);
    sim.transparent_bg = true;
    sim.secondary_motion_enabled = false;
    seek(&mut sim, 500);
    let mut frame = sim.evaluate_snapshot();
    assert_eq!(frame.staging.as_ref().unwrap().surfaces.len(), 27);
    let mut capture = |compute| {
        frame.surfel_use_compute = compute;
        let (rgba, stats) = gpu
            .render_rgba8_frame(&sim.bundle, &frame, 128, 128)
            .unwrap();
        assert_eq!(stats.surfel_instances, 1);
        assert_eq!(stats.active_surfels, 633);
        assert_eq!(stats.surfel_compute_draws, usize::from(compute));
        rgba
    };
    let direct = capture(false);
    let compute = capture(true);
    let mut union = 0;
    let mut intersection = 0;
    for (a, b) in direct
        .as_chunks::<4>()
        .0
        .iter()
        .zip(compute.as_chunks::<4>().0)
    {
        union += usize::from(a[3] > 0 || b[3] > 0);
        intersection += usize::from(a[3] > 0 && b[3] > 0);
    }
    eprintln!(
        "surface reveal coverage on {:?}: {intersection}/{union} pixels in both paths",
        gpu.adapter_info
    );
    assert!(union > 500 && intersection * 100 >= union * 98);
}
