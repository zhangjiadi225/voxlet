use super::live_doc;
use super::named::{bindings, groups_table, open, paint_trial, save, send};
use serde_json::{json, Value};
use voxlet_authoring::portable::Session;
use voxlet_compiler::pipelines::sprite::parts::PngTile;

fn editable_raw(unlock: bool) -> Value {
    let mut raw = json!(live_doc());
    if unlock {
        raw["parts"]["face"]["locked"] = json!([]);
    }
    // 7x3 opaque strip gives room for smooth 2D falloff inside the existing silhouette.
    let mut rgba = Vec::with_capacity(7 * 3 * 4);
    for y in 0..3u8 {
        for x in 0..7u8 {
            rgba.extend_from_slice(&[20 + x * 20, 40 + y * 30, 80, 255]);
        }
    }
    let tile = PngTile::from_rgba(7, 3, &rgba, [0, 2]).unwrap();
    raw["representations"]["front"]["live"]["tiles"]["start"] = json!(tile);
    raw["representations"]["front"]["live"]["layers"][0]["sampling"] = json!("nearest");
    // Ensure p0_0 ([0,0,0]) and p1_0 ([1,0,0]) strictly overlap as visibly linked neighbors.
    let pts =
        &mut raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"];
    pts["p0_0"]["radius"] = json!(0.6);
    pts["p1_0"]["radius"] = json!(0.6);
    raw
}

fn draw(delta: [i32; 2], radius: u16) -> Value {
    json!({"delta": delta, "radius": radius})
}

fn surf(delta: [f32; 3], radius: f32, spacing: f32) -> Value {
    json!({"delta": delta, "radius": radius, "spacing": spacing})
}

fn flow_edit(drawing: Option<Value>, surface: Option<Value>) -> Value {
    let mut edit = json!({"kind": "flow"});
    if let Some(d) = drawing {
        edit["drawing"] = d;
    }
    if let Some(s) = surface {
        edit["surface"] = s;
    }
    edit
}

fn flow(rev: &Value, id: &Value, name: &str, group: &str, edit: Value) -> Value {
    json!({
        "op": "identity_trial",
        "base_revision": rev,
        "identity_id": id,
        "target": {"name": name, "group": group},
        "edit": edit,
    })
}

fn assert_flow_err(
    session: &mut Session,
    rev: &Value,
    before: &Value,
    cmd: Value,
    reasons: &[&str],
) {
    let Err(err) = send(session, cmd.clone()) else {
        panic!("expected flow to fail: {cmd}");
    };
    let err = err.to_ascii_lowercase();
    assert!(
        reasons.iter().any(|needle| err.contains(needle)),
        "unexpected error for {cmd}: {err}"
    );
    assert_eq!(bindings(session, rev), *before);
}

fn assert_flow_ok(session: &mut Session, rev: &Value, before: &Value, cmd: Value) {
    let out = send(session, cmd).unwrap();
    assert_eq!(out["trial"]["eligible"], true);
    assert_eq!(out["identity_summary"]["edit"]["kind"], json!("flow"));
    assert_eq!(out["identity_summary"]["also_affected"], json!([]));
    assert_eq!(bindings(session, rev), *before);
}

#[test]
fn invalid_flow_controls_fail_without_draft_or_mutation() {
    let (mut session, doc, rev) = open(&editable_raw(true));
    let id = save(
        &mut session,
        &rev,
        "rest",
        groups_table(&doc, None, &[("core", &[[3, 1]], &["p0_0"])]),
    );
    let before = bindings(&mut session, &rev);

    let cases: [(Value, &[&str]); 8] = [
        (flow_edit(None, None), &["drawing or surface"]),
        (flow_edit(Some(draw([1, 0], 0)), None), &["radius"]),
        (flow_edit(Some(draw([0, 0], 3)), None), &["delta"]),
        (
            flow_edit(None, Some(surf([0.0, -0.25, 0.0], 0.0, 2.0))),
            &["radius"],
        ),
        (
            flow_edit(None, Some(surf([0.0, -0.25, 0.0], -0.5, 2.0))),
            &["radius"],
        ),
        (
            flow_edit(None, Some(surf([0.0, -0.25, 0.0], 0.5, 0.0))),
            &["spacing"],
        ),
        (
            flow_edit(None, Some(surf([0.0, -0.25, 0.0], 0.5, -1.0))),
            &["spacing"],
        ),
        (
            flow_edit(None, Some(surf([0.0, 0.0, 0.0], 0.5, 2.0))),
            &["delta"],
        ),
    ];
    for (edit, reasons) in cases {
        let cmd = flow(&rev, &id, "rest", "core", edit);
        assert_flow_err(&mut session, &rev, &before, cmd, reasons);
    }

    // Valid combined flow succeeds, proving no pending draft was staged.
    let valid = flow_edit(
        Some(draw([-1, 0], 3)),
        Some(surf([0.0, -0.25, 0.0], 0.5, 2.0)),
    );
    assert_flow_ok(
        &mut session,
        &rev,
        &before,
        flow(&rev, &id, "rest", "core", valid),
    );
}

