use super::*;
use std::collections::BTreeSet;

const GAP_RADIUS: f32 = 0.79;
const DIAMOND_IDS: [&str; 4] = ["e", "w", "n", "s"];

fn diamond_points() -> Value {
    json!({
        "e": pt(1.0, 0.0, GAP_RADIUS),
        "w": pt(-1.0, 0.0, GAP_RADIUS),
        "n": pt(0.0, 1.0, GAP_RADIUS),
        "s": pt(0.0, -1.0, GAP_RADIUS),
    })
}

fn repair_cfg(repair_gaps: bool) -> Value {
    json!({
        "radius": 4.0,
        "spacing": 1.0,
        "repair_gaps": repair_gaps,
    })
}

fn assert_vec3_near(actual: &Value, expected: [f64; 3]) {
    let coords = actual.as_array().unwrap();
    assert_eq!(coords.len(), 3);
    for (a, e) in coords.iter().zip(expected) {
        let v = a.as_f64().unwrap();
        assert!((v - e).abs() < 1e-5, "expected {e}, got {v}");
    }
}

fn pair_ids(value: &Value) -> [String; 2] {
    let arr = value.as_array().unwrap();
    assert_eq!(arr.len(), 2);
    [
        arr[0].as_str().unwrap().to_owned(),
        arr[1].as_str().unwrap().to_owned(),
    ]
}

fn assert_diamond_derivation(derivation: &Value) -> String {
    let child = derivation["child"].as_str().unwrap().to_owned();
    assert!(
        !DIAMOND_IDS.contains(&child.as_str()),
        "repaired child {child} collided with original id"
    );
    assert_eq!(derivation["weights"], json!([0.5, 0.5]));
    let parents = pair_ids(&derivation["parents"]);
    let witnesses = pair_ids(&derivation["witnesses"]);
    let all: BTreeSet<&str> = parents
        .iter()
        .chain(witnesses.iter())
        .map(String::as_str)
        .collect();
    assert_eq!(all, BTreeSet::from(DIAMOND_IDS));
    let p_set: BTreeSet<&str> = parents.iter().map(String::as_str).collect();
    let w_set: BTreeSet<&str> = witnesses.iter().map(String::as_str).collect();
    let x_pair = BTreeSet::from(["e", "w"]);
    let z_pair = BTreeSet::from(["n", "s"]);
    assert!(
        (p_set == x_pair && w_set == z_pair) || (p_set == z_pair && w_set == x_pair),
        "expected opposed parents and enclosing witnesses, got parents={parents:?} witnesses={witnesses:?}"
    );
    child
}

fn assert_blocked_repair(doc_raw: &Value, groups: &[GroupSpec<'_>], expected_points: usize) {
    let (mut s, doc, rev) = open(doc_raw);
    let t = groups_table(&doc, None, groups);
    let id = save(&mut s, &rev, "rest", t);
    let before_bindings = bindings(&mut s, &rev);
    let before_points = points(&mut s, &rev);
    assert_eq!(before_points.as_object().unwrap().len(), expected_points);
    assert!(send(&mut s, adapt(&rev, &id, repair_cfg(true))).is_err());
    assert_eq!(bindings(&mut s, &rev), before_bindings);
    assert_eq!(points(&mut s, &rev), before_points);
}

#[test]
fn genuine_local_gap_repairs_inherits_owner_and_retries_idempotently() {
    let (mut s, doc, rev) = open(&raw(diamond_points()));
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &DIAMOND_IDS)]);
    let id = save(&mut s, &rev, "rest", t.clone());
    let before_bindings = bindings(&mut s, &rev);

    // Perimeter edges (~1.414) are within 1.5 * spacing and diagonals (2.0) are unsupported,
    // so disabling repair_gaps yields a no-op without staging a draft.
    assert!(send(&mut s, adapt(&rev, &id, repair_cfg(false))).is_err());
    assert_eq!(bindings(&mut s, &rev), before_bindings);

    let trial = send(&mut s, adapt(&rev, &id, repair_cfg(true))).unwrap();
    assert_eq!(trial["trial"]["eligible"], true);

    let summary = &trial["identity_summary"];
    assert_eq!(
        (
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"],
        ),
        (&json!(0), &json!(0), &json!("shared"), &json!([]))
    );
    assert!(summary["adapt"].get("drawing").is_none());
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
            &json!(0),
            &json!(1),
            &json!(4),
            &json!(5),
            &json!(true),
        )
    );
    assert!(surf["passes"].as_u64().unwrap() >= 1);

    let mig = migration(&mut s, &t, &trial);
    assert_eq!(mig["issues"], json!([]));
    assert_eq!(mig["next_table"]["revision"], trial["candidate_revision"]);
    let patch = &mig["patches"]["ink"];
    assert_eq!(
        (
            &patch["retained"],
            &patch["added"],
            &patch["removed"],
            &patch["replaced"],
            &patch["unconfirmed"],
        ),
        (&json!(4), &json!(1), &json!(0), &json!(0), &json!(0))
    );
    assert!(patch.get("collapses").is_none());

    let derivations = patch["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), 1);
    let child = assert_diamond_derivation(&derivations[0]);
    assert_eq!(
        derivations[0]["inheritance"],
        json!({"kind": "inherited", "group": "core"})
    );

    let migrated_groups = &mig["next_table"]["links"]["groups"];
    let core_particles = migrated_groups[0]["particles"].as_array().unwrap();
    assert_eq!(core_particles.len(), 5);
    assert!(core_particles.contains(&point(&child)));
    for orig in DIAMOND_IDS {
        assert!(core_particles.contains(&point(orig)));
    }

    let accepted = accept(&mut s, &rev, &trial);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(rev2, &trial["candidate_revision"]);
    assert_eq!(
        bindings(&mut s, rev2)["bindings"]["tables"]["rest"]["links"]["groups"],
        *migrated_groups
    );

    let after_points = points(&mut s, rev2);
    assert_eq!(after_points.as_object().unwrap().len(), 5);
    assert_vec3_near(&after_points[&child]["pos"], [0.0, 0.0, 0.0]);
    assert_vec3_near(&after_points[&child]["normal"], [0.0, -1.0, 0.0]);
    assert!(
        (after_points[&child]["radius"].as_f64().unwrap() - f64::from(GAP_RADIUS)).abs() < 1e-5
    );

    // Accepting closes the gap; retrying the same repair is an idempotent no-op.
    let accepted_bindings = bindings(&mut s, rev2);
    assert!(send(&mut s, adapt(rev2, id2, repair_cfg(true))).is_err());
    assert_eq!(bindings(&mut s, rev2), accepted_bindings);
    assert_eq!(points(&mut s, rev2), after_points);
}

