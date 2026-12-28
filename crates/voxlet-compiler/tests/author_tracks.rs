use glam::Quat;
use serde_json::{json, Value};
use voxlet_compiler::entity::{Action, Compilation, Document, Edit, Lock, AUTHORING_VERSION};

fn inspector() -> Document {
    serde_json::from_str(include_str!(
        "../../../examples/authoring/inspector/entity.json"
    ))
    .unwrap()
}

fn change(op: &str, ms: u32, degrees: Option<f32>) -> Edit {
    let mut v = json!({"op":op,"part":"forearm.r","action":"wave.r"});
    if let Some(deg) = degrees {
        v["key"] = json!({"ms":ms,"deg":deg});
    } else {
        v["ms"] = json!(ms);
    }
    serde_json::from_value(v).unwrap()
}

#[test]
fn independent_insertion_keeps_drawings_bindings_and_explicit_times() {
    let mut doc = inspector();
    doc.actions
        .insert("second".into(), doc.actions["wave.r"].clone());
    let old = Compilation::new(&doc).unwrap();
    let original = &doc.actions["wave.r"];
    assert_eq!(original.angle_at("solid", "forearm.r", 250), Some(16.));
    let op = change("insert_key", 250, Some(24.));
    let (next, trial) = old.edited(&doc, [("solid", &[op][..])]).unwrap();
    assert_eq!(doc.schema_version, 5);
    assert_eq!(next.schema_version, AUTHORING_VERSION);
    let action = &next.actions["wave.r"];
    assert_eq!(action.beats_ms, original.beats_ms);
    assert_eq!(action.beats_ms[3], 300);
    assert_eq!(action.angles_deg["upper.r"], original.angles_deg["upper.r"]);
    assert!(!action.angles_deg.contains_key("forearm.r"));
    let track = action.track("solid", "forearm.r").unwrap();
    assert_eq!(track.times().count(), 14);
    assert_eq!(track.angle_at(225), Some(12.));
    for (i, &ms) in original.beats_ms.iter().enumerate() {
        assert_eq!(
            track.angle_at(ms),
            Some(original.angles_deg["forearm.r"][i])
        );
    }
    assert_eq!(trial.work().reused_representations, ["front"]);
    assert_eq!(trial.work().updated_surface_tracks, ["solid"]);
    assert_eq!(trial.work().reused_surface_clips["solid"], ["second"]);
    assert!(trial.work().rebuilt_surface_parts.is_empty());
    assert_eq!(old.artifacts()["front"], trial.artifacts()["front"]);
    let before = &old.product("solid").unwrap().bundle;
    let after = &trial.product("solid").unwrap().bundle;
    assert_eq!(before.surfels, after.surfels);
    assert_eq!(
        serde_json::to_value(&before.surfel_bindings).unwrap(),
        serde_json::to_value(&after.surfel_bindings).unwrap()
    );
    let clip = after.rigs[0]
        .clips
        .iter()
        .find(|c| c.id == "wave.r")
        .unwrap();
    let arm = clip
        .tracks
        .iter()
        .find(|t| t.bone_id == "forearm.r")
        .unwrap();
    assert_eq!(arm.keyframes.len(), 14);
    let k = &arm.keyframes[3];
    assert!((k.t - 250. / 1200.).abs() < 1e-6);
    assert!(
        (Quat::from_array(k.rotation_quat)
            .to_axis_angle()
            .1
            .to_degrees()
            - 24.)
            .abs()
            < 0.05
    );
    let archive = trial.archive(&next).unwrap();
    assert_eq!(archive.report.schema_version, 5);
    assert!(archive.files == next.archive(None).unwrap().files);
    let update = change("update_key", 250, Some(22.));
    let (updated, changed) = trial.edited(&next, [("solid", &[update][..])]).unwrap();
    assert_eq!(
        updated.actions["wave.r"].angle_at("solid", "forearm.r", 250),
        Some(22.)
    );
    let remove = change("remove_key", 250, None);
    let (restored, result) = changed
        .edited(&updated, [("solid", &[remove][..])])
        .unwrap();
    assert_eq!(
        restored.actions["wave.r"].angle_at("solid", "forearm.r", 250),
        Some(16.)
    );
    assert!(result.archive(&restored).unwrap().files == restored.archive(None).unwrap().files);
}

