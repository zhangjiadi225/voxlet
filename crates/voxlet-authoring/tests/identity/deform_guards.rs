use super::live_doc;
use super::named::{accept, bindings, groups_table, open, paint_trial, save, send};
use serde_json::{json, Value};
use voxlet_authoring::portable::Session;
use voxlet_compiler::entity::{Document, Representation, REST};

fn editable_raw(unlock: bool) -> Value {
    let mut raw = json!(live_doc());
    if unlock {
        raw["parts"]["face"]["locked"] = json!([]);
    }
    raw["representations"]["front"]["live"]["layers"][0]["sampling"] = json!("nearest");
    raw
}

fn deform_edit(drawing: Option<Value>, surface: Option<Value>) -> Value {
    let mut edit = json!({"kind": "deform"});
    if let Some(d) = drawing {
        edit["drawing"] = d;
    }
    if let Some(s) = surface {
        edit["surface"] = s;
    }
    edit
}

fn deform(rev: &Value, id: &Value, name: &str, group: &str, edit: Value) -> Value {
    json!({
        "op": "identity_trial",
        "base_revision": rev,
        "identity_id": id,
        "target": {"name": name, "group": group},
        "edit": edit,
    })
}

fn partition_info(session: &mut Session, rev: &Value, name: &str, group: &str) -> Value {
    send(
        session,
        json!({"op": "identity_catalog", "revision": rev, "target": {"name": name, "group": group}}),
    )
    .unwrap()["partition"]
        .take()
}

fn assert_deform_ok(out: &Value, cells: u64, particles: u64, scope: &str) {
    assert_eq!(out["trial"]["eligible"], true);
    let s = &out["identity_summary"];
    assert_eq!(
        (
            &s["edit"]["kind"],
            &s["changed_cells"],
            &s["changed_particles"],
            &s["surface_scope"],
            &s["also_affected"],
        ),
        (
            &json!("deform"),
            &json!(cells),
            &json!(particles),
            &json!(scope),
            &json!([]),
        )
    );
}

#[test]
fn invalid_deforms_fail_atomically_without_draft_or_pin_changes() {
    let (mut session, doc, rev) = open(&editable_raw(true));
    let id = save(
        &mut session,
        &rev,
        "rest",
        groups_table(&doc, None, &[("left", &[[0, 0]], &["p0_0"])]),
    );
    let before = bindings(&mut session, &rev);
    let d = |dx: i32, dy: i32| json!({"delta": [dx, dy]});
    let s = |x: f32, y: f32, z: f32| json!({"delta": [x, y, z]});

    // Omitted/noop domains, 2D collision, out-of-canvas (including i32 extremes),
    // zero-height shear in 2D/3D, and 3D exact overlap with another point.
    let invalid = [
        deform_edit(None, None),
        deform_edit(Some(d(0, 0)), None),
        deform_edit(None, Some(s(0.0, 0.0, 0.0))),
        deform_edit(Some(d(0, 1)), Some(s(0.0, 0.0, 0.0))),
        deform_edit(Some(d(0, 0)), Some(s(0.0, 0.0, 1.0))),
        deform_edit(Some(d(1, 0)), None),
        deform_edit(Some(d(1, 0)), Some(s(0.0, 0.0, 1.0))),
        deform_edit(Some(d(-4, 0)), None),
        deform_edit(Some(d(5, 0)), None),
        deform_edit(Some(d(i32::MAX, 0)), None),
        deform_edit(Some(d(0, i32::MIN)), None),
        deform_edit(Some(json!({"delta": [0, 1], "shear_x": 1})), None),
        deform_edit(
            None,
            Some(json!({"delta": [0.0, 0.0, 1.0], "shear_x": 1.0})),
        ),
        deform_edit(None, Some(s(1.0, 0.0, 0.0))),
        deform_edit(Some(d(0, 1)), Some(s(0.0, 0.0, -1.0))),
    ];
    for edit in invalid {
        assert!(
            send(
                &mut session,
                deform(&rev, &id, "rest", "left", edit.clone())
            )
            .is_err(),
            "expected invalid deform to fail: {edit}"
        );
        assert_eq!(bindings(&mut session, &rev), before);
    }

    // No pending draft blocks a valid non-overlapping deform, and pins stayed intact.
    let ok = send(
        &mut session,
        deform(
            &rev,
            &id,
            "rest",
            "left",
            deform_edit(Some(d(0, 1)), Some(s(0.0, 0.0, 1.0))),
        ),
    )
    .unwrap();
    assert_deform_ok(&ok, 1, 1, "shared");
    assert_eq!(bindings(&mut session, &rev), before);
}

