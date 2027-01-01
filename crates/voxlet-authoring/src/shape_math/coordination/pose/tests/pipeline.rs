use super::assembly;
use crate::{guard::Policy, query::Query};
use serde_json::{json, Value};
use std::cell::Cell;

fn mixed() -> Value {
    let center =
        json!({"part":"arm","particle":{"kind":"point","patch":"strip","point_id":"center"}});
    let mut sheet = crate::shape_math::coordination::example()["sheets"][0]["pieces"][0].clone();
    sheet["id"] = json!("label");
    sheet["mesh"]["positions"] = json!([[24, 24], [24, 32], [32, 28]]);
    sheet["mesh"]["handles"] = json!([]);
    sheet["mesh"]["anchors"] = json!([{"id":"ink","source":[32,28]}]);
    sheet["follow"] = json!([{"points":["pixel"],"vertices":[0,1,2],"from_ms":0}]);
    sheet["controls"] = json!([{"vertices":[2],"factors":["gain","hinge"],"translate":[1,0]}]);
    let input = json!({
        "times_ms":[0,200,400],
        "axes":[
            {"name":"extra","range":[0,0.25],"start":0.125},
            {"name":"hinge","range":[0,1],"start":0.25},
            {"name":"gain","range":[0,1],"start":0.5}
        ],
        "signals":{"recorded":{"pose":"world","param":"turn"}},
        "channels":[
            {"name":"turn","terms":[{"factors":["recorded"]},{"factors":["extra"],"window":{"recorded":[0.5,0.125]}}]},
            {"name":"bulge","terms":[{"factors":["gain","hinge"]}]}
        ],
        "poses":{
            "world":{"rep":"solid","action":"cycle","markers":{"p":center,"root":{"part":"base"}}},
            "live":{"rep":"art","action":"cycle","markers":{"elbow":{"part":"arm"},"pivot":{"part":"base"}}},
            "projected":{"rep":"solid","action":"cycle","markers":{"pixel":center},"canvas":"drawing",
                "camera":{"target":[0,0,0],"yaw_deg":0,"pitch_deg":0,"ortho_height":32,"size":[64,64]}}
        },
        "sheets":[{"canvas":"drawing","size":[64,64],"pieces":[sheet]}],
        "constraints":[
            {"id":"height","measure":{"kind":"offset","points":["root","p"],"axis":[0,0,1]},"range":[0.24,0.26],"scale":0.1},
            {"id":"bone","measure":{"kind":"distance","points":["elbow","pivot"]},"range":[0,100],"scale":1},
            {"id":"label","measure":{"kind":"distance","points":["pixel","ink"]},"range":[0,25],"scale":1}
        ],
        "proposal_ms":200
    });
    json!({"op":"shape_math","task":{"kind":"coordination","input":input}})
}

