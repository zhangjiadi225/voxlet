use super::named::{accept, bindings, groups_table, open, paint_trial, save, send};
use super::{fixture, point};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_authoring::portable::Session;
use voxlet_compiler::{
    entity::{Document, Representation},
    pipelines::surface::{OrientedPoint, Shape},
};

const PATCH_RGB: [u8; 3] = [16, 32, 48];
const SEAM_RGB: [u8; 3] = [200, 40, 20];
const BASE_RADIUS: f32 = 0.7;
const GRADIENT_REG: f64 = 1e-4;
const DELTA: [f32; 3] = [0.0, -0.6, 0.0];
const FLOW_RADIUS: f32 = 3.0;
const FLOW_SPACING: f32 = 1.0;
const ORIGINALS: [&str; 9] = ["p0", "p1", "p2", "p3", "p4", "p5", "p6", "opp0", "opp1"];

fn setup_line(material_seam: bool) -> (Session, Value, Value, Value) {
    let mut raw = fixture();
    raw["parts"]["face"]["locked"] = json!([]);
    let mut points = serde_json::Map::new();
    for x in 0..7 {
        let mut pt =
            json!({"pos": [x as f32, 0.0, 0.0], "normal": [0.0, -1.0, 0.0], "radius": BASE_RADIUS});
        if material_seam && x >= 4 {
            pt["material"] = json!({"rgb": SEAM_RGB, "roughness": 0.75});
        }
        points.insert(format!("p{x}"), pt);
    }
    // Close opposite-facing sheet well within flow radius, disconnected by normal orientation.
    for (id, x) in [("opp0", 3.0_f32), ("opp1", 4.0_f32)] {
        points.insert(
            id.into(),
            json!({"pos": [x, 0.25, 0.0], "normal": [0.0, 1.0, 0.0], "radius": BASE_RADIUS}),
        );
    }
    let patch = &mut raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
    patch["shape"]["points"] = Value::Object(points);
    patch["strokes"] = json!([]);

    let (mut session, doc, rev) = open(&raw);
    let table = groups_table(
        &doc,
        None,
        &[("pin", &[[0, 0]], &["p1"]), ("target", &[[1, 0]], &["p3"])],
    );
    let id = save(&mut session, &rev, "rest", table.clone());
    (session, rev, table, id)
}

fn surface_flow(rev: &Value, id: &Value) -> Value {
    json!({
        "op": "identity_trial",
        "base_revision": rev,
        "identity_id": id,
        "target": {"name": "rest", "group": "target"},
        "edit": {"kind": "flow", "surface": {"delta": DELTA, "radius": FLOW_RADIUS, "spacing": FLOW_SPACING}},
    })
}

fn draft_migration(session: &mut Session, table: &Value, base: &Value, candidate: &Value) -> Value {
    send(
        session,
        json!({
            "op": "identity_draft",
            "scope": {"kind": "bindings", "table": table},
            "base_revision": base,
            "candidate_revision": candidate,
        }),
    )
    .unwrap()["evidence"]["identity_migration"]
        .take()
}

fn export_points(session: &mut Session, rev: &Value) -> BTreeMap<String, OrientedPoint> {
    let rev_str = rev.as_str().unwrap();
    let exported = session
        .execute(serde_json::from_value(json!({"op": "export", "revision": rev_str})).unwrap())
        .unwrap();
    let doc: Document =
        serde_json::from_slice(&exported.files[&format!("sources/{rev_str}.json")]).unwrap();
    let Some(Representation::Surface(model)) = doc.representations.get("solid") else {
        panic!("expected surface representation");
    };
    let Shape::Points { points } = &model.nodes["face"].patches["ink"].shape else {
        panic!("expected named points patch");
    };
    points.clone()
}