#[test]
fn shape_lock_rejects_deform_without_staging_draft() {
    // Fixture starts with face locked on ["shape"].
    let (mut session, doc, rev) = open(&editable_raw(false));
    let id = save(
        &mut session,
        &rev,
        "rest",
        groups_table(&doc, None, &[("left", &[[0, 0]], &["p0_0"])]),
    );
    let before = bindings(&mut session, &rev);
    let d = json!({"delta": [0, 1]});
    let s = json!({"delta": [0.0, 0.0, 1.0]});

    for edit in [
        deform_edit(Some(d.clone()), None),
        deform_edit(None, Some(s.clone())),
        deform_edit(Some(d), Some(s)),
    ] {
        assert!(send(&mut session, deform(&rev, &id, "rest", "left", edit)).is_err());
        assert_eq!(bindings(&mut session, &rev), before);
    }

    // Color is unlocked; a succeeding paint proves no draft was staged and pins remain valid.
    let paint = send(
        &mut session,
        paint_trial(&rev, &id, "rest", "left", [9, 8, 7]),
    )
    .unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
}

#[test]
fn cross_slot_aliases_report_in_catalog_and_block_only_aliased_domain() {
    let (mut session, doc, rev) = open(&editable_raw(true));
    // Slot "a" aliases cell [0,0] with "b" and point p0_0 with "c".
    save(
        &mut session,
        &rev,
        "a",
        groups_table(&doc, None, &[("both", &[[0, 0]], &["p0_0"])]),
    );
    save(
        &mut session,
        &rev,
        "b",
        groups_table(&doc, None, &[("px", &[[0, 0]], &["p1_0"])]),
    );
    let id = save(
        &mut session,
        &rev,
        "c",
        groups_table(&doc, None, &[("pt", &[[1, 0]], &["p0_0"])]),
    );
    let before = bindings(&mut session, &rev);

    for (name, group, bounds, draw_aliases, surf_aliases) in [
        (
            "a",
            "both",
            [0, 0, 1, 1],
            json!([{"name": "b", "group": "px"}]),
            json!([{"name": "c", "group": "pt"}]),
        ),
        (
            "b",
            "px",
            [0, 0, 1, 1],
            json!([{"name": "a", "group": "both"}]),
            json!([]),
        ),
        (
            "c",
            "pt",
            [1, 0, 1, 1],
            json!([]),
            json!([{"name": "a", "group": "both"}]),
        ),
    ] {
        assert_eq!(
            partition_info(&mut session, &rev, name, group),
            json!({
                "cell_bounds": bounds,
                "drawing_aliases": draw_aliases,
                "surface_aliases": surf_aliases,
            })
        );
    }

    let draw_only = deform_edit(Some(json!({"delta": [0, 1]})), None);
    let surf_only = deform_edit(None, Some(json!({"delta": [0.0, 0.0, 1.0]})));
    let both = deform_edit(
        Some(json!({"delta": [0, 1]})),
        Some(json!({"delta": [0.0, 0.0, 1.0]})),
    );

    for (name, group, edit) in [
        ("a", "both", draw_only.clone()),
        ("a", "both", surf_only.clone()),
        ("a", "both", both.clone()),
        ("b", "px", draw_only.clone()),
        ("b", "px", both.clone()),
        ("c", "pt", surf_only.clone()),
        ("c", "pt", both),
    ] {
        assert!(send(&mut session, deform(&rev, &id, name, group, edit)).is_err());
        assert_eq!(bindings(&mut session, &rev), before);
    }

    // Side-only deform is allowed when only the untouched domain has a cross-slot alias.
    let surf = send(&mut session, deform(&rev, &id, "b", "px", surf_only)).unwrap();
    assert_deform_ok(&surf, 0, 1, "shared");
    send(
        &mut session,
        json!({"op": "discard", "candidate_revision": &surf["candidate_revision"]}),
    )
    .unwrap();

    let draw = send(&mut session, deform(&rev, &id, "c", "pt", draw_only)).unwrap();
    assert_deform_ok(&draw, 1, 0, "unchanged");
    assert_eq!(bindings(&mut session, &rev), before);
}