#[test]
fn independent_clip_signals_drive_view_and_drawing_without_feedback() {
    let doc = assembly();
    let before = doc.revision().unwrap();
    let query: Query = serde_json::from_value(mixed()).unwrap();
    let n = Cell::new(0);
    let out = query
        .with_products(&doc, &Policy::default(), |key| {
            n.set(n.get() + 1);
            let encoded = doc.encode(key)?;
            let product = encoded.decode()?;
            Ok(Some((
                encoded.report.asset.ok_or("missing asset")?.artifact,
                product,
            )))
        })
        .unwrap();
    assert_eq!(n.get(), 2);
    assert_eq!(doc.revision().unwrap(), before);
    let evidence = &out["evidence"];
    assert_eq!(evidence["revision"], before);
    let actual = &evidence["clip_only"]["frames"];
    assert_eq!(actual[1]["signals"]["recorded"], 0.5);
    assert_eq!(
        actual[1]["groups"]["world"]["parameters"]["turn"]["source"],
        "action_track"
    );
    let forced = &evidence["start"]["frames"];
    assert_eq!(forced[0]["controls"]["turn"], 0.);
    assert_eq!(forced[1]["controls"]["turn"], 0.625);
    assert_eq!(forced[2]["controls"]["turn"], 0.);
    for id in ["world", "projected", "live"] {
        assert_eq!(
            forced[1]["groups"][id]["parameters"]["turn"]["value"],
            0.625
        );
    }
    let view = &forced[1]["groups"]["projected"];
    let panel = &forced[1]["groups"]["drawing"];
    let delta = |a: &Value, b: &Value| a[0].as_f64().unwrap() - b[0].as_f64().unwrap();
    let dx = delta(
        &view["points"]["pixel"],
        &actual[0]["groups"]["projected"]["points"]["pixel"],
    );
    assert!((panel["anchors"]["ink"][0].as_f64().unwrap() - 32. - dx - 0.125).abs() < 1e-4);
    assert_eq!(panel["pieces"]["label"]["follow"][0]["mode"], "translation");
    assert_eq!(evidence["selected"]["satisfies_measured"], true);
    assert_eq!(evidence["proposal"]["time_ms"], 200);
    let handles = evidence["proposal"]["sheets"][0]["warps"]["label"]["handles"]
        .as_array()
        .unwrap();
    let pin = handles.iter().find(|h| h["vertex"] == 2).unwrap();
    for i in [0, 1] {
        assert!(
            (pin["target"][i].as_f64().unwrap() - panel["anchors"]["ink"][i].as_f64().unwrap())
                .abs()
                < 1e-4
        );
    }
}

#[test]
fn missing_projection_blocks_one_sheet_without_erasing_world_evidence() {
    let mut q = mixed();
    q["task"]["input"]["poses"]["projected"]["markers"]["pixel"]["particle"]["point_id"] =
        json!("absent");
    let query: Query = serde_json::from_value(q).unwrap();
    let out = query.run(&assembly(), &Policy::default()).unwrap();
    let x = &out["evidence"];
    assert_eq!(x["start"]["status"], "unknown");
    assert!(x["start"]["readings"][0]["value"].is_number());
    assert_eq!(x["start"]["readings"][6]["unknown"], "missing_marker");
    assert!(x["proposal"]["blocked"].is_string());
}

#[test]
fn no_world_to_canvas_shortcut_or_stale_access() {
    let mut q = mixed();
    q["task"]["input"]["sheets"][0]["pieces"][0]["follow"][0]["points"] = json!(["p"]);
    let query: Query = serde_json::from_value(q.clone()).unwrap();
    assert!(query
        .run(&assembly(), &Policy::default())
        .unwrap_err()
        .contains("co-registered"));
    q["revision"] = json!("earlier");
    let stale: Query = serde_json::from_value(q).unwrap();
    let error = stale
        .with_products(&assembly(), &Policy::default(), |_| {
            panic!("read stale product")
        })
        .unwrap_err();
    assert!(error.contains("stale entity revision"));
}

#[test]
fn require_in_frame_separates_offscreen_coordinates_from_coverage() {
    let mut q = mixed();
    let pose = &mut q["task"]["input"]["poses"]["projected"];
    pose["require_in_frame"] = json!(true);
    pose["camera"]["target"] = json!([10000, 0, 0]);
    let query: Query = serde_json::from_value(q).unwrap();
    let out = query.run(&assembly(), &Policy::default()).unwrap();
    let x = &out["evidence"];
    assert_eq!(x["start"]["status"], "unknown");
    assert_eq!(
        x["start"]["frames"][0]["groups"]["projected"]["outside_canvas"],
        json!(["pixel"])
    );
    assert!(x["coverage"]["ranges"][6]["samples"]["min"].is_null());
}

