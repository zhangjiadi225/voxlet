use super::*;
use crate::tests::{make_card_test_bundle, new_headless_or_skip};
use crate::types::CameraUniformGpu;
use bytemuck::Zeroable;
use glam::{Mat4, Vec3};
use serde_json::{json, Value};
use voxlet_format::CardFacing;
use voxlet_sim::VoxletSimulation;

fn camera(width: f32, height: f32) -> CameraUniformGpu {
    CameraUniformGpu {
        view_proj: Mat4::IDENTITY.to_cols_array_2d(),
        cam_origin: [0., 0., 0., 1.],
        cam_forward: [0., 0., 1., 0.],
        viewport_time: [width, height, 0., 0.],
        ..CameraUniformGpu::zeroed()
    }
}

fn command(value: Value) -> EffectCommand {
    serde_json::from_value(value).unwrap()
}

fn play(id: &str, tracks: Value) -> EffectCommand {
    command(json!({"op":"play", "id":id, "startMs":0, "tracks":tracks}))
}

fn at_world(kind: Value) -> Value {
    json!({"at":{"world":[0,0,0.25]}, "durationMs":100, "color":0x5599ff, "effect":kind})
}

#[test]
fn recipes_have_atomic_binding_time_and_geometry_preflight() {
    let scene = make_card_test_bundle();
    let mut fx = EffectTimeline::default();
    let burst = at_world(json!({"kind":"burst","count":3,"width":2,"radius":14,"seed":20}));
    let launch = play("one", json!([burst]));
    fx.apply(&scene, launch.clone(), 3).unwrap();
    let before = fx.sample(50, &[], &camera(200., 100.)).to_vec();
    assert_eq!(before.len(), 3);
    for bad in [
        play("two", json!([burst])),
        play("one", json!([])),
        play(
            "one",
            json!([at_world(json!({"kind":"trail","width":3,"historyMs":4}))]),
        ),
        play("one", json!([at_world(json!({"kind":"glow","radius":0}))])),
        play(
            "one",
            json!([at_world(
                json!({"kind":"burst","count":0,"width":2,"radius":3})
            )]),
        ),
        EffectCommand::Play {
            id: "one".into(),
            start_ms: u64::MAX,
            tracks: serde_json::from_value(json!([burst])).unwrap(),
        },
        EffectCommand::Cancel {
            id: "absent".into(),
        },
    ] {
        assert!(fx.apply(&scene, bad, 3).is_err());
        assert_eq!(fx.sample(50, &[], &camera(200., 100.)), before);
    }
    for at in [
        json!({"actor":"missing"}),
        json!({"actor":"pet_0","bone":"missing"}),
        json!({"actor":"pet_0","socket":"missing"}),
        json!({"actor":"pet_0","bone":"root","socket":"tip"}),
    ] {
        let mut bad_track = at_world(json!({"kind":"glow","radius":1}));
        bad_track["at"] = at;
        let bad = play(
            "one",
            json!([at_world(json!({"kind":"glow","radius":2})), bad_track]),
        );
        assert!(fx.apply(&scene, bad, 3).is_err());
    }
    assert_eq!(fx.sample(50, &[], &camera(200., 100.)), before);
    fx.apply(&scene, launch, 3).unwrap();
    assert_eq!(fx.sample(50, &[], &camera(200., 100.)), before);
    assert!(serde_json::from_value::<EffectCommand>(json!({"op":"clock"})).is_err());
    assert!(serde_json::from_value::<EffectCommand>(json!({"op":"clear","id":"typo"})).is_err());
    assert!(
        serde_json::from_value::<EffectAnchor>(json!({"world":[0,0,0],"actor":"pet_0"})).is_err()
    );
}

