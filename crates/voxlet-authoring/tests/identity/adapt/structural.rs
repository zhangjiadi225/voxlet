use super::*;
use voxlet_authoring::portable::SessionCommand;

fn try_send(session: &mut Session, cmd: Value) -> Result<Value, String> {
    let parsed: SessionCommand = serde_json::from_value(cmd).map_err(|e| e.to_string())?;
    session.execute(parsed).map(|out| out.result)
}

fn surf(delta: [f32; 3], max_strain: f32) -> Value {
    json!({"delta": delta, "radius": 1.5, "spacing": 2.0, "max_strain": max_strain})
}

fn coord(
    rev: &Value,
    id: &Value,
    target: (&str, &str),
    members: Value,
    drawing: Option<Value>,
    surface: Option<Value>,
) -> Value {
    let mut edit = json!({"kind": "coordinate", "members": members});
    if let Some(d) = drawing {
        edit["drawing"] = d;
    }
    if let Some(s) = surface {
        edit["surface"] = s;
    }
    json!({
        "op": "identity_trial", "base_revision": rev, "identity_id": id,
        "target": {"name": target.0, "group": target.1}, "edit": edit,
    })
}

fn assert_rejected(
    s: &mut Session,
    rev: &Value,
    before_b: &Value,
    before_p: &Value,
    cmd: Value,
) -> String {
    let err = match try_send(s, cmd.clone()) {
        Ok(out) => panic!("expected coordinate command to fail: {cmd}, got {out}"),
        Err(err) => err,
    };
    assert_eq!(bindings(s, rev), *before_b);
    assert_eq!(points(s, rev), *before_p);
    err
}

fn assert_rejected_with(
    s: &mut Session,
    rev: &Value,
    before_b: &Value,
    before_p: &Value,
    cmd: Value,
    expected: &str,
) {
    let err = assert_rejected(s, rev, before_b, before_p, cmd);
    assert!(
        err.contains(expected),
        "expected error containing {expected:?}, got {err:?}"
    );
}

#[test]
fn coordinate_enforces_strain_limit_edge_support_and_pin_preservation() {
    // Adjacent cores a (x=0) and b (x=1) link to same-table pin (x=2) and cross-table side (0, 1).
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(0.0, 0.0, 0.6), "b": pt(1.0, 0.0, 0.6),
        "pin": pt(2.0, 0.0, 0.6), "side": pt(0.0, 1.0, 0.6),
    })));
    save(
        &mut s,
        &rev,
        "rest",
        groups_table(
            &doc,
            None,
            &[
                ("left", &[[2, 1]], &["a"]),
                ("right", &[[3, 1]], &["b"]),
                ("pin", &[[5, 1]], &["pin"]),
            ],
        ),
    );
    let id = save(
        &mut s,
        &rev,
        "other",
        groups_table(&doc, None, &[("side", &[[7, 1]], &["side"])]),
    );
    let (before_b, before_p) = (bindings(&mut s, &rev), points(&mut s, &rev));
    let right = json!([{"name": "rest", "group": "right"}]);
    let req = |delta, strain| {
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            None,
            Some(surf(delta, strain)),
        )
    };

    // +0.25 shrinks the (b, pin) link by 25%: reject at max_strain 0.1.
    assert_rejected_with(
        &mut s,
        &rev,
        &before_b,
        &before_p,
        req([0.25, 0.0, 0.0], 0.1),
        "surface coordinate exceeded max_strain on link b-pin",
    );
    // -0.25 stretches (b, pin) to 1.25 (> 2 * 0.6 = 1.2): disconnects despite strain 0.25 <= 0.5.
    assert_rejected_with(
        &mut s,
        &rev,
        &before_b,
        &before_p,
        req([-0.25, 0.0, 0.0], 0.5),
        "surface coordinate broke supported link b-pin",
    );

    // Allowing max_strain 0.3 succeeds and preserves both same-table and cross-table pins.
    let ok = send(&mut s, req([0.25, 0.0, 0.0], 0.3)).unwrap();
    assert_eq!(ok["trial"]["eligible"], true);
    let sum = &ok["identity_summary"];
    assert_eq!(sum["edit"]["kind"], json!("coordinate"));
    assert_eq!(sum["also_affected"], right);
    assert_eq!(sum["changed_particles"], json!(2));
    assert_eq!(sum["coordinate"]["members"], right);
    assert_eq!(sum["coordinate"]["surface"]["checked_links"], json!(3));
    let observed = sum["coordinate"]["surface"]["max_observed_strain"]
        .as_f64()
        .unwrap();
    assert!(
        (observed - 0.25).abs() < 1e-5,
        "unexpected max_observed_strain: {observed}"
    );

    let accepted = accept(&mut s, &rev, &ok);
    let after_p = points(&mut s, &accepted["revision"]);
    assert_eq!(after_p["pin"], before_p["pin"]);
    assert_eq!(after_p["side"], before_p["side"]);
    assert!((after_p["a"]["pos"][0].as_f64().unwrap() - 0.25).abs() < 1e-5);
    assert!((after_p["b"]["pos"][0].as_f64().unwrap() - 1.25).abs() < 1e-5);
}

