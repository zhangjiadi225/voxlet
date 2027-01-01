use super::*;
use crate::lookup;
use voxlet_authoring::{
    guard::{Mutation, Policy, Trial},
    query::Query,
};
use voxlet_compiler::entity::Representation;

fn inspect(doc: &Document, scope: &Value, transition: Value) -> Result<Value, String> {
    let query: Query = serde_json::from_value(
        json!({"op": "identity_migration", "scope": scope, "transition": transition}),
    )
    .unwrap();
    Ok(query.run(doc, &Policy::default())?["evidence"]["identity_migration"].take())
}

fn edits(ops: Value) -> Value {
    json!({"kind": "edits", "changes": [{"rep": "solid", "ops": ops}]})
}

fn change(doc: &Document, transition: &Value) -> Trial {
    let changes: Vec<Mutation> = serde_json::from_value(transition["changes"].clone()).unwrap();
    Policy::default().trial(doc, &changes).unwrap()
}

fn scope(doc: &Document, entries: &[GroupSpec<'_>]) -> Value {
    json!({"kind": "bindings", "table": groups_table(doc, None, entries)})
}

fn update_point(point_id: &str, point: Value) -> Value {
    json!({"op": "update_point", "part": "face", "patch": "ink", "point_id": point_id, "point": point})
}

fn collapse_edge(keep: &str, remove: &str) -> Value {
    json!({"op": "collapse_edge", "part": "face", "patch": "ink", "keep": keep, "remove": remove})
}

fn repair_gap(point_id: &str, parents: [&str; 2], witnesses: [&str; 2]) -> Value {
    json!({
        "op": "repair_gap",
        "part": "face",
        "patch": "ink",
        "point_id": point_id,
        "parents": parents,
        "witnesses": witnesses,
    })
}

fn diamond_raw() -> Value {
    // Opposed parents l/r (distance 2.0 > 2*0.75) enclosed by witnesses t/b (each sqrt(2) <= 1.5).
    raw(json!({
        "l": pt(0.0, 1.0, 0.75),
        "r": pt(2.0, 1.0, 0.75),
        "t": pt(1.0, 2.0, 0.75),
        "b": pt(1.0, 0.0, 0.75),
        "far": pt(5.0, 2.0, 0.75),
    }))
}

fn pair_raw() -> Value {
    raw(json!({
        "a": pt(0.0, 0.0, 0.6),
        "b": pt(0.4, 0.0, 0.6),
        "c": pt(1.2, 0.0, 0.6),
    }))
}

#[test]
fn repair_gap_inherits_same_owner_tracks_witnesses_and_skips_mixed_or_unbound() {
    let doc: Document = serde_json::from_value(diamond_raw()).unwrap();

    // Direct compiler Patch::gap_midpoint contract: Some on valid gap, None on unsupported, Err on invalid source.
    let Representation::Surface(model) = &doc.representations["solid"] else {
        panic!("expected surface representation");
    };
    let ink = &model.nodes["face"].patches["ink"];
    let mid = ink.gap_midpoint(["l", "r"], ["t", "b"]).unwrap().unwrap();
    assert_eq!(mid.pos, [1.0, 0.0, 1.0]);
    assert_eq!(mid.normal, [0.0, -1.0, 0.0]);
    assert!(ink
        .gap_midpoint(["l", "r"], ["t", "far"])
        .unwrap()
        .is_none());
    assert!(ink.gap_midpoint(["l", "missing"], ["t", "b"]).is_err());
    assert!(model.nodes["face"].patches["back"]
        .gap_midpoint(["l", "r"], ["t", "b"])
        .is_err());

    let all_same = scope(&doc, &[("core", &[[0, 0]], &["l", "r", "t", "b"])]);
    let mut transition = edits(json!([
        update_point("far", pt(5.2, 2.0, 0.75)),
        repair_gap("mid", ["l", "r"], ["t", "b"]),
    ]));
    let trial = change(&doc, &transition);
    assert!(trial.eligible);
    transition["candidate_revision"] = json!(trial.after.revision);

    let report = inspect(&doc, &all_same, transition).unwrap();
    let patch = &report["patches"]["ink"];
    assert_eq!(patch["retained"], 5);
    assert_eq!(patch["added"], 1);
    assert_eq!(patch["removed"], 0);
    assert!(patch.get("collapses").is_none());

    let derivations = patch["derivations"].as_array().unwrap();
    assert_eq!(derivations.len(), 1);
    assert_eq!(derivations[0]["operation"], 1);
    assert_eq!(derivations[0]["child"], "mid");
    assert_eq!(derivations[0]["parents"], json!(["l", "r"]));
    assert_eq!(derivations[0]["witnesses"], json!(["t", "b"]));
    assert_eq!(derivations[0]["weights"], json!([0.5, 0.5]));
    assert_eq!(
        derivations[0]["inheritance"],
        json!({"kind": "inherited", "group": "core"})
    );

    let pts = &json!(&trial.candidate)["representations"]["solid"]["nodes"]["face"]["patches"]
        ["ink"]["shape"]["points"];
    assert_eq!(pts["mid"]["pos"], json!([1.0, 0.0, 1.0]));
    assert_eq!(pts["mid"]["normal"], json!([0.0, -1.0, 0.0]));

    let next = &report["next_table"];
    assert_eq!(next["revision"], trial.candidate.revision().unwrap());
    let linked = lookup(
        &trial.candidate,
        next,
        json!({"kind": "surface", "particle": point("mid")}),
        None,
    )
    .unwrap();
    assert_eq!(linked["group"]["id"], "core");
    assert_eq!(linked["group"]["particles"].as_array().unwrap().len(), 5);

    // Parents share "core" but witness "b" belongs to "other" -> different_groups, child not claimed.
    let mixed = scope(
        &doc,
        &[
            ("core", &[[0, 0]], &["l", "r", "t"]),
            ("other", &[[1, 0]], &["b"]),
        ],
    );
    let mixed_report = inspect(
        &doc,
        &mixed,
        edits(json!([repair_gap("mid", ["l", "r"], ["t", "b"])])),
    )
    .unwrap();
    assert_eq!(
        mixed_report["patches"]["ink"]["derivations"][0]["inheritance"]["kind"],
        "different_groups"
    );
    assert_eq!(mixed_report["next_table"]["links"], mixed["table"]["links"]);

    // Witness "b" is unbound -> child stays unbound.
    let unbound = scope(&doc, &[("core", &[[0, 0]], &["l", "r", "t"])]);
    let unbound_report = inspect(
        &doc,
        &unbound,
        edits(json!([repair_gap("mid", ["l", "r"], ["t", "b"])])),
    )
    .unwrap();
    assert_eq!(
        unbound_report["patches"]["ink"]["derivations"][0]["inheritance"]["kind"],
        "unbound"
    );
    assert_eq!(
        unbound_report["next_table"]["links"],
        unbound["table"]["links"]
    );

    // Wire compatibility: refine_edge omits both optional collapses and witnesses fields.
    let pair_doc: Document = serde_json::from_value(pair_raw()).unwrap();
    let pair_scope = scope(&pair_doc, &[("core", &[[0, 0]], &["a", "b"])]);
    let refined = inspect(
        &pair_doc,
        &pair_scope,
        edits(json!([{"op": "refine_edge", "part": "face", "patch": "ink", "point_id": "m", "parents": ["a", "b"]}])),
    )
    .unwrap();
    assert!(refined["patches"]["ink"].get("collapses").is_none());
    assert!(refined["patches"]["ink"]["derivations"][0]
        .get("witnesses")
        .is_none());
}

#[test]
fn repair_gap_rejects_malformed_perimeter_invalid_ids_locks_mixed_material_and_forged_geometry() {
    let mut raw_doc = diamond_raw();
    // Both t1 and t2 link to l and r, but sit on the same +z side rather than enclosing the gap.
    raw_doc["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"]
        ["t1"] = pt(0.9, 1.9, 0.75);
    raw_doc["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"]
        ["t2"] = pt(1.1, 1.9, 0.75);
    let doc: Document = serde_json::from_value(raw_doc.clone()).unwrap();
    let s = scope(&doc, &[("core", &[[0, 0]], &["l", "r", "t", "b"])]);
    let valid = repair_gap("mid", ["l", "r"], ["t", "b"]);

    // Malformed perimeters and invalid/duplicate IDs.
    for bad in [
        repair_gap("", ["l", "r"], ["t", "b"]),
        repair_gap("bad/id", ["l", "r"], ["t", "b"]),
        repair_gap("..", ["l", "r"], ["t", "b"]),
        repair_gap("l", ["l", "r"], ["t", "b"]),
        repair_gap("mid", ["l", "missing"], ["t", "b"]),
        repair_gap("mid", ["l", "r"], ["t", "missing"]),
        repair_gap("mid", ["l", "l"], ["t", "b"]),
        repair_gap("mid", ["l", "r"], ["t", "t"]),
        repair_gap("mid", ["l", "r"], ["l", "b"]),
        repair_gap("mid", ["l", "r"], ["t", "far"]),
        repair_gap("mid", ["l", "r"], ["t1", "t2"]),
    ] {
        assert!(
            inspect(&doc, &s, edits(json!([bad.clone()]))).is_err(),
            "expected repair_gap to fail: {bad}"
        );
    }
    assert!(inspect(&doc, &s, edits(json!([valid.clone(), valid.clone()]))).is_err());

    // Erased witness rejected.
    let mut erased_raw = diamond_raw();
    erased_raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["strokes"] = json!([
        {"id": "hide_t", "region": {"kind": "point", "id": "t"}, "effect": {"kind": "erase"}}
    ]);
    let erased: Document = serde_json::from_value(erased_raw).unwrap();
    assert!(inspect(
        &erased,
        &scope(&erased, &[("core", &[[0, 0]], &["l", "r", "b"])]),
        edits(json!([valid.clone()])),
    )
    .is_err());

    // Mixed material on a witness or parent rejected.
    for point_key in ["b", "r"] {
        let mut mixed_raw = diamond_raw();
        mixed_raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]
            ["points"][point_key]["material"] = json!({"rgb": [90, 40, 20]});
        let mixed: Document = serde_json::from_value(mixed_raw).unwrap();
        assert!(inspect(
            &mixed,
            &scope(&mixed, &[("core", &[[0, 0]], &["l", "r", "t", "b"])]),
            edits(json!([valid.clone()])),
        )
        .is_err());
    }

    // Shape and color locks both reject raw repair_gap.
    for lock in ["shape", "color"] {
        let mut locked_raw = diamond_raw();
        locked_raw["parts"]["face"]["locked"] = json!([lock]);
        let locked: Document = serde_json::from_value(locked_raw).unwrap();
        assert!(inspect(
            &locked,
            &scope(&locked, &[("core", &[[0, 0]], &["l", "r", "t", "b"])]),
            edits(json!([valid.clone()])),
        )
        .unwrap_err()
        .contains("locked"));
    }

    // Caller-supplied geometry is rejected at deserialization.
    for (field, value) in [
        ("pos", json!([9.0, 0.0, 0.0])),
        ("point", pt(9.0, 0.0, 0.5)),
    ] {
        let mut forged = valid.clone();
        forged[field] = value;
        assert!(
            serde_json::from_value::<Mutation>(json!({"rep": "solid", "ops": [forged]}))
                .is_err_and(|e| e.to_string().contains(field))
        );
    }
}

