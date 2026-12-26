//! Probe and edit through the same public requests used by device hosts.
use serde_json::{json, Value};
use voxlet_authoring::portable::Request;
use voxlet_compiler::entity::Document;

fn run(request: Value) -> Result<Value, String> {
    let request: Request = serde_json::from_value(request).map_err(|e| e.to_string())?;
    Ok(request.run()?.result)
}

fn source() -> Value {
    // Two unrelated points with the same name and material overlap at 200 ms.
    json!({
        "schema_version":2, "entity_id":"assembly",
        "parts":{"front":{"role":"rotor"},"back":{"role":"base"},
                 "child":{"role":"attachment","parent":"front"}},
        "actions":{
            "turn":{"beats_ms":[0,200,400],"angles_deg":{"front":[0,90,0]}},
            "tilt":{"beats_ms":[0,200,400],"angles_deg":{"back":[0,30,0]}}
        },
        "representations":{"dots":{"kind":"surface","spacing":0.5,"nodes":{
            "front":{"axis":[0,1,0],"patches":{"ink":{"material":{"rgb":[80,100,120]},
                "shape":{"kind":"points","points":{
                    "pin":{"pos":[2,0,0],"normal":[0,-1,0],"radius":0.5}
                }}}}},
            "back":{"axis":[0,1,0],"patches":{"ink":{"material":{"rgb":[80,100,120]},
                "shape":{"kind":"points","points":{
                    "pin":{"pos":[0,1,-2],"normal":[0,-1,0],"radius":0.7},
                    "tick":{"pos":[2,1,0],"normal":[0,-1,0],"radius":0.7}
                }}}}},
            "child":{"offset":[1,0,0]}
        }}}
    })
}

fn probe(doc: &Value, params: Value) -> Result<Value, String> {
    let mut request = json!({"op":"probe_region","rep":"dots","action":"turn","time_ms":200,
        "size":[160,160],"view_deg":[0,0],"region":{"kind":"rect","rect":[0,0,160,160]}});
    request
        .as_object_mut()
        .unwrap()
        .extend(params.as_object().unwrap().clone());
    run(json!({"op":"query","source":doc,"request":request}))
}

fn trial(doc: &Value, ops: Value) -> Result<Value, String> {
    run(json!({"op":"trial","source":doc,"policy":{},"changes":[{"rep":"dots","ops":ops}]}))
}

fn paint(selection: &Value) -> Value {
    json!({"op":"draw","part":"front","patch":"ink","stroke":{"id":"tint",
        "region":{"kind":"selection","selection":selection},
        "effect":{"kind":"paint","material":{"rgb":[255,100,10]}}}})
}

#[test]
fn posed_mask_selects_only_the_front_owner_and_freezes_the_names() {
    let doc = source();
    let full = probe(&doc, json!({"part":"front"})).unwrap();
    let group = &full["evidence"]["groups"][0];
    let [x, y, w, h]: [u32; 4] = serde_json::from_value(group["bounds"].clone()).unwrap();
    let at = [x + w / 2, y + h / 2];
    let pixel = json!({"kind":"point","at":at});
    let mask = json!({"kind":"mask","rect":[at[0],at[1],2,1],"rows":["10"]});
    let selected = probe(
        &doc,
        json!({"region":mask,"details":true,"revision":full["revision"]}),
    )
    .unwrap();
    let hits = &selected["evidence"];
    assert_eq!(hits["selected_pixels"], 1);
    assert_eq!(hits["groups"][0]["part"], "front");
    assert_eq!(hits["groups"][0]["ids"], json!(["pin"]));
    assert_eq!(hits["groups"][0]["selection"], group["selection"]);
    for params in [
        json!({"region":pixel,"part":"back"}),
        json!({"region":pixel,"time_ms":0}),
    ] {
        let rear = probe(&doc, params).unwrap();
        assert_eq!(rear["evidence"]["groups"][0]["part"], "back");
    }
    let selection = &group["selection"];
    let edited = trial(&doc, json!([paint(selection)])).unwrap();
    let nodes = &edited["candidate"]["representations"]["dots"]["nodes"];
    assert_eq!(
        nodes["front"]["patches"]["ink"]["strokes"][0]["region"],
        json!({"kind":"points","ids":["pin"]})
    );
    // Compare both nodes with the same defaults and f32 precision as the editable source.
    let original: Document = serde_json::from_value(doc.clone()).unwrap();
    assert_eq!(
        nodes["back"],
        json!(original)["representations"]["dots"]["nodes"]["back"]
    );
    assert!(trial(&edited["candidate"], json!([paint(selection)]))
        .unwrap_err()
        .contains("stale"));
    assert!(
        probe(&edited["candidate"], json!({"revision":full["revision"]}))
            .unwrap_err()
            .contains("stale")
    );
    let mut wrong = paint(selection);
    wrong["part"] = json!("back");
    assert!(trial(&doc, json!([wrong]))
        .unwrap_err()
        .contains("different"));
}

