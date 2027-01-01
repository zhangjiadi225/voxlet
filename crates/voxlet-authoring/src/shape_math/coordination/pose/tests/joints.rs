use super::{assembly, prepare, Group, Worlds};
use crate::{guard::Policy, query::Query};
use serde_json::{json, Value};
use voxlet_compiler::entity::{Lock, Representation};
use voxlet_sim::ParamValueSource;

fn mechanism(joints: Value) -> Group {
    serde_json::from_value(json!({
        "rep":"solid","action":"fold","markers":{"tip":{"part":"arm","anchor":"end"}},
        "joints":joints
    }))
    .unwrap()
}

fn near(point: Option<[f64; 3]>, x: f64, y: f64) {
    let p = point.unwrap();
    assert!(
        (p[0] - x).abs() < 1e-4 && (p[1] - y).abs() < 1e-4 && p[2].abs() < 1e-4,
        "{p:?}"
    );
}

#[test]
fn multiple_offsets_follow_the_original_track_with_no_declared_drivers() {
    let mut doc = assembly();
    doc.params.clear();
    doc.drivers.clear();
    doc.actions.remove("cycle");
    doc.representations.remove("art");
    let Representation::Surface(model) = doc.representations.get_mut("solid").unwrap() else {
        panic!("missing surface")
    };
    model.nodes.get_mut("base").unwrap().axis = Some([0., 0., 1.]);
    doc.actions
        .get_mut("fold")
        .unwrap()
        .angles_deg
        .insert("base".into(), vec![45., 45.]);
    let part = doc.parts.get_mut("arm").unwrap();
    part.limits_deg = Some([-15., 15.]);
    part.locked.insert(Lock::Motion);
    let before = doc.revision().unwrap();
    let group = mechanism(json!({
        "base":{"kind":"offset","angle":"raise","axis":[0,0,4]},
        "arm":{"kind":"offset","angle":"return","axis":[0,0,1]}
    }));
    let q: Query = serde_json::from_value(json!({"op":"shape_math","task":{
        "kind":"coordination","input":{
            "axes":[{"name":"raise","range":[0,90],"start":45},
                    {"name":"bend","range":[0,90],"start":90}],
            "channels":[{"name":"return","terms":[{"factors":["bend"],"gain":-1}]}],
            "poses":{"body":group},"times_ms":[0,200],
            "constraints":[{"id":"end","measure":{"kind":"target","point":"tip","target":[2,4,0]},
                "range":[0,0.001],"scale":0.001}]
        }
    }}))
    .unwrap();
    let out = q.run(&doc, &Policy::default()).unwrap();
    let report = &out["evidence"];
    assert_eq!(report["start"]["status"], "satisfied");
    let observed = &report["start"]["frames"][1]["groups"]["body"];
    assert_eq!(observed["parameters"], json!({}));
    assert_eq!(observed["scene_ms"], 200);
    assert_eq!(observed["joint_sources"]["arm"]["motion_locked"], true);
    assert_eq!(
        observed["joint_sources"]["arm"]["source_limits_deg"],
        json!([-15., 15.])
    );
    assert_eq!(observed["joint_springs"][0]["bone_id"], "arm");
    assert_eq!(observed["joint_springs"][0]["initial_deg"], -90.);
    assert_eq!(observed["joint_springs"][0]["rest_deg"], -90.);
    assert_eq!(
        report["clip_only"]["frames"][1]["groups"]["body"]["joint_springs"],
        json!([])
    );
    assert_eq!(doc.revision().unwrap(), before);
}

#[test]
fn release_uses_scene_time_across_rewind_and_never_contaminates_another_group() {
    let doc = assembly();
    let product = doc.compile("solid").unwrap();
    let triggered = mechanism(json!({
        "arm":{"kind":"release","initial":"swing","axis":[0,0,2],
            "max_deg":90,"frequency_hz":1,"damping_ratio":1,"start_ms":100}
    }));
    let ordinary = mechanism(json!({}));
    let controls = [String::from("swing")];
    let times = [0, 100, 350];
    let mut worlds = Worlds::default();
    let mut a = prepare(&triggered, &controls, &doc, &product, &times, &mut worlds).unwrap();
    let mut b = prepare(&ordinary, &controls, &doc, &product, &times, &mut worlds).unwrap();
    assert_eq!(a.joint_bounds(), vec![("swing".to_string(), 90., true)]);
    let candidate = Some(&[90.][..]);
    let late = a.observe(2, candidate, &mut worlds).unwrap();
    // Critical damping after 250 ms at 1 Hz, exactly on a player tick.
    let u = std::f64::consts::FRAC_PI_2;
    let angle = u * (1. + u) * (-u).exp();
    near(late.points["tip"], 4. + 2. * angle.cos(), 2. * angle.sin());
    assert_eq!(late.scene_ms, 350);
    assert_eq!(late.joint_springs[0].start_ms, Some(100));
    let reset = b.observe(2, candidate, &mut worlds).unwrap();
    assert_eq!(reset.scene_ms, 0);
    assert!(reset.joint_springs.is_empty());
    near(reset.points["tip"], 6., 0.);
    near(
        a.observe(1, candidate, &mut worlds).unwrap().points["tip"],
        4.,
        2.,
    );
    let clip = a.observe(1, None, &mut worlds).unwrap();
    assert_eq!(clip.scene_ms, 100);
    assert!(clip.joint_springs.is_empty());
    near(clip.points["tip"], 6., 0.);
    near(
        a.observe(0, candidate, &mut worlds).unwrap().points["tip"],
        6.,
        0.,
    );
    assert_eq!(
        a.observe(2, candidate, &mut worlds).unwrap().points,
        late.points
    );
    assert!(a.observe(1, Some(&[91.]), &mut worlds).is_err());
    near(
        a.observe(1, None, &mut worlds).unwrap().points["tip"],
        6.,
        0.,
    );
}

