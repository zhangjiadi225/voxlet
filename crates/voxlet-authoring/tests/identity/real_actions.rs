use crate::named::{accept, bindings, open, save, send};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use voxlet_authoring::portable::Session;
use voxlet_compiler::entity::{Document, REST};

const INK: &str = "ink";

struct Case<'a> {
    label: &'a str,
    asset: &'a str,
    part: &'a str,
    seed_rgb: [u8; 3],
    relay_rgb: [u8; 3],
    seed_cell: [u16; 2],
    dests: &'a [(&'a str, usize, &'a str, [u16; 2])],
}

const CASES: &[Case<'_>] = &[
    Case {
        label: "danfeng_unique_patch",
        asset: "shanhai/danfeng/entity.json",
        part: "body",
        seed_rgb: [254, 243, 189],
        relay_rgb: [64, 224, 208],
        seed_cell: [26, 32],
        dests: &[
            ("thinking", 0, "unique_patch", [27, 32]),
            ("working", 0, "unique_patch", [27, 30]),
        ],
    },
    Case {
        label: "kun_unique_patch",
        asset: "shanhai/kun/entity.json",
        part: "body",
        seed_rgb: [128, 192, 237],
        relay_rgb: [240, 120, 60],
        seed_cell: [28, 22],
        dests: &[
            ("thinking", 0, "unique_patch", [29, 23]),
            ("working", 0, "unique_patch", [29, 18]),
        ],
    },
    Case {
        label: "danfeng_shared_frame",
        asset: "shanhai/danfeng/entity.json",
        part: "body",
        seed_rgb: [254, 243, 189],
        relay_rgb: [120, 210, 140],
        seed_cell: [26, 32],
        dests: &[("idle", 2, "shared_frame", [26, 32])],
    },
    Case {
        label: "airmail_badge_shared_frame",
        asset: "airmail/entity.json",
        part: "badge",
        seed_rgb: [255, 232, 130],
        relay_rgb: [80, 190, 255],
        seed_cell: [4, 1],
        dests: &[("express", 0, "shared_frame", [4, 1])],
    },
];

fn load_example_with_solid(asset: &str, part: &str, rgb: [u8; 3]) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/authoring")
        .join(asset);
    let mut raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    // Preserve original artwork and actions untouched; append a minimal surface with one seed point.
    let animated: BTreeSet<&str> = raw["actions"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, a)| a.get("angles_deg").and_then(Value::as_object))
        .flat_map(|m| m.keys().map(String::as_str))
        .collect();
    let nodes: Map<String, Value> = raw["parts"]
        .as_object()
        .unwrap()
        .keys()
        .map(|name| {
            let mut node = Map::new();
            if animated.contains(name.as_str()) {
                node.insert("axis".into(), json!([0.0, 1.0, 0.0]));
            }
            if name == part {
                node.insert("patches".into(), json!({ INK: {
                    "material": { "rgb": rgb, "roughness": 0.65 },
                    "shape": { "kind": "points", "points": {
                        INK: { "pos": [0.0, 0.0, 0.0], "normal": [0.0, -1.0, 0.0], "radius": 0.5 }
                    }}
                }}));
            }
            (name.clone(), Value::Object(node))
        })
        .collect();
    raw["representations"]["solid"] = json!({ "kind": "surface", "spacing": 1.0, "nodes": nodes });
    raw
}

fn open_seed(case: &Case<'_>) -> (Session, Document, Value, Value) {
    let (mut session, doc, rev) = open(&load_example_with_solid(
        case.asset,
        case.part,
        case.seed_rgb,
    ));
    let seed_id = save(
        &mut session,
        &rev,
        INK,
        json!({
            "entity_id": doc.entity_id, "revision": &rev, "part": case.part,
            "pixels": "front", "surface": "solid", "action": "idle", "beat": 0,
            "links": { "kind": "groups", "groups": [{
                "id": INK, "cells": [case.seed_cell],
                "particles": [{ "kind": "point", "patch": INK, "point_id": INK }],
            }]},
        }),
    );
    (session, doc, rev, seed_id)
}