#[test]
fn coordinate_rejects_invalid_members_strain_stale_id_and_partial_failures() {
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(0.0, 0.0, 0.6), "b": pt(1.0, 0.0, 0.6),
        "pin": pt(2.0, 0.0, 0.6), "c": pt(5.0, 0.0, 0.6),
    })));
    let stale_id = save(
        &mut s,
        &rev,
        "rest",
        groups_table(
            &doc,
            None,
            &[
                ("left", &[[2, 1]], &["a"]),
                ("right", &[[3, 1]], &["b"]),
                ("pin", &[[5, 1]], &["pin"]),
            ],
        ),
    );
    let id = save(
        &mut s,
        &rev,
        "other",
        groups_table(&doc, None, &[("side", &[[7, 1]], &["c"])]),
    );
    assert_ne!(stale_id, id);
    let (before_b, before_p) = (bindings(&mut s, &rev), points(&mut s, &rev));
    let right = json!([{"name": "rest", "group": "right"}]);
    let ok_surf = surf([0.25, 0.0, 0.0], 0.3);

    let invalid = [
        // Empty, primary-duplicate, and repeated members.
        coord(
            &rev,
            &id,
            ("rest", "left"),
            json!([]),
            None,
            Some(ok_surf.clone()),
        ),
        coord(
            &rev,
            &id,
            ("rest", "left"),
            json!([{"name": "rest", "group": "left"}]),
            None,
            Some(ok_surf.clone()),
        ),
        coord(
            &rev,
            &id,
            ("rest", "left"),
            json!([{"name": "rest", "group": "right"}, {"name": "rest", "group": "right"}]),
            None,
            Some(ok_surf.clone()),
        ),
        // Stale identity_id.
        coord(
            &rev,
            &stale_id,
            ("rest", "left"),
            right.clone(),
            None,
            Some(ok_surf.clone()),
        ),
        // Out-of-range max_strain, null/unknown fields, and missing controls.
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            None,
            Some(surf([0.25, 0.0, 0.0], -0.01)),
        ),
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            None,
            Some(surf([0.25, 0.0, 0.0], 1.01)),
        ),
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            None,
            Some(
                json!({"delta": [0.25, 0.0, 0.0], "radius": 1.5, "spacing": 2.0, "max_strain": null}),
            ),
        ),
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            None,
            Some(json!({"delta": [0.25, 0.0, 0.0], "radius": 1.5, "spacing": 2.0, "extra": 1})),
        ),
        coord(&rev, &id, ("rest", "left"), right.clone(), None, None),
        // Invalid drawing + valid surface must fail atomically without staging a draft.
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            Some(json!({"delta": [1, 0], "radius": 0})),
            Some(ok_surf.clone()),
        ),
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            Some(json!({"delta": [2, 0], "radius": 3})),
            Some(ok_surf.clone()),
        ),
    ];
    for cmd in invalid {
        assert_rejected(&mut s, &rev, &before_b, &before_p, cmd);
    }

    // Subsequent valid coordinate succeeds immediately, proving no draft was left behind.
    let ok = send(
        &mut s,
        coord(&rev, &id, ("rest", "left"), right, None, Some(ok_surf)),
    )
    .unwrap();
    assert_eq!(ok["trial"]["eligible"], true);
    assert_eq!(bindings(&mut s, &rev), before_b);
    assert_eq!(points(&mut s, &rev), before_p);
}

