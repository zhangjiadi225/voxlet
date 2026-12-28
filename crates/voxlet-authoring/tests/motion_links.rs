use glam::Vec3;
use serde_json::{json, Value};
use voxlet_compiler::entity::{Compilation, Document, Edit};
use voxlet_format::{VoxletLimits, VoxletWorldBundle};
use voxlet_sim::{packet::HostPacket, VoxletSimulation};

fn key(ms: u32, x: f32, y: f32) -> Value {
    json!({"ms":ms,"translation":[x,y,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]})
}

fn source() -> Value {
    let scalar = json!({"kind":"scalar","min":0,"max":1,"default_value":0,"allow_host":false});
    let mut value = json!({
        "schema_version":5,"entity_id":"assembly",
        "parts":{
            "table":{"role":"parent"},"guide":{"role":"path","parent":"table"},
            "slide":{"role":"source","parent":"table"},"holder":{"role":"holder"},
            "needle":{"role":"follower","parent":"holder"},"dial":{"role":"indicator"}
        },
        "params":{"near":scalar,"done":scalar},
        "drivers":{"dial_motion":{"scope":"actor_pose","rep":"solid",
            "input":{"kind":"param","param":"near"},
            "target":{"kind":"bone_angle","part":"dial","axis":[0,0,1]},
            "samples":[{"input":0,"value":{"kind":"scalar","value":0}},
                       {"input":1,"value":{"kind":"scalar","value":90}}]}},
        "actions":{"move":{"beats_ms":[0,500],
            "representation_tracks":{"solid":{
                "slide":{"kind":"trs","keys":[key(0,0.,0.),key(200,2.,0.),key(500,2.,3.)]},
                "needle":{"kind":"angle","keys":[{"ms":0,"deg":0},{"ms":500,"deg":90}]}
            }},
            "motion_links":{"solid":[
                {"kind":"trace","source":{"part":"needle","anchor":"tip"},"target":"guide",
                 "path":[[0,0,0],[2,0,0],[2,3,0]],"radius":0.05,"param":"done"},
                {"kind":"contact","source":{"part":"needle","anchor":"tip"},"target":"guide",
                 "target_anchor":"corner","radius":0.25,"falloff":0.5,"param":"near"},
                {"kind":"follow","source":{"part":"slide","anchor":"grip","offset":[0.5,0,0]},
                 "target":"needle","target_anchor":"tip"}
            ]}
        }},
        "representations":{"solid":{"kind":"surface","spacing":0.4,"nodes":{
            "table":{"offset":[9,6,1]},"holder":{"offset":[2,-5,0]},
            "guide":{"offset":[1,0,0],"anchors":{"corner":[2,0,0]}},
            "slide":{"anchors":{"grip":[0.5,0,0]}},
            "needle":{"offset":[2,2,2],"anchors":{"tip":[1,0,0]},"axis":[0,0,1]},
            "dial":{"patches":{"body":{"material":{"rgb":[255,32,16]},
                "shape":{"kind":"box","size":[1,1,1]}}}}
        }}}
    });
    for (part, rotation) in [("table", 0.70710677), ("holder", -0.70710677)] {
        let first = json!({"ms":0,"translation":[0,0,0],
            "rotation_quat":[0,0,rotation,0.70710677],"scale":[2,1,1]});
        let mut last = first.clone();
        last["ms"] = json!(500);
        last["translation"] = json!([1, 2, 3]);
        value["actions"]["move"]["representation_tracks"]["solid"][part] =
            json!({"kind":"trs","keys":[first,last]});
    }
    value
}

fn document(value: Value) -> Document {
    serde_json::from_value(value).unwrap()
}

fn player(doc: &Document) -> VoxletSimulation {
    let bytes = doc.compile("solid").unwrap().bundle.encode_vxc().unwrap();
    let bundle = VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap();
    VoxletSimulation::new(bundle)
}

fn param(sim: &VoxletSimulation, id: &str) -> f32 {
    sim.resolved_actor_params("assembly")
        .into_iter()
        .find(|p| p.id == id)
        .unwrap()
        .value
}

fn seek(sim: &mut VoxletSimulation, ms: u64) {
    sim.seek_actor_time_ms("assembly", "move", ms).unwrap();
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.0001, "got {a}, expected {b}");
}

#[test]
fn compiled_links_follow_anchors_across_scaled_rotating_parents_and_drive_a_third_part() {
    let doc = document(source());
    let bundle = doc.compile("solid").unwrap().bundle;
    let rig = &bundle.rigs[0];
    let bone = |name: &str| rig.bones.iter().position(|b| b.id == name).unwrap();
    let params = &rig.extensions.as_ref().unwrap().clip_extensions["move"].param_tracks;
    assert!(
        params.iter().all(|p| p.keyframes.len() < 20),
        "straight runs should collapse"
    );
    let mut sim = player(&doc);
    for (ms, contact) in [
        (500, 0.),
        (0, 0.),
        (100, 0.),
        (150, 0.5),
        (200, 1.),
        (250, 0.5),
        (313, 0.),
    ] {
        seek(&mut sim, ms);
        let frame = sim.peek_observed();
        let pose = &frame.actors[0];
        let tip = pose.bones[bone("needle")].transform_point3(Vec3::X);
        let grip = pose.bones[bone("slide")].transform_point3(Vec3::X);
        assert!(tip.distance(grip) < 0.005, "{ms}: {tip} vs {grip}");
        close(param(&sim, "done"), ms as f32 / 500.);
        close(param(&sim, "near"), contact);
        let dial = pose.bones[bone("dial")].transform_vector3(Vec3::X);
        close(dial.y, (contact * std::f32::consts::FRAC_PI_2).sin());
    }
    seek(&mut sim, 260);
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: -1. })
        .unwrap();
    sim.step(60.);
    close(param(&sim, "done"), 0.4);
    close(param(&sim, "near"), 1.);
}

