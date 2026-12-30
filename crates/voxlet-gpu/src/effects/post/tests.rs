use crate::tests::{make_card_test_bundle, new_headless_or_skip};
use crate::{EffectCommand, VoxletGpuRenderer};
use serde_json::{json, Value};
use voxlet_sim::VoxletSimulation;

fn command(value: Value) -> EffectCommand {
    serde_json::from_value(value).unwrap()
}

#[test]
fn post_controls_validate_source_budget_and_finite_values() {
    let bundle = make_card_test_bundle();
    for invalid in [
        json!({"op":"lightField","field":{"tracks":[[0,1,5,0,0,0,0]]}}),
        json!({"op":"lightField","field":{"referenceHeight":0}}),
        json!({"op":"lightField","field":{"diffusion":[[-1,1]]}}),
        json!({"op":"lightSample","sample":{"time":1,"emitters":[{"kind":"stars","count":1,"colors":[]}]}}),
        json!({"op":"lightSample","sample":{"time":1,"emitters":[{"kind":"dust","count":1,"colors":[[1,0,0],[0,0,1]],"controls":[1,0,1,0]}]}}),
        json!({"op":"grade","grade":{"sepia":1.5}}),
        json!({"op":"grade","grade":{"brightness":-1}}),
        json!({"op":"grade","grade":{"shadows":[[0,1,0.5]]}}),
        json!({"op":"grade","grade":{"shadows":[[4,16777216,0.5]]}}),
        json!({"op":"grade","grade":{"shadows":[[4,1,2]]}}),
        json!({"op":"grade","grade":{"feather":[0,0,0,1.25]}}),
        json!({"op":"grade","grade":{"crop":[0,0,-0.5,1]}}),
    ] {
        assert!(command(invalid).check_bindings(&bundle).is_err());
    }
    for invalid in [
        json!({"op":"grade"}),
        json!({"op":"lightField"}),
        json!({"op":"grade","grade":{"saturation":1,"extra":true}}),
    ] {
        assert!(serde_json::from_value::<EffectCommand>(invalid).is_err());
    }
    let mut post = crate::effects::EffectTimeline::default();
    let frame = json!({"op":"lightSample","sample":{"time":1,
        "emitters":[{"kind":"filaments","count":1_000_000,"controls":[0,0,1,0],"colors":[[1,1,1],[1,1,1],[1,1,1],[1,1,1],[1,1,1],[1,1,1]]}]}});
    command(frame.clone()).check_bindings(&bundle).unwrap();
    assert!(post.apply(&bundle, command(frame.clone()), 1).is_err());
    post.apply(
        &bundle,
        command(json!({"op":"lightField","field":{"tracks":[[0,1,1,0,0,0,0],[0,1,1,0,0,0,0]]}})),
        1,
    )
    .unwrap();
    let field = post.post.field.as_ref().unwrap();
    let limits = wgpu::Limits {
        max_storage_buffer_binding_size: 48,
        ..Default::default()
    };
    assert!(field.check_device(&limits, None).is_err());
    let EffectCommand::LightSample { sample } = command(frame.clone()) else {
        unreachable!()
    };
    let limits = wgpu::Limits {
        max_compute_workgroups_per_dimension: 1,
        ..Default::default()
    };
    assert!(field.check_device(&limits, Some(&sample)).is_err());
    assert!(post.apply(&bundle, command(frame), 1).is_err());
}

#[test]
fn headless_shadows_follow_previous_alpha_and_feathers_multiply() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    sim.transparent_bg = true;
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let frame = sim.evaluate_snapshot();
    let mut draw = |grade: Value, w, h| {
        gpu.apply_effect_command(&sim.bundle, command(json!({"op":"grade","grade":grade})))
            .unwrap();
        gpu.render_rgba8_frame(&sim.bundle, &frame, w, h).unwrap().0
    };
    let plain = draw(Value::Null, 191, 127);
    let crop = draw(json!({"crop":[0,0,1,0.5]}), 191, 127);
    for (y, (&a, &b)) in plain.iter().zip(&crop).enumerate().skip(3).step_by(4) {
        let fraction = (63.5 - (y / (4 * 191)) as f32).clamp(0., 1.);
        assert!((a as f32 * fraction - b as f32).abs() < 1.);
    }
    let matte = draw(
        json!({"feather":[1,0,0,0],"frameFeather":[1,0,0,0]}),
        191,
        127,
    );
    assert_ne!(plain, matte);
    for (i, (&a, &b)) in plain.iter().zip(&matte).enumerate().skip(3).step_by(4) {
        let t = ((i / 4 % 191) as f32 + 0.5) / 191.;
        assert!((a as f32 * t * t - b as f32).abs() < 1.);
    }
    let shadow = json!({"shadows":[[3,255,0.8],[8,16711680,0.6],[44,65280,0.4]]});
    let halo = draw(shadow.clone(), 191, 127);
    let mut cut = shadow.clone();
    cut["crop"] = json!([0., 0., 1., 0.5]);
    let clipped = draw(cut, 191, 127);
    assert_eq!(&clipped[..4 * 191 * 63], &halo[..4 * 191 * 63]);
    assert!(clipped[4 * 191 * 64..].iter().all(|&n| n == 0));
    assert!(halo
        .as_chunks::<4>()
        .0
        .iter()
        .zip(plain.as_chunks::<4>().0)
        .any(|(over, under)| under[3] == 0 && over[3] > 0 && over[0] > 0 && over[2] > 0));
    assert!(halo
        .as_chunks::<4>()
        .0
        .iter()
        .zip(plain.as_chunks::<4>().0)
        .all(|(over, under)| over[3] >= under[3]));
    assert_eq!(draw(shadow.clone(), 127, 93).len(), 127 * 93 * 4);
    assert_eq!(halo, draw(shadow, 191, 127));
    assert_eq!(plain, draw(Value::Null, 191, 127));
    assert!(gpu.post.is_none());
}

