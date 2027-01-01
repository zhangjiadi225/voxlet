use super::*;
use std::collections::BTreeSet;

fn pos3(sample: &Value) -> [f64; 3] {
    let coords = sample["pos"].as_array().unwrap();
    assert_eq!(coords.len(), 3);
    [
        coords[0].as_f64().unwrap(),
        coords[1].as_f64().unwrap(),
        coords[2].as_f64().unwrap(),
    ]
}

fn assert_pos_near(actual: [f64; 3], expected: [f64; 3], tol: f64, label: &str) {
    for i in 0..3 {
        assert!(
            (actual[i] - expected[i]).abs() < tol,
            "{label} axis {i}: expected {}, got {}",
            expected[i],
            actual[i]
        );
    }
}

fn sorted_pair(a: &str, b: &str) -> [String; 2] {
    if a <= b {
        [a.to_owned(), b.to_owned()]
    } else {
        [b.to_owned(), a.to_owned()]
    }
}

fn front_rep(session: &mut Session, rev: &Value) -> Value {
    let rev_str = rev.as_str().unwrap();
    let exported = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": rev_str})).unwrap())
        .unwrap();
    let doc: Value =
        serde_json::from_slice(&exported.files[&format!("sources/{rev_str}.json")]).unwrap();
    doc["representations"]["front"].clone()
}