#[test]
fn curved_source_drives_staged_reveal_through_the_loop_seam() {
    let mut raw = source();
    let action = &mut raw["actions"]["move"];
    action["looped"] = json!(true);
    let tracks = &mut action["representation_tracks"]["solid"];
    for name in ["table", "holder"] {
        tracks[name]["keys"][1]["translation"] = json!([0, 0, 0]);
    }
    tracks["needle"]["keys"][1]["deg"] = json!(0);
    let mut corner = key(125, 2., 0.);
    corner["path"] = json!({"controls":[[0.1,0,0],[0.2,0,0]]});
    corner["ease"] = json!("ease_in");
    tracks["slide"]["keys"] = json!([key(0, 0., 0.), corner, key(250, 2., 3.), key(500, 0., 0.)]);
    raw["representations"]["solid"]["nodes"]["guide"]["patches"] = json!({
        "line":{"material":{"rgb":[32,96,255]},"shape":{"kind":"box","size":[2,3,0.2]}}
    });
    let mut world = document(raw).compile("solid").unwrap().bundle;
    world.environment.staging = Some(
        serde_json::from_value(json!({"surfaces":[{
            "actor":"assembly","part":"guide","param":"done",
            "reveal":{"kind":"path","points":[[0,0,0],[2,0,0],[2,3,0]]}
        }]}))
        .unwrap(),
    );
    let bytes = world.encode_vxc().unwrap();
    let mut sim = VoxletSimulation::new(
        VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap(),
    );
    let sample = |sim: &mut VoxletSimulation, ms| {
        seek(sim, ms);
        let result = sim.peek_observed();
        let stage = result.frame.staging.unwrap();
        let progress = stage.surfaces.values().next().unwrap().1.progress;
        close(progress, param(sim, "done"));
        progress
    };
    let early = sample(&mut sim, 62);
    assert!(
        (0.001..0.15).contains(&early),
        "curve should delay the stroke: {early}"
    );
    close(sample(&mut sim, 125), 0.4);
    close(sample(&mut sim, 430), 1.);
    close(sample(&mut sim, 500), 0.);
    close(sample(&mut sim, 562), early);
}

#[test]
fn moving_source_keys_rebakes_the_linked_clip_and_leaves_the_base_unmodified() {
    let doc = document(source());
    let base = Compilation::new(&doc).unwrap();
    let edits: Vec<Edit> = serde_json::from_value(json!([
        {"op":"remove_key","part":"slide","action":"move","local":true,"ms":200},
        {"op":"insert_key","part":"slide","action":"move","local":true,"key":key(400,2.,0.)}
    ]))
    .unwrap();
    let (changed, next) = base.edited(&doc, [("solid", edits.as_slice())]).unwrap();
    let mut original = VoxletSimulation::new(base.product("solid").unwrap().bundle.clone());
    let mut edited = VoxletSimulation::new(next.product("solid").unwrap().bundle.clone());
    seek(&mut original, 200);
    seek(&mut edited, 200);
    close(param(&original, "done"), 0.4);
    close(param(&edited, "done"), 0.2);
    close(param(&edited, "near"), 0.);
    seek(&mut edited, 400);
    close(param(&edited, "near"), 1.);
    let mut reopened = player(&document(serde_json::to_value(&changed).unwrap()));
    seek(&mut reopened, 400);
    close(param(&reopened, "done"), 0.4);
    let mut updated_link = source();
    updated_link["actions"]["move"]["motion_links"]["solid"][0]["radius"] = json!(0.1);
    assert_ne!(
        doc.dependency("solid").unwrap(),
        document(updated_link).dependency("solid").unwrap()
    );
}

