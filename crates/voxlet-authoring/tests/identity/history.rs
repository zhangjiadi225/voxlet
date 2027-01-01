use super::super::{lookup, point};
use super::{bindings, editable, edits, refine};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use voxlet_authoring::{
    guard::Policy,
    identity::NamedTarget,
    repository::{Command, Entry, Index, State},
};
use voxlet_compiler::media::storage::ScratchDir;

fn cmd(root: &Path, input: Value) -> Result<Entry, String> {
    Index::apply(root, &serde_json::from_value::<Command>(input).unwrap())
}
fn state(root: &Path, generation: Option<usize>) -> Value {
    Index::identity_bindings(root, generation).unwrap()
}
fn init_repo(name: &str) -> (ScratchDir, PathBuf, String, Value) {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join(name);
    let doc = editable();
    let base = doc.revision().unwrap();
    let edge = bindings(&doc)["table"].clone();
    Index::create(&root, &doc, Policy::default()).unwrap();
    (scratch, root, base, edge)
}
fn save_edge(root: &Path, base: &str, table: &Value) {
    cmd(
        root,
        json!({"mode":"save_identity","operation_id":"save-edge",
        "base_revision":base,"base_generation":1,"name":"edge","table":table}),
    )
    .unwrap();
}
fn restore_history(op: &str, base: &str, base_gen: usize, target: usize, rev: &str) -> Value {
    json!({"mode":"restore_history","operation_id":op,"base_revision":base,
        "base_generation":base_gen,"generation":target,"revision":rev})
}
fn accept_edits(root: &Path, op: &str, base: &str, ops: Value) -> String {
    let changes = edits(ops)["changes"].clone();
    let draft = cmd(
        root,
        json!({"mode":"trial","operation_id":op,"base_revision":base,"changes":changes}),
    )
    .unwrap();
    cmd(
        root,
        json!({"mode":"accept","operation_id":op,"base_revision":base,
        "candidate_revision":draft.candidate_revision}),
    )
    .unwrap()
    .candidate_revision
}
fn assert_restored(actual: &Value, expected_gen: usize, expected: &Value) {
    assert_eq!(actual["generation"], expected_gen);
    assert_eq!(actual["revision"], expected["revision"]);
    assert_eq!(actual["snapshot_id"], expected["snapshot_id"]);
    assert_eq!(actual["identity_id"], expected["identity_id"]);
}

