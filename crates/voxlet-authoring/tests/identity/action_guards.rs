use crate::named::{accept, bindings, groups_table, open, paint_trial, save, send, GroupSpec};
use serde_json::{json, Value};
use voxlet_authoring::portable::{Session, SessionCommand};
use voxlet_compiler::entity::{Document, REST};

const SEED_CELLS: &[[u16; 2]] = &[[0, 0], [1, 0], [0, 1], [1, 1]];
const REPEATED: [&str; 3] = ["aabb..aabb", "ccdd..ccdd", "eeff..eeff"];

fn guard_fixture() -> Value {
    let mut raw = crate::fixture();
    raw["actions"]["guard"] = json!({"beats_ms": [0, 100, 200, 300], "looped": false});
    let front = &mut raw["representations"]["front"];
    front["palette"] = json!({
        "aa": "#102030", "bb": "#204060", "cc": "#308040", "dd": "#a03020",
        "ee": "#d0b020", "ff": "#8020a0", "gg": "#40a0c0",
    });
    let layer = &mut front["layers"][0];
    layer["offset"] = json!([1, 1]);
    // 0: unique seed motif, 1: repeated motif with transparent separator, 2: unrelated color, 3: shifted motif.
    layer["frames"] = json!([
        ["aabb....", "ccdd....", "eeff...."],
        REPEATED,
        ["gggggggg", "gggggggg", "gggggggg"],
        ["..aabb..", "..ccdd..", "..eeff.."],
    ]);
    layer["keys"] = json!({
        "pulse": [{"frame": 0}, {"frame": 3}, {"frame": 0}],
        "guard": [{"frame": 1}, {"frame": 2}, {"frame": 0, "hidden": true}, {"frame": 0}],
    });
    raw
}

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

fn seeded(raw: &Value) -> (Session, Document, Value, Value) {
    let (mut session, doc, rev) = open(raw);
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "seed",
        None,
        0,
        &[("g", SEED_CELLS, &["p0_0"])],
    );
    (session, doc, rev, id)
}

fn matching(id: &Value, (name, group): (&str, &str), dests: &[(&str, &str, usize)]) -> Value {
    let destinations: Vec<_> = dests
        .iter()
        .map(|(n, action, beat)| json!({"name": n, "action": action, "beat": beat}))
        .collect();
    json!({"identity_id": id, "target": {"name": name, "group": group}, "destinations": destinations})
}

fn seed_match(id: &Value, dests: &[(&str, &str, usize)]) -> Value {
    matching(id, ("seed", "g"), dests)
}

fn match_cmd(rev: &Value, payload: Value) -> Value {
    json!({"op": "identity_match", "revision": rev, "matching": payload})
}

fn link_cmd(rev: &Value, payload: Value, match_id: &str) -> Value {
    json!({"op": "identity_link", "base_revision": rev, "matching": payload, "match_id": match_id})
}

fn with(base: &Value, edit: impl FnOnce(&mut Value)) -> Value {
    let mut v = base.clone();
    edit(&mut v);
    v
}

fn assert_not_ready(session: &mut Session, rev: &Value, before: &Value, payload: Value) -> Value {
    let report = send(session, match_cmd(rev, payload.clone())).unwrap();
    assert_eq!(report["ready"], false);
    assert_eq!(report["members"], json!([]));
    let token = report["match_id"].as_str().unwrap();
    assert!(send(session, link_cmd(rev, payload, token)).is_err());
    assert_eq!(bindings(session, rev), *before);
    report
}

fn assert_fail_closed(session: &mut Session, rev: &Value, before: &Value, payload: Value) {
    if let Ok(report) = send(session, match_cmd(rev, payload.clone())) {
        assert_eq!(report["ready"], false);
        assert_eq!(report["members"], json!([]));
        let token = report["match_id"].as_str().unwrap_or("0000000000000000");
        assert!(send(session, link_cmd(rev, payload, token)).is_err());
    }
    assert_eq!(bindings(session, rev), *before);
}

