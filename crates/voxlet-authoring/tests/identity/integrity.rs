use super::{live_doc, point, table};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
use voxlet_authoring::{
    guard::Policy,
    repository::{Command, Index, State},
};
use voxlet_compiler::{
    entity::{Document, REST},
    media::storage::ScratchDir,
    pipelines::sprite::parts::PngTile,
};

fn doc_with_gap() -> Document {
    let mut raw = json!(live_doc());
    let tile = PngTile::from_rgba(3, 1, &[1, 2, 3, 128, 0, 0, 0, 0, 1, 2, 3, 255], [3, 2]).unwrap();
    raw["representations"]["front"]["live"]["tiles"]["start"] = json!(tile);
    serde_json::from_value(raw).unwrap()
}

fn setup(name: &str, doc: &Document) -> (ScratchDir, PathBuf, String) {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join(name);
    let rev = doc.revision().unwrap();
    Index::create(&root, doc, Policy::default()).unwrap();
    (scratch, root, rev)
}

fn grp(id: &str, cell: [u16; 2], pt: &str) -> Value {
    json!({"id": id, "cells": [cell], "particles": [point(pt)]})
}

fn groups_table(doc: &Document, action: Option<&str>, groups: &[Value]) -> Value {
    let mut t = table(doc);
    if let Some(a) = action {
        t["action"] = json!(a);
    }
    t["links"] = json!({"kind": "groups", "groups": groups});
    t
}

fn set(mut v: Value, key: &str, val: Value) -> Value {
    v[key] = val;
    v
}

fn save_cmd(op: &str, rev: &str, base_gen: usize, name: &str, table: &Value) -> Command {
    serde_json::from_value(json!({"mode": "save_identity", "operation_id": op,
        "base_revision": rev, "base_generation": base_gen, "name": name, "table": table}))
    .unwrap()
}

fn restore_cmd(op: &str, rev: &str, base_gen: usize, generation: usize) -> Command {
    serde_json::from_value(json!({"mode": "restore_history", "operation_id": op,
        "base_revision": rev, "base_generation": base_gen, "generation": generation, "revision": rev})).unwrap()
}

fn history_len(root: &Path) -> usize {
    Index::open(root).unwrap().repository.history.len()
}

#[test]
fn save_identity_retry_generation_and_validation_guards() {
    let doc = doc_with_gap();
    let (_scratch, root, rev) = setup("integrity", &doc);

    // Initial project has no bindings; generation bounds are 1-based.
    for query in [None, Some(1)] {
        let out = Index::identity_bindings(&root, query).unwrap();
        assert_eq!(
            (&out["entity_id"], &out["revision"], &out["generation"]),
            (&json!(doc.entity_id), &json!(rev), &json!(1))
        );
        assert!(out["identity_id"].is_null() && out["bindings"].is_null());
    }
    assert!(
        Index::identity_bindings(&root, Some(0)).is_err()
            && Index::identity_bindings(&root, Some(2)).is_err()
    );

    let ink = groups_table(&doc, None, &[grp("g0", [0, 0], "p0_0")]);
    let first = save_cmd("save-ink", &rev, 1, "ink", &ink);
    let saved = Index::apply(&root, &first).unwrap();
    assert_eq!(
        (saved.candidate_revision.as_str(), history_len(&root)),
        (rev.as_str(), 2)
    );
    // Idempotent retry keeps the entry; stale base_generation fails even with same revision.
    assert_eq!(json!(Index::apply(&root, &first).unwrap()), json!(saved));
    assert!(Index::apply(&root, &save_cmd("stale-gen", &rev, 1, "ink", &ink)).is_err());
    assert_eq!(history_len(&root), 2);

    let g2 = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &g2["generation"],
            &g2["bindings"]["tables"]["ink"],
            &g2["bindings"]["pending"]
        ),
        (&json!(2), &ink, &json!({}))
    );
    assert!(Index::identity_bindings(&root, Some(1)).unwrap()["bindings"].is_null());

    // Reject malformed names/tables, grid links, missing/invalid addresses and duplicates.
    assert!(serde_json::from_value::<Command>(json!({"mode": "save_identity", "operation_id": "bad-json",
        "base_revision": rev, "base_generation": 2, "name": "ink", "table": set(ink.clone(), "extra", json!(true))})).is_err());
    let invalid = [
        ("", ink.clone()),
        ("   ", ink.clone()),
        ("bad_entity", set(ink.clone(), "entity_id", json!("other"))),
        (
            "bad_rev",
            set(ink.clone(), "revision", json!("0000000000000000")),
        ),
        ("grid", table(&doc)),
        ("empty", groups_table(&doc, None, &[])),
        (
            "missing_second",
            groups_table(
                &doc,
                None,
                &[grp("a", [0, 0], "p0_0"), grp("b", [2, 0], "missing")],
            ),
        ),
        (
            "transparent",
            groups_table(&doc, None, &[grp("a", [1, 0], "p0_0")]),
        ),
        ("oob", groups_table(&doc, None, &[grp("a", [3, 0], "p0_0")])),
        (
            "dup_cell",
            groups_table(
                &doc,
                None,
                &[grp("a", [0, 0], "p0_0"), grp("b", [0, 0], "p1_0")],
            ),
        ),
        (
            "dup_particle",
            groups_table(
                &doc,
                None,
                &[grp("a", [0, 0], "p0_0"), grp("b", [2, 0], "p0_0")],
            ),
        ),
        (
            "dup_id",
            groups_table(
                &doc,
                None,
                &[grp("a", [0, 0], "p0_0"), grp("a", [2, 0], "p1_0")],
            ),
        ),
    ];
    for (i, (name, bad)) in invalid.iter().enumerate() {
        assert!(
            Index::apply(&root, &save_cmd(&format!("reject-{i}"), &rev, 2, name, bad)).is_err(),
            "expected error for {name}"
        );
    }
    assert_eq!(history_len(&root), 2);

    // Multiple keys persist across successful upserts.
    let detail = groups_table(&doc, Some("pulse"), &[grp("d0", [2, 0], "p1_0")]);
    let ink_v2 = groups_table(&doc, None, &[grp("g0", [0, 0], "p0_1")]);
    Index::apply(&root, &save_cmd("save-detail", &rev, 2, "detail", &detail)).unwrap();
    Index::apply(&root, &save_cmd("upsert-ink", &rev, 3, "ink", &ink_v2)).unwrap();
    let active = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &active["generation"],
            &active["bindings"]["tables"]["ink"],
            &active["bindings"]["tables"]["detail"]
        ),
        (&json!(4), &ink_v2, &detail)
    );
}