#[test]
fn replacement_preserves_blend_order_and_replay_rebuilds_the_burst() {
    let scene = make_card_test_bundle();
    let mut fx = EffectTimeline::default();
    let view = camera(160., 90.);
    let layered = |seed: u32| {
        let mut glow = at_world(json!({"kind":"glow","radius":10}));
        glow["fadeOutMs"] = json!(40);
        glow["color"] = json!(0xff0000);
        play(
            "cast",
            json!([
                glow,
                at_world(json!({"kind":"burst","count":4,"width":1,"radius":8,"seed":seed})),
            ]),
        )
    };
    let mut cover = at_world(json!({"kind":"shockwave","width":2,"radius":25}));
    cover["color"] = json!(0x00ff00);
    let last = play("cover", json!([cover]));
    fx.apply(&scene, layered(1), 6).unwrap();
    fx.apply(&scene, last.clone(), 6).unwrap();
    let first = fx.sample(80, &[], &view).to_vec();
    assert_eq!(first.len(), 6);
    assert_eq!(&first[0][8..12], &[1., 0., 0., 0.5]);
    assert_eq!(&first[5][8..11], &[0., 1., 0.]);
    fx.apply(&scene, layered(2), 6).unwrap();
    let changed = fx.sample(80, &[], &view);
    assert_eq!(first[0], changed[0]);
    assert_ne!(&first[1..5], &changed[1..5]);
    assert_eq!(first[5], changed[5]);
    fx.apply(&scene, command(json!({"op":"cancel","id":"cast"})), 6)
        .unwrap();
    assert_eq!(fx.sample(80, &[], &view), &first[5..]);
    assert!(fx.sample(100, &[], &view).is_empty());

    fx.apply(&scene, layered(1), 6).unwrap();
    fx.apply(&scene, last, 6).unwrap();
    fx.sample(20, &[], &view);
    fx.sample(73, &[], &view);
    assert_eq!(fx.sample(80, &[], &view), first);
}

#[test]
fn external_clock_gates_delays_fades_and_cancellation() {
    let scene = make_card_test_bundle();
    let mut fx = EffectTimeline::default();
    let mut ring = at_world(json!({"kind":"shockwave","radius":20,"width":2}));
    ring["delayMs"] = json!(20);
    ring["fadeInMs"] = json!(20);
    let clip = play("pulse", json!([ring]));
    fx.apply(&scene, clip.clone(), 2).unwrap();
    assert!(fx.sample(19, &[], &camera(200., 100.)).is_empty());
    fx.apply(&scene, command(json!({"op":"clock","timeMs":30})), 2)
        .unwrap();
    let sample = fx.sample(501, &[], &camera(200., 100.)).to_vec();
    assert_eq!(sample.len(), 1);
    assert!((sample[0][11] - 0.45).abs() < 1e-5);
    assert_eq!(fx.sample(950, &[], &camera(200., 100.)), sample);
    fx.apply(&scene, command(json!({"op":"clock","timeMs":null})), 2)
        .unwrap();
    assert!(fx.sample(119, &[], &camera(200., 100.))[0][2] > sample[0][2]);
    assert!(fx.sample(120, &[], &camera(200., 100.)).is_empty());
    assert!(fx.is_empty());
    fx.apply(&scene, clip.clone(), 2).unwrap();
    fx.apply(&scene, command(json!({"op":"cancel","id":"pulse"})), 2)
        .unwrap();
    assert!(fx.is_empty());
    fx.apply(&scene, command(json!({"op":"clock","timeMs":10})), 2)
        .unwrap();
    fx.apply(&scene, command(json!({"op":"clear"})), 2).unwrap();
    fx.apply(&scene, clip, 2).unwrap();
    assert_eq!(fx.sample(30, &[], &camera(200., 100.)), sample);
}

#[test]
fn offsets_follow_actor_axes_from_each_solved_joint_and_reject_world_anchors() {
    for at in [
        json!({"world":[0,0,0],"offset":[1,2,3]}),
        json!({"actor":"pet_0","offset":[1,2]}),
    ] {
        assert!(serde_json::from_value::<EffectAnchor>(at).is_err());
    }
    let mut bundle = make_card_test_bundle();
    bundle.rigs[0].sockets.push(
        serde_json::from_value(json!({
            "id":"tip","label":"Tip","bone_id":"root"
        }))
        .unwrap(),
    );
    let mut sim = VoxletSimulation::new(bundle);
    let mut poses = sim.evaluate_rendered().actors;
    // A quarter turn and double scale should carry local +X into world +Y.
    poses[0].root = Mat4::from_cols(
        (Vec3::Y * 2.).extend(0.),
        (Vec3::X * -2.).extend(0.),
        (Vec3::Z * 2.).extend(0.),
        Vec3::new(0.25, 0., 0.25).extend(1.),
    );
    poses[0].bones[0] = Mat4::from_translation(Vec3::new(-0.25, 0., 0.25));
    poses[0].socket_transforms = vec![Mat4::from_translation(Vec3::new(0., -0.25, 0.25))];
    let glow = |at: Value| {
        json!({
            "at": at, "durationMs":100, "color":0xffffff, "effect":{"kind":"glow","radius":3}
        })
    };
    let mut fx = EffectTimeline::default();
    let clip = play(
        "attach",
        json!([
            glow(json!({"actor":"pet_0","offset":[0.125,0,0.125]})),
            glow(json!({"actor":"pet_0","bone":"root","offset":[0.125,0,0]})),
            glow(json!({"actor":"pet_0","socket":"tip","offset":[0.125,0,0]})),
            glow(json!({"actor":"pet_0"})),
        ]),
    );
    fx.apply(&sim.bundle, clip.clone(), 4).unwrap();
    let records = fx.sample(0, &poses, &camera(200., 100.));
    assert_eq!(&records[0][..2], &[0.625, 0.375]);
    assert_eq!(records[0][6], 0.5);
    assert_eq!(&records[1][..2], &[0.375, 0.375]);
    assert_eq!(&records[2][..2], &[0.5, 0.5]);
    assert_eq!(&records[3][..2], &[0.625, 0.5]);

    poses[0].root = Mat4::from_translation(Vec3::new(0.25, 0., 0.25));
    let records = fx.sample(1, &poses, &camera(200., 100.));
    assert_eq!(&records[2][..2], &[0.5625, 0.625]);

    let EffectCommand::Play { mut tracks, .. } = clip else {
        unreachable!()
    };
    tracks[0].at = EffectAnchor::Actor {
        actor: "pet_0".into(),
        bone: None,
        socket: None,
        offset: Some([f32::INFINITY, 0., 0.]),
    };
    assert!(fx
        .apply(
            &sim.bundle,
            EffectCommand::Play {
                id: "attach".into(),
                start_ms: 0,
                tracks,
            },
            4,
        )
        .is_err());
    assert_eq!(fx.sample(2, &poses, &camera(200., 100.)).len(), 4);
}

