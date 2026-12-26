use serde_json::{json, Value};
use voxlet_authoring::{
    guard::{Mutation, Policy},
    query::Query,
};
use voxlet_compiler::entity::{Document, Edit, Lock, Representation, SourceMap};

fn view(part: &str) -> Value {
    json!({"kind":"pixels","canvas":[8,8],"palette":{"x":"#ff4444","y":"#44ff44","z":"#4422ff"},
        "layers":[{"part":part,"offset":[1,2],"frames":[["xx"],["yy"],["zz"]]}]})
}

fn signal() -> Document {
    let mut flat = view("dot");
    let layer = &mut flat["layers"][0];
    layer["poses"] = json!({"stop":{},"go":{"frame":1,"shift":[1,0]},"off":{"hidden":true}});
    layer["keys"] = json!({"change":[{},{"frame":1,"shift":[1,0]},{"hidden":true},{}]});
    serde_json::from_value(
        json!({"schema_version":2,"entity_id":"signal","parts":{"dot":{"role":"light"}},
            "actions":{"change":{"beats_ms":[0,120,400,600]}},
            "representations":{"flat":flat}
        }),
    )
    .unwrap()
}

fn two_views() -> Document {
    let mut left = view("led");
    let mut right = view("led");
    left["layers"][0]["poses"] =
        json!({"go":{"frame":2,"shift":[0,3]},"stop":{},"off":{"hidden":true}});
    right["layers"][0]["poses"] =
        json!({"go":{"frame":0,"shift":[2,0]},"stop":{"frame":1},"off":{"hidden":true}});
    serde_json::from_value(
        json!({"schema_version":2,"entity_id":"target","parts":{"led":{"role":"light"}},
            "representations":{"left":left,"right":right}
        }),
    )
    .unwrap()
}

fn action(doc: &Document, pattern: Option<Value>) -> Value {
    let req = json!({"op":"action","action":"change","pattern":pattern});
    serde_json::from_value::<Query>(req)
        .unwrap()
        .run(doc, &Policy::default())
        .unwrap()["evidence"]
        .take()
}

fn pattern() -> Value {
    action(&signal(), None)["pattern"].take()
}

#[test]
fn one_sequence_resolves_to_different_drawings_shifts_and_visibility_in_each_view() {
    let recipe = pattern();
    let names = json!(["stop", "go", "off", "stop"]);
    assert_eq!(recipe["tracks"]["dot"]["poses"], names);
    assert!(recipe["tracks"]["dot"].get("keys").is_none());
    let doc = two_views();
    let plan = action(&doc, Some(recipe));
    assert_eq!(plan["status"], "can_generate", "{plan}");
    assert_eq!(plan["binding"]["dot"], "led");
    let changes: Vec<Mutation> = serde_json::from_value(plan["changes"].clone()).unwrap();
    assert_eq!(changes.len(), 2);
    let trial = Policy::default().trial(&doc, &changes).unwrap();
    assert_eq!(trial.after.revision, plan["candidate_revision"]);
    assert!(trial.eligible);
    let candidate = trial.candidate;
    for (rep, frame, xy, rgb) in [
        ("left", 2, [1, 5], [68, 34, 255, 255]),
        ("right", 0, [3, 2], [255, 68, 68, 255]),
    ] {
        let product = candidate.encode(rep).unwrap().decode().unwrap();
        let SourceMap::Pixels { frames } = product.locations else {
            panic!()
        };
        let card = &product.bundle.cards[0];
        let start = (xy[1] * 8 + xy[0]) * 4;
        let frame_bytes = card.decode_true_color_frame_rgba(2).unwrap();
        assert_eq!(&frame_bytes[start..start + 4], &rgb);
        assert_eq!(frames[2].parts["led"].source_frame, frame);
        assert_eq!(frames[2].time_ms, 120);
        assert_eq!(frames[3].parts["led"].visible, 0);
        assert_eq!(frames[1].image_id, frames[4].image_id);
    }
    assert_eq!(
        action(&candidate, None)["pattern"]["tracks"]["led"]["poses"],
        names
    );
    assert!(doc.actions.is_empty());
}

#[test]
fn a_held_named_pose_can_resolve_to_a_different_drawing() {
    let mut doc = signal();
    let Representation::Pixels(art) = doc.representations.get_mut("flat").unwrap() else {
        panic!()
    };
    art.layers[0]
        .keys
        .get_mut("change")
        .unwrap()
        .fill(Default::default());
    let hold = action(&doc, None)["pattern"].take();
    assert_eq!(hold["tracks"]["dot"]["poses"], json!(vec!["stop"; 4]));
    let plan = action(&two_views(), Some(hold));
    assert_eq!(plan["pixel_only_parts"], json!(["led"]));
    let keys = &plan["changes"][1]["ops"][0]["keys"];
    assert!(keys.as_array().unwrap().iter().all(|k| k["frame"] == 1));
}