#[test]
fn corrupted_or_missing_identity_record_blocks_query_and_restore_until_repaired() {
    let doc = live_doc();
    let (_scratch, root, rev) = setup("record-integrity", &doc);
    let ink = groups_table(&doc, None, &[grp("g0", [0, 0], "p0_0")]);
    let detail = groups_table(&doc, None, &[grp("d0", [1, 0], "p1_0")]);
    Index::apply(&root, &save_cmd("save-ink", &rev, 1, "ink", &ink)).unwrap();
    Index::apply(&root, &save_cmd("save-detail", &rev, 2, "detail", &detail)).unwrap();
    assert!(Index::apply(&root, &restore_cmd("r-zero", &rev, 3, 0)).is_err());
    assert!(Index::apply(&root, &restore_cmd("r-oob", &rev, 3, 4)).is_err());

    let g2 = Index::identity_bindings(&root, Some(2)).unwrap();
    let snap: Value = serde_json::from_slice(
        &fs::read(
            root.join("records")
                .join(format!("{}.json", g2["snapshot_id"].as_str().unwrap())),
        )
        .unwrap(),
    )
    .unwrap();
    let record_id = snap["identity_record"].as_str().unwrap();
    assert_ne!(record_id, g2["identity_id"].as_str().unwrap());
    let record_path = root.join("records").join(format!("{record_id}.json"));
    let original = fs::read(&record_path).unwrap();

    // Corrupted and missing linked records error without advancing history.
    fs::write(&record_path, b"corrupted").unwrap();
    assert!(
        Index::identity_bindings(&root, Some(2)).is_err()
            && Index::apply(&root, &restore_cmd("r-corrupt", &rev, 3, 2)).is_err()
    );
    assert_eq!(history_len(&root), 3);
    fs::remove_file(&record_path).unwrap();
    assert!(
        Index::identity_bindings(&root, Some(2)).is_err()
            && Index::apply(&root, &restore_cmd("r-missing", &rev, 3, 2)).is_err()
    );
    assert_eq!(history_len(&root), 3);

    // Repairing original bytes lets query and restore succeed.
    fs::write(&record_path, &original).unwrap();
    assert_eq!(Index::identity_bindings(&root, Some(2)).unwrap(), g2);
    Index::apply(&root, &restore_cmd("r-ok", &rev, 3, 2)).unwrap();
    assert_eq!(history_len(&root), 4);
    let active = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &active["generation"],
            &active["identity_id"],
            &active["bindings"]
        ),
        (&json!(4), &g2["identity_id"], &g2["bindings"])
    );
    assert!(Index::identity_bindings(&root, Some(5)).is_err());
}

