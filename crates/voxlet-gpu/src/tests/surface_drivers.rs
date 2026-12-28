use super::*;
use glam::Vec3;
use voxlet_format::{
    ClipExtensions, DiscreteAppearanceTrack, RigDriverCombine, RigDriverInput, RigDriverSample,
    RigDriverSampleValue, RigDriverScope, RigDriverSpec, RigDriverTarget, RigExtensions,
    RigMaterialEntry, RigParamKind, RigParamSpec, SurfelMorphDelta, SurfelMorphTable,
    SurfelMorphTarget,
};
use voxlet_sim::ViewSpec;

fn surface_fixture(wide: bool) -> VoxletSimulation {
    let mut asset = skinned_sphere(1024);
    let target = |name: &str, delta: [f32; 3]| SurfelMorphTarget {
        name: name.into(),
        max_displacement: 5.,
        deltas: (0..1024)
            .map(|point_index| SurfelMorphDelta {
                point_index,
                pos_delta: delta,
                normal_delta: [0.05, 0., 0.],
                radius_delta: 0.1,
            })
            .collect(),
    };
    asset.morph_table = Some(SurfelMorphTable {
        targets: vec![target("slide", [4., 0., 0.]), target("lift", [0., 0., 4.])],
        max_influences_per_point: 2,
    });
    let mut bundle = make_surfel_bundle(asset);
    bundle.camera_presets[0].yaw_rad = 0.;
    bundle.camera_presets[0].pitch_rad = 0.;
    let binding = &mut bundle.surfel_bindings[0];
    binding.root_bone_id = Some("root".into());
    let rig = &mut bundle.rigs[0];
    if wide {
        let skin = bundle.surfels[0].skin.as_mut().unwrap();
        for i in 2..=256 {
            let mut joint = rig.bones[0].clone();
            joint.id = format!("joint{i}");
            if i == 256 {
                joint.rest_offset[0] = 2.;
            }
            rig.bones.push(joint);
            skin.joint_palette.push(i);
            skin.bone_local_bounds.push(([-8., -8., 2.], [8., 8., 18.]));
            skin.bone_weighted_centroids.push([0.; 4]);
            binding
                .inverse_bind_matrices
                .push(Mat4::IDENTITY.to_cols_array());
        }
        skin.influences.fill([0, 255]);
        skin.extended_joints = vec![[256, 0, 0, 0]; 1024];
    }
    let driver = |name: &str, ti: u16| RigDriverSpec {
        id: name.into(),
        scope: RigDriverScope::ActorShared,
        input: RigDriverInput::Param { param_index: ti },
        target: RigDriverTarget::MorphWeight {
            surfel_index: 0,
            target_index: ti,
        },
        combine: RigDriverCombine::Exclusive,
        samples: [0., 1.]
            .map(|value| RigDriverSample {
                input: value,
                value: RigDriverSampleValue::Scalar { value },
            })
            .to_vec(),
    };
    rig.extensions = Some(RigExtensions {
        params: ["slide", "lift"]
            .map(|name| RigParamSpec {
                id: name.into(),
                kind: RigParamKind::Scalar,
                unit: String::new(),
                default_value: 0.,
                min: 0.,
                max: 1.,
                allow_action: true,
                allow_host: true,
            })
            .to_vec(),
        drivers: vec![driver("slide", 0), driver("lift", 1)],
        materials: vec![RigMaterialEntry {
            id: "green".into(),
            rgb: [20, 220, 70],
            roughness: 0.4,
            metallic: 0.,
            emissive: 0.,
        }],
        clip_extensions: [(
            "idle".into(),
            ClipExtensions {
                appearance_tracks: vec![DiscreteAppearanceTrack {
                    bone_id: "root".into(),
                    visibility_keys: vec![(0.75, false)],
                    material_keys: vec![(0.5, 0)],
                }],
                ..Default::default()
            },
        )]
        .into(),
        ..Default::default()
    });
    let mut sim = VoxletSimulation::new(bundle);
    sim.secondary_motion_enabled = false;
    sim.transparent_bg = true;
    sim
}

fn set_param(sim: &mut VoxletSimulation, actor: &str, name: &str, value: f32) {
    sim.try_apply_packet(HostPacket::SetAgentParam {
        actor_id: actor.into(),
        name: name.into(),
        value,
    })
    .unwrap();
}

