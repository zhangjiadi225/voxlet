use super::{live_doc, point, table};
use serde_json::{json, Value};
use std::path::Path;
use voxlet_authoring::{
    guard::Policy,
    repository::{Command, Index, State},
};
use voxlet_compiler::{
    entity::{Document, REST},
    media::storage::ScratchDir,
    pipelines::sprite::parts::PngTile,
};

const ROW_COLORS: [[u8; 4]; 6] = [
    [10, 20, 30, 255],
    [40, 50, 60, 255],
    [70, 80, 90, 255],
    [100, 110, 120, 255],
    [130, 140, 150, 255],
    [160, 170, 180, 255],
];

fn flow_doc() -> Document {
    let mut raw = json!(live_doc());
    raw["parts"]["face"]["locked"] = json!([]);
    let rgba: Vec<u8> = ROW_COLORS.into_iter().flatten().collect();
    let tile = PngTile::from_rgba(6, 1, &rgba, [1, 2]).unwrap();
    raw["representations"]["front"]["live"]["tiles"]["start"] = json!(tile);
    raw["representations"]["front"]["live"]["layers"][0]["pivot"] = json!([1, 2]);
    raw["representations"]["front"]["live"]["layers"][0]["sampling"] = json!("nearest");
    raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"] = json!({
        "material": {"rgb": [16, 32, 48], "roughness": 0.75},
        "shape": {"kind": "points", "points": {
            "p0_0": {"pos": [0.0, 0.0, 0.0], "normal": [0.0, -1.0, 0.0], "radius": 0.7},
            "p1_0": {"pos": [1.0, 0.0, 0.0], "normal": [0.0, -1.0, 0.0], "radius": 0.7}
        }},
        "strokes": []
    });
    serde_json::from_value(raw).unwrap()
}

fn history_len(root: &Path) -> usize {
    Index::open(root).unwrap().repository.history.len()
}

