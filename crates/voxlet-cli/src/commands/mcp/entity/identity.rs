use super::{call, NAMES};
use serde_json::{json, Value};
use voxlet_compiler::media::storage::ScratchDir;

#[test]
fn identity_catalog_and_trial_roundtrip_through_mcp() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("project");
    let mcp = |edit: bool, request: Value, draft: Option<&str>| {
        let mut args = json!({"path":path,"request":request});
        if let Some(id) = draft {
            args["draft"] = json!(id);
        }
        let result = call(NAMES[usize::from(edit)], &args);
        let text = result["content"][0]["text"].as_str().unwrap();
        if result["isError"] == true {
            Err(text.to_owned())
        } else {
            Ok(serde_json::from_str::<Value>(text).unwrap())
        }
    };

    // Compact schema 5 dual-rep source with one palette cell and one named point.
    let created = mcp(
        true,
        json!({"mode":"create","source":{
            "schema_version":5,"entity_id":"tile","parts":{"face":{"role":"panel"}},
            "representations":{
                "front":{"kind":"pixels","canvas":[8,8],"palette":{"aa":"#102030"},
                    "layers":[{"part":"face","offset":[3,2],"frames":[["aa"]]}]},
                "solid":{"kind":"surface","spacing":1,"nodes":{"face":{"patches":{"ink":{
                    "material":{"rgb":[16,32,48]},"shape":{"kind":"points","points":{
                        "p0_0":{"pos":[0,0,0],"normal":[0,-1,0],"radius":0.5}}}}}}}}
            }
        }}),
        None,
    )
    .unwrap();
    assert_eq!(
        created["capabilities"]["identity_trial"],
        json!(["paint", "deform", "flow", "adapt", "coordinate", "relay"])
    );
    assert_eq!(created["capabilities"]["identity_partition"], true);
    let base = &created["revision"];

    // Save an explicit groups binding and discover real pins via identity_catalog.
    mcp(
        true,
        json!({"mode":"save_identity","operation_id":"save-ink",
        "base_revision":base,"base_generation":1,"name":"ink","table":{
            "entity_id":"tile","revision":base,"part":"face","pixels":"front","surface":"solid",
            "action":"__rest","beat":0,"links":{"kind":"groups","groups":[{"id":"spot",
                "cells":[[0,0]],"particles":[{"kind":"point","patch":"ink","point_id":"p0_0"}]}]}
        }}),
        None,
    )
    .unwrap();
    let catalog = mcp(false, json!({"op":"identity_catalog"}), None).unwrap();
    let target = json!({"name":"ink","group":"spot"});
    assert_eq!(catalog["revision"], *base);
    assert_eq!(catalog["generation"], 2);
    assert_eq!(catalog["pending"], json!({}));
    assert!(catalog.get("appearance").is_none());
    assert_eq!(catalog["targets"].as_array().unwrap().len(), 1);
    assert_eq!(catalog["targets"][0]["target"], target);

    // Stage a guarded 2D+3D paint using catalog pins and check compact summary counts.
    let draft = mcp(
        true,
        json!({"mode":"identity_trial","operation_id":"paint-spot",
        "base_revision":catalog["revision"],"base_generation":catalog["generation"],
        "identity_id":catalog["identity_id"],"target":target,
        "edit":{"kind":"paint","rgb":[30,60,90]}}),
        None,
    )
    .unwrap();
    assert_eq!(draft["active_revision"], *base);
    assert_eq!(draft["entry"]["eligible"], true);
    let candidate = &draft["entry"]["candidate_revision"];
    assert_ne!(candidate, base);
    assert!(draft.get("changes").is_none());
    let summary = &draft["identity_summary"];
    assert_eq!(summary["changed_cells"], 1);
    assert_eq!(summary["changed_particles"], 1);
    assert_eq!(summary["surface_scope"], "shared");
    assert_eq!(summary["also_affected"], json!([]));

    // Reject unknown catalog query fields and draft reads.
    assert!(mcp(false, json!({"op":"identity_catalog","extra":true}), None).is_err());
    assert!(mcp(
        false,
        json!({"op":"identity_catalog",
        "target":{"name":"ink","group":"spot","extra":true}}),
        None
    )
    .is_err());
    assert!(mcp(false, json!({"op":"identity_catalog"}), Some("paint-spot")).is_err());

    // Explicit accept advances history and filtered catalog confirms both painted sides.
    let accepted = mcp(
        true,
        json!({"mode":"accept","operation_id":"paint-spot",
        "base_revision":base,"candidate_revision":candidate}),
        None,
    )
    .unwrap();
    assert_eq!(accepted["active_revision"], *candidate);
    let after = mcp(
        false,
        json!({"op":"identity_catalog","target":target}),
        None,
    )
    .unwrap();
    assert_eq!(after["revision"], *candidate);
    assert_eq!(after["generation"], 3);
    assert!(after["identity_id"].is_string() && after["identity_id"] != catalog["identity_id"]);
    assert_eq!(after["targets"].as_array().unwrap().len(), 1);
    assert_eq!(after["appearance"]["pixel_rgb"], json!([30, 60, 90]));
    assert_eq!(after["appearance"]["surface_rgb"], json!([30, 60, 90]));
    assert!(after["appearance"]["source_frame"].is_u64());
}

