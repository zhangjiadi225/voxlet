use super::*;

fn collinear() -> Value {
    raw(json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(0.2, 0.0, 0.79),
        "c": pt(1.0, 0.0, 0.79),
    }))
}

fn surface_cfg() -> Value {
    json!({"radius": 3.0, "spacing": 1.0})
}

fn assert_single_ab_collapse(patch: &Value) -> (&str, &str) {
    assert_eq!(
        (
            &patch["retained"],
            &patch["added"],
            &patch["removed"],
            &patch["replaced"],
            &patch["unconfirmed"],
            &patch["derivations"],
        ),
        (
            &json!(2),
            &json!(0),
            &json!(1),
            &json!(0),
            &json!(0),
            &json!([]),
        )
    );
    let collapses = patch["collapses"].as_array().unwrap();
    assert_eq!(collapses.len(), 1);
    assert!(collapses[0]["operation"].as_u64().is_some());
    let removed = collapses[0]["removed"].as_str().unwrap();
    let kept = collapses[0]["kept"].as_str().unwrap();
    assert!(
        ["a", "b"].contains(&removed) && ["a", "b"].contains(&kept) && removed != kept,
        "unexpected collapse pair: removed={removed}, kept={kept}"
    );
    (removed, kept)
}

fn assert_adapt_rejected(s: &mut Session, rev: &Value, id: &Value, surface: Value) -> String {
    let before_bindings = bindings(s, rev);
    let before_points = points(s, rev);
    let err = send(s, adapt(rev, id, surface)).unwrap_err();
    assert_eq!(bindings(s, rev), before_bindings);
    assert_eq!(points(s, rev), before_points);
    // Staging and discarding a paint trial proves no draft was left pending.
    let probe = send(s, paint_trial(rev, id, "rest", "core", [201, 103, 57])).unwrap();
    assert_eq!(probe["trial"]["eligible"], true);
    send(
        s,
        json!({"op": "discard", "candidate_revision": &probe["candidate_revision"]}),
    )
    .unwrap();
    err
}

#[test]
fn same_owner_confirmed_collapse_prunes_group_and_keeps_survivor_stationary() {
    let (mut s, doc, rev) = open(&collinear());
    let before = points(&mut s, &rev);
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b", "c"])]);
    let id = save(&mut s, &rev, "rest", t.clone());

    let trial = send(&mut s, adapt(&rev, &id, surface_cfg())).unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    assert!(trial["trial"].get("mutations").is_none());

    let summary = &trial["identity_summary"];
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
    assert!(surf["passes"].as_u64().unwrap() >= 1);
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

    let mig = migration(&mut s, &t, &trial);
    assert_eq!(mig["issues"], json!([]));
    assert_eq!(mig["next_table"]["revision"], trial["candidate_revision"]);
    let (removed, kept) = assert_single_ab_collapse(&mig["patches"]["ink"]);
    let next_groups = &mig["next_table"]["links"]["groups"];
    assert_eq!(
        *next_groups,
        json!([{"id": "core", "cells": [[3, 1]], "particles": [point(kept), point("c")]}])
    );

    let accepted = accept(&mut s, &rev, &trial);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(rev2, &trial["candidate_revision"]);
    assert_eq!(
        bindings(&mut s, rev2)["bindings"]["tables"]["rest"]["links"]["groups"],
        *next_groups
    );

    let after = points(&mut s, rev2);
    assert_eq!(after.as_object().unwrap().len(), 2);
    assert!(after.get(removed).is_none());
    assert_eq!(after[kept], before[kept]);
    assert_eq!(after["c"], before["c"]);

    // Follow-up paint operates on the two surviving confirmed particles and unchanged cell.
    let paint = send(
        &mut s,
        paint_trial(rev2, id2, "rest", "core", [201, 103, 57]),
    )
    .unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
    assert_eq!(
        (
            &paint["identity_summary"]["changed_cells"],
            &paint["identity_summary"]["changed_particles"],
            &paint["identity_summary"]["surface_scope"],
        ),
        (&json!(1), &json!(2), &json!("shared"))
    );
}

