use serde_json::{json, Value};
use voxlet_authoring::portable::{Request, Session};

fn send(session: &mut Session, cmd: Value) -> Result<Value, String> {
    session
        .execute(serde_json::from_value(cmd).unwrap())
        .map(|out| out.result)
}

#[test]
fn portable_identity_import_flows_through_session_save_trial_accept_and_catalog() {
    let (base_rgb, painted_rgb) = ([16u8, 32, 48], [200u8, 80, 40]);
    // 4x1 offset plane (origin [1, 0]): two same-RGB samples with partial alpha and a gap.
    let plane = concat!("00000000", "10203080", "00000000", "102030ff");

    let req: Request = serde_json::from_value(json!({
        "op": "identity_import",
        "entity_id": "badge",
        "size": [4, 1],
        "input": {"kind": "layers", "layers": [plane]},
        "regions": [
            {"part": "layer0", "group": "left", "rect": [1, 0, 1, 1]},
            {"part": "layer0", "group": "right", "rect": [3, 0, 1, 1]},
        ],
    }))
    .unwrap();
    let imported = req.run().unwrap().result;
    let rev = imported["revision"].clone();
    let suggestion = &imported["identity_import"];
    assert_eq!(imported["partial_alpha"], 1);
    assert_eq!(suggestion["confirmed"], false);
    let tables = suggestion["tables"].as_array().unwrap();
    assert_eq!(tables.len(), 1);

    let mut session = Session::default();
    let text = imported["candidate"].to_string();
    send(
        &mut session,
        json!({"op": "append", "sequence": 0, "text": text}),
    )
    .unwrap();
    let opened = send(&mut session, json!({"op": "open", "revision": &rev})).unwrap();
    assert_eq!(opened["revision"], rev);

    // Import suggestions are unconfirmed and never auto-saved on open.
    let b = send(
        &mut session,
        json!({"op": "identity_bindings", "revision": &rev}),
    )
    .unwrap();
    assert_eq!(b.get("identity_id"), Some(&Value::Null));
    assert_eq!(b.get("bindings"), Some(&Value::Null));
    let c = send(
        &mut session,
        json!({"op": "identity_catalog", "revision": &rev}),
    )
    .unwrap();
    assert_eq!(c.get("identity_id"), Some(&Value::Null));
    assert_eq!(c["targets"], json!([]));

    let save = json!({
        "op": "save_identity", "base_revision": &rev, "name": "rest", "table": &tables[0],
    });
    let saved = send(&mut session, save).unwrap();
    let id = &saved["identity_id"];
    assert!(id.as_str().is_some_and(|s| !s.is_empty()));

    let left = json!({"name": "rest", "group": "left"});
    let trial = send(
        &mut session,
        json!({
            "op": "identity_trial", "base_revision": &rev, "identity_id": id,
            "target": &left, "edit": {"kind": "paint", "rgb": painted_rgb},
        }),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    let s = &trial["identity_summary"];
    assert_eq!((&s["target"], &s["identity_id"]), (&left, id));
    assert_eq!(
        (
            &s["changed_cells"],
            &s["changed_particles"],
            &s["surface_scope"],
            &s["also_affected"]
        ),
        (&json!(1), &json!(1), &json!("shared"), &json!([]))
    );

    let accept = json!({
        "op": "accept", "base_revision": &rev, "candidate_revision": &trial["candidate_revision"],
    });
    let accepted = send(&mut session, accept).unwrap();
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert_ne!(rev2, &rev);
    assert!(id2.as_str().is_some_and(|s| !s.is_empty()));
    assert!(send(
        &mut session,
        json!({"op": "identity_catalog", "revision": &rev})
    )
    .is_err());

    for (group, rgb) in [("left", painted_rgb), ("right", base_rgb)] {
        let cmd = json!({
            "op": "identity_catalog", "revision": rev2, "target": {"name": "rest", "group": group},
        });
        let entry = send(&mut session, cmd).unwrap();
        assert_eq!((&entry["revision"], &entry["identity_id"]), (rev2, id2));
        let app = &entry["appearance"];
        assert_eq!(
            (&app["pixel_rgb"], &app["surface_rgb"]),
            (&json!(rgb), &json!(rgb))
        );
    }
}

#[test]
fn portable_identity_deform_rebases_tile_and_preserves_sibling() {
    let (left_rgb, right_rgb, painted_rgb) = ([16u8, 32, 48], [64u8, 80, 96], [200u8, 80, 40]);
    // 6x3 plane starting inside canvas (origin [2, 1]): 2-px transparent left margin,
    // two semi-alpha target rows on x=2, 2-px gap, and an opaque sibling to the right at (5, 1).
    let plane = concat!(
        "00000000", "00000000", "00000000", "00000000", "00000000", "00000000", "00000000",
        "00000000", "10203080", "00000000", "00000000", "405060ff", "00000000", "00000000",
        "102030c0", "00000000", "00000000", "00000000",
    );

    let req: Request = serde_json::from_value(json!({
        "op": "identity_import",
        "entity_id": "banner",
        "size": [6, 3],
        "input": {"kind": "layers", "layers": [plane]},
        "regions": [
            {"part": "layer0", "group": "left", "rect": [2, 1, 1, 2]},
            {"part": "layer0", "group": "right", "rect": [5, 1, 1, 1]},
        ],
    }))
    .unwrap();
    let imported = req.run().unwrap().result;
    let rev = imported["revision"].clone();
    assert_eq!(imported["partial_alpha"], 2);
    let tables = imported["identity_import"]["tables"].as_array().unwrap();
    assert_eq!(tables.len(), 1);

    let mut session = Session::default();
    send(
        &mut session,
        json!({"op": "append", "sequence": 0, "text": imported["candidate"].to_string()}),
    )
    .unwrap();
    let opened = send(&mut session, json!({"op": "open", "revision": &rev})).unwrap();
    assert_eq!(
        opened["capabilities"]["identity_trial"],
        json!(["paint", "deform", "flow", "adapt", "coordinate", "relay"])
    );

    let saved = send(
        &mut session,
        json!({"op": "save_identity", "base_revision": &rev, "name": "rest", "table": &tables[0]}),
    )
    .unwrap();
    let id = &saved["identity_id"];

    let left = json!({"name": "rest", "group": "left"});
    let focused = send(
        &mut session,
        json!({"op": "identity_catalog", "revision": &rev, "target": &left}),
    )
    .unwrap();
    assert_eq!(
        focused["partition"],
        json!({
            "cell_bounds": [0, 0, 1, 2],
            "drawing_aliases": [],
            "surface_aliases": [],
        })
    );

    // Move top row left by 2 and bottom row left by 1; shift surface depth + shear_x.
    let deform = json!({
        "kind": "deform",
        "drawing": {"delta": [-2, 0], "shear_x": 1},
        "surface": {"delta": [0.0, 0.5, 0.0], "shear_x": 0.25},
    });
    let trial = send(
        &mut session,
        json!({
            "op": "identity_trial", "base_revision": &rev, "identity_id": id,
            "target": &left, "edit": &deform,
        }),
    )
    .unwrap();
    assert_eq!(trial["trial"]["eligible"], true);
    assert!(trial["trial"].get("mutations").is_none());
    assert!(trial["trial"]["generated_ops"]
        .as_u64()
        .is_some_and(|n| n > 0));
    let s = &trial["identity_summary"];
    assert_eq!((&s["target"], &s["identity_id"]), (&left, id));
    assert_eq!(s["edit"]["kind"], "deform");
    assert_eq!(
        (
            &s["changed_cells"],
            &s["changed_particles"],
            &s["surface_scope"],
            &s["also_affected"],
        ),
        (&json!(2), &json!(2), &json!("shared"), &json!([]))
    );

    // Draft is not active until accepted.
    let cand = &trial["candidate_revision"];
    assert!(send(
        &mut session,
        json!({"op": "identity_bindings", "revision": cand}),
    )
    .is_err());
    let still_base = send(
        &mut session,
        json!({"op": "identity_bindings", "revision": &rev}),
    )
    .unwrap();
    assert_eq!(still_base["identity_id"], *id);
    assert_eq!(
        still_base["bindings"]["tables"]["rest"]["links"]["groups"][0]["cells"],
        json!([[0, 0], [0, 1]])
    );
    assert_eq!(
        still_base["bindings"]["tables"]["rest"]["links"]["groups"][1]["cells"],
        json!([[3, 0]])
    );

    let accepted = send(
        &mut session,
        json!({"op": "accept", "base_revision": &rev, "candidate_revision": cand}),
    )
    .unwrap();
    let (rev2, id2) = (&accepted["revision"], &accepted["identity_id"]);
    assert_ne!(rev2, &rev);
    assert_ne!(id2, id);

    // New tile origin is [0, 1]: moved target and stationary sibling both rebase cleanly.
    let bindings2 = send(
        &mut session,
        json!({"op": "identity_bindings", "revision": rev2}),
    )
    .unwrap();
    assert_eq!(bindings2["identity_id"], *id2);
    assert_eq!(bindings2["bindings"]["pending"], json!({}));
    let table2 = &bindings2["bindings"]["tables"]["rest"];
    let groups2 = table2["links"]["groups"].as_array().unwrap();
    assert_eq!(groups2.len(), 2);
    assert_eq!(groups2[0]["id"], "left");
    assert_eq!(groups2[0]["cells"], json!([[0, 0], [1, 1]]));
    assert_eq!(
        groups2[0]["particles"],
        json!([
            {"kind": "point", "patch": "ink", "point_id": "p2_1"},
            {"kind": "point", "patch": "ink", "point_id": "p2_2"},
        ])
    );
    assert_eq!(groups2[1]["id"], "right");
    assert_eq!(groups2[1]["cells"], json!([[5, 0]]));
    assert_eq!(
        groups2[1]["particles"],
        json!([{"kind": "point", "patch": "ink", "point_id": "p5_1"}])
    );

    // Verify preserved semi-alpha, surface positions, and materials via source readback.
    let read_left = send(
        &mut session,
        json!({
            "op": "query", "revision": rev2,
            "request": {"op": "identity", "table": table2, "from": {"kind": "group", "id": "left"}},
        }),
    )
    .unwrap();
    let id_left = &read_left["evidence"]["identity"];
    assert_eq!(
        id_left["rgba"],
        json!([[16, 32, 48, 128], [16, 32, 48, 192]])
    );
    assert_eq!(id_left["materials"][0]["rgb"], json!(left_rgb));
    assert_eq!(id_left["materials"][1]["rgb"], json!(left_rgb));

    for (point_id, pos, rgb) in [
        ("p2_1", [-1.5f32, 0.5, 0.5], left_rgb),
        ("p2_2", [-1.25f32, 0.5, -0.5], left_rgb),
        ("p5_1", [1.5f32, 0.0, 0.5], right_rgb),
    ] {
        let pt = send(
            &mut session,
            json!({
                "op": "query", "revision": rev2,
                "request": {
                    "op": "source", "rep": "dots", "part": "layer0",
                    "patch": "ink", "point_id": point_id,
                },
            }),
        )
        .unwrap();
        let data = &pt["evidence"]["source"]["data"];
        assert_eq!(data["point"]["pos"], json!(pos));
        assert_eq!(data["material"]["rgb"], json!(rgb));
    }

    // Re-painting the moved target updates only `left` and leaves the sibling untouched.
    let paint_trial = send(
        &mut session,
        json!({
            "op": "identity_trial", "base_revision": rev2, "identity_id": id2,
            "target": &left, "edit": {"kind": "paint", "rgb": painted_rgb},
        }),
    )
    .unwrap();
    let rev3 = send(
        &mut session,
        json!({
            "op": "accept", "base_revision": rev2,
            "candidate_revision": &paint_trial["candidate_revision"],
        }),
    )
    .unwrap()["revision"]
        .clone();
    let bindings3 = send(
        &mut session,
        json!({"op": "identity_bindings", "revision": &rev3}),
    )
    .unwrap();
    let table3 = &bindings3["bindings"]["tables"]["rest"];
    for (group, rgba, rgb) in [
        (
            "left",
            json!([[200, 80, 40, 128], [200, 80, 40, 192]]),
            painted_rgb,
        ),
        ("right", json!([[64, 80, 96, 255]]), right_rgb),
    ] {
        let q = send(
            &mut session,
            json!({
                "op": "query", "revision": &rev3,
                "request": {"op": "identity", "table": table3, "from": {"kind": "group", "id": group}},
            }),
        )
        .unwrap();
        assert_eq!(q["evidence"]["identity"]["rgba"], rgba);
        let cat = send(
            &mut session,
            json!({
                "op": "identity_catalog", "revision": &rev3,
                "target": {"name": "rest", "group": group},
            }),
        )
        .unwrap();
        assert_eq!(
            (
                &cat["appearance"]["pixel_rgb"],
                &cat["appearance"]["surface_rgb"]
            ),
            (&json!(rgb), &json!(rgb))
        );
    }
}