#[test]
fn conflicting_invalid_and_legacy_overwrites_do_not_modify_the_base() {
    let mut doc = inspector();
    let revision = doc.revision().unwrap();
    for edit in [
        change("insert_key", 200, Some(18.)),
        change("update_key", 250, Some(18.)),
        change("insert_key", 250, Some(76.)),
        change("insert_key", 1300, Some(0.)),
        change("remove_key", 0, None),
        change("remove_key", 1200, None),
        change("remove_key", 215, None),
    ] {
        assert!(doc.edited("solid", &[edit]).is_err());
    }
    assert_eq!(doc.revision().unwrap(), revision);
    let edit = change("insert_key", 250, Some(24.));
    let next = doc.edited("solid", std::slice::from_ref(&edit)).unwrap();
    let legacy: Edit = serde_json::from_value(
        json!({"op":"angle","part":"forearm.r","action":"wave.r","beat":3,"degrees":13}),
    )
    .unwrap();
    assert!(next.edited("solid", &[legacy]).is_err());
    doc.parts
        .get_mut("forearm.r")
        .unwrap()
        .locked
        .insert(Lock::Motion);
    assert!(doc.edited("solid", &[edit]).is_err());
    let mut bad = next.clone();
    bad.schema_version = 2;
    assert!(bad.validate().is_err());
    let mut bad = next;
    bad.actions
        .get_mut("wave.r")
        .unwrap()
        .angles_deg
        .insert("forearm.r".into(), vec![0.; 13]);
    assert!(bad.validate().is_err());
}

fn transform(part: &str, q: Value, scale: Value) -> Edit {
    serde_json::from_value(
        json!({"op":"insert_key","part":part,"action":"wave.r","local":true,
       "key":{"ms":250,"translation":[1,2,3],"rotation_quat":q,"scale":scale}}),
    )
    .unwrap()
}

#[test]
fn local_pose_preserves_other_representations_and_restricts_hinges() {
    let doc = inspector();
    let q = Quat::from_rotation_x(0.4) * Quat::from_rotation_z(0.3);
    let edit = transform("hand.r", json!(q.to_array()), json!([1, 1.1, 1]));
    assert!(doc.edited("front", std::slice::from_ref(&edit)).is_err());
    let next = doc.edited("solid", &[edit]).unwrap();
    assert_eq!(
        next.dependency("front").unwrap(),
        doc.dependency("front").unwrap()
    );
    let world = next.encode("solid").unwrap().decode().unwrap().bundle;
    let hand = world.rigs[0]
        .clips
        .iter()
        .find(|c| c.id == "wave.r")
        .unwrap()
        .tracks
        .iter()
        .find(|t| t.bone_id == "hand.r")
        .unwrap();
    let k = &hand.keyframes[1];
    assert_eq!(k.translation, [1., 2., 3.]);
    assert_eq!(k.scale, [1., 1.1, 1.]);
    assert!(Quat::from_array(k.rotation_quat).dot(q).abs() > 0.9999);
    for edit in [
        transform("forearm.r", json!(q.to_array()), json!([1, 1, 1])),
        transform("hand.r", json!([0, 0, 0, 2]), json!([1, 1, 1])),
        transform("hand.r", json!([0, 0, 0, 1]), json!([1, 0, 1])),
    ] {
        assert!(doc.edited("solid", &[edit]).is_err());
    }
    let hinge = transform("forearm.r", json!([0, 0, 0, 1]), json!([1, 1, 1]));
    let split = doc.edited("solid", &[hinge]).unwrap();
    assert_eq!(
        split.dependency("front").unwrap(),
        doc.dependency("front").unwrap()
    );
    assert_eq!(
        split.actions["wave.r"].angle_at("front", "forearm.r", 300),
        Some(32.)
    );
}