#[test]
fn collapse_edge_drops_same_owner_records_mapping_and_protects_stroke_references() {
    let groups: &[GroupSpec<'_>] = &[
        ("core", &[[0, 0]], &["a", "b"]),
        ("side", &[[1, 0]], &["c"]),
    ];

    // Raw collapse must reject removing any stroke-referenced endpoint.
    let mut blocked_raw = pair_raw();
    blocked_raw["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["strokes"] = json!([
        {
            "id": "paint_ab",
            "region": {"kind": "points", "ids": ["a", "b"]},
            "effect": {"kind": "paint", "material": {"rgb": [7, 8, 9]}}
        },
        {
            "id": "paint_c",
            "region": {"kind": "point", "id": "c"},
            "effect": {"kind": "paint", "material": {"rgb": [40, 50, 60]}}
        }
    ]);
    let blocked_doc: Document = serde_json::from_value(blocked_raw).unwrap();
    assert!(inspect(
        &blocked_doc,
        &scope(&blocked_doc, groups),
        edits(json!([collapse_edge("a", "b")])),
    )
    .is_err());

    // Valid collapse: "a" and "b" share the same raw material, and strokes only reference "a" and "c".
    let mut raw_doc = pair_raw();
    let ink = &mut raw_doc["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
    for id in ["a", "b"] {
        ink["shape"]["points"][id]["material"] = json!({"rgb": [7, 8, 9]});
    }
    ink["strokes"] = json!([
        {
            "id": "paint_a",
            "region": {"kind": "point", "id": "a"},
            "effect": {"kind": "paint", "material": {"rgb": [7, 8, 9]}}
        },
        {
            "id": "paint_c",
            "region": {"kind": "point", "id": "c"},
            "effect": {"kind": "paint", "material": {"rgb": [40, 50, 60]}}
        }
    ]);
    let doc: Document = serde_json::from_value(raw_doc).unwrap();
    let s = scope(&doc, groups);
    let mut transition = edits(json!([
        update_point("c", pt(1.1, 0.0, 0.6)),
        collapse_edge("a", "b"),
    ]));
    let trial = change(&doc, &transition);
    assert!(trial.eligible);
    transition["candidate_revision"] = json!(trial.after.revision);

    let report = inspect(&doc, &s, transition).unwrap();
    let patch = &report["patches"]["ink"];
    assert_eq!(patch["retained"], 2);
    assert_eq!(patch["removed"], 1);
    assert_eq!(patch["added"], 0);
    assert_eq!(patch["replaced"], 0);
    assert_eq!(
        patch["collapses"],
        json!([{"operation": 1, "removed": "b", "kept": "a"}])
    );
    assert_eq!(report["issues"], json!([]));

    let next = &report["next_table"];
    assert_eq!(next["revision"], trial.candidate.revision().unwrap());
    assert_eq!(next["links"]["groups"][0]["particles"], json!([point("a")]));
    assert_eq!(next["links"]["groups"][1]["particles"], json!([point("c")]));

    // Surviving strokes remain unchanged and preserve painted materials on "a" and "c".
    let ink_before = &json!(&doc)["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
    let ink_after =
        &json!(&trial.candidate)["representations"]["solid"]["nodes"]["face"]["patches"]["ink"];
    assert!(ink_after["shape"]["points"].get("b").is_none());
    assert_eq!(ink_after["strokes"], ink_before["strokes"]);

    let kept = lookup(
        &trial.candidate,
        next,
        json!({"kind": "surface", "particle": point("a")}),
        None,
    )
    .unwrap();
    assert_eq!(kept["group"]["particles"], json!([point("a")]));
    assert_eq!(kept["materials"][0]["rgb"], json!([7, 8, 9]));
    let side = lookup(
        &trial.candidate,
        next,
        json!({"kind": "surface", "particle": point("c")}),
        None,
    )
    .unwrap();
    assert_eq!(side["materials"][0]["rgb"], json!([40, 50, 60]));
    assert!(lookup(
        &trial.candidate,
        next,
        json!({"kind": "surface", "particle": point("b")}),
        None,
    )
    .is_err());
}

#[test]
fn collapse_edge_rejects_invalid_ids_unsupported_links_locks_mixed_material_and_forged_geometry() {
    let mut raw_doc = pair_raw();
    raw_doc["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"]
        ["far"] = pt(4.0, 0.0, 0.6);
    raw_doc["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["shape"]["points"]
        ["flip"] = json!({"pos": [0.2, 0.0, 0.0], "normal": [0.0, 1.0, 0.0], "radius": 0.6});
    let doc: Document = serde_json::from_value(raw_doc).unwrap();
    let s = scope(&doc, &[("core", &[[0, 0]], &["a", "b"])]);
    let valid = collapse_edge("a", "b");

    for bad in [
        collapse_edge("a", "a"),
        collapse_edge("missing", "b"),
        collapse_edge("a", "missing"),
        collapse_edge("a", "far"),
        collapse_edge("a", "flip"),
    ] {
        assert!(
            inspect(&doc, &s, edits(json!([bad.clone()]))).is_err(),
            "expected collapse_edge to fail: {bad}"
        );
    }

    // Mixed material via stroke on "b" and erased "b" both fail.
    for stroke in [
        json!({"id": "tint_b", "region": {"kind": "point", "id": "b"},
            "effect": {"kind": "paint", "material": {"rgb": [90, 20, 10]}}}),
        json!({"id": "hide_b", "region": {"kind": "point", "id": "b"},
            "effect": {"kind": "erase"}}),
    ] {
        let mut mutated = pair_raw();
        mutated["representations"]["solid"]["nodes"]["face"]["patches"]["ink"]["strokes"] =
            json!([stroke]);
        let d: Document = serde_json::from_value(mutated).unwrap();
        assert!(inspect(
            &d,
            &scope(&d, &[("core", &[[0, 0]], &["a"])]),
            edits(json!([valid.clone()])),
        )
        .is_err());
    }

    for lock in ["shape", "color"] {
        let mut locked_raw = pair_raw();
        locked_raw["parts"]["face"]["locked"] = json!([lock]);
        let locked: Document = serde_json::from_value(locked_raw).unwrap();
        assert!(inspect(
            &locked,
            &scope(&locked, &[("core", &[[0, 0]], &["a", "b"])]),
            edits(json!([valid.clone()])),
        )
        .unwrap_err()
        .contains("locked"));
    }

    for (field, value) in [
        ("pos", json!([9.0, 0.0, 0.0])),
        ("point", pt(9.0, 0.0, 0.5)),
    ] {
        let mut forged = valid.clone();
        forged[field] = value;
        assert!(
            serde_json::from_value::<Mutation>(json!({"rep": "solid", "ops": [forged]}))
                .is_err_and(|e| e.to_string().contains(field))
        );
    }
}

#[test]
fn cross_owner_collapse_and_post_collapse_recycling_never_forge_continuity() {
    let raw_doc = pair_raw();
    let doc: Document = serde_json::from_value(raw_doc.clone()).unwrap();

    // Cross-owner raw collapse compiles but cannot migrate the confirmed binding.
    let cross = scope(
        &doc,
        &[("left", &[[0, 0]], &["a"]), ("right", &[[1, 0]], &["b"])],
    );
    let op = edits(json!([collapse_edge("a", "b")]));
    assert!(change(&doc, &op).eligible);
    let report = inspect(&doc, &cross, op.clone()).unwrap();
    assert_eq!(
        report["patches"]["ink"]["collapses"],
        json!([{"operation": 0, "removed": "b", "kept": "a"}])
    );
    assert!(report.get("next_table").is_none());
    assert!(report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["particle"] == point("b") && i["reason"] == "address_lost"));

    // Unbound keeper also cannot absorb a confirmed removed binding.
    let unbound_keeper = scope(&doc, &[("right", &[[1, 0]], &["b"])]);
    let unbound_report = inspect(&doc, &unbound_keeper, op.clone()).unwrap();
    assert!(unbound_report.get("next_table").is_none());
    assert!(unbound_report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["particle"] == point("b") && i["reason"] == "address_lost"));

    // Accepting a cross-owner raw collapse in Session moves the ambiguous slot to pending.
    let (mut s, sdoc, rev) = open(&raw_doc);
    let t = groups_table(
        &sdoc,
        None,
        &[("left", &[[0, 0]], &["a"]), ("right", &[[1, 0]], &["b"])],
    );
    save(&mut s, &rev, "rest", t);
    let staged = send(
        &mut s,
        json!({"op": "trial", "base_revision": &rev, "changes": op["changes"]}),
    )
    .unwrap();
    let accepted = accept(&mut s, &rev, &staged);
    let after = bindings(&mut s, &accepted["revision"]);
    assert!(after["bindings"]["tables"].get("rest").is_none());
    assert!(after["bindings"]["pending"]["rest"].is_array());

    // Same-owner collapse followed by removing/recycling the keeper or dropped ID never forges continuity.
    let same = scope(&doc, &[("core", &[[0, 0]], &["a", "b"])]);
    let remove =
        |id: &str| json!({"op": "remove_point", "part": "face", "patch": "ink", "point_id": id});
    let add = |id: &str, sample: Value| json!({"op": "add_point", "part": "face", "patch": "ink", "point_id": id, "point": sample});

    let recycle_keeper = inspect(
        &doc,
        &same,
        edits(json!([
            collapse_edge("a", "b"),
            remove("a"),
            add("a", pt(0.0, 0.0, 0.6))
        ])),
    )
    .unwrap();
    assert!(recycle_keeper.get("next_table").is_none());
    assert_eq!(recycle_keeper["patches"]["ink"]["replaced"], 1);
    let keeper_issues = recycle_keeper["issues"].as_array().unwrap();
    assert!(keeper_issues
        .iter()
        .any(|i| i["particle"] == point("a") && i["reason"] == "address_replaced"));
    assert!(keeper_issues
        .iter()
        .any(|i| i["particle"] == point("b") && i["reason"] == "address_lost"));

    let recycle_dropped = inspect(
        &doc,
        &same,
        edits(json!([
            collapse_edge("a", "b"),
            add("b", pt(0.44, 0.0, 0.6))
        ])),
    )
    .unwrap();
    assert!(recycle_dropped.get("next_table").is_none());
    assert_eq!(recycle_dropped["patches"]["ink"]["replaced"], 1);
    assert!(recycle_dropped["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["particle"] == point("b") && i["reason"] == "address_replaced"));

    let drop_keeper = inspect(
        &doc,
        &same,
        edits(json!([collapse_edge("a", "b"), remove("a")])),
    )
    .unwrap();
    assert!(drop_keeper.get("next_table").is_none());
    assert_eq!(drop_keeper["patches"]["ink"]["removed"], 2);
}