#[test]
fn identity_import_matches_portable_and_requires_explicit_save() {
    use image::{Rgba, RgbaImage};
    use std::{fmt::Write as _, path::Path};
    use voxlet_authoring::portable::{capabilities, Request};

    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let png = scratch.path().join("offset.png");
    let mut image = RgbaImage::new(8, 6);
    image.put_pixel(2, 1, Rgba([220, 40, 30, 255]));
    image.put_pixel(3, 1, Rgba([220, 40, 30, 255]));
    image.put_pixel(5, 3, Rgba([30, 140, 220, 255]));
    image.save(&png).unwrap();

    let mcp = |path: &Path, edit: bool, request: Value| {
        let res = call(
            NAMES[usize::from(edit)],
            &json!({"path":path,"request":request}),
        );
        let text = res["content"][0]["text"].as_str().unwrap();
        if res["isError"] == true {
            Err(text.to_owned())
        } else {
            Ok(serde_json::from_str::<Value>(text).unwrap())
        }
    };
    assert_eq!(capabilities()["identity_import"], true);
    assert_eq!(capabilities()["identity_partition"], true);
    assert_eq!(
        capabilities()["identity_trial"],
        json!(["paint", "deform", "flow", "adapt", "coordinate", "relay"])
    );

    // Overlapping region samples must fail before creating a project directory.
    let rejected = scratch.path().join("rejected");
    assert!(mcp(
        &rejected,
        true,
        json!({"mode":"identity_import","entity_id":"offset",
        "input":{"kind":"layers","layers":[&png]},"regions":[
            {"part":"layer0","group":"a","rect":[2,1,2,1]},
            {"part":"layer0","group":"b","rect":[3,1,3,3]}
        ]})
    )
    .is_err());
    assert!(!rejected.exists());

    let project = scratch.path().join("project");
    let regions = json!([
        {"part":"layer0","group":"bar","rect":[2,1,2,1]},
        {"part":"layer0","group":"dot","rect":[5,3,1,1]}
    ]);
    let imported = mcp(
        &project,
        true,
        json!({"mode":"identity_import","entity_id":"offset",
        "input":{"kind":"layers","layers":[&png]},"regions":&regions}),
    )
    .unwrap();
    let mut hex = String::with_capacity(image.as_raw().len() * 2);
    for byte in image.as_raw() {
        let _ = write!(hex, "{byte:02x}");
    }
    let portable = serde_json::from_value::<Request>(json!({"op":"identity_import",
        "entity_id":"offset","size":[8,6],"input":{"kind":"layers","layers":[&hex]},"regions":&regions}))
        .unwrap().run().unwrap().result;

    let (rev, report) = (&imported["revision"], &imported["identity_import"]);
    assert_eq!(imported["mode"], "identity_import");
    assert_eq!(imported["visual_review"], true);
    assert!(imported.get("candidate").is_none());
    assert_eq!(*rev, portable["revision"]);
    assert_eq!(*report, portable["identity_import"]);
    assert_eq!(
        imported["source_point_counts"],
        portable["source_point_counts"]
    );
    assert_eq!(
        (
            &report["basis"],
            &report["confirmed"],
            &report["unconfirmed"]
        ),
        (&json!("sampled_ink"), &json!(false), &json!([]))
    );
    assert_eq!(report["layers"][0]["origin"], json!([2, 1]));
    assert_eq!(report["tables"][0]["revision"], *rev);

    // Import suggestions are never auto-confirmed into saved identity bindings.
    let before = mcp(&project, false, json!({"op":"identity_catalog"})).unwrap();
    assert_eq!(
        (
            &before["revision"],
            &before["generation"],
            &before["targets"],
            &before["pending"]
        ),
        (rev, &json!(1), &json!([]), &json!({}))
    );
    assert!(before["identity_id"].is_null());

    // Explicitly saving the suggested table populates identity_catalog with aligned RGB.
    mcp(
        &project,
        true,
        json!({"mode":"save_identity","operation_id":"confirm-import",
        "base_revision":rev,"base_generation":1,"name":"layer0","table":&report["tables"][0]}),
    )
    .unwrap();
    let after = mcp(&project, false, json!({"op":"identity_catalog"})).unwrap();
    assert_eq!((&after["revision"], &after["generation"]), (rev, &json!(2)));
    assert!(after["identity_id"].is_string());
    assert_eq!(after["targets"].as_array().unwrap().len(), 2);
    let dot = mcp(
        &project,
        false,
        json!({"op":"identity_catalog",
        "target":{"name":"layer0","group":"dot"}}),
    )
    .unwrap();
    assert_eq!(dot["appearance"]["pixel_rgb"], json!([30, 140, 220]));
    assert_eq!(dot["appearance"]["surface_rgb"], json!([30, 140, 220]));

    // Explicitly partition bar using its two actual aligned members.
    let bar = report["tables"][0]["links"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == "bar")
        .unwrap();
    assert_eq!(bar["cells"], json!([[0, 0], [1, 0]]));
    assert_eq!(bar["particles"].as_array().unwrap().len(), 2);
    let split = mcp(
        &project,
        true,
        json!({
            "mode": "identity_partition",
            "operation_id": "split-bar",
            "base_revision": &after["revision"],
            "base_generation": &after["generation"],
            "identity_id": &after["identity_id"],
            "target": {"name": "layer0", "group": "bar"},
            "groups": [
                {"id": "bar_left", "cells": [&bar["cells"][0]], "particles": [&bar["particles"][0]]},
                {"id": "bar_right", "cells": [&bar["cells"][1]], "particles": [&bar["particles"][1]]}
            ]
        }),
    )
    .unwrap();
    assert_eq!(split["active_revision"], *rev);
    assert_eq!(split["active_generation"], 3);
    assert_eq!(split["entry"]["state"], "accepted");

    // Check updated accepted catalog pins and focused partition metadata on one child.
    let split_catalog = mcp(&project, false, json!({"op": "identity_catalog"})).unwrap();
    assert_eq!(split_catalog["revision"], *rev);
    assert_eq!(split_catalog["generation"], 3);
    assert!(
        split_catalog["identity_id"].is_string()
            && split_catalog["identity_id"] != after["identity_id"]
    );
    assert_eq!(split_catalog["pending"], json!({}));
    assert_eq!(split_catalog["targets"].as_array().unwrap().len(), 3);
    assert!(split_catalog.get("partition").is_none());

    let child = json!({"name": "layer0", "group": "bar_left"});
    let focused = mcp(
        &project,
        false,
        json!({"op": "identity_catalog", "target": &child}),
    )
    .unwrap();
    assert_eq!(focused["revision"], *rev);
    assert_eq!(focused["generation"], 3);
    assert_eq!(focused["identity_id"], split_catalog["identity_id"]);
    assert_eq!(focused["targets"].as_array().unwrap().len(), 1);
    assert_eq!(focused["targets"][0]["target"], child);
    assert_eq!(
        focused["partition"],
        json!({
            "cell_bounds": [0, 0, 1, 1],
            "drawing_aliases": [],
            "surface_aliases": []
        })
    );

    // Stage an eligible surface-only deform trial on one child, inspect summary, and discard.
    let draft = mcp(
        &project,
        true,
        json!({
            "mode": "identity_trial",
            "operation_id": "deform-bar-left",
            "base_revision": &focused["revision"],
            "base_generation": &focused["generation"],
            "identity_id": &focused["identity_id"],
            "target": &child,
            "edit": {"kind": "deform", "surface": {"delta": [0.0, -0.25, 0.0]}}
        }),
    )
    .unwrap();
    assert_eq!(draft["active_revision"], *rev);
    assert_eq!(draft["visual_review"], true);
    assert_eq!(draft["entry"]["state"], "draft");
    assert_eq!(draft["entry"]["eligible"], true);
    assert_ne!(draft["entry"]["candidate_revision"], *rev);
    assert!(draft.get("changes").is_none());
    let summary = &draft["identity_summary"];
    assert_eq!(summary["target"], child);
    assert_eq!(summary["edit"]["kind"], "deform");
    assert_eq!(summary["identity_id"], focused["identity_id"]);
    assert_eq!(summary["changed_cells"], 0);
    assert_eq!(summary["changed_particles"], 1);
    assert_eq!(summary["surface_scope"], "shared");
    assert_eq!(summary["also_affected"], json!([]));

    let discarded = mcp(
        &project,
        true,
        json!({
            "mode": "discard",
            "operation_id": "deform-bar-left",
            "base_revision": rev
        }),
    )
    .unwrap();
    assert_eq!(discarded["active_revision"], *rev);
    assert_eq!(discarded["active_generation"], 3);
    assert_eq!(discarded["entry"]["state"], "discarded");

    // Stage an eligible surface-only flow trial on bar_left while bar_right stays protected.
    let flow = mcp(
        &project,
        true,
        json!({
            "mode": "identity_trial",
            "operation_id": "flow-bar-left",
            "base_revision": &focused["revision"],
            "base_generation": &focused["generation"],
            "identity_id": &focused["identity_id"],
            "target": &child,
            "edit": {
                "kind": "flow",
                "surface": {"delta": [0.0, -0.1, 0.0], "radius": 2.0, "spacing": 1.0}
            }
        }),
    )
    .unwrap();
    assert_eq!(flow["active_revision"], *rev);
    assert_eq!(flow["visual_review"], true);
    assert_eq!(flow["entry"]["state"], "draft");
    assert_eq!(flow["entry"]["eligible"], true);
    assert_ne!(flow["entry"]["candidate_revision"], *rev);
    assert!(flow.get("changes").is_none());
    let flow_summary = &flow["identity_summary"];
    assert_eq!(flow_summary["target"], child);
    assert_eq!(flow_summary["edit"]["kind"], "flow");
    assert_eq!(flow_summary["identity_id"], focused["identity_id"]);
    assert_eq!(flow_summary["changed_cells"], 0);
    assert_eq!(flow_summary["changed_particles"], 1);
    assert_eq!(flow_summary["surface_scope"], "shared");
    assert_eq!(flow_summary["also_affected"], json!([]));
    assert_eq!(
        flow_summary["flow"]["surface"],
        json!({"followers": 0, "added_points": 0, "skipped_material_edges": 0})
    );
    assert!(flow_summary["flow"]["drawing"].is_null());
    // Visual review policy still gates direct acceptance of the flow draft.
    assert!(mcp(
        &project,
        true,
        json!({
            "mode": "accept",
            "operation_id": "flow-bar-left",
            "base_revision": rev,
            "candidate_revision": &flow["entry"]["candidate_revision"]
        }),
    )
    .is_err());

    let discarded_flow = mcp(
        &project,
        true,
        json!({
            "mode": "discard",
            "operation_id": "flow-bar-left",
            "base_revision": rev
        }),
    )
    .unwrap();
    assert_eq!(discarded_flow["active_revision"], *rev);
    assert_eq!(discarded_flow["active_generation"], 3);
    assert_eq!(discarded_flow["entry"]["state"], "discarded");

    // Stage an eligible surface-only adapt trial on bar_left while bar_right stays protected.
    let adapt = mcp(
        &project,
        true,
        json!({
            "mode": "identity_trial",
            "operation_id": "adapt-bar-left",
            "base_revision": &focused["revision"],
            "base_generation": &focused["generation"],
            "identity_id": &focused["identity_id"],
            "target": &child,
            "edit": {
                "kind": "adapt",
                "surface": {"delta": [0.0, -0.08, 0.0], "radius": 2.0, "spacing": 1.0, "passes": 2}
            }
        }),
    )
    .unwrap();
    assert_eq!(adapt["active_revision"], *rev);
    assert_eq!(adapt["visual_review"], true);
    assert_eq!(adapt["entry"]["state"], "draft");
    assert_eq!(adapt["entry"]["eligible"], true);
    assert_ne!(adapt["entry"]["candidate_revision"], *rev);
    assert!(adapt.get("changes").is_none());
    let adapt_summary = &adapt["identity_summary"];
    assert_eq!(adapt_summary["target"], child);
    assert_eq!(adapt_summary["edit"]["kind"], "adapt");
    assert_eq!(adapt_summary["identity_id"], focused["identity_id"]);
    assert_eq!(adapt_summary["changed_cells"], 0);
    assert_eq!(adapt_summary["changed_particles"], 1);
    assert_eq!(adapt_summary["surface_scope"], "shared");
    assert_eq!(adapt_summary["also_affected"], json!([]));
    let adapt_surface = &adapt_summary["adapt"]["surface"];
    assert!(adapt_surface["passes"].as_u64().is_some_and(|n| n <= 2));
    assert_eq!(adapt_surface["moved_points"], 1);
    assert_eq!(adapt_surface["followers"], 0);
    assert_eq!(adapt_surface["split_points"], 0);
    assert_eq!(adapt_surface["merged_points"], 0);
    assert_eq!(adapt_surface["repaired_gaps"], 0);
    assert!(adapt_surface["points_before"]
        .as_u64()
        .is_some_and(|n| n >= 1));
    assert_eq!(
        adapt_surface["points_after"],
        adapt_surface["points_before"]
    );
    assert_eq!(adapt_surface["stable"], true);
    assert!(adapt_summary["adapt"]["drawing"].is_null());

    // Visual review policy still gates direct acceptance of the adapt draft without mutating active state.
    assert!(mcp(
        &project,
        true,
        json!({
            "mode": "accept",
            "operation_id": "adapt-bar-left",
            "base_revision": rev,
            "candidate_revision": &adapt["entry"]["candidate_revision"]
        }),
    )
    .is_err());
    let unchanged = mcp(&project, false, json!({"op": "identity_catalog"})).unwrap();
    assert_eq!(unchanged["revision"], *rev);
    assert_eq!(unchanged["generation"], 3);
    assert_eq!(unchanged["identity_id"], focused["identity_id"]);

    let discarded_adapt = mcp(
        &project,
        true,
        json!({
            "mode": "discard",
            "operation_id": "adapt-bar-left",
            "base_revision": rev
        }),
    )
    .unwrap();
    assert_eq!(discarded_adapt["active_revision"], *rev);
    assert_eq!(discarded_adapt["active_generation"], 3);
    assert_eq!(discarded_adapt["entry"]["state"], "discarded");

    // Stage a coordinated surface translation across bar_left and bar_right without merging them.
    let sibling = json!({"name": "layer0", "group": "bar_right"});
    let coordinate = mcp(
        &project,
        true,
        json!({
            "mode": "identity_trial",
            "operation_id": "coordinate-bar",
            "base_revision": &focused["revision"],
            "base_generation": &focused["generation"],
            "identity_id": &focused["identity_id"],
            "target": &child,
            "edit": {
                "kind": "coordinate",
                "members": [&sibling],
                "surface": {"delta": [0.0, -0.05, 0.0], "radius": 4.0, "spacing": 2.0, "max_strain": 0.0}
            }
        }),
    )
    .unwrap();
    assert_eq!(coordinate["active_revision"], *rev);
    assert_eq!(coordinate["visual_review"], true);
    assert_eq!(coordinate["entry"]["state"], "draft");
    assert_eq!(coordinate["entry"]["eligible"], true);
    assert_ne!(coordinate["entry"]["candidate_revision"], *rev);
    assert!(coordinate.get("changes").is_none());
    let coord_summary = &coordinate["identity_summary"];
    assert_eq!(coord_summary["target"], child);
    assert_eq!(coord_summary["edit"]["kind"], "coordinate");
    assert_eq!(coord_summary["identity_id"], focused["identity_id"]);
    assert_eq!(coord_summary["changed_cells"], 0);
    assert_eq!(coord_summary["changed_particles"], 2);
    assert_eq!(coord_summary["surface_scope"], "shared");
    assert_eq!(coord_summary["also_affected"], json!([&sibling]));
    let coord_meta = &coord_summary["coordinate"];
    assert_eq!(coord_meta["members"], json!([&sibling]));
    assert!(coord_meta["drawing"].is_null());
    let coord_surface = &coord_meta["surface"];
    assert_eq!(coord_surface["followers"], 0);
    assert_eq!(coord_surface["added_points"], 0);
    assert_eq!(coord_surface["skipped_material_edges"], 0);
    assert!(coord_surface["checked_links"]
        .as_u64()
        .is_some_and(|n| n >= 1));
    assert!(coord_surface["max_observed_strain"]
        .as_f64()
        .is_some_and(|s| s <= 1e-5));

    // Visual review policy still gates direct acceptance of the coordinate draft.
    assert!(mcp(
        &project,
        true,
        json!({
            "mode": "accept",
            "operation_id": "coordinate-bar",
            "base_revision": rev,
            "candidate_revision": &coordinate["entry"]["candidate_revision"]
        }),
    )
    .is_err());

    let discarded_coord = mcp(
        &project,
        true,
        json!({
            "mode": "discard",
            "operation_id": "coordinate-bar",
            "base_revision": rev
        }),
    )
    .unwrap();
    assert_eq!(discarded_coord["active_revision"], *rev);
    assert_eq!(discarded_coord["active_generation"], 3);
    assert_eq!(discarded_coord["entry"]["state"], "discarded");

    // Confirm catalog is restored with both partition groups intact and unmerged.
    let restored = mcp(&project, false, json!({"op": "identity_catalog"})).unwrap();
    assert_eq!(restored["revision"], *rev);
    assert_eq!(restored["generation"], 3);
    assert_eq!(restored["identity_id"], focused["identity_id"]);
    let restored_targets = restored["targets"].as_array().unwrap();
    assert_eq!(restored_targets.len(), 3);
    assert!(restored_targets
        .iter()
        .any(|entry| entry["target"] == child));
    assert!(restored_targets
        .iter()
        .any(|entry| entry["target"] == sibling));
}

