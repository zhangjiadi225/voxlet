use super::*;
use voxlet_authoring::portable::SessionCommand;

fn pair_points() -> Value {
    json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(1.0, 0.0, 0.79),
    })
}

fn valid_surface() -> Value {
    json!({"radius": 3.0, "spacing": 0.6})
}

fn valid_drawing() -> Value {
    json!({"delta": [-1, 0], "radius": 3})
}

fn trial_cmd(rev: &Value, id: &Value, name: &str, group: &str, edit: Value) -> Value {
    json!({
        "op": "identity_trial",
        "base_revision": rev,
        "identity_id": id,
        "target": {"name": name, "group": group},
        "edit": edit,
    })
}

fn try_send(session: &mut Session, cmd: Value) -> Result<Value, String> {
    let parsed: SessionCommand = serde_json::from_value(cmd).map_err(|e| e.to_string())?;
    session.execute(parsed).map(|out| out.result)
}

fn assert_rejected(session: &mut Session, rev: &Value, before: &Value, cmd: Value) {
    assert!(
        try_send(session, cmd.clone()).is_err(),
        "expected adapt command to fail: {cmd}"
    );
    assert_eq!(bindings(session, rev), *before);
}

fn assert_adapt_ok(session: &mut Session, rev: &Value, before: &Value, cmd: Value) -> Value {
    let out = send(session, cmd).unwrap();
    assert_eq!(out["trial"]["eligible"], true);
    assert_eq!(out["identity_summary"]["edit"]["kind"], json!("adapt"));
    assert_eq!(out["identity_summary"]["also_affected"], json!([]));
    assert_eq!(bindings(session, rev), *before);
    out
}

#[test]
fn invalid_adapt_controls_fail_without_draft_or_mutation() {
    let (mut s, doc, rev) = open(&raw(pair_points()));
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b"])]);
    let id = save(&mut s, &rev, "rest", t);
    let before = bindings(&mut s, &rev);

    let invalid_edits = [
        // Omitted surface control (alone or with drawing).
        json!({"kind": "adapt"}),
        json!({"kind": "adapt", "drawing": valid_drawing()}),
        // Explicit nulls on edit or surface fields.
        json!({"kind": "adapt", "surface": null}),
        json!({"kind": "adapt", "surface": valid_surface(), "drawing": null}),
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.6, "passes": null}}),
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.6, "repair_gaps": null}}),
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.6, "delta": null}}),
        // Unknown keys on edit or surface control.
        json!({"kind": "adapt", "surface": valid_surface(), "extra": true}),
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.6, "extra": 1}}),
        // Passes outside 1..=6.
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.6, "passes": 0}}),
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.6, "passes": 7}}),
        // Nonpositive radius or spacing.
        json!({"kind": "adapt", "surface": {"radius": 0.0, "spacing": 0.6}}),
        json!({"kind": "adapt", "surface": {"radius": -1.0, "spacing": 0.6}}),
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.0}}),
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": -0.5}}),
    ];
    for edit in invalid_edits {
        assert_rejected(
            &mut s,
            &rev,
            &before,
            trial_cmd(&rev, &id, "rest", "core", edit),
        );
    }

    // Valid baseline control succeeds immediately, proving no draft was staged.
    let ok = assert_adapt_ok(&mut s, &rev, &before, adapt(&rev, &id, valid_surface()));
    let accepted = accept(&mut s, &rev, &ok);
    let paint = send(
        &mut s,
        paint_trial(
            &accepted["revision"],
            &accepted["identity_id"],
            "rest",
            "core",
            [30, 60, 90],
        ),
    )
    .unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
}