#[test]
fn beam_binds_two_distinct_solved_anchors_and_interpolates_endpoint_depth() {
    let mut bundle = make_card_test_bundle();
    let mut other = bundle.actors[0].clone();
    other.id = "pet_1".into();
    bundle.actors.push(other);
    bundle.rigs[0].sockets.push(
        serde_json::from_value(json!({
            "id":"tip","label":"Tip","bone_id":"root"
        }))
        .unwrap(),
    );
    let mut sim = VoxletSimulation::new(bundle);
    let mut poses = sim.evaluate_rendered().actors;
    // The logical contact stays at a different position than the visible attachment.
    poses[0].sockets = vec![(0, Vec3::ZERO)];
    poses[0].socket_transforms = vec![Mat4::from_translation(Vec3::new(-0.5, 0.0, 0.25))];
    poses[1].bones[0] = Mat4::from_translation(Vec3::new(0.5, 0.0, 0.75));
    let mut fx = EffectTimeline::default();
    let beam = play(
        "link",
        json!([{
            "at":{"actor":"pet_0","socket":"tip"}, "durationMs":100, "color":0xff8800,
            "effect":{"kind":"beam","to":{"actor":"pet_1","bone":"root"},"width":2,"glow":6}
        }]),
    );
    fx.apply(&sim.bundle, beam.clone(), 2).unwrap();
    let data = fx.sample(0, &poses, &camera(200., 100.));
    assert_eq!(data.len(), 2);
    assert!(data[0][5] > data[1][5]);
    assert_eq!(&data[1][..4], &[0.5, 0.5, 0.25, 0.0]);
    assert_eq!(data[1][6], 0.5);
    assert_eq!(data[1][14], 0.25);
    assert!(fx.sample(1, &poses[..1], &camera(200., 100.)).is_empty());
    poses[1].bones[0] = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.5));
    assert_eq!(fx.sample(2, &poses, &camera(200., 100.))[1][0], 0.375);
    assert!(!fx.forget("unknown"));
    assert!(fx.forget("pet_1"));
    assert!(fx.is_empty());
    fx.apply(&sim.bundle, beam, 2).unwrap();
    assert!(fx.forget("pet_0"));
    assert!(fx.is_empty());
}

