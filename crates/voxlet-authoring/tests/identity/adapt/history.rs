use super::*;
use std::path::Path;
use voxlet_authoring::{
    guard::Policy,
    repository::{Command, Entry, Index, State},
};
use voxlet_compiler::{entity::REST, media::storage::ScratchDir};

fn history_len(root: &Path) -> usize {
    Index::open(root).unwrap().repository.history.len()
}

fn run_cmd(root: &Path, input: Value) -> Result<Entry, String> {
    Index::apply(root, &serde_json::from_value::<Command>(input).unwrap())
}

fn ink_points(doc: &Document) -> serde_json::Map<String, Value> {
    json!(doc)["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"]
        .as_object()
        .unwrap()
        .clone()
}

fn sorted_pair(arr: &Value) -> [String; 2] {
    let mut items: Vec<String> = serde_json::from_value(arr.clone()).unwrap();
    assert_eq!(items.len(), 2);
    items.sort();
    items.try_into().unwrap()
}

#[test]
fn identity_adapt_reopen_draft_accept_and_restore_history() {
    let doc: Document = serde_json::from_value(raw(json!({
        "e": pt(1.0, 0.0, 0.79),
        "w": pt(-1.0, 0.0, 0.79),
        "n": pt(0.0, 1.0, 0.79),
        "s": pt(0.0, -1.0, 0.79),
    })))
    .unwrap();
    let orig_cells = doc
        .source_cells("front", "face", REST, 0, &[[3, 1], [4, 1]])
        .unwrap()
        .1;

    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("adapt-history");
    let rev = doc.revision().unwrap();
    Index::create(&root, &doc, Policy::default()).unwrap();

    let rest = groups_table(&doc, None, &[("core", &[[3, 1]], &["e", "w", "n", "s"])]);
    run_cmd(
        &root,
        json!({
            "mode": "save_identity", "operation_id": "save-rest",
            "base_revision": rev, "base_generation": 1, "name": "rest", "table": rest,
        }),
    )
    .unwrap();
    let orig = Index::identity_bindings(&root, None).unwrap();
    let orig_id = orig["identity_id"].as_str().unwrap().to_string();
    assert_eq!(
        (&orig["generation"], &orig["revision"]),
        (&json!(2), &json!(rev))
    );

    // Stage a combined 2D drawing flow + 3D adapt gap-repair trial.
    let draft = run_cmd(
        &root,
        json!({
            "mode": "identity_trial", "operation_id": "adapt-core",
            "base_revision": rev, "base_generation": 2, "identity_id": orig_id,
            "target": {"name": "rest", "group": "core"},
            "edit": {
                "kind": "adapt",
                "drawing": {"delta": [1, 0], "radius": 3},
                "surface": {"radius": 4.0, "spacing": 1.0, "repair_gaps": true},
            },
        }),
    )
    .unwrap();
    assert_eq!((draft.state, history_len(&root)), (State::Draft, 2));
    assert!(draft.eligible && draft.candidate_revision != rev);

    // Reopen from disk and verify pending draft, summary counters, and untouched active state.
    let reopened = Index::open(&root).unwrap();
    assert_eq!(reopened.current(&root).unwrap().report.revision, rev);
    assert_eq!(
        reopened.repository.operations["adapt-core"].state,
        State::Draft
    );
    assert_eq!(
        reopened.draft(&root, "adapt-core").unwrap().report.revision,
        draft.candidate_revision
    );
    assert_eq!(Index::identity_bindings(&root, None).unwrap(), orig);

    let summary = reopened
        .trial_summary(&root, "adapt-core")
        .unwrap()
        .identity_summary
        .unwrap();
    assert_eq!(
        (
            &summary["edit"]["kind"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"],
        ),
        (&json!("adapt"), &json!(0), &json!("shared"), &json!([]))
    );
    let draw = &summary["adapt"]["drawing"];
    let draw_followers = draw["followers"].as_u64().unwrap();
    let resampled_cells = draw["resampled_cells"].as_u64().unwrap();
    let target_cells_after = draw["target_cells_after"].as_u64().unwrap();
    assert!(draw_followers >= 1 && resampled_cells >= 1 && target_cells_after >= 1);
    assert_eq!(
        summary["changed_cells"].as_u64().unwrap(),
        1 + draw_followers
    );
    let surf = &summary["adapt"]["surface"];
    assert!((1..=3).contains(&surf["passes"].as_u64().unwrap()));
    assert_eq!(
        (
            &surf["moved_points"],
            &surf["followers"],
            &surf["split_points"],
            &surf["merged_points"],
            &surf["repaired_gaps"],
            &surf["points_before"],
            &surf["points_after"],
            &surf["stable"],
        ),
        (
            &json!(0),
            &json!(0),
            &json!(0),
            &json!(0),
            &json!(1),
            &json!(4),
            &json!(5),
            &json!(true),
        )
    );

    // Recompute migration from the persisted draft and check witnesses + flattened ordinal > 0.
    let draft_req = serde_json::from_value(json!({
        "base_revision": rev,
        "candidate_revision": draft.candidate_revision,
        "scope": {"kind": "bindings", "table": rest},
    }))
    .unwrap();
    let mig = Index::identity_draft(&root, "adapt-core", &draft_req).unwrap()["evidence"]
        ["identity_migration"]
        .take();
    assert_eq!(
        (&mig["trial"]["eligible"], &mig["issues"]),
        (&json!(true), &json!([]))
    );
    assert_eq!(mig["next_table"]["revision"], draft.candidate_revision);

    let patch = &mig["patches"]["ink"];
    assert_eq!(
        (&patch["retained"], &patch["added"], &patch["removed"]),
        (&json!(4), &json!(1), &json!(0))
    );
    assert!(patch.get("collapses").is_none());
    let derivations = patch["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), 1);
    let derivation = &derivations[0];
    assert!(derivation["operation"].as_u64().unwrap() > 0);
    let child_id = derivation["child"].as_str().unwrap().to_string();
    assert!(!["e", "w", "n", "s"].contains(&child_id.as_str()));
    let parents = sorted_pair(&derivation["parents"]);
    let witnesses = sorted_pair(&derivation["witnesses"]);
    let ew = ["e".to_string(), "w".to_string()];
    let ns = ["n".to_string(), "s".to_string()];
    assert!(
        (parents == ew && witnesses == ns) || (parents == ns && witnesses == ew),
        "expected opposed parents and enclosing witnesses, got parents={parents:?} witnesses={witnesses:?}"
    );
    assert_eq!(
        derivation["inheritance"],
        json!({"kind": "inherited", "group": "core"})
    );

    let draft_group = &mig["next_table"]["links"]["groups"][0];
    assert_eq!(draft_group["id"], "core");
    let draft_particles = draft_group["particles"].as_array().unwrap();
    assert_eq!(draft_particles.len(), 5);
    for id in ["e", "w", "n", "s", child_id.as_str()] {
        assert!(draft_particles.contains(&point(id)));
    }
    let migrated_cells: Vec<[u16; 2]> =
        serde_json::from_value(draft_group["cells"].clone()).unwrap();
    assert_eq!(migrated_cells.len() as u64, target_cells_after);
    assert!(migrated_cells.contains(&[4, 1]));

    // Accept from disk and verify latest bindings (5 particles) and source geometry.
    let accepted = run_cmd(
        &root,
        json!({
            "mode": "accept", "operation_id": "adapt-core",
            "base_revision": rev, "candidate_revision": draft.candidate_revision,
        }),
    )
    .unwrap();
    let moved_rev = accepted.candidate_revision.clone();
    assert_eq!((accepted.state, history_len(&root)), (State::Accepted, 3));
    assert_eq!(moved_rev, draft.candidate_revision);
    assert!(Index::identity_draft(&root, "adapt-core", &draft_req).is_err());

    let moved = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &moved["generation"],
            &moved["revision"],
            &moved["bindings"]["pending"],
        ),
        (&json!(3), &json!(moved_rev), &json!({}))
    );
    assert_ne!(moved["identity_id"], orig["identity_id"]);
    assert_eq!(moved["bindings"]["tables"]["rest"], mig["next_table"]);
    assert_eq!(
        moved["bindings"]["tables"]["rest"]["links"]["groups"][0]["particles"]
            .as_array()
            .unwrap()
            .len(),
        5
    );

    let moved_doc = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    let moved_rgba = moved_doc
        .source_cells("front", "face", REST, 0, &migrated_cells)
        .unwrap()
        .1;
    assert!(moved_rgba.iter().all(|c| *c == orig_cells[0]));

    let moved_pts = ink_points(&moved_doc);
    assert_eq!(moved_pts.len(), 5);
    let child_pos: [f32; 3] = serde_json::from_value(moved_pts[&child_id]["pos"].clone()).unwrap();
    assert!(child_pos.iter().all(|v| v.abs() < 1e-5));

    // Restore back to generation 2 and verify exact original revision, bindings, and geometry.
    run_cmd(
        &root,
        json!({
            "mode": "restore_history", "operation_id": "restore-orig",
            "base_revision": moved_rev, "base_generation": 3, "generation": 2, "revision": rev,
        }),
    )
    .unwrap();
    assert_eq!(history_len(&root), 4);

    let restored = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &restored["generation"],
            &restored["revision"],
            &restored["snapshot_id"],
            &restored["identity_id"],
            &restored["bindings"],
        ),
        (
            &json!(4),
            &orig["revision"],
            &orig["snapshot_id"],
            &orig["identity_id"],
            &orig["bindings"],
        )
    );
    let catalog = Index::identity_catalog(&root, None).unwrap();
    assert_eq!(
        (
            &catalog["generation"],
            &catalog["revision"],
            &catalog["identity_id"],
        ),
        (&json!(4), &orig["revision"], &orig["identity_id"])
    );

    let restored_doc = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    assert_eq!(restored_doc.revision().unwrap(), rev);
    assert_eq!(
        restored_doc
            .source_cells("front", "face", REST, 0, &[[3, 1], [4, 1]])
            .unwrap()
            .1,
        orig_cells
    );
    let restored_pts = ink_points(&restored_doc);
    assert_eq!(restored_pts.len(), 4);
    assert!(!restored_pts.contains_key(&child_id));
}