#[test]
fn locked_shape_or_color_rejects_adapt_without_draft() {
    for lock in ["shape", "color"] {
        let mut doc_raw = raw(pair_points());
        doc_raw["parts"]["face"]["locked"] = json!([lock]);
        let (mut s, doc, rev) = open(&doc_raw);
        let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b"])]);
        let id = save(&mut s, &rev, "rest", t);
        let before = bindings(&mut s, &rev);

        assert_rejected(&mut s, &rev, &before, adapt(&rev, &id, valid_surface()));
        assert_rejected(
            &mut s,
            &rev,
            &before,
            trial_cmd(
                &rev,
                &id,
                "rest",
                "core",
                json!({"kind": "adapt", "surface": valid_surface(), "drawing": valid_drawing()}),
            ),
        );

        // Run a followup blocked whenever any draft exists.
        if lock == "shape" {
            let paint = send(&mut s, paint_trial(&rev, &id, "rest", "core", [9, 8, 7])).unwrap();
            assert_eq!(paint["trial"]["eligible"], true);
        } else {
            let other = groups_table(&doc, None, &[("side", &[[0, 0]], &["a"])]);
            save(&mut s, &rev, "other", other);
        }
    }
}

#[test]
fn stale_identity_id_rejects_adapt_without_draft() {
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(1.0, 0.0, 0.79),
        "c": pt(4.0, 0.0, 0.79),
    })));
    let stale_id = save(
        &mut s,
        &rev,
        "rest",
        groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b"])]),
    );
    let fresh_id = save(
        &mut s,
        &rev,
        "other",
        groups_table(&doc, None, &[("side", &[[0, 0]], &["c"])]),
    );
    assert_ne!(stale_id, fresh_id);
    let before = bindings(&mut s, &rev);

    assert_rejected(
        &mut s,
        &rev,
        &before,
        adapt(&rev, &stale_id, valid_surface()),
    );
    assert_adapt_ok(
        &mut s,
        &rev,
        &before,
        adapt(&rev, &fresh_id, valid_surface()),
    );
}

#[test]
fn aliased_surface_rejects_adapt_without_blocking_unaliased_surface() {
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(1.0, 0.0, 0.79),
        "c": pt(4.0, 0.0, 0.79),
        "d": pt(5.0, 0.0, 0.79),
    })));
    // "rest/core" aliases drawing with "px/draw_only" and surface with "pt/surf_only".
    save(
        &mut s,
        &rev,
        "rest",
        groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b"])]),
    );
    save(
        &mut s,
        &rev,
        "px",
        groups_table(&doc, None, &[("draw_only", &[[3, 1]], &["c", "d"])]),
    );
    let id = save(
        &mut s,
        &rev,
        "pt",
        groups_table(&doc, None, &[("surf_only", &[[0, 0]], &["a"])]),
    );
    let before = bindings(&mut s, &rev);

    let surf_only = json!({"kind": "adapt", "surface": valid_surface()});
    let both = json!({"kind": "adapt", "surface": valid_surface(), "drawing": valid_drawing()});
    for (name, group, edit) in [
        ("rest", "core", surf_only.clone()),
        ("rest", "core", both.clone()),
        ("pt", "surf_only", surf_only.clone()),
        ("px", "draw_only", both),
    ] {
        assert_rejected(
            &mut s,
            &rev,
            &before,
            trial_cmd(&rev, &id, name, group, edit),
        );
    }

    // Surface-only adapt succeeds on "px/draw_only" because only its drawing side is aliased.
    assert_adapt_ok(
        &mut s,
        &rev,
        &before,
        trial_cmd(&rev, &id, "px", "draw_only", surf_only),
    );
}