#[test]
fn loop_endpoint_retains_winding_and_rejects_collapsed_normalized_times() {
    let mut doc = inspector();
    doc.parts.get_mut("forearm.r").unwrap().limits_deg = None;
    doc.actions.insert("spin".into(),serde_json::from_value::<Action>(json!({
        "beats_ms":[0,400],"looped":true,
        "tracks":{"forearm.r":{"kind":"angle","keys":[{"ms":0,"deg":0},{"ms":100,"deg":90},{"ms":300,"deg":270},{"ms":400,"deg":360}]}}
    })).unwrap());
    let edit: Edit = serde_json::from_value(
        json!({"op":"update_key","part":"forearm.r","action":"spin","key":{"ms":0,"deg":5}}),
    )
    .unwrap();
    let next = doc.edited("solid", &[edit]).unwrap();
    assert_eq!(
        next.actions["spin"].angle_at("solid", "forearm.r", 400),
        Some(365.)
    );
    let product = next.compile("solid").unwrap();
    let spin = product.bundle.rigs[0]
        .clips
        .iter()
        .find(|c| c.id == "spin")
        .unwrap();
    assert_eq!(spin.tracks[0].keyframes.len(), 5);
    doc.actions.insert(
        "spin".into(),
        serde_json::from_value(json!({
            "beats_ms":[0,4000000000u32],"tracks":{"forearm.r":{"kind":"angle","keys":[
                {"ms":0,"deg":0},{"ms":3999999999u32,"deg":20},{"ms":4000000000u32,"deg":0}
            ]}}
        }))
        .unwrap(),
    );
    assert!(doc.validate().unwrap_err().contains("indistinguishable"));
}

#[test]
fn local_edits_cannot_resample_a_legacy_half_turn_on_another_surface() {
    let mut doc = inspector();
    doc.parts.get_mut("forearm.r").unwrap().limits_deg = None;
    doc.actions.insert(
        "turn".into(),
        serde_json::from_value(json!({
            "beats_ms":[0,1000], "angles_deg":{"forearm.r":[0,-180]}
        }))
        .unwrap(),
    );
    let insert = |local: bool, ms: u32, deg: i32| -> Edit {
        serde_json::from_value(json!({
            "op":"insert_key","part":"forearm.r","action":"turn","local":local,
            "key":{"ms":ms,"deg":deg}
        }))
        .unwrap()
    };
    let error = doc.edited("front", &[insert(true, 250, -45)]).unwrap_err();
    assert!(error.contains("shared angle track"), "{error}");
    // Explicitly editing the surface or promoting the shared track is safe.
    doc.edited("solid", &[insert(true, 250, -45)]).unwrap();
    let shared = doc.edited("solid", &[insert(false, 500, -90)]).unwrap();
    let next = shared.edited("front", &[insert(true, 250, -30)]).unwrap();
    assert_eq!(
        next.dependency("solid").unwrap(),
        shared.dependency("solid").unwrap()
    );
    assert_eq!(
        next.actions["turn"].angle_at("front", "forearm.r", 250),
        Some(-30.)
    );
}

#[test]
fn near_half_turns_keep_the_authored_direction_after_compression() {
    let mut doc = inspector();
    doc.parts.get_mut("forearm.r").unwrap().limits_deg = None;
    doc.actions.insert(
        "turn".into(),
        serde_json::from_value(json!({
            "beats_ms":[0,200],
            "tracks":{"forearm.r":{"kind":"angle","keys":[
                {"ms":0,"deg":0},{"ms":200,"deg":-179.95}
            ]}}
        }))
        .unwrap(),
    );
    let world = doc.encode("solid").unwrap().decode().unwrap().bundle;
    let clip = world.rigs[0].clips.iter().find(|c| c.id == "turn").unwrap();
    let keys = &clip.tracks[0].keyframes;
    assert_eq!(keys.len(), 3);
    assert_eq!(keys[1].t, 0.5);
    let mid = Quat::from_array(keys[1].rotation_quat);
    assert!(mid.dot(Quat::from_rotation_y(-90_f32.to_radians())).abs() > 0.99999);
    let q = Quat::from_rotation_y(-179.95_f32.to_radians());
    let edit = transform("hand.r", json!(q.to_array()), json!([1, 1, 1]));
    assert!(doc
        .edited("solid", &[edit])
        .unwrap_err()
        .contains("intermediate orientation"));
}