fn center(rgba: &[u8], width: usize) -> (f32, f32) {
    let mut count = 0;
    let mut x = 0;
    let mut y = 0;
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if px[3] > 128 {
            count += 1;
            x += i % width;
            y += i / width;
        }
    }
    assert!(count > 200);
    (x as f32 / count as f32, y as f32 / count as f32)
}

#[test]
fn compute_preserves_sheared_and_high_aspect_disc_coverage() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut asset = skinned_sphere(1);
    let mut dot = asset.unpack_point(asset.points[0]);
    dot.pos = [0., 0., 10.];
    dot.normal = [0., -1., 0.];
    asset.points[0] = voxlet_format::SurfelAsset::pack_point(
        asset.bounds_min,
        asset.bounds_max,
        asset.radius_scale,
        &dot,
    );
    let mut sim = VoxletSimulation::new(make_surfel_bundle(asset));
    sim.transparent_bg = true;
    sim.camera.yaw_rad = 0.;
    sim.camera.pitch_rad = 0.;
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let mut frame = sim.evaluate_snapshot();
    // Use the same affine transform for both joints to isolate one projected
    // disc. Keep the centre fixed, swapping the long axis and handedness.
    for (sx, sz, shear) in [(2., 1., 1.5), (0.5, 5., 0.), (-5., 0.5, 0.)] {
        frame.surfel_skin_matrices.fill([
            [sx, 0., shear, -10. * shear],
            [0., 1., 0., 0.],
            [0., 0., sz, 10. - 10. * sz],
        ]);
        let mut capture = |compute| {
            frame.surfel_use_compute = compute;
            let image = gpu
                .inspect_frame(&sim.bundle, &frame, [256, 256], None)
                .unwrap();
            assert_eq!(image.stats.surfel_compute_draws, usize::from(compute));
            assert_eq!(image.stats.surfel_ewa_draws, 1);
            image.rgba
        };
        let direct = capture(false);
        let pre = capture(true);
        let (mut union, mut intersection) = (0, 0);
        for (a, b) in direct.as_chunks::<4>().0.iter().zip(pre.as_chunks::<4>().0) {
            union += i32::from(a[3] != 0 || b[3] != 0);
            intersection += i32::from(a[3] != 0 && b[3] != 0);
        }
        eprintln!("disc scale {sx}/{sz}, shear {shear}: {intersection} of {union} covered in both");
        assert!(union > 300 && union < 2000);
        assert!(intersection * 100 >= union * 98);
    }
}

#[test]
fn sparse_morph_direct_compute_and_discrete_appearance_use_the_same_draw() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    eprintln!("P1 surface adapter {:?}", gpu.adapter_info);
    let mut sim = surface_fixture(false);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let mut baseline = None;
    gpu.set_raw_surfel_color(true);
    for (slide, lift) in [(0., 0.), (0.5, 0.), (1., 0.), (1., 1.)] {
        set_param(&mut sim, "hero", "slide", slide);
        set_param(&mut sim, "hero", "lift", lift);
        let mut observed = sim.evaluate_rendered();
        let (p, n, r) = observed.world_point_morphed(&sim.bundle, 0, 13).unwrap();
        let asset = &sim.bundle.surfels[0];
        let rest = asset.unpack_point(asset.points[13]);
        let expect = Vec3::from_array(rest.pos) + Vec3::new(4. * slide, 0., 4. * lift);
        assert!(p.distance(expect) < 1e-4);
        assert!(
            n.distance(
                (Vec3::from_array(rest.normal) + Vec3::X * (0.05 * (slide + lift))).normalize()
            ) < 1e-4
        );
        assert!((r - rest.radius - 0.1 * (slide + lift)).abs() < 1e-4);
        let draw = &mut observed.frame;
        draw.surfel_use_compute = false;
        let direct = gpu
            .inspect_frame(&sim.bundle, draw, [128, 128], None)
            .unwrap();
        draw.surfel_use_compute = true;
        let compute = gpu
            .inspect_frame(&sim.bundle, draw, [128, 128], None)
            .unwrap();
        assert_eq!(direct.stats.surfel_compute_draws, 0);
        assert_eq!(compute.stats.surfel_compute_draws, 1);
        let diff: u64 = direct
            .rgba
            .iter()
            .zip(&compute.rgba)
            .map(|(&a, &b)| u64::from(a.abs_diff(b)))
            .sum();
        let error = diff as f32 / direct.rgba.len() as f32;
        let (x, y) = center(&direct.rgba, 128);
        let (bx, by) = *baseline.get_or_insert((x, y));
        eprintln!("P1 weights {slide}, {lift}; direct vs compute MAE {error}; center ({x}, {y})");
        assert!(error < 2.);
        assert!((x - bx - slide * 16.).abs() < 1.);
        assert!((y - by + lift * 16.).abs() < 1.);
    }
    sim.seek_actor_time_ms("hero", "idle", 499).unwrap();
    let before = sim.evaluate_snapshot();
    assert!(before.surfel_instances[0].material_override.is_none());
    sim.seek_actor_time_ms("hero", "idle", 500).unwrap();
    let at = sim.evaluate_snapshot();
    let (raw, _) = gpu.render_rgba8_frame(&sim.bundle, &at, 128, 128).unwrap();
    assert!(
        raw.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1].abs_diff(220) <= 2 && p[0].abs_diff(20) <= 2)
            .count()
            > 500
    );
    gpu.set_raw_surfel_color(false);
    let (lit, _) = gpu.render_rgba8_frame(&sim.bundle, &at, 128, 128).unwrap();
    assert_ne!(raw, lit);
    sim.seek_actor_time_ms("hero", "idle", 750).unwrap();
    let hidden = sim.evaluate_snapshot();
    assert!(hidden.surfel_instances.is_empty());
    let (rgba, stats) = gpu
        .render_rgba8_frame(&sim.bundle, &hidden, 128, 128)
        .unwrap();
    assert_eq!(stats.active_surfels, 0);
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
}