#[test]
fn combined_adapt_is_atomic_on_single_side_failure_and_preserves_pinned_neighbor() {
    // "pin" sits at x=1.25 (distance 0.25 < 0.55 * 0.6 from "b") and pins cell [4, 1].
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(1.0, 0.0, 0.79),
        "pin": pt(1.25, 0.0, 0.79),
    })));
    let t = groups_table(
        &doc,
        None,
        &[
            ("core", &[[3, 1]], &["a", "b"]),
            ("pin", &[[4, 1]], &["pin"]),
        ],
    );
    let id = save(&mut s, &rev, "rest", t.clone());
    let before = bindings(&mut s, &rev);
    let before_pts = points(&mut s, &rev);

    let single_side_failures = [
        // Valid surface + invalid drawing control.
        json!({"kind": "adapt", "surface": valid_surface(), "drawing": {"delta": [-1, 0], "radius": 0}}),
        // Valid surface + drawing crossing pinned sibling cell [4, 1].
        json!({"kind": "adapt", "surface": valid_surface(), "drawing": {"delta": [1, 0], "radius": 3}}),
        // Valid drawing + invalid surface control.
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 0.0}, "drawing": valid_drawing()}),
        // Valid drawing + no-op surface (distance 1.0 within [0.55, 1.5] for spacing 1.0).
        json!({"kind": "adapt", "surface": {"radius": 3.0, "spacing": 1.0}, "drawing": valid_drawing()}),
        // Valid drawing + surface transport colliding with pinned neighbor at x=1.25.
        json!({
            "kind": "adapt",
            "surface": {"radius": 3.0, "spacing": 0.6, "delta": [0.25, 0.0, 0.0]},
            "drawing": valid_drawing(),
        }),
    ];
    for edit in single_side_failures {
        assert_rejected(
            &mut s,
            &rev,
            &before,
            trial_cmd(&rev, &id, "rest", "core", edit),
        );
    }

    // Both valid sides succeed immediately, proving no partial state or draft remained.
    let ok = assert_adapt_ok(
        &mut s,
        &rev,
        &before,
        trial_cmd(
            &rev,
            &id,
            "rest",
            "core",
            json!({"kind": "adapt", "surface": valid_surface(), "drawing": valid_drawing()}),
        ),
    );
    let summary = &ok["identity_summary"];
    assert_eq!(summary["changed_particles"], json!(0));
    assert_eq!(summary["surface_scope"], json!("shared"));
    assert_eq!(summary["adapt"]["surface"]["split_points"], json!(1));
    assert_eq!(summary["adapt"]["surface"]["merged_points"], json!(0));
    assert_eq!(summary["adapt"]["surface"]["stable"], json!(true));
    assert_eq!(summary["adapt"]["drawing"]["target_cells_after"], json!(2));

    let draft = migration(&mut s, &t, &ok);
    assert_eq!(draft["next_table"]["revision"], ok["candidate_revision"]);
    let migrated = &draft["next_table"]["links"]["groups"];
    // DrawingFlow resamples displaced drawing and may yield multiple destination cells.
    let core_cells = migrated[0]["cells"].as_array().unwrap();
    assert_eq!(core_cells.len(), 2);
    assert_eq!(
        json!(core_cells.len()),
        summary["adapt"]["drawing"]["target_cells_after"]
    );
    assert!(core_cells.contains(&json!([2, 1])));
    assert!(!core_cells.contains(&json!([4, 1])));
    let core_pts = migrated[0]["particles"].as_array().unwrap();
    assert_eq!(core_pts.len(), 3);
    assert!(core_pts.contains(&point("a")) && core_pts.contains(&point("b")));
    assert_eq!(
        migrated[1],
        json!({"id": "pin", "cells": [[4, 1]], "particles": [point("pin")]})
    );

    let accepted = accept(&mut s, &rev, &ok);
    let (accepted_rev, accepted_id) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(
        bindings(&mut s, accepted_rev)["bindings"]["tables"]["rest"]["links"]["groups"],
        *migrated
    );

    // Pinned neighbor stays untouched in geometry despite being below merge distance from "b".
    let after_pts = points(&mut s, accepted_rev);
    assert_eq!(after_pts.as_object().unwrap().len(), 4);
    assert_eq!(after_pts["pin"], before_pts["pin"]);
    assert_eq!(after_pts["a"], before_pts["a"]);
    assert_eq!(after_pts["b"], before_pts["b"]);

    // Followup edit on the pinned neighbor still succeeds cleanly.
    let followup = send(
        &mut s,
        paint_trial(accepted_rev, accepted_id, "rest", "pin", [40, 80, 120]),
    )
    .unwrap();
    assert_eq!(followup["trial"]["eligible"], true);
    assert_eq!(followup["identity_summary"]["changed_cells"], json!(1));
    assert_eq!(followup["identity_summary"]["changed_particles"], json!(1));
}