#[test]
fn identity_flow_reopen_draft_accept_and_restore_history() {
    let doc = flow_doc();
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = scratch.path().join("flow-history");
    let rev = doc.revision().unwrap();
    Index::create(&root, &doc, Policy::default()).unwrap();
    let run = |v: Value| Index::apply(&root, &serde_json::from_value::<Command>(v).unwrap());

    // Bind one central 2D cell and one 3D endpoint; adjacent cells and p1_0 stay unbound.
    let mut ink = table(&doc);
    ink["links"] = json!({
        "kind": "groups",
        "groups": [{"id": "core", "cells": [[2, 0]], "particles": [point("p0_0")]}]
    });
    run(json!({
        "mode": "save_identity", "operation_id": "save-ink",
        "base_revision": rev, "base_generation": 1, "name": "ink", "table": ink,
    }))
    .unwrap();
    let orig = Index::identity_bindings(&root, None).unwrap();
    let orig_id = orig["identity_id"].as_str().unwrap().to_string();
    assert_eq!(
        (&orig["generation"], &orig["revision"]),
        (&json!(2), &json!(rev))
    );

    // Stage a combined 2D + 3D flow trial.
    let draft = run(json!({
        "mode": "identity_trial", "operation_id": "flow-core",
        "base_revision": rev, "base_generation": 2, "identity_id": orig_id,
        "target": {"name": "ink", "group": "core"},
        "edit": {
            "kind": "flow",
            "drawing": {"delta": [1, 0], "radius": 3},
            "surface": {"delta": [0.0, -0.5, 0.0], "radius": 3.0, "spacing": 1.0},
        },
    }))
    .unwrap();
    assert_eq!((draft.state, history_len(&root)), (State::Draft, 2));
    assert!(draft.eligible && draft.candidate_revision != rev);

    // Reopen from disk and verify the pending draft, compact summary counters, and untouched active state.
    let reopened = Index::open(&root).unwrap();
    assert_eq!(reopened.current(&root).unwrap().report.revision, rev);
    assert_eq!(
        reopened.repository.operations["flow-core"].state,
        State::Draft
    );
    assert_eq!(
        reopened.draft(&root, "flow-core").unwrap().report.revision,
        draft.candidate_revision
    );
    assert_eq!(Index::identity_bindings(&root, None).unwrap(), orig);

    let summary = reopened
        .trial_summary(&root, "flow-core")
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
        (&json!("flow"), &json!(2), &json!("shared"), &json!([]),)
    );
    let draw_flow = &summary["flow"]["drawing"];
    let draw_followers = draw_flow["followers"].as_u64().unwrap();
    let resampled_cells = draw_flow["resampled_cells"].as_u64().unwrap();
    let target_cells_after = draw_flow["target_cells_after"].as_u64().unwrap();
    assert!(draw_followers >= 1 && resampled_cells >= 1 && target_cells_after >= 1);
    assert_eq!(
        summary["changed_cells"].as_u64().unwrap(),
        1 + draw_followers
    );
    assert_eq!(
        summary["flow"]["surface"],
        json!({"followers": 1, "added_points": 1, "skipped_material_edges": 0})
    );

    // Recompute migration from the persisted draft before accepting.
    let draft_req = serde_json::from_value(json!({
        "base_revision": rev,
        "candidate_revision": draft.candidate_revision,
        "scope": {"kind": "bindings", "table": ink},
    }))
    .unwrap();
    let mig = Index::identity_draft(&root, "flow-core", &draft_req).unwrap()["evidence"]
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
        (&json!(2), &json!(1), &json!(0))
    );
    let derivations = patch["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), 1);
    let child_id = derivations[0]["child"].as_str().unwrap().to_string();
    let parents = derivations[0]["parents"].as_array().unwrap();
    assert!(parents.contains(&json!("p0_0")) && parents.contains(&json!("p1_0")));
    assert_eq!(derivations[0]["inheritance"]["kind"], "unbound");

    let draft_group = &mig["next_table"]["links"]["groups"][0];
    assert_eq!(draft_group["id"], "core");
    assert_eq!(draft_group["particles"], json!([point("p0_0")]));
    let migrated_cells: Vec<[u16; 2]> =
        serde_json::from_value(draft_group["cells"].clone()).unwrap();
    assert_eq!(migrated_cells.len() as u64, target_cells_after);
    assert!(migrated_cells.contains(&[3, 0]));

    // Accept from disk and verify the new binding matches the recomputed draft.
    let accepted = run(json!({
        "mode": "accept", "operation_id": "flow-core",
        "base_revision": rev, "candidate_revision": draft.candidate_revision,
    }))
    .unwrap();
    let moved_rev = accepted.candidate_revision.clone();
    assert_eq!((accepted.state, history_len(&root)), (State::Accepted, 3));
    assert_eq!(moved_rev, draft.candidate_revision);
    assert!(Index::identity_draft(&root, "flow-core", &draft_req).is_err());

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
    assert_eq!(moved["bindings"]["tables"]["ink"], mig["next_table"]);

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
    assert!(moved_rgba.iter().all(|c| *c == ROW_COLORS[2]));

    let moved_raw = json!(moved_doc);
    let pts = moved_raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]
        ["points"]
        .as_object()
        .unwrap();
    assert_eq!(pts.len(), 3);
    let p0: [f32; 3] = serde_json::from_value(pts["p0_0"]["pos"].clone()).unwrap();
    let p1: [f32; 3] = serde_json::from_value(pts["p1_0"]["pos"].clone()).unwrap();
    let child: [f32; 3] = serde_json::from_value(pts[&child_id]["pos"].clone()).unwrap();
    assert!(p0[0].abs() < 1e-5 && (p0[1] + 0.5).abs() < 1e-5 && p0[2].abs() < 1e-5);
    assert!((p1[0] - 1.0).abs() < 1e-5 && p1[1] < 0.0 && p1[1] > -0.5 && p1[2].abs() < 1e-5);
    assert!(child[0] > 0.0 && child[0] < 1.0 && child[1] < 0.0 && child[2].abs() < 1e-5);

    // Restore back to generation 2 and verify exact original revision, bindings, and geometry.
    run(json!({
        "mode": "restore_history", "operation_id": "restore-orig",
        "base_revision": moved_rev, "base_generation": 3, "generation": 2, "revision": rev,
    }))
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
    let all_cells = [[0, 0], [1, 0], [2, 0], [3, 0], [4, 0], [5, 0]];
    assert_eq!(
        restored_doc
            .source_cells("front", "face", REST, 0, &all_cells)
            .unwrap()
            .1,
        ROW_COLORS
    );
    let restored_raw = json!(restored_doc);
    let restored_pts = restored_raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]
        ["shape"]["points"]
        .as_object()
        .unwrap();
    assert_eq!(restored_pts.len(), 2);
    assert_eq!(
        serde_json::from_value::<[f32; 3]>(restored_pts["p0_0"]["pos"].clone()).unwrap(),
        [0.0, 0.0, 0.0]
    );
    assert_eq!(
        serde_json::from_value::<[f32; 3]>(restored_pts["p1_0"]["pos"].clone()).unwrap(),
        [1.0, 0.0, 0.0]
    );
}