#[test]
fn trail_reprojects_history_and_breaks_on_seek_teleport_disappearance_or_expiry() {
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    let mut actors = sim.evaluate_rendered().actors;
    let mut fx = EffectTimeline::default();
    let trail = play(
        "ribbon",
        json!([{
            "at":{"actor":"pet_0"}, "durationMs":300, "color":0xffffff,
            "effect":{"kind":"trail","width":4,"historyMs":20,"breakDistance":0.5}
        }]),
    );
    let mut sample = |fx: &mut EffectTimeline, time, x, camera_x| {
        actors[0].root = Mat4::from_translation(Vec3::new(x, 0.0, 0.5));
        let mut view = camera(120., 120.);
        view.view_proj = Mat4::from_translation(Vec3::new(camera_x, 0.0, 0.0)).to_cols_array_2d();
        fx.sample(time, &actors, &view).to_vec()
    };
    fx.apply(&sim.bundle, trail.clone(), 20).unwrap();
    assert!(sample(&mut fx, 0, -0.5, 0.0).is_empty());
    let first = sample(&mut fx, 10, 0.0, 0.0);
    assert_eq!(first.len(), 1);
    assert_eq!(sample(&mut fx, 10, 0.0, 0.0), first);
    assert_eq!(sample(&mut fx, 10, 0.0, 0.5)[0][0], first[0][0] + 0.25);
    let second = sample(&mut fx, 20, 0.25, 0.0);
    assert_eq!(second.len(), 2);
    assert!(second[0][11] < second[1][11]);
    assert_eq!(sample(&mut fx, 21, 0.5, 0.0).len(), 2);
    assert!(sample(&mut fx, 18, 0.25, 0.0).is_empty());
    assert!(sample(&mut fx, 23, -0.5, 0.0).is_empty());
    assert!(sample(&mut fx, 44, 0.0, 0.0).is_empty());
    assert!(fx.sample(45, &[], &camera(120., 120.)).is_empty());
    assert!(sample(&mut fx, 46, 0.25, 0.0).is_empty());
    fx.apply(&sim.bundle, trail, 20).unwrap();
    assert!(sample(&mut fx, 48, 0.5, 0.0).is_empty());
}

#[test]
fn skipped_presentations_keep_trail_history_and_expire_the_same_effect_ids() {
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    let mut actors = sim.evaluate_rendered().actors;
    let view = camera(120., 120.);
    let mut full = EffectTimeline::default();
    let mut skipped = EffectTimeline::default();
    let trail = play(
        "ribbon",
        json!([{
            "at":{"actor":"pet_0"}, "durationMs":100, "color":0xffffff,
            "effect":{"kind":"trail","width":4,"historyMs":40}
        }]),
    );
    let cancel = command(json!({"op":"cancel","id":"ribbon"}));
    for fx in [&mut full, &mut skipped] {
        fx.apply(&sim.bundle, trail.clone(), 40).unwrap();
    }
    for (time, x) in [(0, -0.25), (10, 0.), (20, 0.25)] {
        actors[0].root = Mat4::from_translation(Vec3::new(x, 0., 0.5));
        let expected = full.sample(time, &actors, &view);
        if time == 10 {
            skipped.advance(time, &actors, None);
            assert!(skipped.quads.is_empty());
        } else {
            assert_eq!(skipped.sample(time, &actors, &view), expected);
        }
    }
    assert_eq!(full.quads.len(), 2);
    full.sample(100, &actors, &view);
    skipped.advance(100, &actors, None);
    for fx in [&mut full, &mut skipped] {
        assert!(fx.apply(&sim.bundle, cancel.clone(), 40).is_err());
        fx.apply(&sim.bundle, trail.clone(), 40).unwrap();
        fx.apply(&sim.bundle, command(json!({"op":"clock","timeMs":15})), 40)
            .unwrap();
        fx.advance(110, &actors, None);
        fx.apply(&sim.bundle, cancel.clone(), 40).unwrap();
    }
}

#[test]
fn shadows_follow_the_caster_and_keep_world_units_across_viewports() {
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    let mut actors = sim.evaluate_rendered().actors;
    actors[0].root = Mat4::from_translation(Vec3::new(3., 5., 4.));
    let mut view = camera(200., 100.);
    view.effect_params[2] = 2.;
    let mut fx = EffectTimeline::default();
    let cast = play(
        "shadow",
        json!([{
            "at":{"actor":"pet_0"}, "durationMs":500, "color":0, "alpha":0.25,
            "effect":{"kind":"shadow","width":4,"length":6,"height":8,"light":[1,0,-2]}
        }]),
    );
    fx.apply(&sim.bundle, cast, 1).unwrap();
    let first = fx.sample(0, &actors, &view)[0];
    // At z=4 above a plane at z=2, light shifts the lower edge by one
    // unit and the upper edge by five. The major axis grows by four.
    assert_eq!(&first[0..8], &[6., 5., 5., 0., 0., 2., 2., 0.]);
    assert_eq!(&first[11..15], &[0.25, 3., 1.5, -1.]);
    view.viewport_time[0] *= 2.;
    assert_eq!(fx.sample(1, &actors, &view)[0], first);
    actors[0].root = Mat4::from_translation(Vec3::new(5., 1., 6.));
    let moved = fx.sample(2, &actors, &view)[0];
    assert_eq!(&moved[0..2], &[9., 1.]);
    for kind in [
        json!({"kind":"shadow","width":0}),
        json!({"kind":"shadow","width":2,"light":[1,0,0]}),
        json!({"kind":"shadow","width":2,"light":[0,0,1]}),
        json!({"kind":"shadow","width":2,"height":-1}),
        json!({"kind":"shadow","width":2,"falloff":-0.1}),
    ] {
        let command = play("shadow", json!([at_world(kind)]));
        assert!(fx.apply(&sim.bundle, command, 1).is_err());
        assert_eq!(fx.sample(2, &actors, &view)[0], moved);
    }
}