#[test]
fn follow_alone_compacts_linear_translations_and_reuses_other_clips() {
    let mut raw = source();
    raw["params"] = json!({});
    raw["drivers"] = json!({});
    let action = &mut raw["actions"]["move"];
    let follow = action["motion_links"]["solid"][2].clone();
    action["motion_links"]["solid"] = json!([follow]);
    action["representation_tracks"]["solid"]
        .as_object_mut()
        .unwrap()
        .remove("needle");
    raw["actions"]["parked"] = json!({"beats_ms":[0,500],"motion_links":{"solid":[follow]}});
    let doc = document(raw);
    let base = Compilation::new(&doc).unwrap();
    let edit: Edit = serde_json::from_value(json!({
        "op":"update_key","part":"slide","action":"move","local":true,"key":key(200,1.,0.)
    }))
    .unwrap();
    let (updated, next) = base
        .edited(&doc, [("solid", std::slice::from_ref(&edit))])
        .unwrap();
    assert_eq!(next.work().updated_surface_tracks, ["solid"]);
    assert_eq!(next.work().reused_surface_clips["solid"], ["parked"]);
    let rig = &next.product("solid").unwrap().bundle.rigs[0];
    assert!(rig.extensions.is_none());
    let clip = rig.clips.iter().find(|c| c.id == "move").unwrap();
    let needle = clip.tracks.iter().find(|t| t.bone_id == "needle").unwrap();
    assert!(
        (3..=6).contains(&needle.keyframes.len()),
        "preserve the bend without 501 dense keys"
    );
    let mut sim = player(&updated);
    let index = |name: &str| rig.bones.iter().position(|b| b.id == name).unwrap();
    for ms in [0, 63, 199, 200, 201, 427, 500] {
        seek(&mut sim, ms);
        let frame = sim.peek_observed();
        let bones = &frame.actors[0].bones;
        let tip = bones[index("needle")].transform_point3(Vec3::X);
        let grip = bones[index("slide")].transform_point3(Vec3::X);
        assert!(tip.distance(grip) < 0.005, "{ms}: {tip} vs {grip}");
    }
}

#[test]
fn trace_requires_the_start_and_holds_while_lifted_or_reversing() {
    let mut raw = source();
    raw["actions"]["move"]["representation_tracks"]["solid"]["slide"]["keys"] = json!([
        key(0, 2., 2.),
        key(100, 0., 0.),
        key(200, 1., 0.),
        key(250, 1., 1.),
        key(300, 2., 1.),
        key(350, 1., 0.),
        key(400, 0., 0.),
        key(500, 2., 0.)
    ]);
    let mut sim = player(&document(raw));
    for (ms, expected) in [
        (0, 0.),
        (100, 0.),
        (200, 0.2),
        (300, 0.2),
        (400, 0.2),
        (500, 0.4),
    ] {
        seek(&mut sim, ms);
        close(param(&sim, "done"), expected);
    }
}

#[test]
fn fast_sweep_hits_both_endpoints_between_samples() {
    let mut raw = source();
    raw["actions"]["move"]["motion_links"]["solid"][0]["path"] = json!([[0, 0, 0], [2, 0, 0]]);
    raw["actions"]["move"]["representation_tracks"]["solid"]["slide"]["keys"] = json!([
        key(0, -1., 0.),
        key(1, 1., 0.),
        key(2, 3., 0.),
        key(500, 3., 0.)
    ]);
    let mut sim = player(&document(raw));
    for (ms, expected) in [(0, 0.), (1, 0.5), (2, 1.)] {
        seek(&mut sim, ms);
        close(param(&sim, "done"), expected);
    }
}

#[test]
fn source_edits_cannot_bypass_follow_and_driver_locks() {
    let edit: Edit = serde_json::from_value(json!({
        "op":"update_key","part":"slide","action":"move","local":true,"key":key(200,1.,0.)
    }))
    .unwrap();
    for locked in ["needle", "dial"] {
        let mut value = source();
        value["parts"][locked]["locked"] = json!(["motion"]);
        let err = document(value)
            .edited("solid", std::slice::from_ref(&edit))
            .unwrap_err();
        assert!(err.contains(locked) && err.contains("locked"), "{err}");
    }
}

#[test]
fn reject_bad_references_cycles_and_competing_writers_before_baking() {
    for (path, value, reason) in [
        (
            "/actions/move/motion_links/solid/0/source/part",
            json!("missing"),
            "unknown motion link part",
        ),
        (
            "/actions/move/motion_links/solid/1/target_anchor",
            json!("missing"),
            "invalid anchor",
        ),
        (
            "/actions/move/motion_links/solid/0/path",
            json!([[0, 0, 0], [0, 0, 0]]),
            "distinct",
        ),
        (
            "/actions/move/motion_links/solid/0/radius",
            json!(0),
            "radius",
        ),
        (
            "/actions/move/motion_links/solid/0/param",
            json!("bad"),
            "scalar parameter",
        ),
        (
            "/actions/move/motion_links/solid/0/param",
            json!("near"),
            "conflicting parameter",
        ),
        (
            "/actions/move/motion_links/solid/2/source",
            json!({"part":"needle"}),
            "cycle",
        ),
        ("/parts/slide/parent", json!("needle"), "cycle"),
        (
            "/drivers/dial_motion/target/part",
            json!("table"),
            "posed at runtime",
        ),
        (
            "/actions/move/motion_links/solid/2/target",
            json!("slide"),
            "conflicting translation",
        ),
    ] {
        let mut raw = source();
        *raw.pointer_mut(path).unwrap() = value;
        let message = document(raw).validate().unwrap_err();
        assert!(
            message.contains(reason),
            "{path}: expected {reason} in {message}"
        );
    }
}
