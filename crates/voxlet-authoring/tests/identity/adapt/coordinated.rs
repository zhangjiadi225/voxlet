use super::*;

fn coordinate(
    rev: &Value,
    id: &Value,
    target: (&str, &str),
    members: &[(&str, &str)],
    drawing: Option<Value>,
    surface: Option<Value>,
) -> Value {
    let mut edit = json!({
        "kind": "coordinate",
        "members": members.iter().map(|(n, g)| json!({"name": n, "group": g})).collect::<Vec<_>>(),
    });
    if let Some(d) = drawing {
        edit["drawing"] = d;
    }
    if let Some(s) = surface {
        edit["surface"] = s;
    }
    json!({
        "op": "identity_trial", "base_revision": rev, "identity_id": id,
        "target": {"name": target.0, "group": target.1}, "edit": edit,
    })
}

fn appearance(session: &mut Session, rev: &Value, name: &str, group: &str) -> Value {
    send(
        session,
        json!({"op": "identity_catalog", "revision": rev, "target": {"name": name, "group": group}}),
    )
    .unwrap()["appearance"]
        .take()
}

fn assert_pos_near(sample: &Value, expected: [f64; 3], label: &str) {
    let coords = sample["pos"].as_array().unwrap();
    assert_eq!(coords.len(), 3);
    for (axis, (actual, want)) in coords.iter().zip(expected).enumerate() {
        let got = actual.as_f64().unwrap();
        assert!(
            (got - want).abs() < 1e-4,
            "{label}[{axis}]: expected {want}, got {got}"
        );
    }
}