#[test]
fn distinct_histories_with_same_revision_keep_separate_bindings() {
    let (_scratch, root, base, edge) = init_repo("history");
    let initial = state(&root, None);
    assert!(initial["generation"] == 1 && initial["revision"] == base);
    assert!(initial["identity_id"].is_null() && initial["bindings"].is_null());

    save_edge(&root, &base, &edge);
    let saved = state(&root, None);
    assert!(saved["generation"] == 2 && saved["revision"] == base);
    assert!(saved["identity_id"].is_string() && saved["bindings"]["tables"]["edge"] == edge);

    let update = json!({"op":"update_point","part":"face","patch":"ink","point_id":"p0_0",
        "point":{"pos":[0.1,0,0],"normal":[0,-1,0],"radius":0.5}});
    let kept_rev = accept_edits(&root, "keep", &base, json!([update]));
    let kept = state(&root, None);
    assert!(kept["generation"] == 3 && kept["revision"] == kept_rev);
    assert!(
        kept["identity_id"].is_string()
            && kept["bindings"]["pending"].as_object().unwrap().is_empty()
    );
    let kept_edge = &kept["bindings"]["tables"]["edge"];
    assert!(kept_edge["revision"] == kept_rev && kept_edge["links"] == edge["links"]);

    cmd(&root, restore_history("back-to-2", &kept_rev, 3, 2, &base)).unwrap();
    assert_restored(&state(&root, None), 4, &saved);

    let mut add = update;
    add["op"] = json!("add_point");
    let ops = json!([{"op":"remove_point","part":"face","patch":"ink","point_id":"p0_0"}, add]);
    assert_eq!(accept_edits(&root, "replace", &base, ops), kept_rev);

    let replaced = state(&root, None);
    assert!(replaced["generation"] == 5 && replaced["revision"] == kept_rev);
    assert!(
        replaced["snapshot_id"] != kept["snapshot_id"]
            && replaced["identity_id"] != kept["identity_id"]
    );
    assert!(replaced["bindings"]["tables"]
        .as_object()
        .unwrap()
        .is_empty());
    assert!(replaced["bindings"]["pending"]["edge"]
        .as_array()
        .unwrap()
        .contains(&json!("address_replaced")));
    assert_eq!(state(&root, Some(3)), kept);

    // Reject target revision mismatch and stale base_generation without advancing history.
    for (op, base_gen, rev, msg) in [
        ("bad-rev", 5, &base, "revision mismatch"),
        ("stale-gen", 4, &kept_rev, "stale base_generation"),
    ] {
        let err = cmd(&root, restore_history(op, &kept_rev, base_gen, 3, rev)).unwrap_err();
        assert!(err.contains(msg), "unexpected error: {err}");
        assert_eq!(state(&root, None)["generation"], 5);
    }

    cmd(&root, restore_history("pick-3", &kept_rev, 5, 3, &kept_rev)).unwrap();
    let picked = state(&root, None);
    assert_restored(&picked, 6, &kept);
    assert_eq!(picked["bindings"], kept["bindings"]);

    // Legacy revision-only restore chooses the newest matching entry.
    for (op, from, to, expected_gen, expected) in [
        ("legacy-base", &kept_rev, &base, 7, &saved),
        ("legacy-latest", &base, &kept_rev, 8, &kept),
    ] {
        cmd(
            &root,
            json!({"mode":"restore","operation_id":op,"base_revision":from,"revision":to}),
        )
        .unwrap();
        assert_restored(&state(&root, None), expected_gen, expected);
    }
}

#[test]
fn accepted_refinement_inherits_group_bindings_in_history() {
    let (_scratch, root, base, edge) = init_repo("refine-history");
    save_edge(&root, &base, &edge);

    let refined_rev = accept_edits(&root, "fine", &base, json!([refine("fine", 0.7)]));
    let after = state(&root, None);
    assert!(after["generation"] == 3 && after["revision"] == refined_rev);
    assert!(
        after["identity_id"].is_string()
            && after["bindings"]["pending"].as_object().unwrap().is_empty()
    );

    let next_table = &after["bindings"]["tables"]["edge"];
    let particles = next_table["links"]["groups"][0]["particles"]
        .as_array()
        .unwrap();
    assert_eq!(next_table["revision"], refined_rev);
    assert!(particles.len() == 3 && particles.contains(&point("fine.0")));

    let refined_doc = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    let found = lookup(
        &refined_doc,
        next_table,
        json!({"kind":"surface","particle":point("fine.0")}),
        None,
    )
    .unwrap();
    assert_eq!(found["group"]["id"], "edge");
}