fn assert_appearance(
    session: &mut Session,
    rev: &Value,
    names: &[String],
    rgb: [u8; 3],
    label: &str,
) {
    for name in names {
        let app = send(
            session,
            json!({
                "op": "identity_catalog", "revision": rev, "target": { "name": name, "group": INK }
            }),
        )
        .unwrap()["appearance"]
            .take();
        assert_eq!(
            (&app["pixel_rgb"], &app["surface_rgb"]),
            (&json!(rgb), &json!(rgb)),
            "{label}: {name}"
        );
    }
}

fn assert_preserved(case: &Case<'_>, before: &Document, after: &Document) {
    let mut changed = BTreeMap::from([(
        ("idle", before.actions["idle"].sampled_beat(0)),
        case.seed_cell,
    )]);
    for &(action, beat, _, cell) in case.dests {
        changed.insert((action, before.actions[action].sampled_beat(beat)), cell);
    }
    let ([sr, sg, sb], [rr, rg, rb]) = (case.seed_rgb, case.relay_rgb);
    let beats = std::iter::once((REST, 0, 0)).chain(before.actions.iter().flat_map(|(a, clip)| {
        (0..clip.beats_ms.len()).map(move |b| (a.as_str(), b, clip.sampled_beat(b)))
    }));
    for (action, beat, eff) in beats {
        let Ok(mut expected) = before.source_drawing("front", case.part, action, beat) else {
            assert!(after
                .source_drawing("front", case.part, action, beat)
                .is_err());
            continue;
        };
        let actual = after
            .source_drawing("front", case.part, action, beat)
            .unwrap();
        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height)
        );
        if let Some(&[x, y]) = changed.get(&(action, eff)) {
            let idx = usize::from(y) * expected.width + usize::from(x);
            assert_eq!(expected.pixels[idx], [sr, sg, sb, 255]);
            expected.pixels[idx] = [rr, rg, rb, 255];
        }
        assert_eq!(
            actual.pixels, expected.pixels,
            "{}: pixel mismatch at {action}@{beat}",
            case.label
        );
    }
}

