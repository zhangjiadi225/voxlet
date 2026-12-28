use super::*;
use voxlet_format::{VoxelBrickAsset, VoxelBrickFrame};

fn batch() -> Value {
    let mut first = paint(1)["paint"].take();
    first["point_ids"] = json!(["p1_0", "p2_0"]);
    let mut second = paint(1)["paint"].take();
    second["asset"] = json!("tile1");
    second["material"]["rgb"] = json!([6, 220, 250]);
    let mut last = paint(1)["paint"].take();
    last["id"] = json!("overlap");
    last["material"]["rgb"] = json!([251, 18, 9]);
    json!({
        "actors":{"replacement":{"asset":"tile0","position":[4,1,0]}},
        "remove_actors":["tile0"],
        "paint":[first, second, last],
    })
}

#[test]
fn mixed_plan_rejects_invalid_strokes_and_retries_stale_targets_as_one_step() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let mut s = setup(lib, 8, 3, None);
    let base = status(&mut s);
    let original = s.bundle.as_ref().unwrap().surfels.clone();
    let plan = dispatch(
        false,
        &lib.join("scenes/grid"),
        json!({"op":"world_preview","base_scene_id":base["base_scene_id"],"edit":batch()}),
        None,
    )
    .unwrap();
    assert_eq!(plan["plan"]["kind"], "batch");
    assert_eq!(plan["plan"]["paint"][2]["id"], "overlap");
    assert_eq!(plan["plan"]["remove_actors"], json!(["tile0"]));
    assert_eq!(plan["plan"]["upserts"], json!(["replacement"]));
    for (field, invalid) in [("id", json!("paint1")), ("point_ids", json!(["missing"]))] {
        let mut bad = batch();
        bad["paint"][2][field] = invalid;
        let job = start(&mut s, bad);
        assert_eq!(wait(&mut s)["job"]["state"], "failed");
        assert!(edit(&mut s, &json!({"op":"apply","job_id":job})).is_err());
        assert_eq!(status(&mut s), base);
    }
    let request = json!({"op":"prepare","generation":s.generation,"edit":batch()});
    let queued = payload(tool(&mut s, "voxlet_world_edit", request));
    assert_eq!(wait(&mut s)["job"]["state"], "ready");
    let request = json!({"op":"apply","job_id":queued["job_id"]});
    // Invalidate only the playback mirror of the last asset.
    let playback = &mut s.sim.as_mut().unwrap().bundle.surfels;
    playback.retain(|surface| !surface.id.contains("tile1"));
    assert!(edit(&mut s, &request).is_err());
    assert_eq!(s.bundle.as_ref().unwrap().surfels, original);
    assert_eq!(s.generation, base["generation"]);
    assert_eq!(s.world.as_ref().unwrap().history.len(), 0);
    assert_eq!(s.bundle.as_ref().unwrap().actors[0].id, "tile0");
    s.sim.as_mut().unwrap().bundle.surfels.clone_from(&original);

    let result = payload(tool(&mut s, "voxlet_world_edit", request));
    assert_eq!(result["painted"], 3);
    assert_eq!(result["depth"], 1);
    assert!(result["surface_upload"].is_null());
    let after = s.bundle.as_ref().unwrap().surfels.clone();
    assert_eq!(s.sim.as_ref().unwrap().bundle.surfels, after);
    assert_eq!(status(&mut s)["actors"]["replacement"]["asset"], "tile0");
    let mut changed = Vec::new();
    for (old, new) in original.iter().zip(&after) {
        assert_eq!(old.id, new.id);
        for (before, point) in old.points.iter().zip(&new.points) {
            if before != point {
                let rgb = point[2].to_le_bytes();
                changed.push([rgb[0], rgb[1], rgb[2]]);
                assert!(new
                    .id
                    .contains(if rgb[0] == 251 { "tile0" } else { "tile1" }));
            }
        }
    }
    changed.sort();
    assert_eq!(changed, [[6, 220, 250], [251, 9, 109], [251, 18, 9]]);
    let duplicate = json!({"op":"prepare","generation":s.generation,"edit":paint(1)});
    assert!(edit(&mut s, &duplicate).unwrap_err().contains("duplicate"));
    let mut other = paint(1);
    other["paint"]["asset"] = json!("tile2");
    assert_eq!(apply(&mut s, other)["depth"], 2);
    assert_eq!(undo(&mut s)["depth"], 1);
    assert_eq!(s.bundle.as_ref().unwrap().surfels, after);
    assert_eq!(undo(&mut s)["depth"], 0);
    assert_eq!(s.bundle.as_ref().unwrap().surfels, original);
    assert_eq!(s.sim.as_ref().unwrap().bundle.surfels, original);
    assert_eq!(status(&mut s)["actors"], base["actors"]);
}