#[test]
fn failure_atomicity_rejects_ambiguous_nomatch_hidden_source_repeat_and_uniform() {
    let (mut session, _, rev, id) = seeded(&guard_fixture());
    let before = bindings(&mut session, &rev);

    // Valid destination followed by an ambiguous repeated motif in a separate frame must fail atomically.
    let multi = assert_not_ready(
        &mut session,
        &rev,
        &before,
        seed_match(&id, &[("ok_dest", "guard", 3), ("ambig_dest", "guard", 0)]),
    );
    let matches = multi["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 2);
    assert!(matches[0]["method"].is_string());
    assert_eq!(matches[1]["reason"], json!("ambiguous"));

    // Separate frame with no matching motif or hidden layer key.
    for (dest, expected) in [
        (("miss", "guard", 1), "no_match"),
        (("gone", "guard", 2), "hidden"),
    ] {
        let report = assert_not_ready(&mut session, &rev, &before, seed_match(&id, &[dest]));
        assert_eq!(report["matches"][0]["reason"], json!(expected));
    }

    // Source-repeat false positive: motif repeats in source frame 0 while frame 3 has one copy.
    let mut repeated_source = guard_fixture();
    repeated_source["representations"]["front"]["layers"][0]["frames"][0] = json!(REPEATED);
    let (mut session, _, rev, id) = seeded(&repeated_source);
    let before = bindings(&mut session, &rev);
    let report = assert_not_ready(
        &mut session,
        &rev,
        &before,
        seed_match(&id, &[("p1", "pulse", 1)]),
    );
    assert_eq!(report["matches"][0]["reason"], json!("ambiguous"));

    // Uniform color patch in a separate frame lacks matching context.
    let mut uniform = guard_fixture();
    let frames = &mut uniform["representations"]["front"]["layers"][0]["frames"];
    frames[0] = json!(["aaaa....", "aaaa...."]);
    frames[3] = json!(["..aaaa..", "..aaaa.."]);
    let (mut session, _, rev, id) = seeded(&uniform);
    let before = bindings(&mut session, &rev);
    let report = assert_not_ready(
        &mut session,
        &rev,
        &before,
        seed_match(&id, &[("p1", "pulse", 1)]),
    );
    assert_eq!(
        report["matches"][0]["reason"],
        json!("insufficient_context")
    );
}

#[test]
fn invalid_inputs_occupied_pending_loop_seam_and_strict_fields_fail_closed() {
    let (mut session, doc, rev, _) = seeded(&guard_fixture());
    save_at(
        &mut session,
        &doc,
        &rev,
        "pulse_seed",
        Some("pulse"),
        0,
        &[("pg", SEED_CELLS, &["p0_1"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "occupied",
        Some("guard"),
        3,
        &[("other", &[[0, 2]], &["p1_0"])],
    );
    let before = bindings(&mut session, &rev);

    // Strict unknown fields injected into matching, destination, target, or command are refused.
    let base = seed_match(&id, &[("p0", "pulse", 0)]);
    let strict_cases = [
        match_cmd(&rev, with(&base, |v| v["extra"] = json!(true))),
        match_cmd(
            &rev,
            with(&base, |v| v["destinations"][0]["cells"] = json!([[0, 0]])),
        ),
        match_cmd(&rev, with(&base, |v| v["target"]["extra"] = json!(1))),
        with(&match_cmd(&rev, base), |v| v["extra"] = json!(true)),
    ];
    for raw in strict_cases {
        assert!(serde_json::from_value::<SessionCommand>(raw).is_err());
    }

    // Empty/blank/duplicate/occupied names, invalid beats, unknown actions, and loop seam duplicates.
    let invalid = [
        seed_match(&id, &[]),
        seed_match(&id, &[("", "pulse", 0)]),
        seed_match(&id, &[("   ", "pulse", 0)]),
        seed_match(&id, &[("dup", "pulse", 0), ("dup", "pulse", 1)]),
        seed_match(&id, &[("occupied", "pulse", 0)]),
        seed_match(&id, &[("seed", "pulse", 0)]),
        seed_match(&id, &[("bad_act", "unknown", 0)]),
        seed_match(&id, &[("bad_beat", "pulse", 3)]),
        seed_match(&id, &[("bad_rest", REST, 1)]),
        seed_match(&id, &[("same_rest", REST, 0)]),
        seed_match(&id, &[("seam0", "pulse", 0), ("seam_last", "pulse", 2)]),
        matching(&id, ("pulse_seed", "pg"), &[("seam_last", "pulse", 2)]),
    ];
    for payload in invalid {
        assert!(send(&mut session, match_cmd(&rev, payload)).is_err());
    }
    assert_eq!(bindings(&mut session, &rev), before);

    // Pending slot name cannot be overwritten by action matching.
    let mut raw = crate::fixture();
    raw["parts"]["face"]["locked"] = json!([]);
    let (mut session, doc, rev) = open(&raw);
    save_at(
        &mut session,
        &doc,
        &rev,
        "seed",
        None,
        0,
        &[("g", &[[0, 0]], &["p0_0"])],
    );
    save_at(
        &mut session,
        &doc,
        &rev,
        "pend",
        Some("pulse"),
        0,
        &[("q", &[[0, 1]], &["p0_1"])],
    );
    let trial = send(
        &mut session,
        json!({"op": "trial", "base_revision": &rev, "changes": [{"rep": "front", "ops": [
            {"op": "paint_pixel", "action": "pulse", "beat": 0, "part": "face", "canvas": [3, 2], "glyph": "bb"}
        ]}]}),
    )
    .unwrap();
    let accepted = accept(&mut session, &rev, &trial);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    let before = bindings(&mut session, rev2);
    assert!(before["bindings"]["pending"]["pend"].is_array());
    assert!(send(
        &mut session,
        match_cmd(rev2, seed_match(id2, &[("pend", "pulse", 1)]))
    )
    .is_err());
    assert_eq!(bindings(&mut session, rev2), before);
}

#[test]
fn link_rejects_stale_pins_forged_tokens_and_mutated_payloads() {
    let (mut session, doc, rev, stale_id) = seeded(&guard_fixture());
    let stale_payload = seed_match(&stale_id, &[("p0", "pulse", 0)]);
    let stale_report = send(&mut session, match_cmd(&rev, stale_payload.clone())).unwrap();
    assert_eq!(stale_report["ready"], true);
    let stale_token = stale_report["match_id"].as_str().unwrap().to_owned();

    // Saving another slot advances identity_id and invalidates the prior digest and preview token.
    let fresh_id = save_at(
        &mut session,
        &doc,
        &rev,
        "extra",
        None,
        0,
        &[("side", &[[0, 2]], &["p1_0"])],
    );
    let before = bindings(&mut session, &rev);
    assert!(send(&mut session, match_cmd(&rev, stale_payload.clone())).is_err());
    assert!(send(&mut session, link_cmd(&rev, stale_payload, &stale_token)).is_err());
    assert_eq!(bindings(&mut session, &rev), before);

    // Fresh preview succeeds; forged token or edited payload after preview must fail closed.
    let fresh_payload = seed_match(&fresh_id, &[("p0", "pulse", 0)]);
    let report = send(&mut session, match_cmd(&rev, fresh_payload.clone())).unwrap();
    assert_eq!(report["ready"], true);
    let token = report["match_id"].as_str().unwrap().to_owned();
    let forged = if token == "0000000000000000" {
        "1111111111111111"
    } else {
        "0000000000000000"
    };

    for cmd in [
        link_cmd(&rev, fresh_payload.clone(), forged),
        link_cmd(
            &rev,
            with(&fresh_payload, |v| {
                v["destinations"][0]["name"] = json!("renamed")
            }),
            &token,
        ),
        link_cmd(
            &rev,
            with(&fresh_payload, |v| v["destinations"][0]["beat"] = json!(1)),
            &token,
        ),
        link_cmd(
            &rev,
            with(&fresh_payload, |v| {
                v["destinations"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"name": "p1", "action": "pulse", "beat": 1}));
            }),
            &token,
        ),
        match_cmd(&json!("0000000000000000"), fresh_payload.clone()),
    ] {
        assert!(send(&mut session, cmd).is_err());
    }
    assert_eq!(bindings(&mut session, &rev), before);

    // Advancing the document revision invalidates the prior revision and preview token.
    let paint = send(
        &mut session,
        paint_trial(&rev, &fresh_id, "extra", "side", [50, 60, 70]),
    )
    .unwrap();
    let accepted = accept(&mut session, &rev, &paint);
    let rev2 = &accepted["revision"];
    let before2 = bindings(&mut session, rev2);
    assert!(send(&mut session, match_cmd(&rev, fresh_payload.clone())).is_err());
    assert!(send(&mut session, link_cmd(&rev, fresh_payload, &token)).is_err());
    assert_eq!(bindings(&mut session, rev2), before2);
}

#[test]
fn partial_particle_and_conflicting_pixel_aliases_fail_closed() {
    // Partial overlapping particle alias with another confirmed group.
    let (mut session, doc, rev) = open(&guard_fixture());
    save_at(
        &mut session,
        &doc,
        &rev,
        "seed",
        None,
        0,
        &[("pair", SEED_CELLS, &["p0_0", "p1_0"])],
    );
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "partial",
        Some("guard"),
        3,
        &[("half", &[[0, 2]], &["p0_0"])],
    );
    let before = bindings(&mut session, &rev);
    assert_fail_closed(
        &mut session,
        &rev,
        &before,
        matching(&id, ("seed", "pair"), &[("p0", "pulse", 0)]),
    );

    // Conflicting pixel alias on the destination beat with another confirmed group.
    let (mut session, doc, rev, _) = seeded(&guard_fixture());
    let id = save_at(
        &mut session,
        &doc,
        &rev,
        "blocker",
        Some("pulse"),
        0,
        &[("other", &[[0, 0]], &["p1_0"])],
    );
    let before = bindings(&mut session, &rev);
    assert_fail_closed(
        &mut session,
        &rev,
        &before,
        seed_match(&id, &[("p0", "pulse", 0)]),
    );
}
