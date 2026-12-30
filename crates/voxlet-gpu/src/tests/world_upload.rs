use super::{make_surfel_bundle, new_headless_or_skip, skinned_sphere, VoxletSimulation};

#[test]
fn playback_reuses_only_identical_points_and_keeps_edits_separate() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_surfel_bundle(skinned_sphere(2048));
    let mut second = world.surfels[0].clone();
    second.id.push_str("_other");
    world.surfels.push(second);
    gpu.try_upload_bundle(&world).unwrap();
    let original = gpu.surfel_state.assets[0].points_buf.clone();
    let replaced = gpu.surfel_state.assets[1].points_buf.clone();
    // A fresh decode owns a different allocation. The same words can move
    // slots or change their bounds without re-uploading point data.
    world.surfels.reverse();
    world.surfels[0].points[1024][2] ^= 0xff;
    world.surfels[1].points = world.surfels[1].points.to_vec().into();
    world.surfels[1].bounds_min[0] -= 0.25;
    gpu.try_upload_bundle(&world).unwrap();
    assert_ne!(gpu.surfel_state.assets[0].points_buf, replaced);
    assert_eq!(gpu.surfel_state.assets[1].points_buf, original);
    assert_eq!(
        gpu.surfel_state.assets[1].bounds_min,
        world.surfels[1].bounds_min
    );
    let stats = gpu.try_upload_editable_report(&world).unwrap();
    assert_eq!(stats.allocated, 2);
    assert_ne!(gpu.surfel_state.assets[1].points_buf, original);
    assert_eq!(gpu.try_upload_editable(&world).unwrap(), 2);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn offscreen_submission_window_stays_bounded_across_uploads() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let world = make_surfel_bundle(skinned_sphere(2048));
    let snap = VoxletSimulation::new(world.clone()).evaluate_snapshot();
    let window = crate::readback::MAX_FRAMES_IN_FLIGHT;
    for _ in 0..2 {
        gpu.try_upload_bundle(&world).unwrap();
        for _ in 0..window * 2 {
            gpu.advance_headless_frame(&world, &snap);
            assert!((1..=window).contains(&gpu.pending_frames.len()));
        }
    }
}

#[test]
fn pose_delta_preserves_the_prototype_and_reverse_seek() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let world = make_surfel_bundle(skinned_sphere(8192));
    gpu.try_upload_bundle(&world).unwrap();
    let points = gpu.surfel_state.assets[0].points_buf.clone();
    let mut snap = VoxletSimulation::new(world.clone()).evaluate_snapshot();
    let rest = gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0;
    let initial = snap.surfel_skin_matrices[1][0][3];
    snap.surfel_skin_matrices[1][0][3] += 5.;
    let posed = gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0;
    assert_ne!(rest, posed);
    assert_eq!(
        gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0,
        posed
    );
    snap.surfel_skin_matrices[1][0][3] = initial;
    assert_eq!(
        gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0,
        rest
    );
    assert_eq!(gpu.surfel_state.assets[0].points_buf, points);
}

#[test]
fn editable_gpu_ranges_match_full_frame_and_preserve_morph_endpoints() {
    let Some(mut renderer) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_surfel_bundle(skinned_sphere(8192));
    let snap = VoxletSimulation::new(world.clone()).evaluate_snapshot();
    let init = renderer.try_upload_editable_report(&world).unwrap();
    assert_eq!((init.allocated, init.point_bytes), (1, 8192 * 16));
    let original = renderer
        .render_rgba8_frame(&world, &snap, 128, 128)
        .unwrap()
        .0;
    for range in [0..1024, 2048..4096] {
        for point in &mut world.surfels[0].points[range] {
            point[2] ^= 0x00ff_ffff;
        }
    }
    let stat = renderer.try_upload_editable_report(&world).unwrap();
    assert_eq!(
        (stat.patched, stat.point_writes, stat.point_bytes),
        (1, 2, 3072 * 16)
    );
    let edited = renderer
        .render_rgba8_frame(&world, &snap, 128, 128)
        .unwrap()
        .0;
    assert_ne!(edited, original);
    let endpoint = renderer
        .capture_primary_surfel_endpoint(&world, &snap)
        .unwrap();
    world.surfels[0].points[0][2] ^= 1;
    assert_eq!(
        renderer
            .try_upload_editable_report(&world)
            .unwrap()
            .allocated,
        1
    );
    assert!(!crate::surfel_rt::AssetRef::ptr_eq(
        &endpoint.asset,
        &renderer.surfel_state.assets[0]
    ));
    world.surfels[0].points[0][2] ^= 1;
    renderer.try_upload_bundle(&world).unwrap();
    assert_eq!(
        edited,
        renderer
            .render_rgba8_frame(&world, &snap, 128, 128)
            .unwrap()
            .0
    );
}

