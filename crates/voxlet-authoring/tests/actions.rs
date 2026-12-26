use serde_json::{json, Value};
use voxlet_authoring::{
    guard::{Policy, Status},
    query::Query,
};
use voxlet_compiler::entity::{Document, Lock, Representation};

fn query(source: &Document, request: Value) -> Value {
    serde_json::from_value::<Query>(request)
        .unwrap()
        .run(source, &Policy::default())
        .unwrap()["evidence"]
        .take()
}

fn source() -> Document {
    serde_json::from_str(include_str!(
        "../../../examples/authoring/inspector/entity.json"
    ))
    .unwrap()
}

fn longer_forearm() -> Document {
    let raw = include_str!("../../../examples/authoring/inspector/entity.json")
        .replace("forearm.r", "elbow_joint");
    let mut d: Value = serde_json::from_str(&raw).unwrap();
    d["entity_id"] = json!("long_reach");
    d["actions"] = json!({});
    for layer in d["representations"]["front"]["layers"]
        .as_array_mut()
        .unwrap()
    {
        if layer["part"] == "elbow_joint" {
            let rows = layer["frames"][0].as_array_mut().unwrap();
            rows.insert(3, rows[3].clone());
            layer["anchors"]["wrist"][1] = json!(8);
        }
        if layer["part"] == "hand.r" {
            layer["offset"][1] = json!(7);
            layer["poses"] = json!({"open":{},"closed":{"frame":2}});
            let frames = layer["frames"].as_array_mut().unwrap();
            frames.push(json!([".nnnn.", "nmbbmn", "nsnnsn", "nw..wn", "nn..nn"]));
            frames.push(json!([".nnnn.", "nmbbmn", "nwnnwn", "nssssn", ".nnnn."]));
        }
    }
    let nodes = &mut d["representations"]["solid"]["nodes"];
    nodes["elbow_joint"]["patches"]["rail"]["shape"]["size"][2] = json!(17);
    nodes["elbow_joint"]["patches"]["rail"]["center"][2] = json!(-12.5);
    nodes["elbow_joint"]["anchors"]["wrist"][2] = json!(-21);
    nodes["hand.r"]["offset"][2] = json!(-21);
    nodes["elbow_joint"]["binding"] = json!({"kind":"blend","start":[0,0,5],"end":[0,0,-7]});
    serde_json::from_value(d).unwrap()
}

#[test]
fn from_static_asset_to_two_measured_cycles_across_different_proportions() {
    let doc = longer_forearm();
    let request = json!({"op":"action","action":"wave.r"});
    let missing = query(&doc, request.clone());
    assert_eq!(
        missing["representations"]["front"]["status"],
        "missing_clip"
    );
    let mut donor = serde_json::to_value(source()).unwrap();
    let hand = donor["representations"]["front"]["layers"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|l| l["part"] == "hand.r")
        .unwrap();
    hand["frames"]
        .as_array_mut()
        .unwrap()
        .push(json!([".nnnn.", "ndbbdn", "nwnnwn", "nssssn", ".nnnn."]));
    hand["poses"] = json!({"open":{},"closed":{"frame":1}});
    hand["keys"]["wave.r"] =
        json!([{}, {}, {}, {"frame":1}, {}, {}, {}, {"frame":1}, {}, {}, {}, {}, {}]);
    let original = query(&serde_json::from_value(donor).unwrap(), request.clone());
    let plan = query(
        &doc,
        json!({"op":"action","action":"wave.r","pattern":original["pattern"]}),
    );
    assert_eq!(plan["status"], "can_generate", "{plan}");
    assert_eq!(plan["binding"]["forearm.r"], "elbow_joint");
    assert_eq!(plan["pixel_only_parts"], json!(["hand.r"]));
    assert_eq!(
        original["pattern"]["tracks"]["hand.r"]["poses"][3],
        "closed"
    );
    let mut policy: Policy = serde_json::from_str(include_str!(
        "../../../examples/authoring/inspector/checks.json"
    ))
    .unwrap();
    policy
        .rules
        .retain(|_, r| matches!(r.test, voxlet_authoring::guard::Check::Motion { .. }));
    assert_eq!(policy.rules.len(), 2);
    let trial = policy
        .trial(
            &doc,
            &serde_json::from_value::<Vec<_>>(plan["changes"].clone()).unwrap(),
        )
        .unwrap();
    assert!(trial
        .before
        .checks
        .values()
        .all(|v| v.status == Status::Unknown));
    assert!(trial.eligible, "{:?}", trial.after.checks);
    assert_eq!(trial.after.revision, plan["candidate_revision"]);
    let front = trial.candidate.encode("front").unwrap().decode().unwrap();
    let voxlet_compiler::entity::SourceMap::Pixels { frames } = front.locations else {
        panic!()
    };
    for beat in [3, 7] {
        assert_eq!(frames[beat + 1].parts["hand.r"].source_frame, 2);
    }
    let described = query(
        &trial.candidate,
        json!({"op":"describe","selector":{"id":"hand.r"}}),
    );
    assert_eq!(
        described["parts"]["hand.r"]["inherited_pivots"]["wave.r"],
        "elbow_joint"
    );
    let published = query(&trial.candidate, request);
    assert_eq!(
        published["pattern"]["tracks"]["hand.r"]["poses"],
        original["pattern"]["tracks"]["hand.r"]["poses"]
    );
    for rep in ["front", "solid"] {
        let facts = &published["representations"][rep];
        assert_eq!(facts["status"], "playable");
        assert_eq!(facts["play"]["clip_id"], "wave.r");
        assert_eq!(facts["duration_ms"], 1200);
    }
    assert!(doc.actions.is_empty());
}