#[test]
fn missing_or_ambiguous_poses_block_transfer_and_a_lock_prevents_reassignment() {
    let doc = two_views();
    let mut broken = doc.clone();
    let Representation::Pixels(art) = broken.representations.get_mut("right").unwrap() else {
        panic!()
    };
    art.layers[0].poses.remove("go");
    let plan = action(&broken, Some(pattern()));
    assert_eq!(plan["status"], "blocked");
    assert!(plan["reason"]
        .as_str()
        .unwrap()
        .contains("right/led: missing pose go at beat 1"));
    assert!(plan.get("changes").is_none());
    let op: Edit = serde_json::from_value(
        json!({"op":"name_pose","part":"led","pose":"go","key":{"shift":[2,0]}}),
    )
    .unwrap();
    let restored = broken.edited("right", std::slice::from_ref(&op)).unwrap();
    assert_eq!(restored.revision().unwrap(), doc.revision().unwrap());
    broken
        .parts
        .get_mut("led")
        .unwrap()
        .locked
        .insert(Lock::Motion);
    assert!(broken
        .edited("right", &[op])
        .unwrap_err()
        .contains("locked"));
    let alias =
        serde_json::from_value(json!({"op":"name_pose","part":"dot","pose":"alias","key":{}}))
            .unwrap();
    let dup = signal().edited("flat", &[alias]).unwrap();
    assert!(action(&dup, None)["transfer_blocked"]
        .as_str()
        .unwrap()
        .contains("ambiguous"));
    let invalid = serde_json::from_value(
        json!({"op":"name_pose","part":"dot","pose":"broken","key":{"frame":8}}),
    )
    .unwrap();
    assert!(signal()
        .edited("flat", &[invalid])
        .unwrap_err()
        .contains("invalid named pose"));
}

#[test]
fn repainting_a_still_does_not_relabel_old_poses_or_hide_local_edits() {
    let doc = signal();
    let paint = |action: &str| {
        serde_json::from_value(
            json!({"op":"paint_pixel","part":"dot","action":action,"beat":0,
        "canvas":[1,2],"glyph":"z"}),
        )
        .unwrap()
    };
    let repainted = doc.edited("flat", &[paint("__rest")]).unwrap();
    let mut unchanged = pattern();
    unchanged["source_revision"] = json!(repainted.revision().unwrap());
    assert_eq!(action(&repainted, None)["pattern"], unchanged);
    let Representation::Pixels(art) = &repainted.representations["flat"] else {
        panic!()
    };
    let layer = &art.layers[0];
    assert_eq!(layer.frames[0], ["zx"]);
    assert_eq!(layer.frames[layer.poses["stop"].frame], ["xx"]);
    let changed = repainted.edited("flat", &[paint("change")]).unwrap();
    assert!(action(&changed, None)["transfer_blocked"]
        .as_str()
        .unwrap()
        .contains("beat 0"));
}

#[test]
fn a_pixel_only_sequence_cannot_claim_a_surface_performance() {
    let target: Document =
        serde_json::from_str(include_str!("../../../examples/authoring/flex/entity.json")).unwrap();
    let plan = action(&target, Some(pattern()));
    assert_eq!(plan["status"], "blocked");
    assert!(plan["reason"].as_str().unwrap().contains("surface"));
}

#[test]
fn repair_joins_one_beat_without_defeating_an_open_pose() {
    let doc: Document = serde_json::from_value(json!({
        "schema_version":2,"entity_id":"catch",
        "parts":{"arm":{"role":"lever","limits_deg":[0,90]},"stop":{"role":"stop"}},
        "actions":{"lock":{"beats_ms":[0,100,200],"angles_deg":{"arm":[0,0,0]}}},
        "representations":{"front":{"kind":"pixels","canvas":[8,8],"palette":{"a":"#ffaa00"},
            "layers":[{"part":"arm","offset":[3,3],"anchors":{"tip":[2,0]},"frames":[["aaa"]]},
                      {"part":"stop","offset":[3,5],"frames":[["a"]]}]}}
    }))
    .unwrap();
    let moving = json!({"part":"arm","anchor":"tip"});
    let target = json!({"part":"stop"});
    let mut rules = json!({
        "locked":{"rep":"front","kind":"join","beat":1,"action":"lock","moving":moving,
            "reference":target,"tolerance":0.001,"search":[{"part":"arm","deltas_deg":[90]}]},
        "free":{"rep":"front","kind":"separation","action":"lock","beat":2,
            "minimum":2.8,"a":moving,"b":target}
    });
    let repair = |rules: &Value| {
        let policy: Policy = serde_json::from_value(json!({"rules":rules})).unwrap();
        policy.repair(&doc, 1).unwrap()
    };
    let fixed = repair(&rules);
    assert!(fixed.eligible, "{:?}", fixed.after.checks);
    assert_eq!(
        fixed.candidate.actions["lock"].angles_deg["arm"],
        [0., 90., 0.]
    );
    assert_eq!(fixed.after.checks["free"].evidence["time_ms"], 200);
    rules["free"]["beat"] = json!(1);
    let conflict = repair(&rules);
    assert!(!conflict.eligible);
    assert!(!conflict.attempts[0].improved);
    assert_eq!(conflict.after.revision, conflict.before.revision);
    rules["free"]["beat"] = json!(3);
    let missing = repair(&rules);
    assert_eq!(missing.stop, "insufficient_evidence");
    assert!(missing.attempts.is_empty());
}