#[test]
fn identity_adapt_same_group_collapse_accept_and_restore_history() {
    // Collinear close pair (a, b) at distance 0.2 < 0.55*spacing with shared neighbor c.
    let doc: Document = serde_json::from_value(raw(json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(0.2, 0.0, 0.79),
        "c": pt(1.0, 0.0, 0.79),
    })))
    .unwrap();
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("adapt-collapse-history");
    let rev = doc.revision().unwrap();
    Index::create(&root, &doc, Policy::default()).unwrap();

    let rest = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b", "c"])]);
    run_cmd(
        &root,
        json!({
            "mode": "save_identity", "operation_id": "save-rest",
            "base_revision": rev, "base_generation": 1, "name": "rest", "table": rest,
        }),
    )
    .unwrap();
    let orig = Index::identity_bindings(&root, None).unwrap();
    let orig_id = orig["identity_id"].as_str().unwrap().to_string();

    let draft = run_cmd(
        &root,
        json!({
            "mode": "identity_trial", "operation_id": "collapse-core",
            "base_revision": rev, "base_generation": 2, "identity_id": orig_id,
            "target": {"name": "rest", "group": "core"},
            "edit": {"kind": "adapt", "surface": {"radius": 4.0, "spacing": 1.0}},
        }),
    )
    .unwrap();
    assert_eq!((draft.state, history_len(&root)), (State::Draft, 2));
    assert!(draft.eligible && draft.candidate_revision != rev);

    let reopened = Index::open(&root).unwrap();
    let summary = reopened
        .trial_summary(&root, "collapse-core")
        .unwrap()
        .identity_summary
        .unwrap();
    assert_eq!(
        (
            &summary["edit"]["kind"],
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"],
        ),
        (
            &json!("adapt"),
            &json!(0),
            &json!(1),
            &json!("shared"),
            &json!([]),
        )
    );
    assert!(summary["adapt"].get("drawing").is_none());
    let surf = &summary["adapt"]["surface"];
    assert!((1..=3).contains(&surf["passes"].as_u64().unwrap()));
    assert_eq!(
        (
            &surf["moved_points"],
            &surf["followers"],
            &surf["split_points"],
            &surf["merged_points"],
            &surf["repaired_gaps"],
            &surf["points_before"],
            &surf["points_after"],
            &surf["stable"],
        ),
        (
            &json!(0),
            &json!(0),
            &json!(0),
            &json!(1),
            &json!(0),
            &json!(3),
            &json!(2),
            &json!(true),
        )
    );

    let draft_req = serde_json::from_value(json!({
        "base_revision": rev,
        "candidate_revision": draft.candidate_revision,
        "scope": {"kind": "bindings", "table": rest},
    }))
    .unwrap();
    let mig = Index::identity_draft(&root, "collapse-core", &draft_req).unwrap()["evidence"]
        ["identity_migration"]
        .take();
    assert_eq!(
        (&mig["trial"]["eligible"], &mig["issues"]),
        (&json!(true), &json!([]))
    );
    let patch = &mig["patches"]["ink"];
    assert_eq!(
        (&patch["retained"], &patch["added"], &patch["removed"]),
        (&json!(2), &json!(0), &json!(1))
    );
    let collapses = patch["collapses"].as_array().unwrap();
    assert_eq!(collapses.len(), 1);
    assert_eq!(collapses[0]["operation"], json!(0));
    assert_eq!(
        (&collapses[0]["kept"], &collapses[0]["removed"]),
        (&json!("a"), &json!("b"))
    );

    let next_particles = mig["next_table"]["links"]["groups"][0]["particles"]
        .as_array()
        .unwrap();
    assert_eq!(next_particles.len(), 2);
    assert!(next_particles.contains(&point("a")) && next_particles.contains(&point("c")));
    assert!(!next_particles.contains(&point("b")));

    let accepted = run_cmd(
        &root,
        json!({
            "mode": "accept", "operation_id": "collapse-core",
            "base_revision": rev, "candidate_revision": draft.candidate_revision,
        }),
    )
    .unwrap();
    let collapsed_rev = accepted.candidate_revision.clone();
    assert_eq!((accepted.state, history_len(&root)), (State::Accepted, 3));
    assert!(Index::identity_draft(&root, "collapse-core", &draft_req).is_err());

    let collapsed = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &collapsed["generation"],
            &collapsed["revision"],
            &collapsed["bindings"]["pending"],
        ),
        (&json!(3), &json!(collapsed_rev), &json!({}))
    );
    assert_eq!(collapsed["bindings"]["tables"]["rest"], mig["next_table"]);

    let collapsed_doc = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    let collapsed_pts = ink_points(&collapsed_doc);
    assert_eq!(collapsed_pts.len(), 2);
    assert!(collapsed_pts.contains_key("a") && collapsed_pts.contains_key("c"));
    assert!(!collapsed_pts.contains_key("b"));

    run_cmd(
        &root,
        json!({
            "mode": "restore_history", "operation_id": "restore-orig",
            "base_revision": collapsed_rev, "base_generation": 3, "generation": 2, "revision": rev,
        }),
    )
    .unwrap();
    assert_eq!(history_len(&root), 4);

    let restored = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &restored["generation"],
            &restored["revision"],
            &restored["snapshot_id"],
            &restored["identity_id"],
            &restored["bindings"],
        ),
        (
            &json!(4),
            &orig["revision"],
            &orig["snapshot_id"],
            &orig["identity_id"],
            &orig["bindings"],
        )
    );
    let restored_doc = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    assert_eq!(restored_doc.revision().unwrap(), rev);
    assert_eq!(ink_points(&restored_doc).len(), 3);
}