#[test]
fn a_pattern_cannot_guess_a_side_overwrite_a_track_or_bypass_a_limit() {
    let pattern = query(&source(), json!({"op":"action","action":"wave.r"}))["pattern"].take();
    let req = json!({"op":"action","action":"wave.r","pattern":pattern});
    let blocked = |source: &Document, request: Value, reason: &str| {
        let answer = query(source, request);
        assert_eq!(answer["status"], "blocked", "{answer}");
        assert!(
            answer["reason"].as_str().unwrap().contains(reason),
            "{answer}"
        );
        assert!(answer["changes"].is_null());
    };
    blocked(&source(), req.clone(), "already exists");
    let doc = longer_forearm();
    let angles = query(&doc, req.clone());
    assert_eq!(angles["status"], "can_generate");
    assert_eq!(angles["pixel_only_parts"], json!([]));
    let mut vague = req.clone();
    vague["pattern"]["tracks"]["forearm.r"]["selector"]["side"] = Value::Null;
    blocked(&doc, vague, "ambiguous");
    let mut reversed = req.clone();
    reversed["pattern"]["tracks"]["upper.r"]["axis"] = json!([0, -1, 0]);
    blocked(&doc, reversed, "axis");
    let mut limited = doc.clone();
    limited.parts.get_mut("elbow_joint").unwrap().limits_deg = Some([-1., 1.]);
    blocked(&limited, req.clone(), "limit violation at beat");
    let mut locked = doc.clone();
    locked
        .parts
        .get_mut("elbow_joint")
        .unwrap()
        .locked
        .insert(Lock::Motion);
    blocked(&locked, req, "locked");
}

#[test]
fn a_new_layer_sequence_is_playable_but_its_frame_indices_are_local() {
    let source:Document=serde_json::from_value(json!({"schema_version":2,"entity_id":"indicator","parts":{"signal":{"role":"light"}},
      "representations":{"flat":{"kind":"pixels","canvas":[8,8],"palette":{"a":"#ffeedd","b":"#00ff00"},
      "layers":[{"part":"signal","offset":[3,3],"frames":[["aa"],["bb"]]}]}}})).unwrap();
    let edits =
        serde_json::from_value::<Vec<_>>(json!([{"op":"animate","action":"flash","part":"signal",
        "beats_ms":[0,100,200],"keys":[{},{"frame":1},{}]}]))
        .unwrap();
    let next = source.edited("flat", &edits).unwrap();
    let info = query(&next, json!({"op":"describe"}));
    assert_eq!(info["parts"]["signal"]["driven_by"], json!(["flash"]));
    let facts = query(&next, json!({"op":"action","action":"flash"}));
    assert_eq!(facts["representations"]["flat"]["status"], "playable");
    assert!(facts["transfer_blocked"]
        .as_str()
        .unwrap()
        .contains("local pixel"));
    assert!(next.edited("flat", &edits).is_err());
    let Representation::Pixels(art) = &next.representations["flat"] else {
        unreachable!()
    };
    assert_eq!(art.layers[0].keys["flash"][1].frame, 1);
}