fn run_case(case: &Case<'_>) {
    let (mut session, doc, rev, seed_id) = open_seed(case);
    let dest_names: Vec<String> = case
        .dests
        .iter()
        .map(|(a, b, _, _)| format!("{a}{b}"))
        .collect();
    let dest_json: Vec<Value> = case
        .dests
        .iter()
        .zip(&dest_names)
        .map(|((a, b, _, _), name)| json!({ "name": name, "action": a, "beat": b }))
        .collect();
    let matching = json!({
        "identity_id": &seed_id, "target": { "name": INK, "group": INK }, "destinations": dest_json
    });

    let report = send(
        &mut session,
        json!({ "op": "identity_match", "revision": &rev, "matching": &matching }),
    )
    .unwrap();
    assert_eq!(
        (
            &report["entity_id"],
            &report["revision"],
            &report["identity_id"],
            &report["target"],
            &report["ready"]
        ),
        (
            &json!(doc.entity_id),
            &rev,
            &seed_id,
            &json!({ "name": INK, "group": INK }),
            &json!(true)
        ),
        "{}: unexpected report: {report}",
        case.label
    );
    assert!(report["match_id"].as_str().is_some_and(|s| !s.is_empty()));

    let matches = report["matches"].as_array().unwrap();
    assert_eq!(matches.len(), case.dests.len());
    let mut summary = Vec::with_capacity(case.dests.len());
    for ((entry, &(action, beat, method, cell)), name) in
        matches.iter().zip(case.dests).zip(&dest_names)
    {
        let offset = [
            i32::from(cell[0]) - i32::from(case.seed_cell[0]),
            i32::from(cell[1]) - i32::from(case.seed_cell[1]),
        ];
        assert_eq!(
            (
                &entry["name"],
                &entry["action"],
                &entry["beat"],
                &entry["group"],
                &entry["method"],
                &entry["offset"]
            ),
            (
                &json!(name),
                &json!(action),
                &json!(beat),
                &json!(INK),
                &json!(method),
                &json!(offset)
            )
        );
        assert!(entry.get("reason").is_none());
        summary.push(format!(
            "{name}:{action}@{beat}->{cell:?}({method},{offset:?})"
        ));
    }

    let members = report["members"].as_array().unwrap();
    assert_eq!(members.len(), dest_names.len());
    assert!(!members.contains(&json!({ "name": INK, "group": INK })));
    for name in &dest_names {
        assert!(members.contains(&json!({ "name": name, "group": INK })));
    }

    let linked = send(&mut session, json!({
        "op": "identity_link", "base_revision": &rev, "matching": &matching, "match_id": &report["match_id"]
    }))
    .unwrap();
    let linked_id = &linked["identity_id"];
    assert_eq!(
        (
            &linked["entity_id"],
            &linked["revision"],
            &linked["bindings"]["previous_id"]
        ),
        (&json!(doc.entity_id), &rev, &seed_id)
    );
    assert!(linked_id.is_string() && linked_id != &seed_id);
    assert_eq!(bindings(&mut session, &rev), linked);

    let particle = json!({ "kind": "point", "patch": INK, "point_id": INK });
    for (&(action, beat, _, cell), name) in case.dests.iter().zip(&dest_names) {
        let table = &linked["bindings"]["tables"][name];
        assert_eq!(
            (&table["part"], &table["action"], &table["beat"]),
            (&json!(case.part), &json!(action), &json!(beat))
        );
        let groups = table["links"]["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(
            (
                &groups[0]["id"],
                &groups[0]["cells"],
                &groups[0]["particles"]
            ),
            (&json!(INK), &json!([cell]), &json!([&particle]))
        );
    }

    let all_names: Vec<String> = std::iter::once(INK.to_owned()).chain(dest_names).collect();
    assert_appearance(&mut session, &rev, &all_names, case.seed_rgb, case.label);

    let trial = send(
        &mut session,
        json!({
            "op": "identity_trial", "base_revision": &rev, "identity_id": linked_id,
            "target": { "name": INK, "group": INK },
            "edit": { "kind": "relay", "members": &report["members"], "rgb": case.relay_rgb },
        }),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);

    let rev2 = accept(&mut session, &rev, &trial)["revision"].take();
    assert_ne!(rev2, rev);
    assert_appearance(&mut session, &rev2, &all_names, case.relay_rgb, case.label);

    let out = session
        .execute(serde_json::from_value(json!({ "op": "export", "revision": &rev2 })).unwrap())
        .unwrap();
    let doc2: Document =
        serde_json::from_slice(&out.files[&format!("sources/{}.json", rev2.as_str().unwrap())])
            .unwrap();
    assert_preserved(case, &doc, &doc2);

    eprintln!(
        "[real_actions] {}: seed idle@0 {:?} -> [{}], relay {:?} -> {:?} OK",
        case.label,
        case.seed_cell,
        summary.join(", "),
        case.seed_rgb,
        case.relay_rgb
    );
}

#[test]
fn real_actions_match_link_and_relay() {
    for case in CASES {
        run_case(case);
    }
}

#[test]
fn danfeng_rejects_incompatible_sleep_atomically() {
    let (mut session, _, rev, seed_id) = open_seed(&CASES[0]);
    let before = bindings(&mut session, &rev);
    let mixed = json!({
        "identity_id": &seed_id, "target": { "name": INK, "group": INK },
        "destinations": [{ "name": "thinking0", "action": "thinking", "beat": 0 }, { "name": "sleep0", "action": "sleep", "beat": 0 }],
    });
    let report = send(
        &mut session,
        json!({ "op": "identity_match", "revision": &rev, "matching": &mixed }),
    )
    .unwrap();
    assert_eq!(
        (&report["ready"], &report["members"]),
        (&json!(false), &json!([]))
    );
    let matches = report["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    assert_eq!(
        (&matches[0]["method"], &matches[0]["offset"]),
        (&json!("unique_patch"), &json!([1, 0]))
    );
    assert!(matches[1].get("method").is_none() && matches[1].get("offset").is_none());
    let reason = matches[1]["reason"]
        .as_str()
        .expect("expected failure reason for sleep beat 0");
    assert!(!reason.is_empty());

    assert!(send(&mut session, json!({
        "op": "identity_link", "base_revision": &rev, "matching": &mixed, "match_id": &report["match_id"]
    })).is_err());
    assert_eq!(bindings(&mut session, &rev), before);
    eprintln!("[real_actions] danfeng negative mix (thinking@0 + sleep@0): ready=false, sleep0 reason={reason}, link rejected");
}
