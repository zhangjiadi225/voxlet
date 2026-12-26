use serde_json::json;
use voxlet_authoring::{
    guard::{Policy, Status},
    playback::{MotionGoal, Replay},
};
use voxlet_compiler::entity::{Document, Representation};

fn source() -> Document {
    serde_json::from_value(json!({
        "schema_version":2,"entity_id":"controls",
        "parts":{"pin":{"role":"pointer"},"base":{"role":"pivot"},"led":{"role":"indicator"}},
        "actions":{"turn":{"looped":true,"beats_ms":[0,2000,4000,6000],
            "angles_deg":{"base":[0,120,240,360]}}},
        "representations":{"card":{"kind":"pixels","canvas":[8,8],"palette":{"x":"#abcdef","o":"#ef0112"},
            "layers":[{"part":"pin","offset":[4,4],"frames":[["x"]]},
                {"part":"base","offset":[1,1],"frames":[["x"]]},
                {"part":"led","offset":[6,6],"frames":[["x"],["o"]],
                    "keys":{"turn":[{},{"frame":1},{},{}]}}]}}
    })).unwrap()
}

#[test]
fn a_hold_changes_only_at_the_key_and_the_loop_wraps_exactly() {
    let product = source().encode("card").unwrap().decode().unwrap();
    for smooth in [false, true] {
        let mut replay = Replay::new(&product.bundle);
        replay.sim.subframe_smooth = smooth;
        replay.play(&product.bundle.actors[0].id, "turn").unwrap();
        for (ms, expect) in [
            (0, 1),
            (1999, 1),
            (2000, 2),
            (3999, 2),
            (4000, 3),
            (5999, 3),
            (6000, 1),
        ] {
            let frame = replay.at(ms).unwrap();
            let card = &frame.frame.card_instances[0];
            let index = if card.frame_blend >= 1. {
                card.frame_index
            } else {
                card.prev_frame_index
            };
            assert_eq!(index, expect, "{ms} ms smoothing {smooth}");
        }
    }
}

#[test]
fn an_independent_track_checks_both_sides_of_the_loop_without_extra_drawings() {
    let source = source();
    let policy: Policy = serde_json::from_value(json!({"rules":{"lit":{
        "rep":"card","kind":"visible","action":"turn","part":"led","min_pixels":1
    }}}))
    .unwrap();
    let candidate = source
        .edited(
            "card",
            &[serde_json::from_value(json!({
                "op":"insert_key","part":"led","action":"turn","key":{"ms":1500,"deg":30}
            }))
            .unwrap()],
        )
        .unwrap();
    let report = policy.inspect(&candidate).unwrap();
    let finding = &report.checks["lit"];
    assert_eq!(finding.status, Status::Pass);
    let samples = finding.evidence["samples"].as_array().unwrap();
    let at = |ms| samples.iter().find(|s| s["time_ms"] == ms).unwrap();
    assert_eq!(at(1)["extra"], true);
    assert_eq!(at(1500)["sampled_beat"], 0);
    assert_eq!(at(1500)["source_keys"], json!(["led"]));
    assert_eq!(at(5999)["sampled_beat"], 2);
    assert_eq!(at(6000)["sampled_beat"], 0);
    assert_eq!(at(6000)["beat"], 3);
}

#[test]
fn edits_and_repairs_to_either_end_preserve_the_seam_and_winding() {
    let policy: Policy = serde_json::from_value(
        json!({"rules":{"end":{"kind":"join","rep":"card","action":"turn",
        "beat":3,"moving":{"part":"pin"},"reference":{"part":"base"},"tolerance":0,"align":true}}}),
    )
    .unwrap();
    let d = source();
    let finding = &policy.inspect(&d).unwrap().checks["end"];
    assert_eq!(finding.status, Status::Fail);
    assert_eq!(finding.evidence["sampled_beat"], 0);
    assert!(policy
        .inspect(&d.edited("card", &finding.allowed_edits).unwrap())
        .unwrap()
        .passed());
    let edited=d.edited("card",&serde_json::from_value::<Vec<_>>(json!([
        {"part":"base","op":"angle","action":"turn","beat":3,"degrees":370},
        {"part":"pin","op":"recolor_visible","action":"turn","beat":0,"from":"x","glyph":"o"}
    ])).unwrap()).unwrap();
    assert_eq!(
        edited.actions["turn"].angles_deg["base"],
        [10., 120., 240., 370.]
    );
    let Representation::Pixels(art) = &edited.representations["card"] else {
        unreachable!()
    };
    let keys = &art.layers[0].keys["turn"];
    assert_eq!(keys[0], keys[3]);
    assert_ne!(keys[0], keys[1]);
}

#[test]
fn reject_two_incompatible_values_for_one_loop_endpoint() {
    let mut doc = source();
    doc.actions
        .get_mut("turn")
        .unwrap()
        .angles_deg
        .get_mut("base")
        .unwrap()[3] = 45.;
    assert!(doc.compile("card").is_err());
    let mut doc = source();
    let Representation::Pixels(art) = doc.representations.get_mut("card").unwrap() else {
        unreachable!()
    };
    art.layers[2].keys.get_mut("turn").unwrap()[3].hidden = true;
    assert!(doc.compile("card").is_err());
    doc.actions.get_mut("turn").unwrap().looped = false;
    doc.compile("card").unwrap();
}

#[test]
fn a_different_direction_cannot_certify_a_named_clip() {
    let mut doc = source();
    for side in ["front", "right", "back", "left"] {
        doc.actions
            .insert(format!("turn_{side}"), doc.actions["turn"].clone());
    }
    let policy: Policy =
        serde_json::from_value(json!({"rules":{"match":{"kind":"visible","rep":"card",
        "action":"turn","part":"pin","min_pixels":1}}}))
        .unwrap();
    let finding = &policy.inspect(&doc).unwrap().checks["match"];
    assert_eq!(finding.status, Status::Unknown);
    assert!(finding.evidence.to_string().contains("turn_"));
    assert!(finding.allowed_edits.is_empty());
}

#[test]
fn a_blinking_indicator_cannot_certify_a_still_pointer() {
    let mut doc = source();
    doc.actions.get_mut("turn").unwrap().angles_deg.clear();
    let Representation::Pixels(art) = doc.representations.get_mut("card").unwrap() else {
        unreachable!()
    };
    art.layers[0].keys.insert(
        "turn".into(),
        serde_json::from_value(json!([{},{"shift":[0.25,0]},{"shift":[-0.25,0]},{}])).unwrap(),
    );
    let p = doc.encode("card").unwrap().decode().unwrap();
    let goal:MotionGoal=serde_json::from_value(json!({"action":"turn","moving":{"part":"pin"},"reference":{"part":"base"},
        "axis":[1,0,0],"window_ms":[0,6000],"min_excursion":0.2,"return_tolerance":0.01,"cycles":1})).unwrap();
    let result = goal
        .measure(&p, &p.bundle.actors[0].id, &doc.actions["turn"].beats_ms)
        .unwrap();
    assert_eq!(result.cycles, 1);
    assert!(!result.passed);
}