#[test]
fn a_looped_clip_does_not_restart_the_joint_release() {
    let doc = assembly();
    let product = doc.compile("solid").unwrap();
    let mut triggered = mechanism(json!({
        "arm":{"kind":"release","initial":"swing","axis":[0,0,1],
            "max_deg":90,"frequency_hz":1,"damping_ratio":1,"start_ms":400}
    }));
    triggered.action = "cycle".into();
    let controls = [String::from("swing")];
    let mut worlds = Worlds::default();
    let mut pose = prepare(
        &triggered,
        &controls,
        &doc,
        &product,
        &[0, 400],
        &mut worlds,
    )
    .unwrap();
    let first = pose.observe(0, Some(&[-90.]), &mut worlds).unwrap();
    let repeat = pose.observe(1, Some(&[-90.]), &mut worlds).unwrap();
    assert_eq!(first.sampled_ms, 0.);
    assert_eq!(repeat.sampled_ms, 0.);
    assert_eq!(repeat.scene_ms, 400);
    near(first.points["tip"], 6., 0.);
    near(repeat.points["tip"], 4., -2.);
}

#[test]
fn a_live_view_combines_scalar_and_local_rotation_without_changing_its_baseline() {
    let doc = assembly();
    let product = doc.compile("art").unwrap();
    let group: Group = serde_json::from_value(json!({
        "rep":"art","action":"cycle",
        "camera":{"size":[32,32],"target":[0,0,16],"yaw_deg":0,"pitch_deg":0,"ortho_height":32},
        "markers":{"tip":{"part":"arm","anchor":"end"}},
        "joints":{"base":{"kind":"offset","angle":"add","axis":[0,0,1]}}
    }))
    .unwrap();
    let controls = [String::from("turn"), String::from("add")];
    let mut worlds = Worlds::default();
    let mut pose = prepare(&group, &controls, &doc, &product, &[0], &mut worlds).unwrap();
    assert_eq!(pose.used(), ["turn"]);
    assert_eq!(pose.joint_bounds(), vec![("add".to_string(), 180., false)]);
    let rotated = pose.observe(0, Some(&[0.5, 45.]), &mut worlds).unwrap();
    assert_eq!(
        rotated.parameters["turn"].source,
        ParamValueSource::HostOverride
    );
    near(rotated.points["tip"], 16., 24.);
    let reset = pose.observe(0, None, &mut worlds).unwrap();
    assert_eq!(
        reset.parameters["turn"].source,
        ParamValueSource::ActionTrack
    );
    near(reset.points["tip"], 24., 16.);
}

#[test]
fn invalid_springs_fail_preflight_and_read_only_params_keep_their_permission() {
    let mut doc = assembly();
    doc.drivers.remove("expand");
    doc.params.get_mut("bulge").unwrap().allow_host = false;
    let product = doc.compile("solid").unwrap();
    let controls = [String::from("extra"), String::from("bulge")];
    for joints in [
        json!({"arm":{"kind":"offset","angle":"extra","axis":[0,0,0]}}),
        json!({"arm":{"kind":"offset","angle":"bulge","axis":[0,0,1]}}),
        json!({"arm":{"kind":"offset","angle":"unknown","axis":[0,0,1]}}),
        json!({"arm":{"kind":"release","initial":"extra","axis":[0,0,1],
            "max_deg":30,"frequency_hz":100,"damping_ratio":1}}),
    ] {
        assert!(prepare(
            &mechanism(joints),
            &controls,
            &doc,
            &product,
            &[0],
            &mut Worlds::default()
        )
        .is_err());
    }
}