#[test]
fn single_core_gap_repair_leaves_child_unbound() {
    let (mut s, doc, rev) = open(&raw(diamond_points()));
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["e"])]);
    let id = save(&mut s, &rev, "rest", t.clone());

    let trial = send(&mut s, adapt(&rev, &id, repair_cfg(true))).unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    let summary = &trial["identity_summary"];
    assert_eq!(summary["changed_particles"], json!(0));
    assert_eq!(summary["surface_scope"], json!("shared"));
    assert_eq!(summary["adapt"]["surface"]["repaired_gaps"], json!(1));
    assert_eq!(summary["adapt"]["surface"]["points_before"], json!(4));
    assert_eq!(summary["adapt"]["surface"]["points_after"], json!(5));
    assert_eq!(summary["adapt"]["surface"]["stable"], json!(true));

    let mig = migration(&mut s, &t, &trial);
    assert_eq!(mig["issues"], json!([]));
    let derivations = mig["patches"]["ink"]["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), 1);
    let child = assert_diamond_derivation(&derivations[0]);
    assert_eq!(derivations[0]["inheritance"], json!({"kind": "unbound"}));
    assert_eq!(
        mig["next_table"]["links"]["groups"],
        json!([{"id": "core", "cells": [[3, 1]], "particles": [point("e")]}])
    );

    let accepted = accept(&mut s, &rev, &trial);
    let rev2 = &accepted["revision"];
    assert_eq!(
        bindings(&mut s, rev2)["bindings"]["tables"]["rest"]["links"]["groups"],
        mig["next_table"]["links"]["groups"]
    );
    let after_points = points(&mut s, rev2);
    assert_eq!(after_points.as_object().unwrap().len(), 5);
    assert_vec3_near(&after_points[&child]["pos"], [0.0, 0.0, 0.0]);
}

#[test]
fn open_three_points_blocks_gap_repair() {
    let mut pts = diamond_points();
    pts.as_object_mut().unwrap().remove("s");
    assert_blocked_repair(&raw(pts), &[("core", &[[3, 1]], &["e", "w", "n"])], 3);
}

#[test]
fn material_seam_blocks_gap_repair() {
    let mut pts = diamond_points();
    pts["n"]["material"] = json!({"rgb": [200, 40, 20], "roughness": 0.75});
    assert_blocked_repair(&raw(pts), &[("core", &[[3, 1]], &DIAMOND_IDS)], 4);
}

#[test]
fn disconnected_opposing_normals_block_gap_repair() {
    // Two opposite-facing sheets: e/w face -Y while n/s face +Y.
    let mut two_sheets = diamond_points();
    two_sheets["n"]["normal"] = json!([0.0, 1.0, 0.0]);
    two_sheets["s"]["normal"] = json!([0.0, 1.0, 0.0]);
    assert_blocked_repair(&raw(two_sheets), &[("core", &[[3, 1]], &DIAMOND_IDS)], 4);

    // Single opposing-normal witness breaks enclosure on the -Y sheet.
    let mut flipped_witness = diamond_points();
    flipped_witness["n"]["normal"] = json!([0.0, 1.0, 0.0]);
    assert_blocked_repair(
        &raw(flipped_witness),
        &[("core", &[[3, 1]], &DIAMOND_IDS)],
        4,
    );
}

#[test]
fn erased_existing_center_stroke_blocks_gap_repair() {
    let mut pts = diamond_points();
    pts["c"] = pt(0.0, 0.0, GAP_RADIUS);
    let mut doc_raw = raw(pts);
    doc_raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["strokes"] = json!([
        {"id": "erase_center", "region": {"kind": "point", "id": "c"}, "effect": {"kind": "erase"}}
    ]);
    assert_blocked_repair(&doc_raw, &[("core", &[[3, 1]], &DIAMOND_IDS)], 5);
}

#[test]
fn protected_sibling_witness_blocks_gap_repair() {
    assert_blocked_repair(
        &raw(diamond_points()),
        &[
            ("core", &[[3, 1]], &["e", "w", "n"]),
            ("pin", &[[4, 1]], &["s"]),
        ],
        4,
    );
}
