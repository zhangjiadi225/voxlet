use super::{load, McpSession};
use crate::commands::entity::operations::dispatch;
use image::{Rgba, RgbaImage};
use serde_json::{json, Value};
use std::fs;
use voxlet_compiler::media::storage::ScratchDir;

#[test]
fn a_tiled_source_can_grow_a_cast_without_changing_the_mounted_take() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let png = lib.join("sand.png");
    let mask = lib.join("mask.png");
    RgbaImage::from_pixel(8, 4, Rgba([230, 195, 120, 255]))
        .save(&png)
        .unwrap();
    let mut selection = RgbaImage::from_pixel(8, 4, Rgba([255; 4]));
    selection.put_pixel(2, 1, Rgba([0, 0, 0, 255]));
    selection.save(&mask).unwrap();
    let sand = lib.join("sand");
    let split = dispatch(true, &sand, json!({"mode":"split","entity_id":"sand","max_vxc_bytes":1,
        "input":{"kind":"segments","parts":[
            {"image":png,"mask":mask,"fill":png,"id":"ground","role":"floor","tile_size":4,"pivot":[2,3]},
            {"image":png,"id":"glow","role":"detail","parent":"ground","pivot":[3,2]}
        ]}}), None).unwrap();
    assert_eq!(
        split["source_point_counts"]["ground.tile.0.0"],
        json!({"ink":15,"inferred":1})
    );
    assert_eq!(split["source_point_counts"]["ground.tile.1.0"]["ink"], 16);
    assert!(!split["warnings"].as_array().unwrap().is_empty());
    let point = dispatch(false, &sand, json!({"op":"source","rep":"dots","part":"ground.tile.0.0","patch":"inferred","point_id":"p2_1"}), None).unwrap();
    assert_eq!(
        point["evidence"]["source"]["data"]["material"]["rgb"],
        json!([230, 195, 120])
    );
    let change = json!({"mode":"trial","operation_id":"paint","base_revision":split["revision"],"changes":[{"rep":"dots","ops":[
        {"op":"update_point","part":"ground.tile.0.0","patch":"ink","point_id":"p0_0","point":{"pos":[0,0,0],"normal":[0,-1,0],"radius":0.7,"material":{"rgb":[10,20,30]}}},
        {"op":"remove_point","part":"ground.tile.0.0","patch":"ink","point_id":"p1_0"}
    ]}]});
    let trial = dispatch(true, &sand, change, None).unwrap();
    assert_eq!(
        trial["trial_work"]["rebuilt_surface_parts"]["dots"],
        json!(["ground.tile.0.0"])
    );
    let source = |id, draft| {
        dispatch(
            false,
            &sand,
            json!({"op":"source","rep":"dots","part":"ground.tile.0.0","patch":"ink","point_id":id}),
            draft,
        )
    };
    assert_eq!(
        source("p0_0", Some("paint")).unwrap()["evidence"]["source"]["data"]["material"]["rgb"],
        json!([10, 20, 30])
    );
    assert!(source("p1_0", Some("paint")).is_err());
    assert!(source("p1_0", None).is_ok());
    let edit = |q| dispatch(true, lib, q, None);
    let initial = edit(
        json!({"mode":"compose","output":"scenes/arena","cast":{"id":"arena",
        "assets":{"sand":{"directory":"sand","rep":"dots"}},"actors":{"a":{"asset":"sand"}}}}),
    )
    .unwrap();
    let scene = lib.join("scenes/arena");
    let history = || dispatch(false, &scene, json!({"op":"world_history"}), None).unwrap();
    let base = history();
    let mut session = McpSession::default();
    let path = scene.to_str().unwrap();
    load(&mut session, path, &json!({})).unwrap();
    session.sim.as_mut().unwrap().camera.yaw_rad = 0.3;
    let trial = edit(
        json!({"mode":"world_trial","scene":"scenes/arena","base_revision":base["base_revision"],
        "actors":{"b":{"asset":"sand","position":[8,0,0]}}}),
    )
    .unwrap();
    assert_eq!(history()["scene_id"], initial["scene_id"]);
    let candidate = std::path::Path::new(trial["candidate_path"].as_str().unwrap());
    let preview = dispatch(
        false,
        candidate,
        json!({"op":"preview_cpu","size":[128,96],"particle_budget":1}),
        None,
    )
    .unwrap();
    assert_eq!(preview["approval_evidence"], false);
    assert_eq!(preview["fps"], json!(null));
    assert_eq!(preview["warnings"].as_array().unwrap().len(), 1);
    let image = image::open(candidate.join(preview["image"]["path"].as_str().unwrap()))
        .unwrap()
        .to_rgba8();
    assert_eq!(image.dimensions(), (128, 96));
    assert!(image.pixels().any(|p| p[3] > 0));
    let accept = json!({"mode":"world_accept","scene":"scenes/arena","base_revision":base["base_revision"],
        "candidate_revision":trial["candidate_revision"]});
    let published = edit(accept.clone()).unwrap();
    assert_eq!(history()["cast"]["actors"]["b"]["asset"], "sand");
    assert!(edit(accept.clone()).is_err());
    assert_eq!(session.sim.as_ref().unwrap().bundle.actors.len(), 1);

    let query = json!({"op":"world_delta","base_scene_id":initial["scene_id"]});
    assert!(dispatch(false, &scene, query.clone(), Some("draft")).is_err());
    let result = dispatch(false, &scene, query, None).unwrap();
    assert!(result["delta_bytes"].as_u64() < result["full_bytes"].as_u64());
    let refresh = json!({"base_scene_id":initial["scene_id"],"delta":result["delta"]});
    let mut bad = refresh.clone();
    bad["delta"]["vxc"]["data"] = json!("AAAA");
    let generation = session.generation;
    assert!(load(&mut session, path, &bad).is_err());
    assert!(load(&mut session, path, &json!({"delta":result["delta"]})).is_err());
    assert_eq!(generation, session.generation);
    // No reading the target payloads, even on a machine that has only
    // received the new cast metadata and the opaque patch.
    let files = [
        candidate.join("scene.vxc"),
        candidate.join("locations.json"),
    ];
    for file in &files {
        fs::rename(file, file.with_extension("held")).unwrap();
    }
    let update = load(&mut session, path, &refresh).unwrap();
    assert_eq!(payload(update)["delta_applied"], true);
    for file in &files {
        fs::rename(file.with_extension("held"), file).unwrap();
    }
    assert!(load(&mut session, path, &refresh).is_err());
    let sim = session.sim.as_ref().unwrap();
    assert_eq!(sim.bundle.actors.len(), 2);
    assert_eq!(sim.camera.yaw_rad, 0.3);
    let focus = |region| json!({"base_scene_id":published["scene_id"],"region":region});
    let invalid = focus(json!({"min":[0,0,0],"max":[1,0,1]}));
    assert!(load(&mut session, path, &invalid).is_err());
    let window = focus(json!({"min":[0,-1,-1],"max":[8,1,1]}));
    let left = payload(load(&mut session, path, &window).unwrap());
    assert_eq!(left["unloaded_actors"], json!(["b"]));
    assert_eq!(left["reset_actors"], json!([]));
    let empty = focus(json!({"min":[1,-1,-1],"max":[8,1,1]}));
    let reply = payload(load(&mut session, path, &empty).unwrap());
    assert_eq!(reply["resident_surfaces"], 0);
    assert!(session.sim.as_ref().unwrap().bundle.rigs.is_empty());
    let pinned = focus(json!({"min":[1,-1,-1],"max":[8,1,1],"always_loaded":["b"]}));
    let right = payload(load(&mut session, path, &pinned).unwrap());
    assert_eq!(right["reset_actors"], json!(["b"]));
    assert_eq!(session.sim.as_ref().unwrap().bundle.actors[0].id, "b");
    let all = payload(load(&mut session, path, &focus(Value::Null)).unwrap());
    assert_eq!(all["reset_actors"], json!(["a"]));
    assert_eq!(all["actors"], 2);
    assert_eq!(session.sim.as_ref().unwrap().camera.yaw_rad, 0.3);
    let removal = edit(json!({
        "mode":"world_trial","scene":"scenes/arena",
        "base_revision":published["base_revision"],"remove_actors":["a"]
    }))
    .unwrap();
    let discard = edit(json!({
        "mode":"world_discard","scene":"scenes/arena",
        "base_revision":published["base_revision"],"candidate_revision":removal["candidate_revision"]
    })).unwrap();
    assert_eq!(discard["drafts"], json!([]));
    assert_eq!(discard["cast"], published["cast"]);
    let restored = edit(json!({"mode":"world_restore","scene":"scenes/arena",
         "base_revision":published["base_revision"],"revision":initial["scene_id"]}))
    .unwrap();
    assert_eq!(restored["scene_id"], base["scene_id"]);
    assert_ne!(restored["base_revision"], base["base_revision"]);
    assert!(edit(accept).is_err());
    let compact = |base: &Value| {
        edit(json!({"mode":"world_compact","scene":"scenes/arena","base_revision":base}))
    };
    assert!(compact(&published["base_revision"]).is_err());
    let pending=edit(json!({"mode":"world_trial","scene":"scenes/arena",
        "base_revision":restored["base_revision"], "actors":{"c":{"asset":"sand","position":[12,0,0]}}})).unwrap();
    let packed = compact(&restored["base_revision"]).unwrap();
    assert_eq!(packed["compact"]["packed"][0], published["scene_id"]);
    assert!(packed["compact"]["bytes_saved"].as_u64().unwrap() > 0);
    assert_eq!(packed["drafts"][0], pending["candidate_revision"]);
    let draft = std::path::Path::new(pending["candidate_path"].as_str().unwrap());
    assert!(draft.join("scene.vxc").is_file());
    assert!(scene.join("scene.vxc").is_file());
    assert!(candidate.join("world.delta.json").is_file());
    assert!(files.iter().all(|p| !p.exists()));
    assert_eq!(
        compact(&restored["base_revision"]).unwrap()["compact"]["bytes_saved"],
        0
    );
    // The mounted publication is now a compacted base. A reverse delta
    // can still be built, verified and applied.
    let reverse = dispatch(
        false,
        &scene,
        json!({"op":"world_delta","base_scene_id":published["scene_id"]}),
        None,
    )
    .unwrap();
    let reverse = json!({"base_scene_id":published["scene_id"],"delta":reverse["delta"]});
    load(&mut session, path, &reverse).unwrap();
    assert_eq!(session.sim.as_ref().unwrap().bundle.actors.len(), 1);
    let reselect = || {
        edit(json!({"mode":"world_restore","scene":"scenes/arena",
        "base_revision":restored["base_revision"],"revision":published["scene_id"]}))
    };
    let saved = fs::read(candidate.join("world.delta.json")).unwrap();
    fs::write(candidate.join("world.delta.json"), b"{}").unwrap();
    assert!(reselect().is_err());
    assert_eq!(history()["scene_id"], restored["scene_id"]);
    fs::write(candidate.join("world.delta.json"), saved).unwrap();
    let again = reselect().unwrap();
    assert_eq!(again["scene_id"], published["scene_id"]);
    assert!(files.iter().all(|p| p.is_file()));
    assert_eq!(again["cast"], published["cast"]);
}

fn payload(result: Value) -> Value {
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

mod growth;
mod preview;
mod sites;
