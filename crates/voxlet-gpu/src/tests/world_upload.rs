use super::{make_surfel_bundle, new_headless_or_skip, skinned_sphere, VoxletSimulation};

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
        renderer.device.poll(wgpu::Maintain::Wait);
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
            renderer.device.poll(wgpu::Maintain::Wait);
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