fn view_driven_bundle() -> VoxletWorldBundle {
    let mut bundle = surface_fixture(false).bundle;
    let driver = &mut bundle.rigs[0].extensions.as_mut().unwrap().drivers[0];
    driver.scope = RigDriverScope::ViewRelative;
    driver.input = RigDriverInput::ViewAzimuthDeg {
        reference_bone_index: 0,
        front_axis: [0., -1., 0.],
        right_axis: [1., 0., 0.],
        zero_offset_deg: 0.,
        transition_deg: 15.,
    };
    driver.samples[1].input = 90.;
    bundle
}

#[test]
fn auto_compute_playback_matches_ordered_readback_for_main_and_named_views() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = view_driven_bundle();
    // Above the automatic compute threshold. The 1024-point morph now covers a sparse prefix.
    let mut large = skinned_sphere(20_000);
    large.morph_table = bundle.surfels[0].morph_table.take();
    bundle.surfels[0] = large;
    let mut sim = VoxletSimulation::new(bundle);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let base = sim.step_observed(10.);
    let main = sim.main_view_frame(&base);
    assert!(main.view_id.is_empty());
    let side = sim
        .evaluate_view(
            &base,
            &ViewSpec {
                view_id: "side".into(),
                camera_version: 0,
                parallax_strength: 0.,
                lod_bias: 1.,
                camera: voxlet_sim::CameraState {
                    yaw_rad: 45f32.to_radians(),
                    ..sim.camera
                },
            },
        )
        .frame;
    assert_ne!(main.surfel_morph_weights, side.surfel_morph_weights);
    let read = |gpu: &mut VoxletGpuRenderer, frame: &SimFrameSnapshot, pass| {
        assert!(!frame.surfel_use_compute);
        let (rgba, stats) = gpu.read_frame(&sim.bundle, frame, 256, 256, pass).unwrap();
        assert_eq!(stats.surfel_compute_draws, 1);
        assert_eq!(stats.active_surfels, 20_000);
        rgba
    };
    let a = read(&mut gpu, &main, crate::DrawPass::OrderedReadback);
    let b = read(&mut gpu, &side, crate::DrawPass::OrderedReadback);
    assert!(a != b);
    for (view, expected) in [(&side, &b), (&*main, &a), (&*main, &a), (&side, &b)] {
        let actual = read(&mut gpu, view, crate::DrawPass::Playback);
        assert!(actual == *expected, "unstable view {:?}", view.view_id);
    }
    // The Web canvas and CLI readback must share raw shading, and reusing
    // this renderer for a normal project must restore the original lighting.
    gpu.set_raw_surfel_color(true);
    let raw = read(&mut gpu, &main, crate::DrawPass::OrderedReadback);
    assert!(raw != a);
    assert!(raw == read(&mut gpu, &main, crate::DrawPass::Playback));
    gpu.set_raw_surfel_color(false);
    assert!(a == read(&mut gpu, &main, crate::DrawPass::Playback));
}