#[test]
fn drawing_times_and_other_joints_cannot_alias() {
    let mut doc = inspector();
    for beats in [
        json!([0, 3999999999u32, 4000000000u32]),
        json!([0, 3999999800u32, 4000000000u32]),
    ] {
        doc.actions.insert(
            "slow".into(),
            serde_json::from_value(json!({
                "beats_ms":beats,
                "tracks":{"forearm.r":{"kind":"angle","keys":[
                    {"ms":0,"deg":0},{"ms":3999999801u32,"deg":10},{"ms":4000000000u32,"deg":0}
                ]}}
            }))
            .unwrap(),
        );
        assert!(doc.validate().unwrap_err().contains("indistinguishable"));
    }
}

#[test]
fn promotion_preserves_each_beat_and_midpoint_and_obeys_the_motion_budget() {
    let doc = inspector();
    let old = &doc.actions["wave.r"];
    let same = change("update_key", 300, Some(32.));
    let mut converted = doc.edited("solid", &[same]).unwrap();
    let new = &converted.actions["wave.r"];
    for interval in old.beats_ms.windows(2) {
        let (start, end) = (interval[0], interval[1]);
        for ms in [start, start + (end - start) / 2, end] {
            assert_eq!(
                new.angle_at("solid", "forearm.r", ms),
                old.angle_at("solid", "forearm.r", ms)
            );
        }
    }
    assert_eq!(
        doc.dependency("solid").unwrap(),
        converted.dependency("solid").unwrap()
    );
    let limit = voxlet_format::VoxletLimits::default().max_uncompressed_bytes / 128;
    let columns = (limit / 60000) + 1;
    for i in 0..columns {
        converted
            .parts
            .insert(format!("extra{i}"), doc.parts["hand.r"].clone());
    }
    converted.actions.insert(
        "many".into(),
        Action {
            beats_ms: (0..60000).collect(),
            ..Action::default()
        },
    );
    assert!(converted.validate().unwrap_err().contains("budget"));
}

#[test]
fn driver_validation_rejects_reverse_drive_and_conflicting_writers_and_compiles() {
    let mut doc = inspector();
    doc.params.insert(
        "turn".into(),
        serde_json::from_value(json!({
            "kind": "scalar", "unit": "deg", "default_value": 0.0, "min": -90.0, "max": 90.0
        }))
        .unwrap(),
    );
    // Reject reverse drive: view-relative driver modifying its own ancestor/reference bone.
    doc.drivers.insert(
        "bad_reverse".into(),
        serde_json::from_value(json!({
            "scope": "view_relative",
            "input": {"kind":"view_azimuth_deg","reference_bone":"forearm.r","front_axis":[0,-1,0],"right_axis":[1,0,0]},
            "target": {"kind":"bone_angle","part":"upper.r","axis":[0,1,0]},
            "samples": [{"input":0.0,"value":{"kind":"scalar","value":0.0}},{"input":90.0,"value":{"kind":"scalar","value":10.0}}]
        }))
        .unwrap(),
    );
    assert!(doc.validate().unwrap_err().contains("ancestor"));

    // Replace with valid view-relative driver on a child bone.
    doc.drivers.clear();
    doc.drivers.insert(
        "valid_child".into(),
        serde_json::from_value(json!({
            "scope": "view_relative",
            "input": {"kind":"view_azimuth_deg","reference_bone":"upper.r","front_axis":[0,-1,0],"right_axis":[1,0,0]},
            "target": {"kind":"bone_angle","part":"hand.r","axis":[0,1,0]},
            "samples": [{"input":-90.0,"value":{"kind":"scalar","value":-10.0}},{"input":90.0,"value":{"kind":"scalar","value":10.0}}]
        }))
        .unwrap(),
    );
    let encoded = doc.encode("solid").unwrap();
    assert_eq!(
        u16::from_le_bytes([encoded.preview[4], encoded.preview[5]]),
        voxlet_format::VXC_SCHEMA_VERSION_V6
    );
    let decoded = encoded.decode().unwrap();
    assert!(decoded.bundle.rigs[0].extensions.is_some());

    // Reject duplicate exclusive writers on the same channel.
    let mut dup = doc.clone();
    dup.drivers
        .insert("dup_child".into(), doc.drivers["valid_child"].clone());
    assert!(dup.validate().unwrap_err().contains("conflicting"));
}