#[test]
fn inserted_names_do_not_extend_a_selection_or_reuse_extracted_points() {
    let mut doc = source();
    let new_point = json!({"pos":[-2,0,0],"normal":[0,-1,0],"radius":0.5});
    doc["representations"]["dots"]["nodes"]["front"]["patches"]["ink"]["shape"]["points"]["a"] =
        new_point;
    let result = probe(&doc, json!({"part":"front","time_ms":0})).unwrap();
    let selection = &result["evidence"]["groups"][0]["selection"];
    assert_eq!(selection["ranges"], json!([["a", "pin"]]));
    let insert = |id| {
        json!({"op":"add_point","part":"front","patch":"ink","point_id":id,
        "point":{"pos":[0,0,0],"normal":[0,-1,0],"radius":0.5}})
    };
    let draft = trial(&doc, json!([insert("mid"), paint(selection)])).unwrap();
    let patch = &draft["candidate"]["representations"]["dots"]["nodes"]["front"]["patches"]["ink"];
    assert_eq!(patch["strokes"][0]["region"]["ids"], json!(["a", "pin"]));

    let split = json!({"op":"split","part":"front","patch":"ink","ids":["a"],"new_part":"piece"});
    for ops in [
        json!([split, insert("a"), paint(selection)]),
        json!([split, paint(selection), insert("a")]),
    ] {
        assert!(trial(&doc, ops).unwrap_err().contains("replaced"));
    }
}

#[test]
fn split_and_reparent_keeps_the_old_driver_in_scope_and_rejects_recycled_ids() {
    let doc = source();
    let result = probe(&doc, json!({"part":"front"})).unwrap();
    let selection = &result["evidence"]["groups"][0]["selection"];
    let split =
        json!({"op":"split","part":"front","patch":"ink","new_part":"piece","selection":selection});
    let draft = trial(
        &doc,
        json!([split,{"op":"set_joint","part":"piece","parent":"back"}]),
    )
    .unwrap();
    assert_eq!(
        draft["trial"]["joint_impacts"]["piece"]["actions"],
        json!(["tilt", "turn"])
    );
    assert_eq!(draft["trial"]["tracks"].as_array().unwrap().len(), 2);
    assert_eq!(draft["candidate"]["parts"]["piece"]["parent"], "back");
    let mut patch = doc["representations"]["dots"]["nodes"]["front"]["patches"]["ink"].clone();
    patch["center"] = json!([2, 2, 0]);
    let replace = json!({"op":"add_patch","part":"front","patch":"ink","source":patch});
    assert!(trial(&doc, json!([split, replace, paint(selection)]))
        .unwrap_err()
        .contains("replaced"));
    for ranges in [
        json!([["pin", "pin"], ["pin", "pin"]]),
        json!([["tick", "pin"]]),
        json!([]),
    ] {
        let mut invalid = selection.clone();
        invalid["ranges"] = ranges;
        assert!(trial(&doc, json!([paint(&invalid)])).is_err());
    }
}

#[test]
fn changing_a_joint_requires_fresh_motion_coverage_when_goals_are_configured() {
    let doc = source();
    let draft = run(json!({"op":"trial","source":doc,
        "policy":{"rules":{"other":{"rep":"dots","kind":"posed_ray","action":"tilt","beat":0,
            "origin":[0,-5,-2],"direction":[0,1,0],"expect":{"kind":"hit",
            "target":{"part":"back","patch":"ink"},"point_id":"pin"}}}},
        "changes":[{"rep":"dots","ops":[{"op":"set_joint","part":"front","pivot":[1,0,0]}]}]
    }))
    .unwrap();
    assert_eq!(
        draft["trial"]["joint_impacts"]["front"]["descendants"],
        json!(["child"])
    );
    assert_eq!(draft["trial"]["tracks"][0]["uncovered"], json!(["front"]));
    assert_eq!(draft["trial"]["stop"], "missing_action_goals");
    assert_eq!(draft["trial"]["eligible"], false);
}