#[test]
fn clip_reference_owns_the_baseline_even_if_every_frame_receives_the_same_offset() {
    let mut q = mixed();
    q["task"]["input"]["constraints"] = json!([
        {"id":"added","measure":{"kind":"offset","points":["root","p"],"axis":[0,0,1]},
            "relative":{"kind":"clip_change"},"range":[0.24,0.26],"scale":0.1},
        {"id":"original","measure":{"kind":"distance","points":["root","p"]},
            "relative":{"kind":"clip_ratio"},"range":[0.01,10],"scale":0.1},
        {"id":"motion","measure":{"kind":"clip_drift","point":"p"},
            "range":[0.24,10],"scale":1}
    ]);
    let query: Query = serde_json::from_value(q).unwrap();
    let out = query.run(&assembly(), &Policy::default()).unwrap();
    let x = &out["evidence"];
    let frame = &x["start"]["readings"];
    assert!((frame[0]["value"].as_f64().unwrap() - 0.25).abs() < 1e-4);
    assert!(frame[3]["reference"].as_f64().unwrap() > 1.);
    assert_eq!(x["clip_only"]["readings"][3]["value"], 1.);
    assert_eq!(x["clip_only"]["readings"][6]["value"], 0.);
    assert!(frame[6]["value"].as_f64().unwrap() >= 0.24);
}

#[test]
fn a_missing_reference_cannot_be_substituted_with_a_hypothesis() {
    let mut q = mixed();
    q["task"]["input"]["constraints"] = json!([{"id":"bad","measure":{"kind":"clip_drift","point":"ink"},
        "range":[0,1],"scale":1}]);
    let query: Query = serde_json::from_value(q).unwrap();
    assert!(query
        .run(&assembly(), &Policy::default())
        .unwrap_err()
        .contains("unforced pose"));
}

#[test]
fn missing_unmeasured_projection_cannot_satisfy_a_required_view() {
    let mut q = mixed();
    let view = &mut q["task"]["input"]["poses"]["projected"];
    view["require_in_frame"] = json!(true);
    view["markers"]["lost"] =
        json!({"part":"arm","particle":{"kind":"point","patch":"strip","point_id":"absent"}});
    let query: Query = serde_json::from_value(q).unwrap();
    let out = query.run(&assembly(), &Policy::default()).unwrap();
    let proof = &out["evidence"];
    assert_eq!(proof["start"]["status"], "unknown");
    assert!(proof["start"]["frames"][0]["groups"]["projected"]["missing"]["lost"].is_string());
    assert!(proof["start"]["frames"][0]["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s.as_str().unwrap().contains("missing required")));
    assert!(proof["proposal"]["blocked"].is_string());
}

#[test]
fn every_view_of_one_action_uses_the_same_joints() {
    let mut q = mixed();
    q["task"]["input"]["poses"]["world"]["joints"] = json!({
        "arm":{"kind":"offset","angle":"extra","axis":[0,0,1]}
    });
    let query: Query = serde_json::from_value(q.clone()).unwrap();
    let out = query.run(&assembly(), &Policy::default()).unwrap();
    for frame in out["evidence"]["start"]["frames"].as_array().unwrap() {
        let groups = &frame["groups"];
        let joints = &groups["world"]["joint_springs"];
        assert_eq!(joints[0]["initial_deg"], 0.125);
        assert_eq!(joints, &groups["projected"]["joint_springs"]);
        assert_eq!(groups["live"]["joint_springs"], json!([]));
    }
    q["task"]["input"]["poses"]["projected"]["joints"] = json!({
        "arm":{"kind":"offset","angle":"extra","axis":[0,0,-1]}
    });
    let query: Query = serde_json::from_value(q).unwrap();
    assert!(query
        .run(&assembly(), &Policy::default())
        .unwrap_err()
        .contains("conflicting joint controls"));
}

#[test]
fn a_joint_release_must_begin_within_the_observed_timeline() {
    let mut q = mixed();
    q["task"]["input"]["poses"]["world"]["joints"] = json!({
        "arm":{"kind":"release","initial":"extra","axis":[0,0,1],
               "max_deg":30,"frequency_hz":1,"damping_ratio":1,"start_ms":401}
    });
    let query: Query = serde_json::from_value(q).unwrap();
    assert!(query
        .run(&assembly(), &Policy::default())
        .unwrap_err()
        .contains("no sample reaches"));
}