// Force a late rejection without adding fault switches to the renderer. The
// last surface's GPU mirror is stale, so in-place writes must stop before the
// first surface. An oversized dense brick rejects the fallback before allocation.
fn rejected_upload(s: &mut McpSession, request: &Value) {
    let bundle = s.bundle.as_mut().unwrap();
    let mut stale = bundle.clone();
    for asset in &mut stale.surfels {
        if asset.id.contains("tile1") {
            for point in &mut asset.points {
                point[2] ^= 1;
            }
        }
    }
    s.renderer
        .as_mut()
        .unwrap()
        .try_upload_editable(&stale)
        .unwrap();
    let prior = bundle.surfels.clone();
    let generation = s.generation;
    let depth = s.world.as_ref().unwrap().history.len();
    let actors = serde_json::to_value(&bundle.actors).unwrap();
    bundle.bricks.push(VoxelBrickAsset {
        id: "oversize".into(),
        dims: [u16::MAX; 3],
        pivot: [0.; 3],
        frames: vec![VoxelBrickFrame {
            name: "fault".into(),
            voxels: vec![],
            sparse_surface: None,
        }],
    });
    let err = edit(s, request).unwrap_err();
    assert!(err.contains("GPU upload rejected"), "{err}");
    let bundle = s.bundle.as_mut().unwrap();
    bundle.bricks.pop();
    assert_eq!(s.generation, generation);
    assert_eq!(s.world.as_ref().unwrap().history.len(), depth);
    assert_eq!(serde_json::to_value(&bundle.actors).unwrap(), actors);
    assert_eq!(bundle.surfels, prior);
    assert_eq!(s.sim.as_ref().unwrap().bundle.surfels, prior);
    let gpu = s.renderer.as_mut().unwrap();
    assert_eq!(
        gpu.try_upload_editable(&stale).unwrap(),
        stale.surfels.len()
    );
    gpu.try_upload_editable(bundle).unwrap();
}