#[test]
fn identity_trial_loop_seam_reports_only_peer_beat_when_surface_is_unchanged() {
    let doc = doc_with_gap();
    let action = &doc.actions["pulse"];
    assert_eq!(action.sampled_beat(0), action.sampled_beat(2));
    assert_ne!(action.sampled_beat(0), action.sampled_beat(1));

    let (_scratch, root, rev) = setup("identity-seam", &doc);
    let base = groups_table(&doc, Some("pulse"), &[grp("g0", [0, 0], "p0_0")]);
    for (base_gen, name, beat) in [(1, "b0", 0), (2, "b1", 1), (3, "b2", 2)] {
        let tbl = set(base.clone(), "beat", json!(beat));
        let cmd = save_cmd(&format!("save-{name}"), &rev, base_gen, name, &tbl);
        Index::apply(&root, &cmd).unwrap();
    }

    // p0_0 already has [16, 32, 48], so only the source pixel changes on loop seam beats 0 and 2.
    let catalog = Index::identity_catalog(&root, None).unwrap();
    let trial: Command = serde_json::from_value(json!({
        "mode": "identity_trial",
        "operation_id": "paint-b0",
        "base_revision": catalog["revision"],
        "base_generation": catalog["generation"],
        "identity_id": catalog["identity_id"],
        "target": {"name": "b0", "group": "g0"},
        "edit": {"kind": "paint", "rgb": [16, 32, 48]},
    }))
    .unwrap();
    Index::apply(&root, &trial).unwrap();

    let summary = Index::open(&root)
        .unwrap()
        .trial_summary(&root, "paint-b0")
        .unwrap()
        .identity_summary
        .unwrap();
    assert_eq!(
        (
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"]
        ),
        (&json!(1), &json!(0), &json!("unchanged"))
    );
    assert_eq!(
        summary["also_affected"],
        json!([{"name": "b2", "group": "g0"}])
    );
}