fn cubic_falloff(distance: f64, radius: f64) -> f64 {
    let t = (1.0 - distance / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[test]
fn multipass_densification_splits_inherits_membership_and_repeats_deterministically() {
    let doc_raw = raw(json!({
        "a": pt(0.0, 0.0, 2.1),
        "b": pt(4.0, 0.0, 2.1),
    }));
    let (mut s, doc, rev) = open(&doc_raw);
    let front_before = front_rep(&mut s, &rev);
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a", "b"])]);
    let id = save(&mut s, &rev, "rest", t.clone());

    // Single pass splits only the initial (a, b) edge and has not yet observed an empty pass.
    let trial1 = send(
        &mut s,
        adapt(
            &rev,
            &id,
            json!({"radius": 6.0, "spacing": 0.8, "passes": 1}),
        ),
    )
    .unwrap();
    assert_eq!(trial1["trial"]["eligible"], true);
    let sum1 = &trial1["identity_summary"];
    assert_eq!(
        (
            &sum1["edit"]["kind"],
            &sum1["changed_cells"],
            &sum1["changed_particles"],
            &sum1["surface_scope"],
            &sum1["also_affected"],
        ),
        (
            &json!("adapt"),
            &json!(0),
            &json!(0),
            &json!("shared"),
            &json!([]),
        )
    );
    assert!(sum1["adapt"].get("drawing").is_none());
    let surf1 = &sum1["adapt"]["surface"];
    assert_eq!(
        (
            &surf1["passes"],
            &surf1["moved_points"],
            &surf1["followers"],
            &surf1["split_points"],
            &surf1["merged_points"],
            &surf1["repaired_gaps"],
            &surf1["points_before"],
            &surf1["points_after"],
            &surf1["stable"],
        ),
        (
            &json!(1),
            &json!(0),
            &json!(0),
            &json!(1),
            &json!(0),
            &json!(0),
            &json!(2),
            &json!(3),
            &json!(false),
        )
    );
    let draft1 = migration(&mut s, &t, &trial1);
    assert_eq!(draft1["issues"], json!([]));
    let deriv1 = draft1["patches"]["ink"]["derivations"].as_array().unwrap();
    assert_eq!(deriv1.len(), 1);
    assert_eq!(deriv1[0]["operation"], json!(0));
    assert_eq!(
        sorted_pair(
            deriv1[0]["parents"][0].as_str().unwrap(),
            deriv1[0]["parents"][1].as_str().unwrap(),
        ),
        sorted_pair("a", "b")
    );
    assert_eq!(
        deriv1[0]["inheritance"],
        json!({"kind": "inherited", "group": "core"})
    );
    send(
        &mut s,
        json!({"op": "discard", "candidate_revision": &trial1["candidate_revision"]}),
    )
    .unwrap();

    // Multi-pass densification cascades splits across x = 2, then x = 1 and x = 3, until stable.
    let surface4 = json!({"radius": 6.0, "spacing": 0.8, "passes": 4});
    let trial4 = send(&mut s, adapt(&rev, &id, surface4.clone())).unwrap();
    assert_eq!(trial4["trial"]["eligible"], true);
    let sum4 = &trial4["identity_summary"];
    assert_eq!(
        (
            &sum4["edit"]["kind"],
            &sum4["changed_cells"],
            &sum4["changed_particles"],
            &sum4["surface_scope"],
            &sum4["also_affected"],
        ),
        (
            &json!("adapt"),
            &json!(0),
            &json!(0),
            &json!("shared"),
            &json!([]),
        )
    );
    assert!(sum4["adapt"].get("drawing").is_none());
    let surf4 = &sum4["adapt"]["surface"];
    let split_points = surf4["split_points"].as_u64().unwrap() as usize;
    assert!(
        split_points >= 3,
        "expected at least 3 splits across multiple passes, got {split_points}"
    );
    let passes4 = surf4["passes"].as_u64().unwrap();
    assert!(
        (2..=4).contains(&passes4),
        "unexpected pass count {passes4}"
    );
    assert_eq!(
        (
            &surf4["moved_points"],
            &surf4["followers"],
            &surf4["merged_points"],
            &surf4["repaired_gaps"],
            &surf4["points_before"],
            &surf4["points_after"],
            &surf4["stable"],
        ),
        (
            &json!(0),
            &json!(0),
            &json!(0),
            &json!(0),
            &json!(2),
            &json!(2 + split_points),
            &json!(true),
        )
    );

    let draft4 = migration(&mut s, &t, &trial4);
    assert_eq!(draft4["issues"], json!([]));
    assert_eq!(
        draft4["next_table"]["revision"],
        trial4["candidate_revision"]
    );
    let patch4 = &draft4["patches"]["ink"];
    assert_eq!(
        (
            &patch4["retained"],
            &patch4["added"],
            &patch4["removed"],
            &patch4["replaced"],
            &patch4["unconfirmed"],
        ),
        (
            &json!(2),
            &json!(split_points),
            &json!(0),
            &json!(0),
            &json!(0),
        )
    );

    let deriv4 = patch4["derivations"].as_array().unwrap();
    assert_eq!(deriv4.len(), split_points);
    let mut known_ids: BTreeSet<String> = ["a".to_owned(), "b".to_owned()].into_iter().collect();
    let mut prev_op: Option<u64> = None;
    let mut second_level_count = 0usize;
    let mut first_mid: Option<String> = None;

    for (idx, d) in deriv4.iter().enumerate() {
        let op = d["operation"].as_u64().unwrap();
        if idx == 0 {
            assert_eq!(op, 0);
        }
        if let Some(prev) = prev_op {
            assert!(
                op > prev,
                "derivations must follow flattened edit order: {op} <= {prev}"
            );
        }
        prev_op = Some(op);

        let pa = d["parents"][0].as_str().unwrap();
        let pb = d["parents"][1].as_str().unwrap();
        assert!(known_ids.contains(pa), "parent {pa} used before creation");
        assert!(known_ids.contains(pb), "parent {pb} used before creation");
        assert_eq!(d["weights"], json!([0.5, 0.5]));
        assert_eq!(
            d["inheritance"],
            json!({"kind": "inherited", "group": "core"})
        );

        let child = d["child"].as_str().unwrap();
        assert!(
            !known_ids.contains(child),
            "child {child} collided with existing id"
        );
        if idx == 0 {
            assert_eq!(sorted_pair(pa, pb), sorted_pair("a", "b"));
            first_mid = Some(child.to_owned());
        } else if first_mid
            .as_deref()
            .is_some_and(|mid| pa == mid || pb == mid)
        {
            second_level_count += 1;
        }
        known_ids.insert(child.to_owned());
    }
    assert!(
        second_level_count >= 2,
        "expected second-level splits referencing first midpoint, got {second_level_count}"
    );

    let accepted = accept(&mut s, &rev, &trial4);
    let (accepted_rev, accepted_id) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(accepted_rev, &trial4["candidate_revision"]);
    assert_eq!(front_rep(&mut s, accepted_rev), front_before);

    let accepted_groups =
        &bindings(&mut s, accepted_rev)["bindings"]["tables"]["rest"]["links"]["groups"];
    assert_eq!(accepted_groups, &draft4["next_table"]["links"]["groups"]);
    assert_eq!(accepted_groups[0]["cells"], json!([[3, 1]]));
    let core_particles = accepted_groups[0]["particles"].as_array().unwrap();
    assert_eq!(core_particles.len(), 2 + split_points);
    for id_str in &known_ids {
        assert!(
            core_particles.contains(&point(id_str)),
            "missing inherited particle {id_str} in core group"
        );
    }

    let pts = points(&mut s, accepted_rev);
    let pt_map = pts.as_object().unwrap();
    assert_eq!(pt_map.len(), 2 + split_points);
    assert_pos_near(pos3(&pts["a"]), [0.0, 0.0, 0.0], 1e-5, "original a");
    assert_pos_near(pos3(&pts["b"]), [4.0, 0.0, 0.0], 1e-5, "original b");
    for d in deriv4 {
        let child = d["child"].as_str().unwrap();
        let pa = pos3(&pts[d["parents"][0].as_str().unwrap()]);
        let pb = pos3(&pts[d["parents"][1].as_str().unwrap()]);
        let mid = [0, 1, 2].map(|i| (pa[i] + pb[i]) * 0.5);
        assert_pos_near(pos3(&pts[child]), mid, 1e-5, child);
    }
    for expected_x in [1.0, 2.0, 3.0] {
        assert!(
            pt_map.values().any(|sample| {
                let p = pos3(sample);
                (p[0] - expected_x).abs() < 1e-5 && p[1].abs() < 1e-5 && p[2].abs() < 1e-5
            }),
            "expected densified point at x = {expected_x}"
        );
    }

    // Post-accept paint reaches every inherited particle alongside the unchanged 2D cell.
    let painted_rgb = [180, 90, 45];
    let paint = send(
        &mut s,
        paint_trial(accepted_rev, accepted_id, "rest", "core", painted_rgb),
    )
    .unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
    assert_eq!(
        (
            &paint["identity_summary"]["changed_cells"],
            &paint["identity_summary"]["changed_particles"],
            &paint["identity_summary"]["surface_scope"],
        ),
        (&json!(1), &json!(2 + split_points), &json!("shared"))
    );
    let painted_rev = accept(&mut s, accepted_rev, &paint)["revision"].take();
    let app = send(
        &mut s,
        json!({
            "op": "identity_catalog",
            "revision": &painted_rev,
            "target": {"name": "rest", "group": "core"},
        }),
    )
    .unwrap()["appearance"]
        .take();
    assert_eq!(
        (&app["pixel_rgb"], &app["surface_rgb"]),
        (&json!(painted_rgb), &json!(painted_rgb))
    );

    // Repeating the same multi-pass densification in a fresh session is deterministic.
    let (mut s2, doc2, rev2) = open(&doc_raw);
    let t2 = groups_table(&doc2, None, &[("core", &[[3, 1]], &["a", "b"])]);
    let id2 = save(&mut s2, &rev2, "rest", t2.clone());
    let repeat = send(&mut s2, adapt(&rev2, &id2, surface4)).unwrap();
    assert_eq!(repeat["candidate_revision"], trial4["candidate_revision"]);
    assert_eq!(repeat["identity_summary"], trial4["identity_summary"]);
    assert_eq!(migration(&mut s2, &t2, &repeat), draft4);
    let accepted2 = accept(&mut s2, &rev2, &repeat);
    assert_eq!(
        (&accepted2["revision"], &accepted2["identity_id"]),
        (accepted_rev, accepted_id)
    );
    assert_eq!(points(&mut s2, &accepted2["revision"]), pts);
}

#[test]
fn optional_delta_stretches_endpoint_moves_unbound_follower_and_leaves_child_unbound() {
    let (mut s, doc, rev) = open(&raw(json!({
        "a": pt(0.0, 0.0, 0.79),
        "b": pt(1.0, 0.0, 0.79),
        // Unrelated point matching the legacy temporary motion name must not collide with adapt.
        "flow_motion.0": pt(10.0, 0.0, 0.79),
    })));
    let front_before = front_rep(&mut s, &rev);
    let collision_before = points(&mut s, &rev)["flow_motion.0"].clone();
    let t = groups_table(&doc, None, &[("core", &[[3, 1]], &["a"])]);
    let id = save(&mut s, &rev, "rest", t.clone());

    let delta = [-0.55_f64, 0.0, 0.0];
    let radius = 1.7_f64;
    let trial = send(
        &mut s,
        adapt(
            &rev,
            &id,
            json!({"radius": radius, "spacing": 0.75, "delta": delta}),
        ),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);

    let sum = &trial["identity_summary"];
    assert_eq!(
        (
            &sum["edit"]["kind"],
            &sum["changed_cells"],
            &sum["changed_particles"],
            &sum["surface_scope"],
            &sum["also_affected"],
        ),
        (
            &json!("adapt"),
            &json!(0),
            &json!(2),
            &json!("shared"),
            &json!([]),
        )
    );
    assert!(sum["adapt"].get("drawing").is_none());
    let surf = &sum["adapt"]["surface"];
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
            &json!(2),
            &json!(1),
            &json!(1),
            &json!(0),
            &json!(0),
            &json!(3),
            &json!(4),
            &json!(true),
        )
    );

    let draft = migration(&mut s, &t, &trial);
    assert_eq!(draft["issues"], json!([]));
    assert_eq!(draft["next_table"]["revision"], trial["candidate_revision"]);
    let patch = &draft["patches"]["ink"];
    assert_eq!(
        (
            &patch["retained"],
            &patch["added"],
            &patch["removed"],
            &patch["replaced"],
        ),
        (&json!(3), &json!(1), &json!(0), &json!(0))
    );
    let derivs = patch["derivations"].as_array().unwrap();
    assert_eq!(derivs.len(), 1);
    let d = &derivs[0];
    let child_id = d["child"].as_str().unwrap();
    assert!(
        !child_id.is_empty() && child_id != "a" && child_id != "b" && child_id != "flow_motion.0"
    );
    assert_eq!(
        sorted_pair(
            d["parents"][0].as_str().unwrap(),
            d["parents"][1].as_str().unwrap(),
        ),
        sorted_pair("a", "b")
    );
    assert_eq!(d["weights"], json!([0.5, 0.5]));
    assert_eq!(d["inheritance"], json!({"kind": "unbound"}));

    let accepted = accept(&mut s, &rev, &trial);
    let accepted_rev = &accepted["revision"];
    assert_eq!(accepted_rev, &trial["candidate_revision"]);
    assert_eq!(front_rep(&mut s, accepted_rev), front_before);

    // Original bound point stays in core while the unbound follower and midpoint stay unbound.
    let accepted_groups =
        &bindings(&mut s, accepted_rev)["bindings"]["tables"]["rest"]["links"]["groups"];
    assert_eq!(
        accepted_groups,
        &json!([{"id": "core", "cells": [[3, 1]], "particles": [point("a")]}])
    );

    let pts = points(&mut s, accepted_rev);
    let pt_map = pts.as_object().unwrap();
    assert_eq!(pt_map.len(), 4);
    assert!(
        pt_map.contains_key("a")
            && pt_map.contains_key("b")
            && pt_map.contains_key("flow_motion.0")
            && pt_map.contains_key(child_id)
    );
    assert_eq!(pts["flow_motion.0"], collision_before);

    let pos_a = pos3(&pts["a"]);
    let pos_b = pos3(&pts["b"]);
    let pos_child = pos3(&pts[child_id]);
    let expected_b = [1.0 + delta[0] * cubic_falloff(1.0, radius), 0.0, 0.0];
    assert_pos_near(pos_a, delta, 1e-5, "stretched endpoint a");
    assert_pos_near(pos_b, expected_b, 1e-4, "unbound follower b");
    assert_pos_near(
        pos_child,
        [0, 1, 2].map(|i| (pos_a[i] + pos_b[i]) * 0.5),
        1e-5,
        "midpoint child",
    );
}