#[test]
fn late_gpu_rejection_leaves_apply_and_undo_retryable() {
    let renderer = match VoxletGpuRenderer::new_headless(1) {
        Ok(gpu) => gpu,
        Err(GpuError::NoAdapter) => {
            eprintln!("No adapter available for GPU fault injection");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let mut s = setup(tmp.path(), 16, 2, Some(renderer));
    let frame = |s: &mut McpSession| {
        let sim = s.sim.as_mut().unwrap();
        let snap = sim.evaluate_snapshot();
        s.renderer
            .as_mut()
            .unwrap()
            .render_rgba8_frame(&sim.bundle, &snap, 384, 192)
            .unwrap()
            .0
    };
    let before = frame(&mut s);
    let job = start(&mut s, batch());
    assert_eq!(wait(&mut s)["job"]["state"], "ready");
    let request = json!({"op":"apply","job_id":job});
    rejected_upload(&mut s, &request);
    assert_eq!(frame(&mut s), before);
    let applied = edit(&mut s, &request).unwrap();
    assert_eq!(applied["surface_upload"]["point_bytes"], 48);
    assert_eq!(applied["surface_upload"]["patched"], 2);
    let after = frame(&mut s);
    assert_ne!(before, after);
    let request = json!({"op":"undo","generation":s.generation});
    rejected_upload(&mut s, &request);
    assert_eq!(frame(&mut s), after);
    assert_eq!(edit(&mut s, &request).unwrap()["painted"], 3);
    assert_eq!(frame(&mut s), before);
    eprintln!("Verified GPU rejection and retry on apply and undo, 3 points on 2 surfaces, original frame restored");
}

#[test]
fn one_guarded_world_trial_replays_mixed_history_and_restores_all_aliases() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let mut s = setup(lib, 8, 3, None);
    let scene = lib.join("scenes/grid");
    let original = s.bundle.as_ref().unwrap().surfels.clone();
    let index = lib.join("grid/entity-build.json");
    let before = fs::read(&index).unwrap();
    let base = status(&mut s);
    apply(&mut s, batch());
    // A later brush stroke supersedes a point from the first batch. Undo an
    // intervening third alias so staging cannot leak a discarded stroke.
    let mut third = paint(3);
    third["paint"]["asset"] = json!("tile2");
    apply(&mut s, third);
    undo(&mut s);
    let mut later = paint(1);
    later["paint"]["id"] = json!("top");
    later["paint"]["asset"] = json!("tile1");
    apply(&mut s, later);
    apply(
        &mut s,
        json!({"actors":{"new":{"asset":"tile1","position":[1,1,0]}}}),
    );
    let expected = s.bundle.as_ref().unwrap().surfels.clone();
    let actors = status(&mut s)["actors"].take();
    let mut req = stage(&s, lib);
    assert!(edit(&mut s, &req).is_err());
    req["operation_id"] = json!("multi");
    let result = edit(&mut s, &req).unwrap();
    assert_eq!(result["kind"], "world_trial");
    let trial = &result["trial"];
    let members = trial["asset_trials"].as_object().unwrap();
    assert_eq!(members.len(), 2);
    assert_ne!(members["tile0"]["revision"], members["tile1"]["revision"]);
    let candidate =
        voxlet_authoring::scene::Scene::open(Path::new(trial["candidate_path"].as_str().unwrap()))
            .unwrap();
    assert_eq!(candidate.world.surfels, expected);
    assert_eq!(
        voxlet_authoring::scene::Scene::open(&scene)
            .unwrap()
            .world
            .surfels,
        original
    );
    let accepted = dispatch(
        true,
        lib,
        json!({"mode":"world_accept","scene":"scenes/grid",
        "base_revision":base["base_revision"],"candidate_revision":trial["candidate_revision"]}),
        None,
    )
    .unwrap();
    assert_eq!(accepted["cast"]["actors"], actors);
    assert_eq!(
        voxlet_authoring::scene::Scene::open(&scene)
            .unwrap()
            .world
            .surfels,
        expected
    );
    let restored = dispatch(
        true,
        lib,
        json!({"mode":"world_restore","scene":"scenes/grid",
        "base_revision":accepted["base_revision"],"revision":base["base_scene_id"]}),
        None,
    )
    .unwrap();
    assert_eq!(restored["cast"]["actors"], base["actors"]);
    assert_eq!(
        voxlet_authoring::scene::Scene::open(&scene)
            .unwrap()
            .world
            .surfels,
        original
    );
    assert_eq!(fs::read(index).unwrap(), before);
}

#[test]
fn linked_actor_changes_guard_the_entire_batch() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    split(lib, 8);
    let cast = json!({"id":"linked","assets":{
        "tile0":{"directory":"grid","rep":"dots"},
        "tile1":{"directory":"grid","rep":"dots"}
    },"actors":{"a":{"asset":"tile0"},"b":{"asset":"tile1"}},
        "environment":{"interactions":{"follows":[{"source":{"actor":"a"},"target":{"actor":"b"}}]}}});
    dispatch(
        true,
        lib,
        json!({"mode":"compose","output":"scenes/grid","cast":cast}),
        None,
    )
    .unwrap();
    let mut s = McpSession::default();
    load(
        &mut s,
        lib.join("scenes/grid").to_str().unwrap(),
        &json!({}),
    )
    .unwrap();
    let base = status(&mut s);
    for mut bad in [
        json!({"remove_actors":["a"]}),
        json!({"actors":{"b":{"asset":"tile0"}}}),
    ] {
        bad["paint"] = paint(1)["paint"].take();
        let job = start(&mut s, bad);
        let failed = wait(&mut s);
        assert_eq!(failed["job"]["state"], "failed", "{failed}");
        assert!(edit(&mut s, &json!({"op":"apply","job_id":job}))
            .unwrap_err()
            .contains("interactions"));
        assert_eq!(status(&mut s), base);
    }
    let mut allowed = paint(1);
    allowed["actors"] = json!({"a":{"asset":"tile0","position":[1,1,0]}});
    assert_eq!(apply(&mut s, allowed)["painted"], 1);
    assert_eq!(undo(&mut s)["depth"], 0);
}