#[test]
fn headless_shadow_foreshortens_with_pitch_and_respects_foreground_depth() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    sim.transparent_bg = true;
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let mut frame = sim.evaluate_snapshot();
    frame.camera.target = Vec3::ZERO;
    frame.camera.yaw_rad = 0.;
    frame.camera.pitch_rad = std::f32::consts::FRAC_PI_3;
    frame.camera.ortho_height_voxels = 64.;
    let render = |gpu: &mut VoxletGpuRenderer, view: &SimFrameSnapshot| {
        gpu.prepare_effects(&sim.bundle, view, &[], [64, 64]);
        gpu.render_rgba8_frame(&sim.bundle, view, 64, 64).unwrap().0
    };
    let plain = render(&mut gpu, &frame);
    let shadow = play(
        "ground",
        json!([{
            "at":{"world":[0,0,3]}, "durationMs":500, "color":0x202030,
            "effect":{"kind":"shadow","width":16,"groundZ":0,"falloff":0}
        }]),
    );
    gpu.apply_effect_command(&sim.bundle, shadow).unwrap();
    let combined = render(&mut gpu, &frame);
    frame.card_instances.clear();
    let steep = render(&mut gpu, &frame);
    assert!(plain
        .as_chunks::<4>()
        .0
        .iter()
        .zip(steep.as_chunks::<4>().0)
        .zip(combined.as_chunks::<4>().0)
        .any(|((card, shadow), result)| card[3] == 255
            && shadow[3] == 255
            && card != shadow
            && result == card));
    frame.camera.pitch_rad = std::f32::consts::FRAC_PI_6;
    let shallow = render(&mut gpu, &frame);
    let alpha = |pixels: &[u8], x: usize, y: usize| pixels[(64 * y + x) * 4 + 3];
    assert_eq!(alpha(&steep, 32, 37), 255);
    assert_eq!(alpha(&shallow, 32, 37), 0);
    assert_eq!(alpha(&shallow, 37, 32), 255);
}

#[test]
fn perspective_camera_keeps_effect_depth_in_the_linear_scene_buffer() {
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    sim.parallax_strength = 1.;
    let frame = sim.evaluate_rendered().frame;
    let view = crate::compute_camera_frustum(&sim.bundle, &frame, 240, 120, 0);
    let point = view.snapped_target;
    let clip = Mat4::from_cols_array_2d(&view.uniform.view_proj) * point.extend(1.);
    assert!(clip.z / clip.w > 0.8);
    let mut quads = Vec::new();
    let mut canvas = geometry::Canvas::new(&view.uniform, &mut quads);
    let projected = canvas.project(point, None).unwrap();
    assert!((projected.truncate() - Vec3::new(120., 60., 0.5)).length() < 0.001);
    assert_eq!(canvas.project(point, Some(0.)).unwrap().z, 0.);

    let forward = Vec3::from_slice(&view.uniform.cam_forward);
    let near = canvas
        .project(point - forward * (clip.w * 0.5) - view.cam_right, None)
        .unwrap();
    let far = canvas
        .project(point + forward * (clip.w * 0.5) + view.cam_right * 3., None)
        .unwrap();
    let middle = canvas
        .project(point - forward * (clip.w * 0.25), None)
        .unwrap();
    canvas.beam(near, far, 2., 0., geometry::Paint::new(0xffffff, 1., None));
    let quad = quads[0];
    assert!((quad[15] - 3.).abs() < 1e-4);
    // Screen midpoint lies a quarter of the way along this world-space beam.
    let depth = ((quad[6] - quad[14]) * quad[15] + quad[6] + quad[14]) / (quad[15] + 1.);
    assert!((depth - middle.z).abs() < 1e-5);
    assert!((quad[6] - middle.z).abs() > 1e-4);
}