#[test]
fn paint_checks_every_old_word_before_writing_and_keeps_the_resident_scene() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_surfel_bundle(skinned_sphere(8192));
    gpu.try_upload_editable_report(&world).unwrap();
    let before = gpu.surfel_state.assets[0].points_buf.clone();
    let snap = VoxletSimulation::new(world.clone()).evaluate_snapshot();
    let first = gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0;
    let surface = &mut world.surfels[0];
    let mut prior = Vec::new();
    for i in (0..surface.points.len()).step_by(2) {
        prior.push((i, surface.points[i]));
        surface.points[i][2] ^= 0x00ff_ffff;
    }
    let last = prior.last_mut().unwrap();
    last.1[2] ^= 1;
    assert!(gpu
        .try_patch_surface_materials(0, surface, &prior)
        .is_none());
    prior.last_mut().unwrap().1[2] ^= 1;
    let report = gpu.try_patch_surface_materials(0, surface, &prior).unwrap();
    assert_eq!(report.point_writes, 64);
    assert_eq!(gpu.surfel_state.assets[0].points_buf, before);
    let edited = gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0;
    assert_ne!(edited, first);
    let endpoint = gpu.capture_primary_surfel_endpoint(&world, &snap).unwrap();
    let resident = world.surfels[0].points[0];
    world.surfels[0].points[0][2] ^= 1;
    assert!(gpu
        .try_patch_surface_materials(0, &world.surfels[0], &[(0, resident)])
        .is_none());
    drop(endpoint);
    world.surfels[0].points[0] = resident;
    assert_eq!(gpu.try_upload_editable_report(&world).unwrap().unchanged, 1);
    gpu.try_upload_bundle(&world).unwrap();
    assert_eq!(
        gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0,
        edited
    );
}

#[test]
#[ignore = "manual GPU upload measurement, requires a hardware adapter"]
fn measure_single_point_upload() {
    let mut renderer = new_headless_or_skip(1).expect("GPU required");
    let mut world = make_surfel_bundle(skinned_sphere(300_000));
    for editable in [false, true] {
        renderer.try_upload_editable_report(&world).unwrap();
        renderer.queue.submit([]);
        renderer
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let start = std::time::Instant::now();
        for _ in 0..20 {
            world.surfels[0].points[150_000][2] ^= 1;
            if editable {
                let stat = renderer.try_upload_editable_report(&world).unwrap();
                assert_eq!((stat.patched, stat.point_bytes), (1, 16));
            } else {
                renderer.try_upload_bundle(&world).unwrap();
            }
            renderer.queue.submit([]);
            renderer
                .device
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
        }
        eprintln!("editable={editable} 300000 points, 20 uploads + queue waits, point bytes/op={}, mean={:?}", if editable {16} else {300_000*16}, start.elapsed()/20);
    }
}

#[test]
fn batch_rejects_a_retained_last_surface_before_touching_the_first() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut world = make_surfel_bundle(skinned_sphere(8192));
    let mut other = world.surfels[0].clone();
    other.id.push_str("-second");
    world.surfels.push(other);
    gpu.try_upload_editable(&world).unwrap();
    let snap = VoxletSimulation::new(world.clone()).evaluate_snapshot();
    let frame = gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0;
    let mut next = world.clone();
    let prior: Vec<_> = next
        .surfels
        .iter_mut()
        .map(|asset| {
            let words = asset.points.iter().copied().enumerate().collect::<Vec<_>>();
            for point in &mut asset.points {
                point[2] ^= 0x00ff_ffff;
            }
            words
        })
        .collect();
    let batch = || {
        next.surfels
            .iter()
            .enumerate()
            .map(|(i, asset)| (i, asset, prior[i].as_slice()))
    };
    let retained = gpu.surfel_state.assets[1].clone();
    assert!(gpu.try_patch_surface_batch(batch()).is_none());
    assert_eq!(
        gpu.render_rgba8_frame(&world, &snap, 128, 128).unwrap().0,
        frame
    );
    drop(retained);
    let stats = gpu.try_patch_surface_batch(batch()).unwrap();
    assert_eq!(
        (stats.patched, stats.point_writes, stats.point_bytes),
        (2, 2, 2 * 8192 * 16)
    );
    let changed = gpu.render_rgba8_frame(&next, &snap, 128, 128).unwrap().0;
    assert_ne!(changed, frame);
    gpu.try_upload_bundle(&next).unwrap();
    assert_eq!(
        gpu.render_rgba8_frame(&next, &snap, 128, 128).unwrap().0,
        changed
    );
}

