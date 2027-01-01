use super::{groups_table, json, point, pt, raw, Document, Value};
use std::path::Path;
use voxlet_authoring::{
    guard::Policy,
    repository::{Command, Index, State, WorldEdit},
    scene::{Cast, Scene},
};
use voxlet_compiler::media::storage::ScratchDir;

#[test]
fn identity_coordinate_reopen_accept_and_restore_history() {
    let doc: Document = serde_json::from_value(raw(json!({
        "l": pt(0.0, 0.0, 0.79),
        "r": pt(1.0, 0.0, 0.79),
    })))
    .unwrap();
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("coord-history");
    let rev = doc.revision().unwrap();
    Index::create(&root, &doc, Policy::default()).unwrap();

    let run = |v: Value| Index::apply(&root, &serde_json::from_value::<Command>(v).unwrap());
    let history_len = || Index::open(&root).unwrap().repository.history.len();
    let ink_pos = |d: &Document, id: &str| -> [f32; 3] {
        serde_json::from_value(
            json!(d)["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]
                ["points"][id]["pos"]
                .clone(),
        )
        .unwrap()
    };

    let rest = groups_table(
        &doc,
        None,
        &[("left", &[[2, 1]], &["l"]), ("right", &[[5, 1]], &["r"])],
    );
    run(json!({
        "mode": "save_identity", "operation_id": "save-rest",
        "base_revision": rev, "base_generation": 1, "name": "rest", "table": rest,
    }))
    .unwrap();
    let orig = Index::identity_bindings(&root, None).unwrap();
    let orig_id = orig["identity_id"].as_str().unwrap().to_string();
    assert_eq!(
        (&orig["generation"], &orig["revision"]),
        (&json!(2), &json!(rev))
    );

    // Stage a pure rigid surface coordinate translation across both groups with zero strain.
    let member = json!({"name": "rest", "group": "right"});
    let draft = run(json!({
        "mode": "identity_trial", "operation_id": "coord-lr",
        "base_revision": rev, "base_generation": 2, "identity_id": orig_id,
        "target": {"name": "rest", "group": "left"},
        "edit": {
            "kind": "coordinate",
            "members": [&member],
            "surface": {"delta": [0.0, 0.1, 0.0], "radius": 4.0, "spacing": 100.0, "max_strain": 0.0},
        },
    }))
    .unwrap();
    assert_eq!((draft.state, history_len()), (State::Draft, 2));
    assert!(draft.eligible && draft.candidate_revision != rev);

    // Reopen from disk and verify pending draft, persisted summary, and untouched active state.
    let reopened = Index::open(&root).unwrap();
    assert_eq!(reopened.current(&root).unwrap().report.revision, rev);
    assert_eq!(
        reopened.repository.operations["coord-lr"].state,
        State::Draft
    );
    assert_eq!(
        reopened.draft(&root, "coord-lr").unwrap().report.revision,
        draft.candidate_revision
    );
    assert_eq!(Index::identity_bindings(&root, None).unwrap(), orig);

    let summary = reopened
        .trial_summary(&root, "coord-lr")
        .unwrap()
        .identity_summary
        .unwrap();
    assert_eq!(
        (
            &summary["target"],
            &summary["edit"]["kind"],
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"],
        ),
        (
            &json!({"name": "rest", "group": "left"}),
            &json!("coordinate"),
            &json!(0),
            &json!(2),
            &json!("shared"),
            &json!([&member]),
        )
    );
    let coord = &summary["coordinate"];
    assert_eq!(coord["members"], json!([&member]));
    assert!(coord.get("drawing").is_none());
    let surf = &coord["surface"];
    assert_eq!(
        (
            &surf["followers"],
            &surf["added_points"],
            &surf["skipped_material_edges"],
            &surf["checked_links"]
        ),
        (&json!(0), &json!(0), &json!(0), &json!(1))
    );
    assert!((0.0..1e-5).contains(&surf["max_observed_strain"].as_f64().unwrap()));

    // Accept from disk and verify separate groups stay unmerged while both points moved.
    let accepted = run(json!({
        "mode": "accept", "operation_id": "coord-lr",
        "base_revision": rev, "candidate_revision": draft.candidate_revision,
    }))
    .unwrap();
    let moved_rev = accepted.candidate_revision;
    assert_eq!((accepted.state, history_len()), (State::Accepted, 3));
    assert_eq!(moved_rev, draft.candidate_revision);

    let moved = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &moved["generation"],
            &moved["revision"],
            &moved["bindings"]["pending"]
        ),
        (&json!(3), &json!(moved_rev), &json!({}))
    );
    assert_ne!(moved["identity_id"], orig["identity_id"]);
    assert_eq!(
        moved["bindings"]["tables"]["rest"]["links"]["groups"],
        json!([
            {"id": "left", "cells": [[2, 1]], "particles": [point("l")]},
            {"id": "right", "cells": [[5, 1]], "particles": [point("r")]},
        ])
    );

    let moved_doc = Index::open(&root)
        .unwrap()
        .current(&root)
        .unwrap()
        .source(&root)
        .unwrap();
    let (l_pos, r_pos) = (ink_pos(&moved_doc, "l"), ink_pos(&moved_doc, "r"));
    assert!(l_pos[0].abs() < 1e-5 && (l_pos[1] - 0.1).abs() < 1e-5 && l_pos[2].abs() < 1e-5);
    assert!(
        (r_pos[0] - 1.0).abs() < 1e-5 && (r_pos[1] - 0.1).abs() < 1e-5 && r_pos[2].abs() < 1e-5
    );

    // Restore back to generation 2 and verify exact original snapshot, bindings, and geometry.
    run(json!({
        "mode": "restore_history", "operation_id": "restore-orig",
        "base_revision": moved_rev, "base_generation": 3, "generation": 2, "revision": rev,
    }))
    .unwrap();
    assert_eq!(history_len(), 4);

    let restored = Index::identity_bindings(&root, None).unwrap();
    assert_eq!(
        (
            &restored["generation"],
            &restored["revision"],
            &restored["snapshot_id"],
            &restored["identity_id"],
            &restored["bindings"]
        ),
        (
            &json!(4),
            &orig["revision"],
            &orig["snapshot_id"],
            &orig["identity_id"],
            &orig["bindings"]
        )
    );
    let catalog = Index::identity_catalog(&root, None).unwrap();
    assert_eq!(
        (
            &catalog["generation"],
            &catalog["revision"],
            &catalog["identity_id"]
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
    assert_eq!(ink_pos(&restored_doc, "l"), [0.0, 0.0, 0.0]);
    assert_eq!(ink_pos(&restored_doc, "r"), [1.0, 0.0, 0.0]);
}

fn world_edit(lib: &Path, request: &Value) -> Value {
    serde_json::from_value::<WorldEdit>(request.clone())
        .unwrap()
        .apply(lib)
        .unwrap()
}

#[test]
fn world_actor_coordinate_migrates_drawing_cells_across_slots_without_pending() {
    let doc: Document = serde_json::from_value(raw(json!({
        "l": pt(0.0, 0.0, 0.7),
        "m": pt(1.0, 0.0, 0.7),
        "r": pt(2.0, 0.0, 0.7),
        "p": pt(3.0, 0.0, 0.7),
    })))
    .unwrap();
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = scratch.path();
    let parent = lib.join("tile");
    let rev = doc.revision().unwrap();
    Index::create(&parent, &doc, Policy::default()).unwrap();

    let run = |v: Value| Index::apply(&parent, &serde_json::from_value::<Command>(v).unwrap());
    let primary = groups_table(
        &doc,
        None,
        &[("left", &[[2, 1]], &["l"]), ("pin", &[[7, 1]], &["p"])],
    );
    let second = groups_table(&doc, None, &[("right", &[[4, 1]], &["r"])]);
    run(json!({
        "mode": "save_identity", "operation_id": "save-primary",
        "base_revision": rev, "base_generation": 1, "name": "primary", "table": primary,
    }))
    .unwrap();
    run(json!({
        "mode": "save_identity", "operation_id": "save-second",
        "base_revision": rev, "base_generation": 2, "name": "second", "table": second,
    }))
    .unwrap();

    let parent_before = Index::identity_bindings(&parent, None).unwrap();
    assert_eq!(parent_before["generation"], 3);
    let orig_id = parent_before["identity_id"].as_str().unwrap().to_owned();

    // Compose a scene with two actors sharing the same asset alias.
    let cast: Cast = serde_json::from_value(json!({
        "id": "take",
        "assets": {"tile": {"directory": "tile", "rep": "front"}},
        "actors": {
            "left": {"asset": "tile", "action": "pulse", "position": [0, 0, 0]},
            "right": {"asset": "tile", "action": "pulse", "position": [16, 0, 0]},
        },
    }))
    .unwrap();
    cast.resolve(lib).unwrap().save(&lib.join("take")).unwrap();

    // Stage an actor-scoped paired 2D + 3D coordinate edit, then accept normally.
    let initial = Scene::world_history(&lib.join("take")).unwrap();
    let draft = world_edit(
        lib,
        &json!({
            "mode": "world_identity_trial",
            "scene": "take",
            "base_revision": initial["base_revision"],
            "operation_id": "coord-actor",
            "identity_edit": {
                "actor": "left",
                "scope": "actor",
                "base_generation": 3,
                "identity_id": orig_id,
                "target": {"name": "primary", "group": "left"},
                "edit": {
                    "kind": "coordinate",
                    "members": [{"name": "second", "group": "right"}],
                    "drawing": {"delta": [1, 0], "radius": 3},
                    "surface": {"delta": [0.2, 0.0, 0.0], "radius": 2.0, "spacing": 2.0},
                },
            },
        }),
    );
    assert_eq!(draft["scope"], "actor");
    assert_eq!(draft["actor"], "left");
    let new_alias = draft["asset"].as_str().unwrap().to_owned();
    assert_ne!(new_alias, "tile");
    assert_eq!(draft["identity_summary"]["edit"]["kind"], "coordinate");
    assert!(draft["asset_trials"].get(new_alias.as_str()).is_some());
    assert!(draft["asset_trials"].get("tile").is_none());

    let published = world_edit(
        lib,
        &json!({
            "mode": "world_accept",
            "scene": "take",
            "base_revision": draft["base_revision"],
            "candidate_revision": draft["candidate_revision"],
        }),
    );
    assert_eq!(published["scene_id"], draft["candidate_revision"]);
    assert_eq!(published["cast"]["actors"]["left"]["asset"], new_alias);
    assert_eq!(published["cast"]["actors"]["right"]["asset"], "tile");
    assert_eq!(published["cast"]["assets"]["tile"]["directory"], "tile");
    assert_eq!(published["cast"]["assets"]["tile"]["revision"], rev);

    let actor_rev = draft["asset_trials"][&new_alias]["revision"]
        .as_str()
        .unwrap();
    assert_ne!(actor_rev, rev);
    assert_eq!(
        published["cast"]["assets"][&new_alias]["revision"],
        actor_rev
    );

    // Fork bindings must migrate both slots' drawing cells via FormTrace without becoming pending.
    let fork = lib.join(
        published["cast"]["assets"][&new_alias]["directory"]
            .as_str()
            .unwrap(),
    );
    let migrated = Index::identity_bindings(&fork, None).unwrap();
    assert_eq!(migrated["revision"], actor_rev);
    assert_eq!(migrated["bindings"]["pending"], json!({}));
    assert_eq!(
        migrated["bindings"]["tables"]["primary"]["revision"],
        actor_rev
    );
    assert_eq!(
        migrated["bindings"]["tables"]["second"]["revision"],
        actor_rev
    );
    assert_eq!(
        migrated["bindings"]["tables"]["primary"]["links"]["groups"],
        json!([
            {"id": "left", "cells": [[3, 1]], "particles": [point("l")]},
            {"id": "pin", "cells": [[7, 1]], "particles": [point("p")]},
        ])
    );
    assert_eq!(
        migrated["bindings"]["tables"]["second"]["links"]["groups"],
        json!([
            {"id": "right", "cells": [[5, 1]], "particles": [point("r")]},
        ])
    );

    // Source project bindings stay untouched.
    assert_eq!(
        Index::identity_bindings(&parent, None).unwrap(),
        parent_before
    );
}