#[test]
fn headless_gpu_effects_respect_depth_layer_order_observation_and_reload() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut bundle = make_card_test_bundle();
    bundle.cards[0].facing = CardFacing::FixedPlane;
    gpu.try_upload_bundle(&bundle).unwrap();
    let mut sim = VoxletSimulation::new(bundle);
    sim.transparent_bg = true;
    let observed = sim.evaluate_rendered();
    let frame = &observed.frame;
    let render = |gpu: &mut VoxletGpuRenderer| {
        gpu.render_rgba8_frame(&sim.bundle, frame, 64, 64)
            .unwrap()
            .0
    };
    let read_live = |gpu: &mut VoxletGpuRenderer| {
        gpu.render_observation(&sim.bundle, frame, [64, 64], 1, true)
            .unwrap()
            .0
    };
    let plain = render(&mut gpu);
    assert!(plain.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
    assert!(gpu.set_card_uv_projection("missing", &[]).is_err());
    assert!(gpu
        .set_card_uv_projection("hero_card", &[1., 0., 0., 0., 1., 0., -1., 0.])
        .is_err());
    gpu.set_card_uv_projection("hero_card", &[0.; 8]).unwrap();
    assert_ne!(render(&mut gpu), plain);
    assert_eq!(
        gpu.render_observation(&sim.bundle, frame, [64, 64], 1, false)
            .unwrap()
            .0,
        plain
    );
    gpu.set_card_uv_projection("hero_card", &[]).unwrap();
    let mut tint = [
        0.5,
        0.5,
        0.5,
        0.0,
        0.0,
        0.5,
        1.0,
        0.0,
        0.0,
        1.0,
        0.0,
        1.0,
        1.0,
        0.0,
        0.0,
        std::f32::consts::TAU,
    ];
    let mut masked_light = tint;
    masked_light[12] = ((6 << 17) | (9 << 11) | (10 << 5) | 16 | 8) as f32;
    gpu.set_view_effects(&masked_light).unwrap();
    assert!(gpu
        .set_view_effects(&[tint, masked_light].concat())
        .is_err());
    masked_light[12] = ((51 << 5) | 16) as f32;
    assert!(gpu.set_view_effects(&masked_light).is_err());
    gpu.set_view_effects(&tint).unwrap();
    assert!(gpu.set_view_effects(&[0.0; 15]).is_err());
    assert!(gpu.set_view_effects(&[f32::NAN; 16]).is_err());
    // An observation must neither expose nor consume the next draw's pending primitives.
    assert_eq!(read_live(&mut gpu), plain);
    let behind = render(&mut gpu);
    assert_ne!(plain, behind);
    assert!(plain
        .as_chunks::<4>()
        .0
        .iter()
        .zip(behind.as_chunks::<4>().0)
        .any(|(a, b)| a[3] == 255 && a == b));
    let mut alternate = frame.clone();
    alternate.camera.target.x += 10.;
    let inspect = |gpu: &mut VoxletGpuRenderer, live| {
        gpu.render_observation(&sim.bundle, &alternate, [64, 64], 1, live)
            .unwrap()
            .0
    };
    assert_eq!(inspect(&mut gpu, true), inspect(&mut gpu, false));
    for (live, expected) in [(true, &behind), (false, &plain), (true, &behind)] {
        assert_eq!(
            &gpu.render_observation(&sim.bundle, frame, [64, 64], 1, live)
                .unwrap()
                .0,
            expected
        );
    }
    // Queuing a replacement or clearing it leaves the submitted batch observable.
    tint[6] = 0.0;
    gpu.set_view_effects(&tint).unwrap();
    assert_eq!(read_live(&mut gpu), behind);
    let front = render(&mut gpu);
    assert_ne!(front, behind);
    assert!(front.as_chunks::<4>().0.iter().all(|p| p == &front[0..4]));
    gpu.set_view_effects(&tint).unwrap();
    gpu.set_view_effects(&[]).unwrap();
    assert_eq!(read_live(&mut gpu), front);
    assert_eq!(render(&mut gpu), plain);
    let glow = play(
        "pulse",
        json!([{
            "at":{"actor":"pet_0"}, "durationMs":1000, "color":0xff8800, "depth":0,
            "effect":{"kind":"glow","radius":24}
        }]),
    );
    gpu.apply_effect_command(&sim.bundle, glow.clone()).unwrap();
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    let lit = render(&mut gpu);
    assert_ne!(lit, plain);
    assert!(plain
        .as_chunks::<4>()
        .0
        .iter()
        .zip(lit.as_chunks::<4>().0)
        .any(|(p, q)| p[3] == 0 && (1..255).contains(&q[3])));
    gpu.set_view_effects(&tint).unwrap();
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    assert_eq!(read_live(&mut gpu), lit);
    assert_eq!(render(&mut gpu), front);
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    assert_eq!(render(&mut gpu), lit);
    // An empty sample clears the layer even if a previous prepare had no draw.
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    gpu.prepare_effects(&sim.bundle, frame, &[], [64, 64]);
    assert_eq!(render(&mut gpu), plain);
    assert!(gpu.has_effects());
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    assert_eq!(render(&mut gpu), lit);
    gpu.apply_effect_command(
        &sim.bundle,
        EffectCommand::Clock {
            time_ms: Some(1000),
        },
    )
    .unwrap();
    // Neither editing the clock nor preparing the expired track rewrites the last draw.
    assert_eq!(read_live(&mut gpu), lit);
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    assert_eq!(read_live(&mut gpu), lit);
    assert_eq!(render(&mut gpu), plain);
    assert!(!gpu.has_effects());

    gpu.apply_effect_command(&sim.bundle, EffectCommand::Clock { time_ms: None })
        .unwrap();
    gpu.apply_effect_command(&sim.bundle, glow).unwrap();
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    assert_eq!(render(&mut gpu), lit);
    gpu.prepare_effects(&sim.bundle, frame, &observed.actors, [64, 64]);
    gpu.set_view_effects(&tint).unwrap();
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    assert!(!gpu.has_effects());
    assert_eq!(read_live(&mut gpu), plain);
    assert_eq!(render(&mut gpu), plain);
}

