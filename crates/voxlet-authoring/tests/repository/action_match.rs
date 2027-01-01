use super::{cmd, flag_with_identity, fs, json, Index, Policy, ScratchDir, State};
use std::collections::BTreeSet;
use voxlet_authoring::identity::{ActionDestination, ActionMatch, NamedTarget};

#[test]
fn action_match_query_link_idempotency_and_history_restore() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.path();
    let (doc, mut wind0) = flag_with_identity();
    let base = doc.revision().unwrap();
    Index::create(root, &doc, Policy::default()).unwrap();

    // Save the confirmed __rest seed binding at generation 2.
    let save_seed = cmd(
        &base,
        "bind-seed",
        json!({"mode": "save_identity", "base_generation": 1, "name": "seed", "table": &wind0}),
    );
    Index::apply(root, &save_seed).unwrap();
    let before = Index::identity_bindings(root, None).unwrap();
    assert_eq!(
        (&before["generation"], &before["revision"]),
        (&json!(2), &json!(base))
    );
    let identity_id = before["identity_id"].as_str().unwrap().to_owned();

    let matching = ActionMatch {
        identity_id: identity_id.clone(),
        target: NamedTarget {
            name: "seed".into(),
            group: "edge".into(),
        },
        destinations: vec![ActionDestination {
            name: "wind0".into(),
            action: "wind".into(),
            beat: 0,
        }],
    };
    let mut wrong_identity = matching.clone();
    wrong_identity.identity_id = "0000000000000000".into();

    let index_bytes = || fs::read(root.join("entity-build.json")).unwrap();
    let records = || -> BTreeSet<String> {
        fs::read_dir(root.join("records"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    };
    let history_len = || Index::open(root).unwrap().repository.history.len();
    let (index_before, records_before) = (index_bytes(), records());

    // Query pins revision and identity and must not write index or record files.
    assert!(Index::identity_match(root, "0000000000000000", &matching).is_err());
    assert!(Index::identity_match(root, &base, &wrong_identity).is_err());
    let report = Index::identity_match(root, &base, &matching).unwrap();
    let match_id = report["match_id"].as_str().unwrap().to_owned();
    assert!(!match_id.is_empty());
    assert_eq!(
        report,
        json!({
            "entity_id": doc.entity_id, "revision": base, "generation": 2, "identity_id": identity_id,
            "target": {"name": "seed", "group": "edge"}, "ready": true, "match_id": match_id,
            "matches": [{"name": "wind0", "action": "wind", "beat": 0, "group": "edge", "method": "shared_frame", "offset": [0, 0]}],
            "members": [{"name": "wind0", "group": "edge"}],
        })
    );
    assert_eq!(
        (&index_bytes(), &records(), history_len()),
        (&index_before, &records_before, 2)
    );

    let link_cmd = |id, base_gen: usize, target: &ActionMatch, token: &str| {
        cmd(
            &base,
            id,
            json!({"mode": "identity_link", "base_generation": base_gen, "matching": target, "match_id": token}),
        )
    };

    // Invalid match token, stale base_generation, or mismatched identity_id must not advance history.
    let rejects = [
        ("link-bad-token", 2, &matching, "0000000000000000"),
        ("link-bad-gen", 1, &matching, match_id.as_str()),
        ("link-bad-identity", 2, &wrong_identity, match_id.as_str()),
    ];
    for (id, base_gen, target, token) in rejects {
        assert!(Index::apply(root, &link_cmd(id, base_gen, target, token)).is_err());
    }
    let after_rejects = Index::open(root).unwrap();
    assert_eq!(after_rejects.repository.history.len(), 2);
    assert!(rejects
        .iter()
        .all(|(id, ..)| !after_rejects.repository.operations.contains_key(*id)));
    assert_eq!(
        (
            &index_bytes(),
            &records(),
            &Index::identity_bindings(root, None).unwrap()
        ),
        (&index_before, &records_before, &before),
    );

    // Successful identity_link writes one metadata-only generation on the same revision with no draft.
    let link = link_cmd("link-wind0", 2, &matching, &match_id);
    let (linked_entry, work) = Index::apply_with_work(root, &link).unwrap();
    assert!(work.is_none() && linked_entry.eligible && linked_entry.trial.is_none());
    assert_eq!(
        (
            &linked_entry.state,
            &linked_entry.base_revision,
            &linked_entry.candidate_revision,
            linked_entry.generation
        ),
        (&State::Accepted, &base, &base, 2),
    );
    let idx = Index::open(root).unwrap();
    assert_eq!(
        (
            idx.repository.history.len(),
            idx.current(root).unwrap().report.revision.as_str()
        ),
        (3, base.as_str())
    );
    assert!(idx.draft(root, "link-wind0").is_err());

    // Exact replay is idempotent; reusing operation_id with altered input fails.
    let (replayed, replay_work) = Index::apply_with_work(root, &link).unwrap();
    assert!(replay_work.is_none());
    assert_eq!(
        (
            &replayed.state,
            &replayed.candidate,
            &replayed.candidate_revision,
            replayed.generation
        ),
        (
            &State::Accepted,
            &linked_entry.candidate,
            &linked_entry.candidate_revision,
            linked_entry.generation
        ),
    );
    assert!(Index::apply(
        root,
        &link_cmd("link-wind0", 2, &matching, "0000000000000000")
    )
    .is_err());
    assert_eq!(history_len(), 3);

    // Active and historical identity_bindings preserve seed and expose the new wind0 table.
    let linked = Index::identity_bindings(root, None).unwrap();
    assert_eq!(
        (&linked["generation"], &linked["revision"]),
        (&json!(3), &json!(base))
    );
    assert_ne!(linked["identity_id"], before["identity_id"]);
    wind0["action"] = json!("wind");
    wind0["beat"] = json!(0);
    assert_eq!(
        linked["bindings"]["tables"],
        json!({"seed": before["bindings"]["tables"]["seed"], "wind0": wind0})
    );
    assert_eq!(linked["bindings"]["pending"], json!({}));
    assert_eq!(Index::identity_bindings(root, Some(2)).unwrap(), before);
    assert_eq!(Index::identity_bindings(root, Some(3)).unwrap(), linked);

    // Restoring generation 2 and then generation 3 recovers exact prior and linked bindings.
    for (id, base_gen, target_gen, expected) in [
        ("restore-prior", 3usize, 2usize, &before),
        ("restore-linked", 4, 3, &linked),
    ] {
        let restore = cmd(
            &base,
            id,
            json!({"mode": "restore_history", "base_generation": base_gen, "generation": target_gen, "revision": &base}),
        );
        assert_eq!(Index::apply(root, &restore).unwrap().state, State::Restored);
        assert_eq!(history_len(), base_gen + 1);
        let active = Index::identity_bindings(root, None).unwrap();
        assert_eq!(
            (
                &active["generation"],
                &active["revision"],
                &active["identity_id"],
                &active["snapshot_id"],
                &active["bindings"]
            ),
            (
                &json!(base_gen + 1),
                &json!(base),
                &expected["identity_id"],
                &expected["snapshot_id"],
                &expected["bindings"]
            ),
        );
    }
}
