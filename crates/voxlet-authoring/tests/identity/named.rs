use super::{fixture, point, table};
use serde_json::{json, Value};
use voxlet_authoring::portable::Session;
use voxlet_compiler::entity::Document;

pub(super) type GroupSpec<'a> = (&'a str, &'a [[u16; 2]], &'a [&'a str]);

pub(super) fn send(session: &mut Session, cmd: Value) -> Result<Value, String> {
    session
        .execute(serde_json::from_value(cmd).unwrap())
        .map(|out| out.result)
}

pub(super) fn open(raw: &Value) -> (Session, Document, Value) {
    let doc: Document = serde_json::from_value(raw.clone()).unwrap();
    let rev = json!(doc.revision().unwrap());
    let mut session = Session::default();
    send(
        &mut session,
        json!({"op": "append", "sequence": 0, "text": raw.to_string()}),
    )
    .unwrap();
    send(&mut session, json!({"op": "open", "revision": &rev})).unwrap();
    (session, doc, rev)
}

fn group_json(id: &str, cells: &[[u16; 2]], pts: &[&str]) -> Value {
    json!({
        "id": id,
        "cells": cells,
        "particles": pts.iter().map(|p| point(p)).collect::<Vec<_>>(),
    })
}

pub(super) fn groups_table(
    doc: &Document,
    action: Option<&str>,
    entries: &[GroupSpec<'_>],
) -> Value {
    let mut t = table(doc);
    if let Some(a) = action {
        t["action"] = json!(a);
    }
    let groups: Vec<_> = entries
        .iter()
        .map(|(id, cells, pts)| group_json(id, cells, pts))
        .collect();
    t["links"] = json!({"kind": "groups", "groups": groups});
    t
}

pub(super) fn save(session: &mut Session, rev: &Value, name: &str, t: Value) -> Value {
    send(
        session,
        json!({"op": "save_identity", "base_revision": rev, "name": name, "table": t}),
    )
    .unwrap()["identity_id"]
        .take()
}

pub(super) fn bindings(session: &mut Session, rev: &Value) -> Value {
    send(session, json!({"op": "identity_bindings", "revision": rev})).unwrap()
}

pub(super) fn paint_trial(rev: &Value, id: &Value, name: &str, group: &str, rgb: [u8; 3]) -> Value {
    json!({
        "op": "identity_trial", "base_revision": rev, "identity_id": id,
        "target": {"name": name, "group": group}, "edit": {"kind": "paint", "rgb": rgb},
    })
}

fn appearance(session: &mut Session, rev: &Value, name: &str, group: &str) -> Value {
    send(session, json!({"op": "identity_catalog", "revision": rev, "target": {"name": name, "group": group}}))
        .unwrap()["appearance"]
        .take()
}

pub(super) fn accept(session: &mut Session, rev: &Value, trial: &Value) -> Value {
    send(session, json!({"op": "accept", "base_revision": rev, "candidate_revision": &trial["candidate_revision"]}))
        .unwrap()
}

fn assert_rgb(
    session: &mut Session,
    rev: &Value,
    name: &str,
    group: &str,
    pixel: [u8; 3],
    surface: [u8; 3],
) {
    let app = appearance(session, rev, name, group);
    assert_eq!(
        (&app["pixel_rgb"], &app["surface_rgb"]),
        (&json!(pixel), &json!(surface))
    );
}

#[test]
fn aliases_track_shared_surface_and_skip_unchanged_hold_action() {
    let (mut session, doc, rev) = open(&fixture());
    // Three explicit tables share group name "mark": "pulse" shares p0_0/p0_1
    // on another action, while "side" is disjoint.
    let shared: &[GroupSpec<'_>] = &[
        ("mark", &[[0, 0]], &["p0_0"]),
        ("prior", &[[0, 1]], &["p0_1"]),
    ];
    save(&mut session, &rev, "rest", groups_table(&doc, None, shared));
    save(
        &mut session,
        &rev,
        "pulse",
        groups_table(&doc, Some("pulse"), shared),
    );
    let id = save(
        &mut session,
        &rev,
        "side",
        groups_table(&doc, None, &[("mark", &[[1, 0]], &["p1_0"])]),
    );

    // Painting rest/mark updates both sides and reports only pulse/mark as also_affected.
    let both = send(
        &mut session,
        paint_trial(&rev, &id, "rest", "mark", [30, 60, 90]),
    )
    .unwrap();
    assert_eq!(both["trial"]["eligible"], true);
    assert!(both["trial"].get("mutations").is_none());
    let s = &both["identity_summary"];
    assert_eq!(
        (&s["target"], &s["identity_id"]),
        (&json!({"name": "rest", "group": "mark"}), &id)
    );
    assert_eq!(
        (
            &s["changed_cells"],
            &s["changed_particles"],
            &s["surface_scope"]
        ),
        (&json!(1), &json!(1), &json!("shared"))
    );
    assert_eq!(
        s["also_affected"],
        json!([{"name": "pulse", "group": "mark"}])
    );

    let accepted = accept(&mut session, &rev, &both);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert_rgb(
        &mut session,
        rev2,
        "pulse",
        "mark",
        [16, 32, 48],
        [30, 60, 90],
    );
    assert_rgb(
        &mut session,
        rev2,
        "side",
        "mark",
        [16, 32, 48],
        [16, 32, 48],
    );

    // p0_1 already has surface RGB [7, 8, 9], so painting rest/prior to [7, 8, 9]
    // is 2D-only and must not report the hold-action alias pulse/prior as affected.
    let px = send(
        &mut session,
        paint_trial(rev2, id2, "rest", "prior", [7, 8, 9]),
    )
    .unwrap();
    assert_eq!(px["trial"]["eligible"], true);
    let s = &px["identity_summary"];
    assert_eq!(
        (
            &s["changed_cells"],
            &s["changed_particles"],
            &s["surface_scope"]
        ),
        (&json!(1), &json!(0), &json!("unchanged"))
    );
    assert_eq!(s["also_affected"], json!([]));

    let rev3 = accept(&mut session, rev2, &px)["revision"].take();
    assert_rgb(
        &mut session,
        &rev3,
        "pulse",
        "prior",
        [16, 32, 48],
        [7, 8, 9],
    );
}

#[test]
fn color_lock_rejects_named_edit_without_draft_or_partial_change() {
    let mut raw = fixture();
    raw["parts"]["face"]["locked"] = json!(["color"]);
    let (mut session, doc, rev) = open(&raw);
    let id = save(
        &mut session,
        &rev,
        "rest",
        groups_table(&doc, None, &[("mark", &[[0, 0]], &["p0_0"])]),
    );
    let before = appearance(&mut session, &rev, "rest", "mark");

    assert!(send(
        &mut session,
        paint_trial(&rev, &id, "rest", "mark", [30, 60, 90])
    )
    .is_err());
    // No draft was staged (saving another slot succeeds) and source appearance is unchanged.
    save(
        &mut session,
        &rev,
        "side",
        groups_table(&doc, None, &[("mark", &[[1, 0]], &["p1_0"])]),
    );
    assert_eq!(appearance(&mut session, &rev, "rest", "mark"), before);
}

#[test]
fn mixed_appearance_reports_null_for_non_uniform_sides() {
    let mut raw = fixture();
    raw["representations"]["front"]["palette"]["bb"] = json!("#12345680");
    let (mut session, doc, rev) = open(&raw);
    // [0,0] ("aa") vs [0,1] ("bb") differ in pixel RGB; p0_0 vs p0_1 differ via the prior stroke.
    let mixed = groups_table(
        &doc,
        None,
        &[("mixed", &[[0, 0], [0, 1]], &["p0_0", "p0_1"])],
    );
    save(&mut session, &rev, "rest", mixed);

    let app = appearance(&mut session, &rev, "rest", "mixed");
    assert_eq!(app.get("pixel_rgb"), Some(&Value::Null));
    assert_eq!(app.get("surface_rgb"), Some(&Value::Null));
}

fn partition_fixture() -> Value {
    let mut raw = fixture();
    raw["representations"]["front"]["layers"][0]["frames"] = json!([["aaaaaa", "bbbb.."]]);
    let points =
        &mut raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"];
    for (id, pos) in [("p1_1", [1, 0, -1]), ("p2_0", [2, 0, 0])] {
        points[id] = json!({"pos": pos, "normal": [0, -1, 0], "radius": 0.5});
    }
    raw
}

fn partition_cmd(rev: &Value, id: &Value, name: &str, group: &str, groups: Value) -> Value {
    json!({
        "op": "identity_partition",
        "base_revision": rev,
        "identity_id": id,
        "target": {"name": name, "group": group},
        "groups": groups,
    })
}

#[test]
fn partition_replaces_target_with_explicit_children_and_pins_identity() {
    let (mut session, doc, rev) = open(&partition_fixture());
    let stale_id = save(
        &mut session,
        &rev,
        "other",
        groups_table(&doc, None, &[("side", &[[2, 0]], &["p2_0"])]),
    );
    let keep = group_json("keep", &[[1, 1]], &["p1_1"]);
    let id = save(
        &mut session,
        &rev,
        "rest",
        groups_table(
            &doc,
            None,
            &[
                (
                    "whole",
                    &[[0, 0], [1, 0], [0, 1]],
                    &["p0_0", "p1_0", "p0_1"],
                ),
                ("keep", &[[1, 1]], &["p1_1"]),
            ],
        ),
    );

    // Explicit disjoint cover with non-ordered many-to-one and one-to-many particle assignments.
    let upper = group_json("upper", &[[0, 1], [0, 0]], &["p1_0"]);
    let lower = group_json("lower", &[[1, 0]], &["p0_1", "p0_0"]);
    let children = json!([upper, lower]);

    // Stale identity_id is rejected even when the target and replacement groups are valid.
    assert!(send(
        &mut session,
        partition_cmd(&rev, &stale_id, "rest", "whole", children.clone()),
    )
    .is_err());

    let out = send(
        &mut session,
        partition_cmd(&rev, &id, "rest", "whole", children.clone()),
    )
    .unwrap();
    assert_eq!(out["revision"], rev);
    let id2 = &out["identity_id"];
    assert!(id2.is_string() && id2 != &id);
    assert_eq!(out["bindings"]["previous_id"], id);

    let groups = out["bindings"]["tables"]["rest"]["links"]["groups"]
        .as_array()
        .unwrap();
    assert_eq!(groups.len(), 3);
    assert!(groups.iter().all(|g| g["id"] != "whole"));
    for expected in [&children[0], &children[1], &keep] {
        assert!(
            groups.contains(expected),
            "missing expected group {expected}"
        );
    }
    assert_eq!(bindings(&mut session, &rev), out);

    // The prior identity_id is now stale and must be rejected.
    assert!(send(
        &mut session,
        partition_cmd(&rev, &id, "rest", "whole", children),
    )
    .is_err());
}

#[test]
fn partition_rejects_invalid_groups_without_partial_changes() {
    let (mut session, doc, rev) = open(&partition_fixture());
    let id = save(
        &mut session,
        &rev,
        "rest",
        groups_table(
            &doc,
            None,
            &[
                (
                    "whole",
                    &[[0, 0], [1, 0], [0, 1]],
                    &["p0_0", "p1_0", "p0_1"],
                ),
                ("keep", &[[1, 1]], &["p1_1"]),
            ],
        ),
    );
    let before = bindings(&mut session, &rev);
    let valid = json!([
        group_json("a", &[[0, 0], [0, 1]], &["p1_0"]),
        group_json("b", &[[1, 0]], &["p0_0", "p0_1"]),
    ]);
    let mutate = |edit: fn(&mut Value)| {
        let mut g = valid.clone();
        edit(&mut g);
        g
    };

    let invalid = [
        ("empty", json!([])),
        (
            "one_child",
            json!([group_json(
                "only",
                &[[0, 0], [1, 0], [0, 1]],
                &["p0_0", "p1_0", "p0_1"],
            )]),
        ),
        ("duplicate_child_name", mutate(|g| g[1]["id"] = json!("a"))),
        (
            "duplicate_sibling_name",
            mutate(|g| g[0]["id"] = json!("keep")),
        ),
        (
            "repeated_cell",
            mutate(|g| g[1]["cells"].as_array_mut().unwrap().push(json!([0, 1]))),
        ),
        (
            "repeated_point",
            mutate(|g| {
                g[0]["particles"]
                    .as_array_mut()
                    .unwrap()
                    .push(point("p0_0"))
            }),
        ),
        (
            "omitted_cell",
            mutate(|g| {
                g[0]["cells"].as_array_mut().unwrap().pop();
            }),
        ),
        (
            "omitted_point",
            mutate(|g| {
                g[1]["particles"].as_array_mut().unwrap().pop();
            }),
        ),
        (
            "foreign_cell",
            mutate(|g| g[1]["cells"].as_array_mut().unwrap().push(json!([2, 0]))),
        ),
        (
            "foreign_point",
            mutate(|g| {
                g[1]["particles"]
                    .as_array_mut()
                    .unwrap()
                    .push(point("p2_0"))
            }),
        ),
    ];

    for (case, groups) in invalid {
        assert!(
            send(
                &mut session,
                partition_cmd(&rev, &id, "rest", "whole", groups)
            )
            .is_err(),
            "expected error for {case}"
        );
    }
    assert_eq!(bindings(&mut session, &rev), before);
}