#[test]
fn identity_match_and_link_roundtrip_through_mcp() {
    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let path = scratch.path().join("project");
    let mcp = |edit: bool, request: Value, draft: Option<&str>| {
        let mut args = json!({"path": path, "request": request});
        if let Some(id) = draft {
            args["draft"] = json!(id);
        }
        let result = call(NAMES[usize::from(edit)], &args);
        let text = result["content"][0]["text"].as_str().unwrap();
        if result["isError"] == true {
            Err(text.to_owned())
        } else {
            Ok(serde_json::from_str::<Value>(text).unwrap())
        }
    };
    let read_catalog = || mcp(false, json!({"op":"identity_catalog"}), None).unwrap();

    // Minimal schema 5 dual-rep fixture with an action sharing frame 0 with __rest.
    let created = mcp(
        true,
        json!({"mode":"create","source":{
            "schema_version":5,"entity_id":"tile","parts":{"face":{"role":"panel"}},
            "actions":{"walk":{"beats_ms":[0,150]}},
            "representations":{
                "front":{"kind":"pixels","canvas":[8,8],"palette":{"aa":"#102030"},
                    "layers":[{"part":"face","offset":[3,2],"frames":[["aa"]],
                        "keys":{"walk":[{"frame":0},{"frame":0}]}}]},
                "solid":{"kind":"surface","spacing":1,"nodes":{"face":{"patches":{"ink":{
                    "material":{"rgb":[16,32,48]},"shape":{"kind":"points","points":{
                        "p0_0":{"pos":[0,0,0],"normal":[0,-1,0],"radius":0.5}}}}}}}}
            }
        }}),
        None,
    )
    .unwrap();
    assert_eq!(created["capabilities"]["identity_action_match"], true);
    let base = &created["revision"];

    // Save one accepted seed binding on __rest beat 0 and inspect catalog pins.
    mcp(
        true,
        json!({"mode":"save_identity","operation_id":"save-seed",
        "base_revision":base,"base_generation":1,"name":"seed","table":{
            "entity_id":"tile","revision":base,"part":"face","pixels":"front","surface":"solid",
            "action":"__rest","beat":0,"links":{"kind":"groups","groups":[{"id":"g",
                "cells":[[0,0]],"particles":[{"kind":"point","patch":"ink","point_id":"p0_0"}]}]}
        }}),
        None,
    )
    .unwrap();
    let before = read_catalog();
    assert_eq!(
        (
            &before["revision"],
            &before["generation"],
            &before["pending"]
        ),
        (base, &json!(2), &json!({}))
    );

    let seed = json!({"name":"seed","group":"g"});
    let walk = json!({"name":"walk0","group":"g"});
    let matching = json!({
        "identity_id": &before["identity_id"], "target": &seed,
        "destinations": [{"name":"walk0","action":"walk","beat":0}]
    });
    let match_req = json!({"op":"identity_match","revision":base,"matching":&matching});
    let link_req = |op: &str, id: &str| {
        json!({
            "mode":"identity_link","operation_id":op,"base_revision":base,
            "base_generation":2,"matching":&matching,"match_id":id
        })
    };

    // Query identity_match on accepted state and verify native generation and ready report.
    let matched = mcp(false, match_req.clone(), None).unwrap();
    let match_id = matched["match_id"].as_str().unwrap();
    assert!(!match_id.is_empty());
    assert_eq!(
        (
            &matched["entity_id"],
            &matched["revision"],
            &matched["generation"],
            &matched["identity_id"],
            &matched["target"],
            &matched["ready"]
        ),
        (
            &json!("tile"),
            base,
            &json!(2),
            &before["identity_id"],
            &seed,
            &json!(true)
        )
    );
    assert_eq!(
        matched["matches"],
        json!([{"name":"walk0","action":"walk","beat":0,"group":"g",
        "method":"shared_frame","offset":[0,0]}])
    );
    assert_eq!(matched["members"], json!([&walk]));

    // Reject unknown fields (including map and destination cells), draft calls, and wrong digest.
    for key in ["extra", "map"] {
        let mut bad = match_req.clone();
        bad[key] = json!(true);
        assert!(mcp(false, bad, None).is_err());
    }
    let mut with_cells = match_req.clone();
    with_cells["matching"]["destinations"][0]["cells"] = json!([[0, 0]]);
    assert!(mcp(false, with_cells, None).is_err());
    assert!(mcp(false, match_req, Some("pending-draft")).is_err());
    let mut link_extra = link_req("link-extra", match_id);
    link_extra["extra"] = json!(true);
    assert!(mcp(true, link_extra, None).is_err());
    assert!(mcp(
        true,
        link_req("link-draft", match_id),
        Some("pending-draft")
    )
    .is_err());
    let wrong = if match_id == "0000000000000000" {
        "1111111111111111"
    } else {
        "0000000000000000"
    };
    assert!(mcp(true, link_req("link-wrong", wrong), None).is_err());
    assert_eq!(read_catalog(), before);
    assert!(
        mcp(false, json!({"op":"history"}), None).unwrap()["operations"]
            .get("link-wrong")
            .is_none()
    );

    // Persist the matched destination atomically (metadata-only, no draft).
    let linked = mcp(true, link_req("link-walk0", match_id), None).unwrap();
    assert_eq!(
        (
            &linked["active_revision"],
            &linked["active_generation"],
            &linked["entry"]["state"],
            &linked["entry"]["eligible"],
            &linked["entry"]["candidate_revision"]
        ),
        (base, &json!(3), &json!("accepted"), &json!(true), base)
    );
    let after = read_catalog();
    assert_eq!(
        (&after["revision"], &after["generation"], &after["pending"]),
        (base, &json!(3), &json!({}))
    );
    assert!(after["identity_id"].is_string() && after["identity_id"] != before["identity_id"]);
    let targets = after["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 2);
    assert!(
        targets.iter().any(|e| e["target"] == seed) && targets.iter().any(|e| e["target"] == walk)
    );
}