#[test]
fn coordinated_surface_and_drawing_flow_preserves_identities_and_pins() {
    let (mut s, doc, rev) = open(&raw(json!({
        "l": pt(0.0, 0.0, 0.7), "m": pt(1.0, 0.0, 0.7),
        "r": pt(2.0, 0.0, 0.7), "p": pt(3.0, 0.0, 0.7),
    })));
    let before_pts = points(&mut s, &rev);
    let t = groups_table(
        &doc,
        None,
        &[
            ("left", &[[2, 1]], &["l"]),
            ("right", &[[4, 1]], &["r"]),
            ("pin", &[[7, 1]], &["p"]),
        ],
    );
    let id = save(&mut s, &rev, "rest", t.clone());

    let trial = send(
        &mut s,
        coordinate(
            &rev,
            &id,
            ("rest", "left"),
            &[("rest", "right")],
            Some(json!({"delta": [1, 0], "radius": 3})),
            Some(json!({"delta": [0.2, 0.0, 0.0], "radius": 2.0, "spacing": 2.0})),
        ),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);

    let sum = &trial["identity_summary"];
    let member_list = json!([{"name": "rest", "group": "right"}]);
    assert_eq!(
        (
            &sum["edit"]["kind"],
            &sum["changed_particles"],
            &sum["surface_scope"],
            &sum["also_affected"]
        ),
        (
            &json!("coordinate"),
            &json!(3),
            &json!("shared"),
            &member_list
        )
    );
    assert!(sum["changed_cells"].as_u64().unwrap() > 2);

    let coord = &sum["coordinate"];
    assert_eq!(coord["members"], member_list);
    assert!(coord["drawing"]["followers"].as_u64().unwrap() > 0);
    assert!(coord["drawing"]["resampled_cells"].as_u64().unwrap() > 0);
    assert_eq!(coord["drawing"]["target_cells_after"], json!(2));

    let surf = &coord["surface"];
    assert_eq!(
        (
            &surf["followers"],
            &surf["added_points"],
            &surf["skipped_material_edges"],
            &surf["checked_links"]
        ),
        (&json!(1), &json!(0), &json!(0), &json!(3))
    );
    let strain = surf["max_observed_strain"].as_f64().unwrap();
    assert!((strain - 0.2).abs() < 1e-4, "unexpected strain {strain}");

    // Migration tracks exact 2D moves and keeps all three identities separate.
    let draft = migration(&mut s, &t, &trial);
    assert_eq!(draft["issues"], json!([]));
    assert_eq!(draft["next_table"]["revision"], trial["candidate_revision"]);
    let expected_groups = json!([
        {"id": "left", "cells": [[3, 1]], "particles": [point("l")]},
        {"id": "right", "cells": [[5, 1]], "particles": [point("r")]},
        {"id": "pin", "cells": [[7, 1]], "particles": [point("p")]},
    ]);
    assert_eq!(draft["next_table"]["links"]["groups"], expected_groups);

    let accepted = accept(&mut s, &rev, &trial);
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(rev2, &trial["candidate_revision"]);
    let after_bindings = bindings(&mut s, rev2)["bindings"].take();
    assert_eq!(after_bindings["pending"], json!({}));
    assert_eq!(
        after_bindings["tables"]["rest"]["links"]["groups"],
        expected_groups
    );

    // Shared unbound follower "m" moves once by 0.5 * delta = 0.1, not twice; pin stays fixed.
    let after_pts = points(&mut s, rev2);
    assert_pos_near(&after_pts["l"], [0.2, 0.0, 0.0], "left core");
    assert_pos_near(&after_pts["m"], [1.1, 0.0, 0.0], "shared follower");
    assert_pos_near(&after_pts["r"], [2.2, 0.0, 0.0], "right core");
    assert_eq!(after_pts["p"], before_pts["p"]);

    // Follow-up named paint affects only the second group.
    let left_before = appearance(&mut s, rev2, "rest", "left");
    let pin_before = appearance(&mut s, rev2, "rest", "pin");
    let rgb = [200, 90, 40];
    let paint = send(&mut s, paint_trial(rev2, id2, "rest", "right", rgb)).unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
    assert_eq!(
        (
            &paint["identity_summary"]["changed_cells"],
            &paint["identity_summary"]["changed_particles"],
            &paint["identity_summary"]["also_affected"]
        ),
        (&json!(1), &json!(1), &json!([]))
    );
    let rev3 = accept(&mut s, rev2, &paint)["revision"].take();
    let right_after = appearance(&mut s, &rev3, "rest", "right");
    let left_after = appearance(&mut s, &rev3, "rest", "left");
    let pin_after = appearance(&mut s, &rev3, "rest", "pin");
    assert_eq!(
        (&right_after["pixel_rgb"], &right_after["surface_rgb"]),
        (&json!(rgb), &json!(rgb))
    );
    assert_eq!(
        (&left_after["pixel_rgb"], &left_after["surface_rgb"]),
        (&left_before["pixel_rgb"], &left_before["surface_rgb"])
    );
    assert_eq!(
        (&pin_after["pixel_rgb"], &pin_after["surface_rgb"]),
        (&pin_before["pixel_rgb"], &pin_before["surface_rgb"])
    );
    // Painting right replaces the shared live drawing for the rest beat, advancing source_frame together.
    let frame_before = left_before["source_frame"].as_u64().unwrap();
    assert_eq!(pin_before["source_frame"].as_u64(), Some(frame_before));
    let frame_after = right_after["source_frame"].as_u64().unwrap();
    assert!(frame_after > frame_before);
    assert_eq!(left_after["source_frame"].as_u64(), Some(frame_after));
    assert_eq!(pin_after["source_frame"].as_u64(), Some(frame_after));

    let post_paint_bindings = bindings(&mut s, &rev3)["bindings"].take();
    assert_eq!(post_paint_bindings["pending"], json!({}));
    assert_eq!(
        post_paint_bindings["tables"]["rest"]["links"]["groups"],
        expected_groups
    );
}