#[test]
fn fields_follow_scene_time_without_history_and_reject_invalid_replacements() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    sim.transparent_bg = true;
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let mut frame = sim.evaluate_snapshot();
    frame.camera.target = Vec3::ZERO;
    frame.camera.ortho_height_voxels = 64.;
    let mut sample = |gpu: &mut VoxletGpuRenderer, ms| {
        frame.time_ms = ms;
        gpu.prepare_effects(&sim.bundle, &frame, &[], [64, 64]);
        gpu.render_rgba8_frame(&sim.bundle, &frame, 64, 64)
            .unwrap()
            .0
    };
    let plain = sample(&mut gpu, 0);
    let track = json!({"at":{"world":[-10,0,3]},"color":0xfab034,"durationMs":2000,"depth":0,
        "effect":{"kind":"field","source":{"kind":"plane","u":[5,0,0],"v":[0,1,5]},"count":80,
        "to":{"world":[15,1,4]},"size":4,"cycles":2,"glow":0.7,"endColor":0xa8f1ff,"turbulence":2,
        "vortex":std::f32::consts::PI,"stagger":0.2,"release":0.1,"curve":[0,0,8],"material":"mist"}});
    gpu.apply_effect_command(&sim.bundle, play("light", json!([track])))
        .unwrap();
    let mid = sample(&mut gpu, 650);
    assert_ne!(plain, mid);
    assert_ne!(mid, sample(&mut gpu, 120));
    assert_eq!(mid, sample(&mut gpu, 1650));
    for (key, value) in [
        ("cycles", json!(0)),
        ("release", json!(0.9)),
        ("count", json!(65537)),
        ("targetModel", json!("missing")),
    ] {
        let mut invalid = track.clone();
        invalid["effect"][key] = value;
        assert!(gpu
            .apply_effect_command(&sim.bundle, play("light", json!([invalid])))
            .is_err());
    }
    assert_eq!(mid, sample(&mut gpu, 650));
    assert_eq!(plain, sample(&mut gpu, 2000));
}

#[test]
fn preset_tracks_use_current_pose_reverse_ease_and_resume_host_control() {
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    let id = sim.bundle.actors[0].id.clone();
    let sample = sim.step_observed(0.);
    let mut timeline = EffectTimeline::default();
    let track = json!({
        "at":{"actor":id}, "durationMs":1000,"delayMs":30,"color":0xffb530,
        "effect":{"kind":"preset","motion":"wind","from":1.0,"to":0.0,"cycles":2,"ease":"smooth","glow":8}
    });
    timeline
        .apply(&sim.bundle, play("wind", json!([track])), 4)
        .unwrap();
    let view = camera(96., 96.);
    for ms in [155, 655, 405, 155] {
        timeline.sample(ms, &sample.actors, &view);
        assert_eq!(timeline.presets.len(), 1);
        let cue = &timeline.presets[0];
        assert_eq!(cue.cards, sample.actors[0].cards);
        assert_eq!(cue.progress, if ms == 405 { 0.15625 } else { 0.84375 });
    }
    timeline.sample(1030, &sample.actors, &view);
    assert!(timeline.presets.is_empty());
    let bad = play(
        "bad",
        json!([at_world(json!({"kind":"preset","motion":"sand"}))]),
    );
    assert!(bad.check_bindings(&sim.bundle).is_err());
}