#[test]
fn headless_light_field_tracks_flare_resize_seek_observe_and_clear() {
    let Some(mut gpu) = new_headless_or_skip(1) else {
        return;
    };
    let mut sim = VoxletSimulation::new(make_card_test_bundle());
    sim.transparent_bg = true;
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let frame = sim.evaluate_snapshot();
    let render = |gpu: &mut VoxletGpuRenderer, w, h| {
        gpu.render_rgba8_frame(&sim.bundle, &frame, w, h).unwrap().0
    };
    let send =
        |gpu: &mut VoxletGpuRenderer, value| gpu.apply_effect_command(&sim.bundle, command(value));
    let plain = render(&mut gpu, 192, 128);
    assert!(gpu.post.is_none());
    send(&mut gpu, json!({"op":"grade","grade":{"brightness":0.5}})).unwrap();
    let dim = render(&mut gpu, 192, 128);
    assert!(dim
        .as_chunks::<4>()
        .0
        .iter()
        .zip(plain.as_chunks::<4>().0)
        .all(|(a, b)| a[3] == b[3] && a[0] <= b[0]));
    assert_ne!(dim, plain);
    assert!(gpu.post.as_ref().unwrap().field.is_none());
    let field = json!({"op":"lightField","field":{
        "referenceHeight":128,"response":0.75,"diffusion":[[0,0.7],[1.4,0.6],[4.2,0.3],[6.5,0.15]],
        "tracks":[[0.1,0.2,0.8,0.2,0.4,0.3,0.3],[0.3,0.4,0.9,2,0,0,0]],
        "anchors":[[-0.2,0.1],[0.2,0.1]]
    }});
    send(&mut gpu, field).unwrap();
    let colors = [
        [1., 0., 0.],
        [0., 1., 0.],
        [0., 0., 1.],
        [1., 1., 0.],
        [0., 1., 1.],
        [1., 0., 1.],
    ];
    let mut emitters = Vec::new();
    for kind in [
        "stars",
        "release",
        "filaments",
        "dust",
        "rim",
        "shell",
        "streaks",
        "fan",
    ] {
        let n = match kind {
            "release" | "filaments" => 6,
            "rim" => 4,
            _ => 2,
        };
        let mut emitter = json!({"kind":kind,"colors":&colors[..n],"count":32});
        if kind != "rim" {
            emitter["controls"] = json!([0.5, 0.2, u32::from(kind == "filaments"), 0]);
        }
        if matches!(kind, "release" | "streaks") {
            emitter["samples"] = json!(8);
        }
        emitters.push(emitter);
    }
    let sample = json!({"op":"lightSample","sample":{
        "time":1,"center":[0.1,0.05],"radius":0.15,"tilt":0.22,"emitters":emitters,
        "flares":[{"center":[0.2,0.2],"color":[1,0.5,0.2],"glow":[[0.04,1],[0.06,0.1]],"rays":[[0,0.1,2,1]]}]
    }});
    send(&mut gpu, sample.clone()).unwrap();
    let lit = render(&mut gpu, 192, 128);
    assert_ne!(lit, dim);
    let at = |x, y| lit[4 * ((192 * y + x) as usize)];
    assert!(at(134, 32) > 100); // Positive Y up, including the field centre.
    let mut alternate = sample.clone();
    alternate["sample"]["emitters"][1]["kind"] = json!("gather");
    alternate["sample"]["time"] = json!(3.8);
    send(&mut gpu, alternate.clone()).unwrap();
    assert_eq!(
        gpu.render_observation(&sim.bundle, &frame, [192, 128], 1, true)
            .unwrap()
            .0,
        lit
    );
    assert_ne!(render(&mut gpu, 192, 128), lit);
    assert_eq!(render(&mut gpu, 129, 97).len(), 129 * 97 * 4);
    send(&mut gpu, sample).unwrap();
    alternate["sample"]["emitters"][1]["count"] = json!(u32::MAX);
    assert!(send(&mut gpu, alternate).is_err());
    assert_eq!(render(&mut gpu, 192, 128), lit);
    send(&mut gpu, json!({"op":"lightField","field":null})).unwrap();
    assert_eq!(render(&mut gpu, 192, 128), dim);
    send(&mut gpu, json!({"op":"clear"})).unwrap();
    assert_eq!(render(&mut gpu, 192, 128), plain);
    assert!(gpu.post.is_none());
}