#[test]
fn overlapping_intra_group_shift_migrates_draft_and_preserves_rgba() {
    let (mut session, doc, rev) = open(&editable_raw(true));
    let table = groups_table(
        &doc,
        None,
        &[("pair", &[[0, 0], [1, 0]], &["p0_0", "p1_0"])],
    );
    let id = save(&mut session, &rev, "rest", table.clone());

    // Shift both neighboring cells right by one so [0,0] lands on [1,0]'s former cell.
    let trial = send(
        &mut session,
        deform(
            &rev,
            &id,
            "rest",
            "pair",
            deform_edit(Some(json!({"delta": [1, 0]})), None),
        ),
    )
    .unwrap();
    assert_deform_ok(&trial, 2, 0, "unchanged");

    let candidate = &trial["candidate_revision"];
    let draft = send(
        &mut session,
        json!({
            "op": "identity_draft",
            "scope": {"kind": "bindings", "table": table},
            "base_revision": &rev,
            "candidate_revision": candidate,
        }),
    )
    .unwrap()["evidence"]["identity_migration"]
        .take();
    assert_eq!(draft["next_table"]["revision"], *candidate);
    let migrated_groups = &draft["next_table"]["links"]["groups"];
    assert_eq!(migrated_groups[0]["cells"], json!([[1, 0], [2, 0]]));

    let accepted_rev = accept(&mut session, &rev, &trial)["revision"].take();
    assert_eq!(accepted_rev, *candidate);
    let after = bindings(&mut session, &accepted_rev);
    let accepted_table = &after["bindings"]["tables"]["rest"];
    assert_eq!(*migrated_groups, accepted_table["links"]["groups"]);

    let read = send(
        &mut session,
        json!({
            "op": "query",
            "revision": &accepted_rev,
            "request": {
                "op": "identity",
                "table": accepted_table,
                "from": {"kind": "group", "id": "pair"},
            },
        }),
    )
    .unwrap();
    assert_eq!(
        read["evidence"]["identity"]["rgba"],
        json!([[1, 2, 3, 128], [1, 2, 3, 255]])
    );

    // Verify the vacated source cell [0,0] is cleared and shifted pixels kept distinct RGBA.
    let rev_str = accepted_rev.as_str().unwrap();
    let exported = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": rev_str})).unwrap())
        .unwrap();
    let accepted_doc: Document =
        serde_json::from_slice(&exported.files[&format!("sources/{rev_str}.json")]).unwrap();
    let Some(Representation::Pixels(art)) = accepted_doc.representations.get("front") else {
        panic!("expected pixel representation");
    };
    let live = art.live.as_ref().unwrap();
    let (tile_id, _) = live.layers[0]
        .editable_tile(&accepted_doc.actions, REST, 0)
        .unwrap();
    assert_eq!(
        live.tiles.get(tile_id).unwrap().rgba(art.canvas).unwrap(),
        (3, 1, vec![0, 0, 0, 0, 1, 2, 3, 128, 1, 2, 3, 255])
    );
}