fn cubic_falloff(distance: f64, radius: f64) -> f64 {
    let t = (1.0 - distance / radius).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Expected normal and equal-area radius for a unit-spaced x-line point with rest normal (0,-1,0)
/// displaced along Y by `dy * w`, including the `GRADIENT_REG` Tikhonov term in tangent least squares.
fn flat_line_disc(w_left: f64, w_right: f64, dy: f64) -> ([f32; 3], f32) {
    let slope = dy * (w_right - w_left) / (2.0 * (1.0 + GRADIENT_REG));
    let area = 1.0_f64.hypot(slope);
    (
        [(slope / area) as f32, (-1.0 / area) as f32, 0.0],
        (f64::from(BASE_RADIUS) * area.sqrt()) as f32,
    )
}

fn mean_unit_normal(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    let sum = [0, 1, 2].map(|i| f64::from(a[i]) + f64::from(b[i]));
    let len = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
    sum.map(|v| (v / len) as f32)
}

fn assert_vec3_near(actual: [f32; 3], expected: [f32; 3], label: &str) {
    for i in 0..3 {
        assert!(
            (actual[i] - expected[i]).abs() < 1e-5,
            "{label} axis {i}: expected {}, got {}",
            expected[i],
            actual[i]
        );
    }
}

fn assert_disc_near(pt: &OrientedPoint, normal: [f32; 3], radius: f32, label: &str) {
    assert_vec3_near(pt.normal, normal, &format!("{label} normal"));
    assert!(
        (pt.radius - radius).abs() < 1e-5,
        "{label} radius: expected {radius}, got {}",
        pt.radius
    );
}

fn sorted_pair(a: &str, b: &str) -> [String; 2] {
    if a <= b {
        [a.to_owned(), b.to_owned()]
    } else {
        [b.to_owned(), a.to_owned()]
    }
}

fn verify_derivations(
    derivations: &[Value],
    points: &BTreeMap<String, OrientedPoint>,
) -> BTreeMap<[String; 2], String> {
    let mut pairs = BTreeMap::new();
    for d in derivations {
        assert_eq!(d["weights"], json!([0.5, 0.5]));
        assert_eq!(d["inheritance"], json!({"kind": "unbound"}));
        let child_id = d["child"].as_str().unwrap();
        assert!(
            !ORIGINALS.contains(&child_id),
            "derived child {child_id} collided with original id"
        );
        let (pa, pb) = (
            d["parents"][0].as_str().unwrap(),
            d["parents"][1].as_str().unwrap(),
        );
        let (child, a, b) = (&points[child_id], &points[pa], &points[pb]);
        assert_vec3_near(
            child.pos,
            [0, 1, 2].map(|i| (a.pos[i] + b.pos[i]) * 0.5),
            child_id,
        );
        assert_disc_near(
            child,
            mean_unit_normal(a.normal, b.normal),
            a.radius.min(b.radius),
            child_id,
        );
        pairs.insert(sorted_pair(pa, pb), child_id.to_owned());
    }
    pairs
}

#[test]
fn surface_flow_falloff_refinement_pins_and_determinism() {
    let (mut session, rev, table, id) = setup_line(false);
    let trial = send(&mut session, surface_flow(&rev, &id)).unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    assert!(trial["trial"].get("mutations").is_none());

    let summary = &trial["identity_summary"];
    assert_eq!(
        (
            &summary["edit"]["kind"],
            &summary["changed_cells"],
            &summary["changed_particles"],
            &summary["surface_scope"],
            &summary["also_affected"]
        ),
        (
            &json!("flow"),
            &json!(0),
            &json!(4),
            &json!("shared"),
            &json!([])
        )
    );
    assert!(summary["flow"].get("drawing").is_none());
    let surf_stats = &summary["flow"]["surface"];
    assert_eq!(
        (
            &surf_stats["followers"],
            &surf_stats["skipped_material_edges"]
        ),
        (&json!(3), &json!(0))
    );
    let added_points = surf_stats["added_points"].as_u64().unwrap() as usize;
    assert!(
        added_points >= 3,
        "expected stretched interior edges to refine, got {added_points}"
    );

    let candidate = &trial["candidate_revision"];
    let draft = draft_migration(&mut session, &table, &rev, candidate);
    assert_eq!(draft["issues"], json!([]));
    assert_eq!(draft["next_table"]["revision"], *candidate);
    let patch_report = &draft["patches"]["ink"];
    assert_eq!(
        (
            &patch_report["retained"],
            &patch_report["added"],
            &patch_report["removed"],
            &patch_report["replaced"],
            &patch_report["unconfirmed"]
        ),
        (
            &json!(9),
            &json!(added_points),
            &json!(0),
            &json!(0),
            &json!(0)
        )
    );
    let derivations = patch_report["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), added_points);

    let accepted = accept(&mut session, &rev, &trial);
    let (accepted_rev, accepted_id) = (&accepted["revision"], &accepted["identity_id"]);
    assert_eq!(accepted_rev, candidate);

    // No mixed-ownership or unbound child may enter any confirmed binding group.
    let accepted_table = bindings(&mut session, accepted_rev)["bindings"]["tables"]["rest"].take();
    assert_eq!(
        accepted_table["links"]["groups"],
        draft["next_table"]["links"]["groups"]
    );
    assert_eq!(
        accepted_table["links"]["groups"],
        json!([
            {"id": "pin", "cells": [[0, 0]], "particles": [point("p1")]},
            {"id": "target", "cells": [[1, 0]], "particles": [point("p3")]},
        ])
    );

    let points = export_points(&mut session, accepted_rev);
    assert_eq!(points.len(), ORIGINALS.len() + added_points);
    for orig in ORIGINALS {
        assert!(points.contains_key(orig), "missing original point {orig}");
    }

    let dy = f64::from(DELTA[1]);
    let w1 = cubic_falloff(1.0, f64::from(FLOW_RADIUS));
    let w2 = cubic_falloff(2.0, f64::from(FLOW_RADIUS));
    assert_vec3_near(points["p3"].pos, [3.0, DELTA[1], 0.0], "target p3");
    assert_vec3_near(
        points["p2"].pos,
        [2.0, (dy * w1) as f32, 0.0],
        "follower p2",
    );
    assert_vec3_near(
        points["p4"].pos,
        [4.0, (dy * w1) as f32, 0.0],
        "follower p4",
    );
    assert_vec3_near(
        points["p5"].pos,
        [5.0, (dy * w2) as f32, 0.0],
        "follower p5",
    );
    // Pinned sibling inside radius, radius-boundary endpoints, and opposite sheet stay stationary.
    for (id, pos, normal) in [
        ("p0", [0.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ("p1", [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ("p6", [6.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ("opp0", [3.0, 0.25, 0.0], [0.0, 1.0, 0.0]),
        ("opp1", [4.0, 0.25, 0.0], [0.0, 1.0, 0.0]),
    ] {
        assert_eq!(points[id].pos, pos, "{id} moved unexpectedly");
        assert_eq!(
            points[id].normal, normal,
            "{id} normal changed unexpectedly"
        );
        assert_eq!(
            points[id].radius, BASE_RADIUS,
            "{id} radius changed unexpectedly"
        );
    }

    // p3 has symmetric neighbors (w1 on both sides) so its tangent gradient is zero.
    assert_eq!(points["p3"].normal, [0.0, -1.0, 0.0]);
    assert_eq!(points["p3"].radius, BASE_RADIUS);
    // Nonzero tangent gradient on p2, p4, p5 tilts the normal and increases equal-area radius.
    for (id, w_left, w_right) in [("p2", 0.0, 1.0), ("p4", 1.0, w2), ("p5", w1, 0.0)] {
        let (exp_n, exp_r) = flat_line_disc(w_left, w_right, dy);
        assert!(
            points[id].radius > BASE_RADIUS,
            "{id}: expected equal-area radius > {BASE_RADIUS}"
        );
        assert_disc_near(&points[id], exp_n, exp_r, id);
    }

    let refined_pairs = verify_derivations(derivations, &points);
    for expected in [
        sorted_pair("p2", "p3"),
        sorted_pair("p3", "p4"),
        sorted_pair("p4", "p5"),
    ] {
        assert!(
            refined_pairs.contains_key(&expected),
            "expected stretched edge {expected:?} to refine"
        );
    }
    for forbidden in [
        sorted_pair("p0", "p1"),
        sorted_pair("p1", "p2"),
        sorted_pair("opp0", "opp1"),
    ] {
        assert!(
            !refined_pairs.contains_key(&forbidden),
            "protected or disconnected edge {forbidden:?} must not refine"
        );
    }

    // Accepted bindings remain queryable and usable for subsequent named edits.
    let read = send(
        &mut session,
        json!({
            "op": "query",
            "revision": accepted_rev,
            "request": {"op": "identity", "table": &accepted_table, "from": {"kind": "group", "id": "target"}},
        }),
    )
    .unwrap();
    assert_eq!(
        read["evidence"]["identity"]["group"]["particles"],
        json!([point("p3")])
    );
    let paint = send(
        &mut session,
        paint_trial(accepted_rev, accepted_id, "rest", "target", [30, 60, 90]),
    )
    .unwrap();
    assert_eq!(paint["trial"]["eligible"], true);
    assert_eq!(paint["identity_summary"]["changed_particles"], json!(1));

    // Repeating the same flow in a fresh session is deterministic.
    let (mut session2, rev2, _, id2) = setup_line(false);
    let trial2 = send(&mut session2, surface_flow(&rev2, &id2)).unwrap();
    assert_eq!(trial2["candidate_revision"], trial["candidate_revision"]);
    assert_eq!(trial2["identity_summary"], trial["identity_summary"]);
    let accepted2 = accept(&mut session2, &rev2, &trial2);
    assert_eq!(
        (&accepted2["revision"], &accepted2["identity_id"]),
        (accepted_rev, accepted_id)
    );
    let points2 = export_points(&mut session2, &accepted2["revision"]);
    assert_eq!(points2.len(), points.len());
    for (k, p1) in &points {
        let p2 = &points2[k];
        assert_eq!(p1.pos.map(f32::to_bits), p2.pos.map(f32::to_bits));
        assert_eq!(p1.normal.map(f32::to_bits), p2.normal.map(f32::to_bits));
        assert_eq!(p1.radius.to_bits(), p2.radius.to_bits());
    }
}

#[test]
fn surface_flow_skips_material_seam_edges() {
    let (mut session, rev, table, id) = setup_line(true);
    let trial = send(&mut session, surface_flow(&rev, &id)).unwrap();
    assert_eq!(trial["trial"]["eligible"], true);

    let summary = &trial["identity_summary"];
    assert_eq!(summary["changed_particles"], json!(4));
    let surf_stats = &summary["flow"]["surface"];
    assert_eq!(
        (
            &surf_stats["followers"],
            &surf_stats["skipped_material_edges"]
        ),
        (&json!(3), &json!(1))
    );
    let added_points = surf_stats["added_points"].as_u64().unwrap() as usize;
    assert!(added_points >= 2);

    let draft = draft_migration(&mut session, &table, &rev, &trial["candidate_revision"]);
    assert_eq!(draft["issues"], json!([]));
    let derivations = draft["patches"]["ink"]["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), added_points);

    let accepted_rev = accept(&mut session, &rev, &trial)["revision"].take();
    let points = export_points(&mut session, &accepted_rev);

    // Followers across the material seam still deform by exact cubic falloff and disc transport.
    let dy = f64::from(DELTA[1]);
    let w1 = cubic_falloff(1.0, f64::from(FLOW_RADIUS));
    let w2 = cubic_falloff(2.0, f64::from(FLOW_RADIUS));
    assert_vec3_near(
        points["p4"].pos,
        [4.0, (dy * w1) as f32, 0.0],
        "seam follower p4",
    );
    assert_vec3_near(
        points["p5"].pos,
        [5.0, (dy * w2) as f32, 0.0],
        "seam follower p5",
    );
    let (exp_n4, exp_r4) = flat_line_disc(1.0, w2, dy);
    assert_disc_near(&points["p4"], exp_n4, exp_r4, "seam follower p4");
    assert_eq!(points["p1"].pos, [1.0, 0.0, 0.0]);
    assert_eq!(points["opp0"].pos, [3.0, 0.25, 0.0]);

    let refined_pairs = verify_derivations(derivations, &points);
    assert!(
        !refined_pairs.contains_key(&sorted_pair("p3", "p4")),
        "material seam edge (p3, p4) must be skipped"
    );
    let left_child = &points[&refined_pairs[&sorted_pair("p2", "p3")]];
    assert_eq!(
        left_child.material.map(|m| m.rgb).unwrap_or(PATCH_RGB),
        PATCH_RGB
    );
    let right_child = &points[&refined_pairs[&sorted_pair("p4", "p5")]];
    assert_eq!(
        right_child.material.map(|m| m.rgb).unwrap_or(PATCH_RGB),
        SEAM_RGB
    );
}