#[test]
fn view_history_and_sparse_weights_are_isolated_in_both_render_orders() {
    use std::time::Instant;
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = view_driven_bundle();
    bundle.surfels[0].lod_levels.clear();
    let mut sim = VoxletSimulation::new(bundle);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let base = sim.step_observed(10.);
    let camera = |id: &str, yaw: f32, h: f32| ViewSpec {
        view_id: id.into(),
        camera_version: 0,
        parallax_strength: 0.,
        lod_bias: 1.,
        camera: voxlet_sim::CameraState {
            yaw_rad: yaw.to_radians(),
            ortho_height_voxels: h,
            ..sim.camera
        },
    };
    let front = camera("front", 0., 92.);
    let side = camera("side", 45., 96.);
    let a = sim.evaluate_view(&base, &front).frame;
    let b = sim.evaluate_view(&base, &side).frame;
    assert_eq!(a.frame_id, b.frame_id);
    assert_eq!(a.surfel_morph_weights, [0., 0.]);
    assert!((b.surfel_morph_weights[0] - 0.5).abs() < 1e-5);
    let draw = |gpu: &mut VoxletGpuRenderer, snap: &SimFrameSnapshot| {
        gpu.inspect_frame(&sim.bundle, snap, [96, 96], None)
            .unwrap()
    };
    let aa = draw(&mut gpu, &a);
    let bb = draw(&mut gpu, &b);
    assert_ne!(aa.stats.active_surfels, bb.stats.active_surfels);
    assert_eq!(aa.rgba, draw(&mut gpu, &a).rgba);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    assert_eq!(bb.rgba, draw(&mut gpu, &b).rgba);
    assert_eq!(aa.rgba, draw(&mut gpu, &a).rgba);
    assert_eq!(bb.rgba, draw(&mut gpu, &b).rgba);
    let mut changed = b.clone();
    changed.view_id.clone_from(&a.view_id);
    changed.camera_version = 1;
    assert_eq!(
        bb.stats.active_surfels,
        draw(&mut gpu, &changed).stats.active_surfels
    );
    let csr_bytes = gpu.surfel_state.assets[0]
        .morph_data_buf
        .as_ref()
        .unwrap()
        .size();
    assert_eq!(csr_bytes, 1024 * 8 + 2048 * 32);
    // End-to-end development measurements include view evaluation, GPU work and readback.
    // The shared simulation step and upload happen once, outside both timing loops.
    for count in 1..=2 {
        let mut times = Vec::new();
        for _ in 0..20 {
            let start = Instant::now();
            for spec in [&front, &side].into_iter().take(count) {
                let frame = sim.evaluate_view(&base, spec);
                let _ = draw(&mut gpu, &frame.frame);
            }
            times.push(start.elapsed().as_secs_f64() * 1000.);
        }
        times.sort_by(f64::total_cmp);
        eprintln!("P1 {count} view(s) 96x96 eval + draw + readback, n=20, p50={:.3}ms p95={:.3}ms, sparse GPU data {csr_bytes}B + {}B weights", times[9], times[18], 4*a.surfel_morph_weights.len());
    }
    // Without the extension, neither a CSR buffer nor a per-draw weight row is needed.
    let mut legacy = sim.bundle.clone();
    legacy.surfels[0].morph_table = None;
    legacy.rigs[0].extensions = None;
    let mut legacy = VoxletSimulation::new(legacy);
    let legacy_base = legacy.step_observed(10.);
    let legacy_snap = legacy.evaluate_view(&legacy_base, &front).frame;
    gpu.try_upload_bundle(&legacy.bundle).unwrap();
    assert!(gpu.surfel_state.assets[0].morph_data_buf.is_none());
    assert!(legacy_snap.surfel_morph_weights.is_empty());
    let original = gpu
        .inspect_frame(&legacy.bundle, &legacy_snap, [96, 96], None)
        .unwrap();
    assert_eq!(original.rgba, aa.rgba);
    assert_eq!(original.stats.active_surfels, aa.stats.active_surfels);
}