#[test]
fn identity_trial_pins_generation_and_identity_and_rejects_stale_or_invalid_requests() {
    let (_scratch, root, base, edge) = init_repo("identity-trial-stale");
    save_edge(&root, &base, &edge);

    let cat2 = Index::identity_catalog(&root, None).unwrap();
    let id2 = cat2["identity_id"].as_str().unwrap();
    assert_eq!(
        (&cat2["generation"], &cat2["revision"]),
        (&json!(2), &json!(base))
    );

    let target = json!({"name": "edge", "group": "edge"});
    let trial = |op: &str, base_gen: usize, id: &str, tgt: Value, rgb: [u8; 3]| {
        json!({
            "mode": "identity_trial", "operation_id": op, "base_revision": base,
            "base_generation": base_gen, "identity_id": id,
            "target": tgt, "edit": {"kind": "paint", "rgb": rgb}
        })
    };

    // Valid trial stages a draft; idempotent retry keeps the entry, changed input fails.
    let first = trial("paint-edge", 2, id2, target.clone(), [30, 60, 90]);
    let draft = cmd(&root, first.clone()).unwrap();
    assert_eq!(draft.state, State::Draft);
    assert!(draft.eligible && draft.generation == 2 && draft.candidate_revision != base);
    assert_eq!(json!(cmd(&root, first).unwrap()), json!(draft));
    assert!(cmd(
        &root,
        trial("paint-edge", 2, id2, target.clone(), [31, 60, 90])
    )
    .is_err());

    // Saving bindings on the same revision advances generation and supersedes the draft.
    cmd(
        &root,
        json!({"mode": "save_identity", "operation_id": "resave-edge",
            "base_revision": base, "base_generation": 2, "name": "edge", "table": edge}),
    )
    .unwrap();
    let cat3 = Index::identity_catalog(&root, None).unwrap();
    let id3 = cat3["identity_id"].as_str().unwrap();
    assert_eq!(
        (&cat3["generation"], &cat3["revision"]),
        (&json!(3), &json!(base))
    );
    assert_ne!(id3, id2);

    // Old Accept fails; stale base_generation and stale identity_id fail separately.
    assert!(cmd(
        &root,
        json!({"mode": "accept", "operation_id": "paint-edge",
            "base_revision": base, "candidate_revision": draft.candidate_revision}),
    )
    .is_err());
    for bad in [
        trial("stale-gen", 2, id3, target.clone(), [30, 60, 90]),
        trial("stale-id", 3, id2, target.clone(), [30, 60, 90]),
    ] {
        assert!(cmd(&root, bad).is_err());
    }

    // Current generation stays queryable with exact appearance, without advancing history.
    let named = NamedTarget {
        name: "edge".into(),
        group: "edge".into(),
    };
    let focused = Index::identity_catalog(&root, Some(&named)).unwrap();
    assert_eq!(
        (&focused["generation"], &focused["identity_id"]),
        (&json!(3), &json!(id3))
    );
    assert_eq!(focused["appearance"]["pixel_rgb"], json!([16, 32, 48]));
    assert_eq!(focused["appearance"]["surface_rgb"], json!([16, 32, 48]));
    assert_eq!(state(&root, None)["generation"], 3);

    // Reject no-op paint (all sides match) and missing binding name or group.
    assert!(cmd(&root, trial("noop", 3, id3, target.clone(), [16, 32, 48])).is_err());
    for (op, name, group) in [
        ("no-name", "missing", "edge"),
        ("no-group", "edge", "missing"),
    ] {
        assert!(cmd(
            &root,
            trial(
                op,
                3,
                id3,
                json!({"name": name, "group": group}),
                [30, 60, 90]
            )
        )
        .is_err());
        assert!(Index::identity_catalog(
            &root,
            Some(&NamedTarget {
                name: name.into(),
                group: group.into()
            }),
        )
        .is_err());
    }

    // Reject unknown or injected JSON fields during deserialization.
    let mut injected = trial("bad-top", 3, id3, target, [30, 60, 90]);
    injected["changes"] = json!([]);
    for malformed in [
        injected,
        trial(
            "bad-tgt",
            3,
            id3,
            json!({"name": "edge", "group": "edge", "extra": 1}),
            [30, 60, 90],
        ),
        json!({"mode": "identity_trial", "operation_id": "bad-edit", "base_revision": base,
            "base_generation": 3, "identity_id": id3,
            "target": {"name": "edge", "group": "edge"},
            "edit": {"kind": "paint", "rgb": [30, 60, 90], "extra": 1}}),
    ] {
        assert!(serde_json::from_value::<Command>(malformed).is_err());
    }
}