#[test]
fn unbound_collapse_merges_close_neighbors_without_changing_core_binding() {
    let (mut s, doc, rev) = open(&collinear());
    let before = points(&mut s, &rev);
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["c"])]);
    let id = save(&mut s, &rev, "rest", t.clone());

    let trial = send(&mut s, adapt(&rev, &id, surface_cfg())).unwrap();
    assert_eq!(trial["trial"]["eligible"], true);

    let summary = &trial["identity_summary"];
    assert_eq!(
        (
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"],
        ),
        (&json!(0), &json!(1), &json!("shared"), &json!([]))
    );
    let surf = &summary["adapt"]["surface"];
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

    let mig = migration(&mut s, &t, &trial);
    assert_eq!(mig["issues"], json!([]));
    let (removed, kept) = assert_single_ab_collapse(&mig["patches"]["ink"]);
    assert_eq!(mig["next_table"]["links"], t["links"]);

    let accepted = accept(&mut s, &rev, &trial);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(
        bindings(&mut s, rev2)["bindings"]["tables"]["rest"]["links"],
        t["links"]
    );

    let after = points(&mut s, rev2);
    assert_eq!(after.as_object().unwrap().len(), 2);
    assert!(after.get(removed).is_none());
    assert_eq!(after[kept], before[kept]);
    assert_eq!(after["c"], before["c"]);

    let paint = send(
        &mut s,
        paint_trial(rev2, id2, "rest", "core", [201, 103, 57]),
    )
    .unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
    assert_eq!(
        (
            &paint["identity_summary"]["changed_cells"],
            &paint["identity_summary"]["changed_particles"],
        ),
        (&json!(1), &json!(1))
    );
}

#[test]
fn critical_bridge_collapse_is_refused_as_noop() {
    // Chain a -- b -- c -- d with r=0.5 (max link 1.0): only (b, c) is < 0.55*spacing,
    // and both b and c are articulation points whose removal would disconnect the chain.
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(-0.9, 0.0, 0.5),
        "b": pt(0.0, 0.0, 0.5),
        "c": pt(0.2, 0.0, 0.5),
        "d": pt(1.1, 0.0, 0.5),
    })));
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b", "c", "d"])]);
    let id = save(&mut s, &rev, "rest", t);
    assert_adapt_rejected(&mut s, &rev, &id, surface_cfg());
}

#[test]
fn mixed_membership_and_well_spaced_noop_refuse_collapse() {
    // Two different confirmed groups across the only short edge (a, b).
    let (mut s, doc, rev) = open(&collinear());
    let t = groups_table(
        &doc,
        None,
        &[
            ("core", &[[3, 1]], &["a", "c"]),
            ("other", &[[4, 1]], &["b"]),
        ],
    );
    let id = save(&mut s, &rev, "rest", t);
    assert_adapt_rejected(&mut s, &rev, &id, surface_cfg());

    // One bound endpoint (a) and one unbound endpoint (b) across the only short edge.
    let (mut s, doc, rev) = open(&collinear());
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "c"])]);
    let id = save(&mut s, &rev, "rest", t);
    assert_adapt_rejected(&mut s, &rev, &id, surface_cfg());

    // Well-spaced points require no topology change, so adapt fails as a no-op.
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(1.0, 0.0, 0.79),
        "c": pt(2.0, 0.0, 0.79),
    })));
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b", "c"])]);
    let id = save(&mut s, &rev, "rest", t);
    assert_adapt_rejected(&mut s, &rev, &id, surface_cfg());
}

#[test]
fn aliases_block_adapt_and_raw_collapse_never_silently_transfers_other_slot() {
    // Direct surface alias on the target group blocks adapt without mutating any slot.
    let (mut s, doc, rev) = open(&collinear());
    save(
        &mut s,
        &rev,
        "rest",
        groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b", "c"])]),
    );
    let id = save(
        &mut s,
        &rev,
        "alias",
        groups_table(&doc, None, &[("dup", &[[4, 1]], &["a"])]),
    );
    assert_adapt_rejected(&mut s, &rev, &id, surface_cfg());

    // Close points owned by another confirmed slot stay pinned instead of merging as unbound.
    let (mut s, doc, rev) = open(&collinear());
    save(
        &mut s,
        &rev,
        "rest",
        groups_table(&doc, None, &[("core", &[[3, 1]], &["c"])]),
    );
    let id = save(
        &mut s,
        &rev,
        "alias",
        groups_table(&doc, None, &[("hold", &[[4, 1]], &["a", "b"])]),
    );
    assert_adapt_rejected(&mut s, &rev, &id, surface_cfg());

    // A raw collapse_edge prunes a same-owner slot but marks an ambiguous alias pending
    // rather than silently transferring its binding to the kept point.
    let (mut s, doc, rev) = open(&collinear());
    let t_rest = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b", "c"])]);
    let t_alias = groups_table(&doc, None, &[("only_b", &[[4, 1]], &["b"])]);
    save(&mut s, &rev, "rest", t_rest.clone());
    save(&mut s, &rev, "alias", t_alias.clone());

    let raw_trial = send(
        &mut s,
        json!({
            "op": "trial",
            "base_revision": &rev,
            "changes": [{
                "rep": "solid",
                "ops": [{
                    "op": "collapse_edge",
                    "part": "face",
                    "patch": "ink",
                    "keep": "a",
                    "remove": "b",
                }],
            }],
        }),
    )
    .unwrap();
    assert_eq!(raw_trial["trial"]["eligible"], true);

    let mig_rest = migration(&mut s, &t_rest, &raw_trial);
    assert_eq!(mig_rest["issues"], json!([]));
    assert_eq!(
        mig_rest["next_table"]["links"]["groups"],
        json!([{"id": "core", "cells": [[3, 1]], "particles": [point("a"), point("c")]}])
    );

    let mig_alias = migration(&mut s, &t_alias, &raw_trial);
    assert!(!mig_alias["issues"].as_array().unwrap().is_empty());
    assert!(mig_alias.get("next_table").is_none());

    let rev2 = accept(&mut s, &rev, &raw_trial)["revision"].take();
    let after_bindings = bindings(&mut s, &rev2)["bindings"].take();
    assert_eq!(
        after_bindings["tables"]["rest"]["links"]["groups"],
        mig_rest["next_table"]["links"]["groups"]
    );
    assert!(after_bindings["tables"].get("alias").is_none());
    assert!(after_bindings["pending"].get("alias").is_some());
}