#[test]
fn path_and_easing_bake_into_the_playable_scene_without_expanding_the_source() {
    let mut doc = inspector();
    let action = json!({
        "beats_ms":[0,1000],
        "tracks":{"upper.r":{"kind":"angle","keys":[{"ms":0,"deg":0},{"ms":1000,"deg":60,"ease":"ease_in"}]}},
        "representation_tracks":{"solid":{"body":{"kind":"trs","keys":[
            {"ms":0,"translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
            {"ms":1000,"translation":[10,0,0],"rotation_quat":[0,0,0,1],"scale":[2,2,2],
             "ease":[0.42,0,0.58,1],"path":{"controls":[[0,8,0],[10,8,0]],"orient":true}}
        ]}}}
    });
    doc.actions.insert(
        "move".into(),
        serde_json::from_value(action.clone()).unwrap(),
    );
    let id = doc.revision().unwrap();
    let encoded = doc.encode("solid").unwrap();
    let world = encoded.decode().unwrap().bundle;
    let clip = world.rigs[0].clips.iter().find(|c| c.id == "move").unwrap();
    let body = clip.tracks.iter().find(|t| t.bone_id == "body").unwrap();
    assert_eq!(
        doc.actions["move"]
            .track("solid", "body")
            .unwrap()
            .times()
            .count(),
        2
    );
    assert_eq!(id, doc.revision().unwrap());
    let mid = body.keyframes.iter().find(|k| k.t == 0.5).unwrap();
    assert!((mid.translation[0] - 5.).abs() < 0.002 && (mid.translation[1] - 6.).abs() < 0.002);
    assert!((mid.scale[0] - 1.5).abs() < 0.001);
    let forward = Quat::from_array(body.keyframes[0].rotation_quat) * glam::Vec3::X;
    assert!(forward.dot(glam::Vec3::Y) > 0.999);
    let head = clip.tracks.iter().find(|t| t.bone_id == "upper.r").unwrap();
    let angle = doc.actions["move"]
        .angle_at("front", "upper.r", 500)
        .unwrap();
    assert!((18.0..20.0).contains(&angle));
    let key = head.keyframes.iter().find(|k| k.t == 0.5).unwrap();
    assert!(
        (Quat::from_array(key.rotation_quat)
            .to_axis_angle()
            .1
            .to_degrees()
            - angle)
            .abs()
            < 0.05
    );
    for (key, ease) in [(0, json!("ease_in")), (1, json!([0, 0, 1, 2]))] {
        let mut bad = action.clone();
        bad["tracks"]["upper.r"]["keys"][key]["ease"] = ease;
        doc.actions
            .insert("move".into(), serde_json::from_value(bad).unwrap());
        assert!(doc.validate().is_err());
    }
}

#[test]
fn delayed_paths_hold_tangent_orientation_before_and_after_motion() {
    let mut doc = inspector();
    let held = |ms: u32, x: f32| json!({"ms":ms,"translation":[x,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]});
    let mut arrival = held(800, 10.);
    arrival["path"] = json!({"controls":[[0,8,0],[10,8,0]],"orient":true});
    let action = json!({
        "beats_ms":[0,1000],
        "representation_tracks":{"solid":{"body":{"kind":"trs","keys":[
            held(0,0.),held(200,0.),arrival,held(1000,10.)
        ]}}}
    });
    doc.actions
        .insert("move".into(), serde_json::from_value(action).unwrap());
    let world = doc.encode("solid").unwrap().decode().unwrap().bundle;
    let clip = world.rigs[0].clips.iter().find(|c| c.id == "move").unwrap();
    let keys = &clip
        .tracks
        .iter()
        .find(|t| t.bone_id == "body")
        .unwrap()
        .keyframes;
    for key in keys.iter().take(2) {
        assert!((Quat::from_array(key.rotation_quat) * glam::Vec3::X).y > 0.999);
    }
    for key in keys.iter().rev().take(2) {
        assert!((Quat::from_array(key.rotation_quat) * glam::Vec3::X).y < -0.999);
    }
}
