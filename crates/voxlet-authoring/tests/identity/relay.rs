use crate::named::{accept, bindings, groups_table, open, save, send, GroupSpec};
use serde_json::{json, Value};
use voxlet_authoring::portable::Session;
use voxlet_compiler::entity::{Document, REST};

fn save_at(
    session: &mut Session,
    doc: &Document,
    rev: &Value,
    name: &str,
    action: Option<&str>,
    beat: usize,
    entries: &[GroupSpec<'_>],
) -> Value {
    let mut table = groups_table(doc, action, entries);
    table["beat"] = json!(beat);
    save(session, rev, name, table)
}

fn relay_trial(
    rev: &Value,
    id: &Value,
    target: (&str, &str),
    members: &[(&str, &str)],
    rgb: [u8; 3],
) -> Value {
    let members: Vec<_> = members
        .iter()
        .map(|(n, g)| json!({"name": n, "group": g}))
        .collect();
    json!({
        "op": "identity_trial", "base_revision": rev, "identity_id": id,
        "target": {"name": target.0, "group": target.1},
        "edit": {"kind": "relay", "members": members, "rgb": rgb},
    })
}

fn appearance(session: &mut Session, rev: &Value, name: &str, group: &str) -> Value {
    send(session, json!({"op": "identity_catalog", "revision": rev, "target": {"name": name, "group": group}}))
        .unwrap()["appearance"]
        .take()
}

fn export_doc(session: &mut Session, rev: &Value) -> Document {
    let out = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": rev})).unwrap())
        .unwrap();
    serde_json::from_slice(&out.files[&format!("sources/{}.json", rev.as_str().unwrap())]).unwrap()
}

fn assert_relay_err(session: &mut Session, rev: &Value, before: &Value, cmd: Value) {
    assert!(
        send(session, cmd.clone()).is_err(),
        "expected relay error: {cmd}"
    );
    assert_eq!(bindings(session, rev), *before);
}

#[test]
fn relay_updates_distinct_action_drawings_and_single_shared_surface_paint() {
    let (mut session, doc, rev) = open(&crate::fixture());
    // Differing group names ("mark" vs "glow"), distinct cells/alpha, exact same particle p0_0.
    save_at(
        &mut session,
        &doc,
        &rev,
        "rest",
        None,
        0,
        &[("mark", &[[0, 0]], &["p0_0"])],
    );
    save_at(
        &mut session,
        &doc,
        &rev,
        "pulse",
        Some("pulse"),
        0,
        &[("glow", &[[0, 1]], &["p0_0"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "side",
        None,
        0,
        &[("other", &[[1, 0]], &["p1_0"])],
    );

    let trial = send(
        &mut session,
        relay_trial(
            &rev,
            &id,
            ("rest", "mark"),
            &[("pulse", "glow")],
            [30, 60, 90],
        ),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    assert!(trial["trial"].get("mutations").is_none());
    let s = &trial["identity_summary"];
    assert_eq!(
        (&s["target"], &s["identity_id"], &s["edit"]["kind"]),
        (
            &json!({"name": "rest", "group": "mark"}),
            &id,
            &json!("relay")
        )
    );
    assert_eq!(
        (
            &s["changed_cells"],
            &s["changed_particles"],
            &s["surface_scope"]
        ),
        (&json!(2), &json!(1), &json!("shared"))
    );
    assert_eq!(
        s["also_affected"],
        json!([{"name": "pulse", "group": "glow"}])
    );
    assert_eq!(
        s["relay"],
        json!({"members": [{"name": "pulse", "group": "glow"}], "drawings_changed": 2})
    );

    let accepted = accept(&mut session, &rev, &trial);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert!(id2.is_string() && id2 != &id && rev2 != &rev);

    // Re-query both participants and untouched bystander.
    for (name, group, rgb) in [
        ("rest", "mark", [30, 60, 90]),
        ("pulse", "glow", [30, 60, 90]),
        ("side", "other", [16, 32, 48]),
    ] {
        let app = appearance(&mut session, rev2, name, group);
        assert_eq!(
            (&app["pixel_rgb"], &app["surface_rgb"]),
            (&json!(rgb), &json!(rgb))
        );
    }

    // Acceptance releases consistent migrated bindings across all slots.
    let next_bindings = bindings(&mut session, rev2);
    assert_eq!(
        (&next_bindings["revision"], &next_bindings["identity_id"]),
        (rev2, id2)
    );
    assert_eq!(
        (
            &next_bindings["bindings"]["previous_id"],
            &next_bindings["bindings"]["pending"]
        ),
        (&id, &json!({}))
    );
    for slot in ["rest", "pulse", "side"] {
        assert_eq!(next_bindings["bindings"]["tables"][slot]["revision"], *rev2);
    }

    // Independent drawings preserve different cells/alpha, and surface gets exactly one new stroke.
    let doc2 = export_doc(&mut session, rev2);
    assert_eq!(
        doc2.source_cells("front", "face", REST, 0, &[[0, 0], [0, 1]])
            .unwrap()
            .1,
        [[30, 60, 90, 255], [16, 32, 48, 128]]
    );
    assert_eq!(
        doc2.source_cells("front", "face", "pulse", 0, &[[0, 0], [0, 1]])
            .unwrap()
            .1,
        [[16, 32, 48, 255], [30, 60, 90, 128]]
    );
    assert_eq!(
        doc2.source_cells("front", "face", "pulse", 1, &[[0, 0], [0, 1]])
            .unwrap()
            .1,
        [[16, 32, 48, 255], [16, 32, 48, 128]]
    );
    assert_eq!(
        json!(&doc2)["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["strokes"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Repeating the same color is a no-op reject with no stale draft.
    assert_relay_err(
        &mut session,
        rev2,
        &next_bindings,
        relay_trial(
            rev2,
            id2,
            ("rest", "mark"),
            &[("pulse", "glow")],
            [30, 60, 90],
        ),
    );
    save_at(
        &mut session,
        &doc2,
        rev2,
        "extra",
        Some("pulse"),
        1,
        &[("b1", &[[1, 0]], &["p1_0"])],
    );
}

#[test]
fn relay_rejects_overlap_alias_loop_beat_duplicate_missing_and_noop_atomically() {
    // Partial particle overlap rejects without staging a draft.
    let (mut session, doc, rev) = open(&crate::fixture());
    save_at(
        &mut session,
        &doc,
        &rev,
        "rest",
        None,
        0,
        &[("pair", &[[0, 0], [1, 0]], &["p0_0", "p1_0"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "pulse",
        Some("pulse"),
        0,
        &[("one", &[[0, 1]], &["p0_0"])],
    );
    let before = bindings(&mut session, &rev);
    assert_relay_err(
        &mut session,
        &rev,
        &before,
        relay_trial(
            &rev,
            &id,
            ("rest", "pair"),
            &[("pulse", "one")],
            [30, 60, 90],
        ),
    );
    save_at(
        &mut session,
        &doc,
        &rev,
        "ok",
        None,
        0,
        &[("s", &[[0, 1]], &["p0_1"])],
    );

    // Unlisted surface alias rejects; listing all aliases then succeeds.
    let (mut session, doc, rev) = open(&crate::fixture());
    save_at(
        &mut session,
        &doc,
        &rev,
        "rest",
        None,
        0,
        &[("a", &[[0, 0]], &["p0_0"])],
    );
    save_at(
        &mut session,
        &doc,
        &rev,
        "p0",
        Some("pulse"),
        0,
        &[("b", &[[0, 1]], &["p0_0"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "p1",
        Some("pulse"),
        1,
        &[("c", &[[1, 0]], &["p0_0"])],
    );
    let before = bindings(&mut session, &rev);
    assert_relay_err(
        &mut session,
        &rev,
        &before,
        relay_trial(&rev, &id, ("rest", "a"), &[("p0", "b")], [30, 60, 90]),
    );
    assert_eq!(
        send(
            &mut session,
            relay_trial(
                &rev,
                &id,
                ("rest", "a"),
                &[("p0", "b"), ("p1", "c")],
                [30, 60, 90]
            )
        )
        .unwrap()["trial"]["eligible"],
        true
    );

    // Same normalized loop beat (pulse beats 0 and 2) rejects without stale draft.
    let (mut session, doc, rev) = open(&crate::fixture());
    save_at(
        &mut session,
        &doc,
        &rev,
        "b0",
        Some("pulse"),
        0,
        &[("a", &[[0, 0]], &["p0_0"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "b2",
        Some("pulse"),
        2,
        &[("b", &[[0, 1]], &["p0_0"])],
    );
    let before = bindings(&mut session, &rev);
    assert_relay_err(
        &mut session,
        &rev,
        &before,
        relay_trial(&rev, &id, ("b0", "a"), &[("b2", "b")], [30, 60, 90]),
    );
    save_at(
        &mut session,
        &doc,
        &rev,
        "side",
        None,
        0,
        &[("s", &[[1, 0]], &["p1_0"])],
    );

    // Empty, duplicate, missing slot/group, and initial-color no-op reject cleanly.
    let (mut session, doc, rev) = open(&crate::fixture());
    save_at(
        &mut session,
        &doc,
        &rev,
        "rest",
        None,
        0,
        &[("mark", &[[0, 0]], &["p0_0"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "pulse",
        Some("pulse"),
        0,
        &[("glow", &[[0, 1]], &["p0_0"])],
    );
    let before = bindings(&mut session, &rev);
    for (members, rgb) in [
        (&[][..], [30, 60, 90]),
        (&[("rest", "mark")][..], [30, 60, 90]),
        (&[("pulse", "glow"), ("pulse", "glow")][..], [30, 60, 90]),
        (&[("missing", "glow")][..], [30, 60, 90]),
        (&[("pulse", "missing")][..], [30, 60, 90]),
        (&[("pulse", "glow")][..], [16, 32, 48]),
    ] {
        assert_relay_err(
            &mut session,
            &rev,
            &before,
            relay_trial(&rev, &id, ("rest", "mark"), members, rgb),
        );
    }
    assert_eq!(
        send(
            &mut session,
            relay_trial(
                &rev,
                &id,
                ("rest", "mark"),
                &[("pulse", "glow")],
                [30, 60, 90]
            )
        )
        .unwrap()["trial"]["eligible"],
        true
    );
}

#[test]
fn relay_rejects_pending_member_and_color_lock_without_stale_draft() {
    // Pending member slot rejects without staging a draft.
    let mut raw = crate::fixture();
    raw["parts"]["face"]["locked"] = json!([]);
    let (mut session, doc, rev) = open(&raw);
    save_at(
        &mut session,
        &doc,
        &rev,
        "rest",
        None,
        0,
        &[("mark", &[[0, 0]], &["p0_0"])],
    );
    save_at(
        &mut session,
        &doc,
        &rev,
        "pulse",
        Some("pulse"),
        0,
        &[("glow", &[[0, 1]], &["p0_0"])],
    );
    let paint_px = send(
        &mut session,
        json!({"op": "trial", "base_revision": &rev, "changes": [{"rep": "front", "ops": [
            {"op": "paint_pixel", "action": "pulse", "beat": 0, "part": "face", "canvas": [3, 2], "glyph": "bb"}
        ]}]}),
    )
    .unwrap();
    let accepted = accept(&mut session, &rev, &paint_px);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    let before = bindings(&mut session, rev2);
    assert!(before["bindings"]["pending"]["pulse"].is_array());
    assert_relay_err(
        &mut session,
        rev2,
        &before,
        relay_trial(
            rev2,
            id2,
            ("rest", "mark"),
            &[("pulse", "glow")],
            [30, 60, 90],
        ),
    );
    let doc2 = export_doc(&mut session, rev2);
    save_at(
        &mut session,
        &doc2,
        rev2,
        "side",
        None,
        0,
        &[("s", &[[1, 0]], &["p1_0"])],
    );

    // Color lock rejects relay without staging a draft or mutating appearance.
    let mut locked = crate::fixture();
    locked["parts"]["face"]["locked"] = json!(["color"]);
    let (mut session, doc, rev) = open(&locked);
    save_at(
        &mut session,
        &doc,
        &rev,
        "rest",
        None,
        0,
        &[("mark", &[[0, 0]], &["p0_0"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "pulse",
        Some("pulse"),
        0,
        &[("glow", &[[0, 1]], &["p0_0"])],
    );
    let before = bindings(&mut session, &rev);
    let before_app = appearance(&mut session, &rev, "rest", "mark");
    assert_relay_err(
        &mut session,
        &rev,
        &before,
        relay_trial(
            &rev,
            &id,
            ("rest", "mark"),
            &[("pulse", "glow")],
            [30, 60, 90],
        ),
    );
    save_at(
        &mut session,
        &doc,
        &rev,
        "side",
        None,
        0,
        &[("s", &[[1, 0]], &["p1_0"])],
    );
    assert_eq!(appearance(&mut session, &rev, "rest", "mark"), before_app);
}