#[test]
fn coordinate_rejects_cross_table_alias_and_different_patch() {
    let mut doc_raw = raw(json!({
        "a": pt(0.0, 0.0, 0.6), "b": pt(1.0, 0.0, 0.6), "c": pt(4.0, 0.0, 0.6),
    }));
    doc_raw["representations"]["solid"]["nodes"]["face"]["patches"]["alt"] = json!({
        "material": {"rgb": [16, 32, 48], "roughness": 0.75},
        "shape": {"kind": "points", "points": {"q": pt(0.0, 1.0, 0.6)}},
        "strokes": [],
    });
    let (mut s, doc, rev) = open(&doc_raw);
    let mut rest = groups_table(
        &doc,
        None,
        &[("left", &[[2, 1]], &["a"]), ("right", &[[3, 1]], &["b"])],
    );
    rest["links"]["groups"].as_array_mut().unwrap().push(json!({
        "id": "alt", "cells": [[6, 1]], "particles": [{"kind": "point", "patch": "alt", "point_id": "q"}],
    }));
    save(&mut s, &rev, "rest", rest);
    save(
        &mut s,
        &rev,
        "alias_px",
        groups_table(&doc, None, &[("px", &[[3, 1]], &["c"])]),
    );
    let id = save(
        &mut s,
        &rev,
        "alias_pt",
        groups_table(&doc, None, &[("pt", &[[0, 0]], &["b"])]),
    );
    let (before_b, before_p) = (bindings(&mut s, &rev), points(&mut s, &rev));

    let right = json!([{"name": "rest", "group": "right"}]);
    let alt = json!([{"name": "rest", "group": "alt"}]);
    for cmd in [
        // Drawing and surface aliases across tables.
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right.clone(),
            Some(json!({"delta": [-1, 0], "radius": 2})),
            None,
        ),
        coord(
            &rev,
            &id,
            ("rest", "left"),
            right,
            None,
            Some(surf([0.25, 0.0, 0.0], 0.3)),
        ),
        // Members spanning different patches on surface coordinate.
        coord(
            &rev,
            &id,
            ("rest", "left"),
            alt,
            None,
            Some(surf([0.25, 0.0, 0.0], 0.3)),
        ),
    ] {
        assert_rejected(&mut s, &rev, &before_b, &before_p, cmd);
    }

    // Prove no draft was staged.
    let paint = send(&mut s, paint_trial(&rev, &id, "rest", "left", [30, 60, 90])).unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
}

#[test]
fn coordinate_rejects_locked_shape_or_color() {
    for (lock, expected_err) in [("shape", "locked Shape"), ("color", "locked Color")] {
        let mut doc_raw = raw(json!({
            "a": pt(0.0, 0.0, 0.6), "b": pt(1.0, 0.0, 0.6),
        }));
        doc_raw["parts"]["face"]["locked"] = json!([lock]);
        let (mut s, doc, rev) = open(&doc_raw);
        let id = save(
            &mut s,
            &rev,
            "rest",
            groups_table(
                &doc,
                None,
                &[("left", &[[2, 1]], &["a"]), ("right", &[[3, 1]], &["b"])],
            ),
        );
        let (before_b, before_p) = (bindings(&mut s, &rev), points(&mut s, &rev));
        let right = json!([{"name": "rest", "group": "right"}]);

        assert_rejected_with(
            &mut s,
            &rev,
            &before_b,
            &before_p,
            coord(
                &rev,
                &id,
                ("rest", "left"),
                right.clone(),
                None,
                Some(surf([0.25, 0.0, 0.0], 0.3)),
            ),
            expected_err,
        );
        assert_rejected_with(
            &mut s,
            &rev,
            &before_b,
            &before_p,
            coord(
                &rev,
                &id,
                ("rest", "left"),
                right,
                Some(json!({"delta": [1, 0], "radius": 2})),
                Some(surf([0.25, 0.0, 0.0], 0.3)),
            ),
            expected_err,
        );

        // Run a follow-up blocked whenever a draft remains staged.
        if lock == "shape" {
            let paint = send(&mut s, paint_trial(&rev, &id, "rest", "left", [9, 8, 7])).unwrap();
            assert_eq!(paint["trial"]["eligible"], true);
        } else {
            save(
                &mut s,
                &rev,
                "other",
                groups_table(&doc, None, &[("side", &[[0, 0]], &["a"])]),
            );
        }
    }
}