#[test]
fn same_resolution_card_releases_surface_targets_and_can_return_to_3d() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let world = make_surfel_bundle(skinned_sphere(8192));
    let mut snap = VoxletSimulation::new(world.clone()).evaluate_snapshot();
    snap.surfel_use_compute = true;
    gpu.try_upload_editable(&world).unwrap();
    let before = gpu.estimated_scene_bytes();
    assert!(gpu.last_render_stats().is_none());
    let (original, stats) = gpu.render_rgba8_frame(&world, &snap, 384, 384).unwrap();
    assert!(stats.active_surfels > 0);
    assert!(gpu.targets.as_ref().unwrap().ewa.is_some());
    assert!(gpu.surfel_state.pretransformed_buf.is_some());
    assert!(gpu.estimated_scene_bytes() >= before + 384 * 384 * 52);

    let mut idle = snap.clone();
    idle.surfel_instances.clear();
    for _ in 0..119 {
        gpu.advance_headless_frame(&world, &idle);
    }
    assert!(gpu.surfel_state.pretransformed_buf.is_some());
    gpu.advance_headless_frame(&world, &idle);
    assert!(gpu.surfel_state.pretransformed_buf.is_none());
    gpu.render_rgba8_frame(&world, &snap, 384, 384).unwrap();
    assert!(gpu.surfel_state.pretransformed_buf.is_some());

    let card = super::make_card_test_bundle();
    gpu.try_upload_bundle(&card).unwrap();
    assert!(gpu.last_render_stats().is_none());
    assert!(gpu.surfel_state.pretransformed_buf.is_none());
    assert!(gpu.targets.as_ref().unwrap().ewa.is_none());
    let snap2 = VoxletSimulation::new(card.clone()).evaluate_snapshot();
    gpu.render_rgba8_frame(&card, &snap2, 384, 384).unwrap();
    assert_eq!(gpu.last_render_stats().unwrap().active_surfels, 0);
    gpu.try_upload_bundle(&world).unwrap();
    assert_eq!(
        gpu.render_rgba8_frame(&world, &snap, 384, 384).unwrap().0,
        original
    );
}

#[test]
fn sparse_expression_can_wake_and_return_without_replacing_its_skin_or_points() {
    use voxlet_format::{SurfelMorphDelta, SurfelMorphTable, SurfelMorphTarget};
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut asset = skinned_sphere(4096);
    asset.morph_table = Some(SurfelMorphTable {
        max_influences_per_point: 1,
        targets: vec![SurfelMorphTarget {
            name: "crease".into(),
            max_displacement: 4.,
            deltas: (0..256)
                .map(|point_index| SurfelMorphDelta {
                    point_index,
                    pos_delta: [4., 0., 0.],
                    normal_delta: [0.; 3],
                    radius_delta: 0.,
                })
                .collect(),
        }],
    });
    let world = make_surfel_bundle(asset);
    gpu.try_upload_bundle(&world).unwrap();
    let resident = gpu.surfel_state.assets[0].clone();
    let mut snap = VoxletSimulation::new(world.clone()).evaluate_snapshot();
    assert_eq!(snap.surfel_morph_weights, [0.]);
    for compute in [false, true] {
        snap.surfel_use_compute = compute;
        let mut render = |weight, shatter| {
            snap.surfel_morph_weights[0] = weight;
            snap.shatter_amount = shatter;
            gpu.render_rgba8_frame(&world, &snap, 192, 192).unwrap().0
        };
        let rest = render(0., 0.);
        let awake = render(1., 0.);
        assert_ne!(awake, rest);
        assert_ne!(render(1., 0.48), awake);
        assert_eq!(render(1., 0.), awake);
        assert_eq!(render(0., 0.), rest);
    }
    let current = &gpu.surfel_state.assets[0];
    assert_eq!(resident.points_buf, current.points_buf);
    assert_eq!(resident.skin_buf, current.skin_buf);
    assert_eq!(resident.morph_data_buf, current.morph_data_buf);
}