#[test]
fn successive_confirmed_surface_flows_preserve_single_point_group_and_avoid_duplicate_birth() {
    use super::named::{accept, bindings, groups_table, open, save, send};

    let (mut session, doc, rev1) = open(&json!(flow_doc()));
    let id1 = save(
        &mut session,
        &rev1,
        "ink",
        groups_table(&doc, None, &[("core", &[[2, 0]], &["p0_0"])]),
    );
    let expected_groups = json!([{"id": "core", "cells": [[2, 0]], "particles": [point("p0_0")]}]);
    let flow = |rev: &Value, id: &Value| {
        json!({
            "op": "identity_trial", "base_revision": rev, "identity_id": id,
            "target": {"name": "ink", "group": "core"},
            "edit": {"kind": "flow", "surface": {"delta": [0.0, -0.12, 0.0], "radius": 3.0, "spacing": 1.0}},
        })
    };
    let points_at = |session: &mut voxlet_authoring::portable::Session, rev: &Value| -> Value {
        let rev_str = rev.as_str().unwrap();
        let out = session
            .execute(serde_json::from_value(json!({"op": "export", "revision": rev_str})).unwrap())
            .unwrap();
        let raw: Value =
            serde_json::from_slice(&out.files[&format!("sources/{rev_str}.json")]).unwrap();
        raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"]
            .clone()
    };
    let check_bindings = |b: &Value, rev: &Value, id: &Value| {
        assert_eq!(
            (&b["revision"], &b["identity_id"], &b["bindings"]["pending"]),
            (rev, id, &json!({}))
        );
        assert_eq!(b["bindings"]["tables"]["ink"]["revision"], *rev);
        assert_eq!(
            b["bindings"]["tables"]["ink"]["links"]["groups"],
            expected_groups
        );
    };

    // First flow stretches (p0_0, p1_0) past spacing=1.0 and inserts one unbound midpoint.
    let trial1 = send(&mut session, flow(&rev1, &id1)).unwrap();
    assert_eq!(trial1["trial"]["eligible"], true);
    let sum1 = &trial1["identity_summary"];
    assert_eq!(
        (&sum1["changed_cells"], &sum1["changed_particles"]),
        (&json!(0), &json!(2))
    );
    assert_eq!(
        sum1["flow"]["surface"],
        json!({"followers": 1, "added_points": 1, "skipped_material_edges": 0})
    );

    let acc1 = accept(&mut session, &rev1, &trial1);
    let (rev2, id2) = (&acc1["revision"], &acc1["identity_id"]);
    assert!(rev2 != &rev1 && id2 != &id1);
    check_bindings(&bindings(&mut session, rev2), rev2, id2);

    // Stale first pin must be rejected after accepting the first flow.
    assert!(send(&mut session, flow(rev2, &id1)).is_err());
    assert!(send(&mut session, flow(&rev1, &id1)).is_err());

    let pts1 = points_at(&mut session, rev2);
    let pts1_map = pts1.as_object().unwrap();
    assert_eq!(pts1_map.len(), 3);
    let child_id = pts1_map
        .keys()
        .find(|k| k.as_str() != "p0_0" && k.as_str() != "p1_0")
        .unwrap()
        .clone();
    let child_y1 = pts1_map[&child_id]["pos"][1].as_f64().unwrap();

    // Second flow moves p1_0 and the first child; existing midpoint blocks duplicate birth,
    // and both short sub-edges stay below spacing=1.0.
    let trial2 = send(&mut session, flow(rev2, id2)).unwrap();
    assert_eq!(trial2["trial"]["eligible"], true);
    let sum2 = &trial2["identity_summary"];
    assert_eq!(
        (&sum2["changed_cells"], &sum2["changed_particles"]),
        (&json!(0), &json!(3))
    );
    assert_eq!(
        sum2["flow"]["surface"],
        json!({"followers": 2, "added_points": 0, "skipped_material_edges": 0})
    );

    let acc2 = accept(&mut session, rev2, &trial2);
    let (rev3, id3) = (&acc2["revision"], &acc2["identity_id"]);
    assert!(rev3 != rev2 && id3 != id2);
    check_bindings(&bindings(&mut session, rev3), rev3, id3);

    let pts2 = points_at(&mut session, rev3);
    let pts2_map = pts2.as_object().unwrap();
    assert_eq!(pts2_map.len(), 3);
    assert!(pts2_map[&child_id]["pos"][1].as_f64().unwrap() < child_y1);
}