#[test]
fn scene_returns_pinned_entity_addresses_for_each_instance() {
    let doc = source();
    let result = run(json!({"op":"scene","sources":{"unit":doc},
        "cast":{"id":"pair","assets":{"item":{"directory":"unit","rep":"dots"}},
            "actors":{"a":{"asset":"item","position":[-4,0,0]},"b":{"asset":"item","position":[4,0,0]}},
            "cameras":[{"id":"view","name":"View","target":[0,0,0],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":16}]},
        "inspection":{"viewport":[160,160],"probes":{"box":{"kind":"probe_region",
            "region":{"kind":"rect","rect":[0,0,160,160]}}}}
    })).unwrap();
    let groups = result["inspection"]["samples"][0]["probes"]["box"]["groups"]
        .as_array()
        .unwrap();
    for actor in ["a", "b"] {
        let group = groups
            .iter()
            .find(|g| g["actor"] == actor && g["part"] == "front")
            .unwrap();
        assert_eq!(
            group["selection"]["revision"],
            result["inspection"]["sources"]["item"]["revision"]
        );
        assert_eq!(group["selection"]["rep"], "dots");
        trial(&doc, json!([paint(&group["selection"])])).unwrap();
    }
}

#[test]
fn rebasing_keeps_the_tip_at_rest_and_rotates_about_the_corrected_center() {
    let doc = source();
    let draft = trial(
        &doc,
        json!([{"part":"front","op":"set_joint","pivot":[1,0,0]}]),
    )
    .unwrap();
    let trace = |asset: &Value, marker: Value| {
        let result = run(json!({"op":"query","source":asset,"request":{
            "op":"trace","rep":"dots","action":"turn","times_ms":[0,200,400],"marker":marker
        }}))
        .unwrap();
        result["evidence"]["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|sample| {
                let pos: [f32; 3] =
                    serde_json::from_value(sample["location"]["position"].clone()).unwrap();
                glam::Vec3::from(pos)
            })
            .collect::<Vec<_>>()
    };
    let marker = json!({"part":"front","particle":{"kind":"point","patch":"ink","point_id":"pin"}});
    let before = trace(&doc, marker.clone());
    let after = trace(&draft["candidate"], marker);
    let pivot = trace(&draft["candidate"], json!({"part":"front"}));
    assert!(after[0].distance(before[0]) < 0.01);
    assert!(after[1].distance(before[1]) > 1.);
    assert!(after[2].distance(after[0]) < 0.01);
    for (point, center) in after.iter().zip(&pivot) {
        assert!(center.distance(pivot[0]) < 0.01);
        assert!((point.distance(*center) - 1.).abs() < 0.01);
    }
}

#[test]
fn screen_probe_applies_camera_correction_without_changing_world_trace() {
    let mut doc = source();
    let baseline = probe(&doc, json!({"part":"front","time_ms":0})).unwrap();
    let world = |doc: &Value| {
        run(json!({"op":"query","source":doc,"request":{
            "op":"trace","rep":"dots","action":"turn","times_ms":[0],
            "marker":{"part":"front","particle":{"kind":"point","patch":"ink","point_id":"pin"}}
        }}))
        .unwrap()["evidence"]["samples"][0]["location"]["position"]
            .clone()
    };
    let before = world(&doc);
    doc["schema_version"] = json!(4);
    doc["drivers"] = json!({"correct":{
        "rep":"dots","scope":"view_relative",
        "input":{"kind":"view_azimuth_deg","reference_bone":"back",
            "front_axis":[0,-1,0],"right_axis":[1,0,0],"transition_deg":5},
        "target":{"kind":"bone_trs","part":"front"},
        "samples":([-30,0,30].map(|angle|json!({"input":angle,"value":{
            "kind":"trs","translation":[if angle==0 {2} else {0},0,0],
            "scale":[1,1,1],"rotation_quat":[0,0,0,1]}})))
    }});
    let shifted = probe(&doc, json!({"part":"front","time_ms":0})).unwrap();
    let x = |v: &Value| v["evidence"]["groups"][0]["bounds"][0].as_u64().unwrap();
    assert!(x(&shifted) > x(&baseline));
    assert_eq!(world(&doc), before);

    let scene = |doc: &Value| {
        run(json!({"op":"scene","sources":{"unit":doc},
        "cast":{"id":"one","assets":{"item":{"directory":"unit","rep":"dots"}},
            "actors":{"a":{"asset":"item","position":[0,0,0],"action":"turn"}},
            "cameras":[{"id":"view","name":"View","target":[0,0,0],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":16}]},
        "inspection":{"viewport":[160,160],"probes":{
            "ray":{"kind":"ray","origin":[2,-5,0],"direction":[0,1,0]},
            "box":{"kind":"probe_region","subject":{"actor":"a","part":"front"},
                   "region":{"kind":"rect","rect":[0,0,160,160]}}}}
    })).unwrap()["inspection"]["samples"][0]["probes"].clone()
    };
    let original = scene(&source());
    let corrected = scene(&doc);
    assert_eq!(original["ray"]["hit"]["part"], "front");
    assert_eq!(original["ray"], corrected["ray"]);
    let bounds = |v: &Value| v["box"]["groups"][0]["bounds"][0].as_u64().unwrap();
    assert!(bounds(&corrected) > bounds(&original));
}