#[test]
fn locked_shape_or_color_rejects_flow_without_draft() {
    for lock in ["shape", "color"] {
        let mut raw = editable_raw(false);
        raw["parts"]["face"]["locked"] = json!([lock]);
        let (mut session, doc, rev) = open(&raw);
        let id = save(
            &mut session,
            &rev,
            "rest",
            groups_table(&doc, None, &[("core", &[[3, 1]], &["p0_0"])]),
        );
        let before = bindings(&mut session, &rev);
        let d = draw([-1, 0], 3);
        let s = surf([0.0, -0.25, 0.0], 0.5, 2.0);
        let reason = format!("locked {lock}");

        for edit in [
            flow_edit(Some(d.clone()), None),
            flow_edit(None, Some(s.clone())),
            flow_edit(Some(d), Some(s)),
        ] {
            let cmd = flow(&rev, &id, "rest", "core", edit);
            assert_flow_err(&mut session, &rev, &before, cmd, &[reason.as_str()]);
        }

        // Prove no draft was staged by running an operation blocked whenever a draft exists.
        if lock == "shape" {
            let paint = send(
                &mut session,
                paint_trial(&rev, &id, "rest", "core", [9, 8, 7]),
            )
            .unwrap();
            assert_eq!(paint["trial"]["eligible"], true);
        } else {
            let other = groups_table(&doc, None, &[("side", &[[0, 0]], &["p0_1"])]);
            save(&mut session, &rev, "other", other);
        }
    }
}

#[test]
fn stale_identity_id_rejects_flow_without_draft() {
    let (mut session, doc, rev) = open(&editable_raw(true));
    let rest = groups_table(&doc, None, &[("core", &[[3, 1]], &["p0_0"])]);
    let other = groups_table(&doc, None, &[("side", &[[0, 0]], &["p0_1"])]);
    let stale_id = save(&mut session, &rev, "rest", rest);
    let fresh_id = save(&mut session, &rev, "other", other);
    assert_ne!(stale_id, fresh_id);
    let before = bindings(&mut session, &rev);
    let valid = flow_edit(
        Some(draw([-1, 0], 3)),
        Some(surf([0.0, -0.25, 0.0], 0.5, 2.0)),
    );

    assert_flow_err(
        &mut session,
        &rev,
        &before,
        flow(&rev, &stale_id, "rest", "core", valid.clone()),
        &["stale or mismatched identity_id"],
    );
    assert_flow_ok(
        &mut session,
        &rev,
        &before,
        flow(&rev, &fresh_id, "rest", "core", valid),
    );
}