#[test]
fn two_actors_wide_palette_morph_keeps_exact_view_surface_and_lod_point_ids() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = surface_fixture(true);
    let mut bundle = sim.bundle.clone();
    let mut extra = bundle.actors[0].clone();
    extra.id = "second".into();
    bundle.actors.push(extra);
    let mut other = bundle.surfels[0].clone();
    other.id = "other".into();
    bundle.surfels.push(other);
    let mut binding = bundle.surfel_bindings[0].clone();
    binding.surfel_id = "other".into();
    bundle.surfel_bindings.push(binding);
    sim.reconcile_members(bundle);
    sim.seek_actor_time_ms("second", "idle", 500).unwrap();
    set_param(&mut sim, "second", "slide", 1.);
    let base = sim.step_observed(0.);
    let camera = ViewSpec {
        view_id: "front".into(),
        camera: sim.camera,
        camera_version: 8,
        parallax_strength: 0.,
        lod_bias: 1.,
    };
    let src = sim.evaluate_view(&base, &camera).frame;
    assert_eq!(src.surfel_instances.len(), 4);
    gpu.set_max_surfel_points_per_frame(256);
    gpu.set_raw_surfel_color(true);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    assert!(gpu
        .capture_primary_surfel_endpoint(&sim.bundle, &src)
        .is_none());
    assert!(gpu
        .capture_surfel_endpoint_for(&sim.bundle, &src, 1, "missing")
        .is_none());
    let captured = gpu
        .capture_surfel_endpoint_for(&sim.bundle, &src, 1, "sphere_shell")
        .unwrap();
    assert_eq!(captured.morph_weights, [1., 0.]);
    assert_eq!(captured.view_id, "front");
    let samples = morph::extract_surfel_morph_points_for(&sim.bundle, &src, 1, "sphere_shell", 256);
    let points = morph::extract_snapshot_morph_points(&sim.bundle, &src, 256);
    assert_eq!(points.len(), 256);
    assert_eq!(points.iter().filter(|p| p.rgba[1] == 220).count(), 128);
    assert_eq!(samples.len(), 256);
    let asset = &sim.bundle.surfels[0];
    for (lane, sample) in samples.iter().enumerate() {
        // Each lane selects the midpoint of its stride of four packed surfels.
        let rest = asset.unpack_point(asset.points[lane * 4 + 2]);
        assert!((sample.pos[0] - rest.pos[0] - 6.).abs() < 1e-4);
        assert_eq!(sample.rgba, [20, 220, 70, 255]);
    }
    let mut dst = src.clone();
    dst.surfel_morph_weights.fill(0.);
    dst.surfel_instances.reverse();
    assert!(gpu.begin_surfel_cross_form_morph_for(
        captured,
        &sim.bundle,
        &dst,
        1,
        "sphere_shell",
        500.,
        0
    ));
    let (first, stats) = gpu.render_rgba8_frame(&sim.bundle, &dst, 128, 128).unwrap();
    assert_eq!(stats.active_surfels, 256);
    let (x, _) = center(&first, 128);
    assert!((x - 87.5).abs() < 2., "source centroid {x}");
    assert!(
        first
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1] > p[0])
            .count()
            > 500
    );
    assert!(gpu.advance_cross_form_morph(250., [0.; 2], [1.; 2], 0.));
    let (half, _) = gpu.render_rgba8_frame(&sim.bundle, &dst, 128, 128).unwrap();
    let (x, _) = center(&half, 128);
    assert!((x - 79.5).abs() < 2., "midpoint centroid {x}");
    dst.surfel_instances.rotate_left(1);
    let (same, _) = gpu.render_rgba8_frame(&sim.bundle, &dst, 128, 128).unwrap();
    assert_eq!(same, half);
}

#[test]
fn staging_mask_keeps_dynamic_morph_weights_separate() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = surface_fixture(false);
    sim.bundle.environment.staging = Some(
        serde_json::from_value(serde_json::json!({"surfaces":[{
            "actor":"hero","reveal":{"kind":"mask","size":[2,1],"values":[0,255]},
            "keys":[{"ms":0,"progress":0.5}]
        }]}))
        .unwrap(),
    );
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    for compute in [false, true] {
        let mut sample = |slide| {
            set_param(&mut sim, "hero", "slide", slide);
            let mut frame = sim.evaluate_snapshot();
            frame.surfel_use_compute = compute;
            let (rgba, _) = gpu
                .render_rgba8_frame(&sim.bundle, &frame, 128, 128)
                .unwrap();
            center(&rgba, 128)
        };
        let (x, y) = sample(0.);
        let (mx, my) = sample(1.);
        assert!(x < 60. && (mx - x - 16.).abs() < 1. && (my - y).abs() < 1.);
    }
}