#[test]
fn morph_target_reference_protects_point_from_adapt_collapse() {
    // In `collinear()`, `b` is the only removable interior point; reserving it via a
    // legitimate named morph target delta forces adapt coarsening to refuse as a no-op.
    let base: Document = serde_json::from_value(collinear()).unwrap();
    let morph: voxlet_compiler::entity::Edit = serde_json::from_value(json!({
        "op": "upsert_morph_target",
        "part": "face",
        "name": "lift",
        "spec": {
            "part": "face",
            "base_geometry_revision": base.revision().unwrap(),
            "deltas": [{
                "address": {"kind": "named", "patch": "ink", "point_id": "b"},
                "pos_delta": [0.0, 0.0, 0.1],
            }],
        },
    }))
    .unwrap();
    let morphed = base.edited("solid", &[morph]).unwrap();

    let (mut s, doc, rev) = open(&json!(morphed));
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b", "c"])]);
    let id = save(&mut s, &rev, "rest", t);
    let err = assert_adapt_rejected(&mut s, &rev, &id, surface_cfg());
    assert_eq!(err, "surface adapt produced no changes");
}

#[test]
fn same_owner_interior_duplicate_prefers_centered_survivor() {
    // Prefer shorter worst neighbor span over lexical order for strict interior pairs.
    let mut lattice = serde_json::Map::from_iter([("a_extra".to_string(), pt(1.08, 1.0, 0.79))]);
    for x in 0..=2u8 {
        for z in 0..=2u8 {
            let key = if (x, z) == (1, 1) {
                "z_center".into()
            } else {
                format!("p_{x}_{z}")
            };
            lattice.insert(key, pt(f32::from(x), f32::from(z), 0.79));
        }
    }
    let (mut s, doc, rev) = open(&raw(Value::Object(lattice)));
    let before = points(&mut s, &rev);
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["z_center", "a_extra"])]);
    let id = save(&mut s, &rev, "rest", t.clone());

    let trial = send(&mut s, adapt(&rev, &id, surface_cfg())).unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    let mig = migration(&mut s, &t, &trial);
    assert_eq!(mig["issues"], json!([]));
    let patch = &mig["patches"]["ink"];
    assert_eq!(
        (&patch["retained"], &patch["removed"]),
        (&json!(9), &json!(1))
    );
    let collapses = patch["collapses"].as_array().unwrap();
    assert_eq!(collapses.len(), 1);
    assert_eq!(
        (&collapses[0]["removed"], &collapses[0]["kept"]),
        (&json!("a_extra"), &json!("z_center"))
    );

    let rev2 = accept(&mut s, &rev, &trial)["revision"].take();
    let groups = &bindings(&mut s, &rev2)["bindings"]["tables"]["rest"]["links"]["groups"];
    assert_eq!(
        *groups,
        json!([{"id": "core", "cells": [[3, 1]], "particles": [point("z_center")]}])
    );
    let after = points(&mut s, &rev2);
    assert_eq!(after.as_object().unwrap().len(), 9);
    assert!(after.get("a_extra").is_none());
    for (k, v) in before.as_object().unwrap() {
        if k != "a_extra" {
            assert_eq!(after.get(k), Some(v));
        }
    }
}