#[test]
fn cross_slot_alias_blocks_only_aliased_flow_domain() {
    let (mut session, doc, rev) = open(&editable_raw(true));
    // Slot "a" aliases cell [3,1] with "b" and point p0_0 with "c".
    save(
        &mut session,
        &rev,
        "a",
        groups_table(&doc, None, &[("both", &[[3, 1]], &["p0_0"])]),
    );
    save(
        &mut session,
        &rev,
        "b",
        groups_table(&doc, None, &[("px", &[[3, 1]], &["p1_0"])]),
    );
    let c = groups_table(&doc, None, &[("pt", &[[0, 0]], &["p0_0"])]);
    let id = save(&mut session, &rev, "c", c);
    let before = bindings(&mut session, &rev);

    let draw_only = flow_edit(Some(draw([-1, 0], 3)), None);
    let surf_only = flow_edit(None, Some(surf([0.0, -0.25, 0.0], 0.5, 2.0)));
    let both = flow_edit(
        Some(draw([-1, 0], 3)),
        Some(surf([0.0, -0.25, 0.0], 0.5, 2.0)),
    );

    for (name, group, edit) in [
        ("a", "both", draw_only.clone()),
        ("a", "both", surf_only.clone()),
        ("a", "both", both.clone()),
        ("b", "px", draw_only),
        ("b", "px", both.clone()),
        ("c", "pt", surf_only.clone()),
        ("c", "pt", both),
    ] {
        assert_flow_err(
            &mut session,
            &rev,
            &before,
            flow(&rev, &id, name, group, edit),
            &["aliases another confirmed binding"],
        );
    }

    // Surface-only flow succeeds on "b/px" because only its drawing side is aliased.
    assert_flow_ok(
        &mut session,
        &rev,
        &before,
        flow(&rev, &id, "b", "px", surf_only),
    );
}

#[test]
fn sibling_destination_surface_fold_and_partial_failures_are_atomic() {
    const RASTER_CROSS: &[&str] = &["would cross transparent, pinned, or out-of-bounds"];
    const SURF_COLLIDE: &[&str] = &["collides", "overlap"];
    const SURF_FOLD: &[&str] = &["folded or reversed"];
    const SURF_STRETCH: &[&str] = &["overstretched"];

    let (mut session, doc, rev) = open(&editable_raw(true));
    // "right" pins cell [4,1] directly ahead of "left" ([3,1]) and pins p1_0 linked to p0_0.
    let table = groups_table(
        &doc,
        None,
        &[
            ("left", &[[3, 1]], &["p0_0"]),
            ("right", &[[4, 1]], &["p1_0"]),
        ],
    );
    let id = save(&mut session, &rev, "rest", table);
    let before = bindings(&mut session, &rev);

    let good_draw = draw([-1, 0], 3);
    let good_surf = surf([0.0, -0.25, 0.0], 0.5, 2.0);
    let sibling_draw = draw([1, 0], 3);
    let collide_surf = surf([1.0, 0.0, 0.0], 2.0, 2.0);
    let fold_surf = surf([1.5, 0.0, 0.0], 2.0, 2.0);
    let overstretch_surf = surf([-1.1, 0.0, 0.0], 2.0, 2.0);

    let cases: [(Value, &[&str]); 8] = [
        // 2D confirmed sibling as destination.
        (flow_edit(Some(sibling_draw.clone()), None), RASTER_CROSS),
        // 3D collision onto pinned visibly linked particle p1_0.
        (flow_edit(None, Some(collide_surf.clone())), SURF_COLLIDE),
        // 3D fold crossing past pinned visibly linked particle p1_0.
        (flow_edit(None, Some(fold_surf)), SURF_FOLD),
        // 3D over-stretch against fixed sibling p1_0.
        (flow_edit(None, Some(overstretch_surf)), SURF_STRETCH),
        // Atomic failure when only the surface side fails with a valid drawing.
        (
            flow_edit(
                Some(good_draw.clone()),
                Some(surf([0.0, -0.25, 0.0], 0.5, 0.0)),
            ),
            &["spacing"],
        ),
        (
            flow_edit(Some(good_draw.clone()), Some(collide_surf)),
            SURF_COLLIDE,
        ),
        // Atomic failure when only the drawing side fails with a valid surface.
        (
            flow_edit(Some(draw([-1, 0], 0)), Some(good_surf.clone())),
            &["radius"],
        ),
        (
            flow_edit(Some(sibling_draw), Some(good_surf.clone())),
            RASTER_CROSS,
        ),
    ];
    for (edit, reasons) in cases {
        let cmd = flow(&rev, &id, "rest", "left", edit);
        assert_flow_err(&mut session, &rev, &before, cmd, reasons);
    }

    // Both valid sides succeed immediately, proving no partial draft or state mutation remained.
    let valid = flow_edit(Some(good_draw), Some(good_surf));
    assert_flow_ok(
        &mut session,
        &rev,
        &before,
        flow(&rev, &id, "rest", "left", valid),
    );
}