#[test]
fn identity_partition_deform_reopen_accept_and_restore_history() {
    let mut raw = json!(doc_with_gap());
    raw["parts"]["face"]["locked"] = json!([]);
    raw["representations"]["front"]["live"]["layers"][0]["sampling"] = json!("nearest");
    let doc: Document = serde_json::from_value(raw).unwrap();
    let (_scratch, root, rev) = setup("partition-deform", &doc);
    let run = |v: Value| Index::apply(&root, &serde_json::from_value::<Command>(v).unwrap());

    // Save one group covering both occupied cells and both named points.
    let both = json!({"id": "both", "cells": [[0, 0], [2, 0]], "particles": [point("p0_0"), point("p1_0")]});
    let ink = groups_table(&doc, None, &[both]);
    Index::apply(&root, &save_cmd("save-ink", &rev, 1, "ink", &ink)).unwrap();
    let orig = Index::identity_bindings(&root, None).unwrap();
    let orig_id = orig["identity_id"].as_str().unwrap().to_string();
    assert_eq!(
        (&orig["generation"], &orig["revision"]),
        (&json!(2), &json!(rev))
    );

    // Partition explicitly into two children; reject stale generation and keep retry idempotent.
    let children = json!([grp("left", [0, 0], "p0_0"), grp("right", [2, 0], "p1_0")]);
    let partition_cmd = |op: &str, base_gen: usize, id: &str| {
        json!({
            "mode": "identity_partition", "operation_id": op,
            "base_revision": rev, "base_generation": base_gen, "identity_id": id,
            "target": {"name": "ink", "group": "both"}, "groups": children,
        })
    };
    assert!(run(partition_cmd("stale-before", 1, &orig_id)).is_err());
    assert_eq!(history_len(&root), 2);

    let split_cmd = partition_cmd("split-ink", 2, &orig_id);
    let split_entry = run(split_cmd.clone()).unwrap();
    assert_eq!(
        (
            split_entry.state,
            split_entry.candidate_revision.as_str(),
            history_len(&root)
        ),
        (State::Accepted, rev.as_str(), 3)
    );
    assert_eq!(json!(run(split_cmd).unwrap()), json!(split_entry));
    assert_eq!(history_len(&root), 3);

    let split = Index::identity_bindings(&root, None).unwrap();
    let split_id = split["identity_id"].as_str().unwrap().to_string();
    assert_eq!(
        (&split["generation"], &split["revision"]),
        (&json!(3), &json!(rev))
    );
    assert_ne!(split_id, orig_id);
    assert_eq!(
        split["bindings"]["tables"]["ink"]["links"]["groups"],
        children
    );
    assert!(run(partition_cmd("stale-after", 2, &split_id)).is_err());
    assert_eq!(history_len(&root), 3);

    // Stage two same-generation deform trials on "right"; confirming the first supersedes the second.
    let deform_cmd = |op: &str| {
        json!({
            "mode": "identity_trial", "operation_id": op,
            "base_revision": rev, "base_generation": 3, "identity_id": split_id,
            "target": {"name": "ink", "group": "right"},
            "edit": {"kind": "deform", "drawing": {"delta": [-1, 0]}, "surface": {"delta": [0.0, -1.0, 0.0]}},
        })
    };
    let accept_cmd = |op: &str, cand: &str| json!({"mode": "accept", "operation_id": op, "base_revision": rev, "candidate_revision": cand});
    let draft = run(deform_cmd("deform-right")).unwrap();
    assert_eq!((draft.state, history_len(&root)), (State::Draft, 3));
    assert!(draft.eligible && draft.candidate_revision != rev);
    let other = run(deform_cmd("deform-right-2")).unwrap();
    assert_eq!((other.state, history_len(&root)), (State::Draft, 3));

    let summary = Index::open(&root)
        .unwrap()
        .trial_summary(&root, "deform-right")
        .unwrap()
        .identity_summary
        .unwrap();
    assert_eq!(
        (
            &summary["edit"]["kind"],
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"]
        ),
        (
            &json!("deform"),
            &json!(1),
            &json!(1),
            &json!("shared"),
            &json!([])
        )
    );

    // Reopen and accept the first from disk so persistent FormTrace replay migrates bindings.
    let accepted = run(accept_cmd("deform-right", &draft.candidate_revision)).unwrap();
    let moved_rev = accepted.candidate_revision.clone();
    assert_eq!((accepted.state, history_len(&root)), (State::Accepted, 4));
    assert_eq!(moved_rev, draft.candidate_revision);
    assert!(run(accept_cmd("deform-right-2", &other.candidate_revision)).is_err());
    assert_eq!(history_len(&root), 4);

    let moved = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &moved["generation"],
            &moved["revision"],
            &moved["bindings"]["pending"]
        ),
        (&json!(4), &json!(moved_rev), &json!({}))
    );
    assert_ne!(moved["identity_id"], split["identity_id"]);
    assert_eq!(moved["bindings"]["tables"]["ink"]["revision"], moved_rev);
    assert_eq!(
        moved["bindings"]["tables"]["ink"]["links"]["groups"],
        json!([grp("left", [0, 0], "p0_0"), grp("right", [1, 0], "p1_0")])
    );

    let moved_doc = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    assert_eq!(
        moved_doc
            .source_cells("front", "face", REST, 0, &[[0, 0], [1, 0]])
            .unwrap()
            .1,
        [[1, 2, 3, 128], [1, 2, 3, 255]]
    );
    let moved_raw = json!(moved_doc);
    let pts = &moved_raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]
        ["points"];
    for (id, pos) in [("p1_0", [1.0f32, -1.0, 0.0]), ("p0_0", [0.0, 0.0, 0.0])] {
        assert_eq!(
            serde_json::from_value::<[f32; 3]>(pts[id]["pos"].clone()).unwrap(),
            pos
        );
    }

    // Restore to the split generation (3), then back to the original saved generation (2).
    let assert_restored = |expected_gen: usize, expected: &Value| {
        let b = Index::identity_bindings(&root, None).unwrap();
        assert_eq!(
            (
                &b["generation"],
                &b["revision"],
                &b["snapshot_id"],
                &b["identity_id"],
                &b["bindings"]
            ),
            (
                &json!(expected_gen),
                &expected["revision"],
                &expected["snapshot_id"],
                &expected["identity_id"],
                &expected["bindings"]
            )
        );
        let c = Index::identity_catalog(&root, None).unwrap();
        assert_eq!(
            (&c["generation"], &c["revision"], &c["identity_id"]),
            (
                &json!(expected_gen),
                &expected["revision"],
                &expected["identity_id"]
            )
        );
    };
    run(json!({
        "mode": "restore_history", "operation_id": "restore-split",
        "base_revision": moved_rev, "base_generation": 4, "generation": 3, "revision": rev,
    }))
    .unwrap();
    assert_restored(5, &split);

    Index::apply(&root, &restore_cmd("restore-orig", &rev, 5, 2)).unwrap();
    assert_restored(6, &orig);
}