#[test]
fn cross_slot_surface_coordinate_survives_and_is_order_invariant() {
    let doc_raw = raw(json!({
        "a": pt(0.0, 0.0, 0.7), "ab": pt(1.0, 0.0, 0.7), "b": pt(2.0, 0.0, 0.7),
        "bc": pt(3.0, 0.0, 0.7), "c": pt(4.0, 0.0, 0.7), "pin": pt(5.0, 0.0, 0.7),
    }));
    let surface = json!({"delta": [0.0, -0.2, 0.0], "radius": 2.0, "spacing": 2.0});

    let run = |primary: (&str, &str), members: &[(&str, &str)]| {
        let (mut s, doc, rev) = open(&doc_raw);
        let before_pin = points(&mut s, &rev)["pin"].clone();
        save(
            &mut s,
            &rev,
            "left",
            groups_table(&doc, None, &[("g_a", &[[1, 1]], &["a"])]),
        );
        save(
            &mut s,
            &rev,
            "mid",
            groups_table(&doc, None, &[("g_b", &[[3, 1]], &["b"])]),
        );
        save(
            &mut s,
            &rev,
            "right",
            groups_table(&doc, None, &[("g_c", &[[5, 1]], &["c"])]),
        );
        let id = save(
            &mut s,
            &rev,
            "pin_slot",
            groups_table(&doc, None, &[("pin", &[[7, 1]], &["pin"])]),
        );

        let trial = send(
            &mut s,
            coordinate(&rev, &id, primary, members, None, Some(surface.clone())),
        )
        .unwrap();
        assert_eq!(trial["trial"]["eligible"], true);
        let sum = &trial["identity_summary"];
        let expected_members: Value = members
            .iter()
            .map(|(n, g)| json!({"name": n, "group": g}))
            .collect();
        assert_eq!(
            (
                &sum["changed_cells"],
                &sum["changed_particles"],
                &sum["surface_scope"],
                &sum["also_affected"],
                &sum["coordinate"]["members"]
            ),
            (
                &json!(0),
                &json!(5),
                &json!("shared"),
                &expected_members,
                &expected_members
            )
        );
        assert!(sum["coordinate"].get("drawing").is_none());

        let accepted = accept(&mut s, &rev, &trial);
        let rev2 = accepted["revision"].clone();
        let after_pts = points(&mut s, &rev2);
        assert_eq!(after_pts["pin"], before_pin);
        let mut after_bindings = bindings(&mut s, &rev2)["bindings"].take();
        assert_eq!(after_bindings["pending"], json!({}));
        (trial, accepted, after_pts, after_bindings["tables"].take())
    };

    let (t1, acc1, pts1, tables1) = run(("left", "g_a"), &[("mid", "g_b"), ("right", "g_c")]);
    let (t2, acc2, pts2, tables2) = run(("right", "g_c"), &[("left", "g_a"), ("mid", "g_b")]);

    // Candidate revision, geometry, bindings and surface summary are invariant to member order.
    assert_eq!(t1["candidate_revision"], t2["candidate_revision"]);
    assert_eq!(
        t1["identity_summary"]["coordinate"]["surface"],
        t2["identity_summary"]["coordinate"]["surface"]
    );
    assert_eq!(
        (&acc1["revision"], &acc1["identity_id"]),
        (&acc2["revision"], &acc2["identity_id"])
    );
    assert_eq!((&pts1, &tables1), (&pts2, &tables2));

    let surf = &t1["identity_summary"]["coordinate"]["surface"];
    assert_eq!(
        (
            &surf["followers"],
            &surf["added_points"],
            &surf["skipped_material_edges"],
            &surf["checked_links"]
        ),
        (&json!(2), &json!(0), &json!(0), &json!(5))
    );
    let expected_strain = 1.04_f64.sqrt() - 1.0;
    let strain = surf["max_observed_strain"].as_f64().unwrap();
    assert!(
        (strain - expected_strain).abs() < 1e-4,
        "expected strain ~{expected_strain}, got {strain}"
    );

    for (id, pos) in [
        ("a", [0.0, -0.2, 0.0]),
        ("ab", [1.0, -0.1, 0.0]),
        ("b", [2.0, -0.2, 0.0]),
        ("bc", [3.0, -0.1, 0.0]),
        ("c", [4.0, -0.2, 0.0]),
    ] {
        assert_pos_near(&pts1[id], pos, id);
    }
    for (slot, group, cell, pt_id) in [
        ("left", "g_a", [1, 1], "a"),
        ("mid", "g_b", [3, 1], "b"),
        ("right", "g_c", [5, 1], "c"),
        ("pin_slot", "pin", [7, 1], "pin"),
    ] {
        assert_eq!(
            tables1[slot]["links"]["groups"],
            json!([{"id": group, "cells": [cell], "particles": [point(pt_id)]}])
        );
    }
}