#[test]
fn live_presets_rebind_to_the_observed_view_and_never_follow_a_reused_slot() {
    use voxlet_format::ParticleMotion;
    use voxlet_sim::{packet::HostPacket, ViewSpec};

    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    sim.transparent_bg = true;
    sim.camera = (&sim.bundle.camera_presets[0]).into();
    let spawn = |id: &str| HostPacket::SpawnActor {
        actor_id: id.into(),
        template_id: "pet_0".into(),
        position: [20., 0., 0.],
        yaw: 0.,
    };
    sim.try_apply_packet(spawn("copy")).unwrap();
    sim.try_apply_packet(HostPacket::SetActorParticles {
        actor_id: "copy".into(),
        motion: ParticleMotion::Transit,
        progress: 0.2,
    })
    .unwrap();
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let track = play(
        "wind",
        json!([{
            "at":{"actor":"copy"}, "durationMs":1000, "color":0xffffff,
            "effect":{"kind":"preset","motion":"wind","from":0.45,"to":0.45}
        }]),
    );
    gpu.apply_effect_command(&sim.bundle, track).unwrap();
    let size = [192, 96];
    let mut base = sim.evaluate_rendered();
    gpu.prepare_effects(&sim.bundle, &base.frame, &base.actors, size);
    let main = gpu
        .render_rgba8_frame(&sim.bundle, &base.frame, 192, 96)
        .unwrap()
        .0;
    let read = |gpu: &mut VoxletGpuRenderer, frame, live| {
        gpu.render_observation(&sim.bundle, frame, size, 1, live)
            .unwrap()
            .0
    };
    assert!(read(&mut gpu, &base.frame, true) == main);
    assert!(read(&mut gpu, &base.frame, false) != main);

    // Resolve a new camera with the first actor hidden. The second card
    // moves from slot 1 to slot 0, as does the host's held motion.
    base.actors[0].cards = 0..0;
    let mut camera = base.frame.camera;
    camera.target.x += 5.;
    let view = ViewSpec {
        view_id: "side".into(),
        camera,
        camera_version: 1,
        parallax_strength: base.frame.parallax_strength,
        lod_bias: base.frame.surfel_lod_bias,
    };
    let side = sim.evaluate_view(&base, &view);
    assert_eq!(side.frame.actor_particles[0].cards, 0..1);
    let held = read(&mut gpu, &side.frame, false);
    assert!(read(&mut gpu, &side.frame, true) == held);
    let mut compact = side.frame.clone();
    compact.camera = base.frame.camera;
    assert!(read(&mut gpu, &compact, true) == read(&mut gpu, &compact, false));
    let mut expected = side.frame.clone();
    expected.actor_particles[0].motion = ParticleMotion::Wind;
    expected.actor_particles[0].progress = 0.45;
    let wind = read(&mut gpu, &expected, false);
    assert!(wind != held);
    let observed = gpu
        .render_view_observation(&sim.bundle, &side, size, 1, true)
        .unwrap()
        .0;
    assert!(observed == wind);
    assert!(read(&mut gpu, &base.frame, true) == main);

    // A replacement has the same index, draw counts, camera and frame ID.
    // Only the roster revision distinguishes this slot from the original.
    sim.try_apply_packet(HostPacket::DespawnActor {
        actor_id: "copy".into(),
    })
    .unwrap();
    sim.try_apply_packet(spawn("replacement")).unwrap();
    let replacement = sim.evaluate_view(
        &sim.peek_world(),
        &ViewSpec {
            camera: base.frame.camera,
            ..view
        },
    );
    assert_eq!(replacement.frame.frame_id, base.frame.frame_id);
    assert_ne!(
        replacement.frame.roster_revision,
        base.frame.roster_revision
    );
    let inspect = |gpu: &mut VoxletGpuRenderer, live| {
        gpu.render_view_observation(&sim.bundle, &replacement, size, 1, live)
            .unwrap()
            .0
    };
    assert!(inspect(&mut gpu, true) == inspect(&mut gpu, false));
    let raw = |gpu: &mut VoxletGpuRenderer, live| {
        gpu.render_observation(&sim.bundle, &replacement.frame, size, 1, live)
            .unwrap()
            .0
    };
    assert!(raw(&mut gpu, true) == raw(&mut gpu, false));
}
