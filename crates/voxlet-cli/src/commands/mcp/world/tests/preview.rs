mod batch;

use super::{dispatch, growth::split, json, load, payload, McpSession, ScratchDir, Value};
use crate::commands::mcp::{handle_mcp_request, world::edit};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use voxlet_gpu::{GpuError, VoxletGpuRenderer};

fn setup(lib: &Path, size: u32, aliases: usize, renderer: Option<VoxletGpuRenderer>) -> McpSession {
    split(lib, size);
    let mut cast = json!({"id":"grid","assets":{},"actors":{}});
    for i in 0..aliases {
        let name = format!("tile{i}");
        cast["assets"][&name] = json!({"directory":"grid","rep":"dots"});
        cast["actors"][&name] = json!({"asset":name,"position":[64*i,0,0]});
    }
    dispatch(
        true,
        lib,
        json!({"mode":"compose","output":"scenes/grid","cast":cast}),
        None,
    )
    .unwrap();
    let mut session = McpSession {
        renderer,
        ..Default::default()
    };
    let loaded = payload(
        load(
            &mut session,
            lib.join("scenes/grid").to_str().unwrap(),
            &json!({}),
        )
        .unwrap(),
    );
    assert_eq!(loaded["generation"], session.generation);
    session
}

fn status(s: &mut McpSession) -> Value {
    edit(s, &json!({"op":"status"})).unwrap()
}

fn start(s: &mut McpSession, changes: Value) -> Value {
    let result = edit(
        s,
        &json!({"op":"prepare","generation":s.generation,"edit":changes}),
    )
    .unwrap();
    assert_eq!(result["state"], "preparing");
    result["job_id"].clone()
}

fn wait(s: &mut McpSession) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let report = status(s);
        if !matches!(
            report["job"]["state"].as_str(),
            Some("preparing" | "cancelling")
        ) {
            return report;
        }
        assert!(Instant::now() < deadline, "{report}");
        thread::sleep(Duration::from_micros(100));
    }
}

fn apply(s: &mut McpSession, edit_request: Value) -> Value {
    let job = start(s, edit_request);
    let ready = wait(s);
    assert_eq!(ready["job"]["state"], "ready", "{ready}");
    edit(s, &json!({"op":"apply","job_id":job})).unwrap()
}
fn undo(s: &mut McpSession) -> Value {
    edit(s, &json!({"op":"undo","generation":s.generation})).unwrap()
}

fn paint(i: u32) -> Value {
    json!({"paint":{"asset":"tile0","part":"tile.tile.0.0","patch":"ink","id":format!("paint{i}"),
        "point_ids":[format!("p{i}_0")],"material":{"rgb":[251,9,109]}}})
}

fn stage(s: &McpSession, lib: &Path) -> Value {
    json!({"op":"stage","generation":s.generation,"library":lib,"scene":"scenes/grid"})
}

fn tool(s: &mut McpSession, name: &str, arguments: Value) -> Value {
    handle_mcp_request(s,&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}})).unwrap()["result"].clone()
}

#[test]
fn prepare_isolated_apply_once_and_stage_only_by_request() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let scene = lib.join("scenes/grid");
    let mut s = setup(lib, 8, 1, None);
    s.sim.as_mut().unwrap().camera.yaw_rad = 0.75;
    let base = status(&mut s);
    let changes = json!({"actors":{"b":{"asset":"tile0","position":[5,1,0]}}});
    let plan = dispatch(
        false,
        &scene,
        json!({"op":"world_preview","base_scene_id":base["base_scene_id"],"edit":changes}),
        None,
    )
    .unwrap();
    assert_eq!(plan["plan"]["upserts"], json!(["b"]));
    let particle_storage = s.sim.as_ref().unwrap().bundle.surfels[0].points.as_ptr();
    let job = start(&mut s, changes.clone());
    assert!(edit(
        &mut s,
        &json!({"op":"prepare","generation":base["generation"],"edit":changes})
    )
    .is_err());
    assert_eq!(wait(&mut s)["job"]["state"], "ready");
    assert_eq!(s.bundle.as_ref().unwrap().actors.len(), 1);
    assert!(edit(&mut s, &json!({"op":"apply","job_id":999})).is_err());
    let lock = voxlet_compiler::entity::lock_entity_directory(&scene).unwrap();
    let request = json!({"op":"apply","job_id":job});
    assert!(edit(&mut s, &request).is_err());
    assert_eq!(s.generation, base["generation"].as_u64().unwrap());
    lock.unlock().unwrap();
    let applied = payload(tool(&mut s, "voxlet_world_edit", request.clone()));
    assert_eq!(applied["actors"], 2);
    assert_eq!(
        s.sim.as_ref().unwrap().bundle.surfels[0].points.as_ptr(),
        particle_storage
    );
    assert_eq!(s.sim.as_ref().unwrap().camera.yaw_rad, 0.75);
    assert!(edit(&mut s, &request).is_err());
    assert!(edit(
        &mut s,
        &json!({"op":"undo","generation":base["generation"]})
    )
    .is_err());
    assert_eq!(
        tool(
            &mut s,
            "voxlet_send_packet",
            json!({"packet":{"cmd":"despawnActor","actor_id":"tile0"}})
        )["isError"],
        true
    );
    assert_eq!(
        tool(&mut s, "voxlet_actor_remove", json!({"actor_id":"tile0"}))["isError"],
        true
    );
    assert_eq!(
        tool(
            &mut s,
            "voxlet_save_scene",
            json!({"out_vxc_path":lib.join("leak.vxc")})
        )["isError"],
        true
    );
    assert!(!lib.join("leak.vxc").exists());
    assert_eq!(apply(&mut s, paint(0))["depth"], 2);
    assert_eq!(undo(&mut s)["depth"], 1);
    let moved = apply(
        &mut s,
        json!({"actors":{"b":{"asset":"tile0","position":[7,1,0]}},"remove_actors":["tile0"]}),
    );
    assert_eq!(moved["actors"], 1);
    assert_eq!(
        s.sim.as_ref().unwrap().bundle.actors[0].initial_position,
        [7., 1., 0.]
    );
    assert_eq!(undo(&mut s)["actors"], 2);
    assert!(!scene.join("world.json").exists());
    assert!(!scene.join("revisions").exists());
    let req = stage(&s, lib);
    let candidate = edit(&mut s, &req).unwrap();
    assert_eq!(candidate["kind"], "world_trial");
    assert_eq!(candidate["trial"]["scene_id"], base["base_scene_id"]);
    let published = dispatch(
        true,
        lib,
        json!({"mode":"world_accept","scene":"scenes/grid","base_revision":base["base_revision"],
        "candidate_revision":candidate["trial"]["candidate_revision"]}),
        None,
    )
    .unwrap();
    assert_eq!(
        published["cast"]["actors"]["b"]["position"],
        json!([5., 1., 0.])
    );
    assert!(edit(&mut s, &req).is_err());
    assert_eq!(undo(&mut s)["depth"], 0);
    assert_eq!(s.bundle.as_ref().unwrap().actors.len(), 1);
}

#[test]
fn cancellation_invalid_edits_reload_and_same_id_restore_cannot_commit_late() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let scene = lib.join("scenes/grid");
    let mut s = setup(lib, 8, 1, None);
    let base = status(&mut s);
    let id = start(&mut s, paint(0));
    edit(&mut s, &json!({"op":"cancel","job_id":id})).unwrap();
    assert_eq!(wait(&mut s)["job"]["state"], "idle");
    assert!(edit(&mut s, &json!({"op":"apply","job_id":id})).is_err());
    for bad in [
        paint(80),
        json!({"actors":{"a":{"asset":"tile0","action":"missing"}}}),
        json!({"remove_actors":["tile0"]}),
    ] {
        let id = start(&mut s, bad);
        assert_eq!(wait(&mut s)["job"]["state"], "failed");
        assert!(edit(&mut s, &json!({"op":"apply","job_id":id})).is_err());
    }
    let id = start(&mut s, paint(0));
    assert_eq!(wait(&mut s)["job"]["state"], "ready");
    dispatch(true,lib,json!({"mode":"world_restore","scene":"scenes/grid","base_revision":base["base_revision"],"revision":base["base_scene_id"]}),None).unwrap();
    let apply = json!({"op":"apply","job_id":id});
    assert!(edit(&mut s, &apply)
        .unwrap_err()
        .contains("stale mounted history"));
    assert_eq!(s.generation, base["generation"].as_u64().unwrap());
    load(&mut s, scene.to_str().unwrap(), &json!({})).unwrap();
    assert!(edit(&mut s, &apply).is_err());
    let id = start(&mut s, paint(0));
    let zap = tool(&mut s, "voxlet_actor_remove", json!({"actor_id":"tile0"}));
    assert_eq!(zap["isError"], false);
    assert!(edit(&mut s, &json!({"op":"apply","job_id":id})).is_err());
}

#[test]
fn paint_undo_and_guarded_source_round_trip() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let scene = lib.join("scenes/grid");
    let entity = lib.join("grid");
    let gpu = match VoxletGpuRenderer::new_headless(1) {
        Ok(gpu) => Some(gpu),
        Err(GpuError::NoAdapter) => None,
        Err(e) => panic!("{e}"),
    };
    let mut s = setup(lib, 16, 2, gpu);
    let index = entity.join("entity-build.json");
    let original = fs::read(&index).unwrap();
    let before = s.bundle.as_ref().unwrap().surfels.clone();
    let frame = |s: &mut McpSession| {
        s.renderer.as_mut().map(|gpu| {
            let sim = s.sim.as_mut().unwrap();
            let snap = sim.evaluate_snapshot();
            gpu.render_rgba8_frame(&sim.bundle, &snap, 384, 192)
                .unwrap()
                .0
        })
    };
    let original_frame = frame(&mut s);
    let one = apply(&mut s, paint(1));
    assert_eq!(one["painted"], 1);
    if s.renderer.is_some() {
        assert_eq!(one["surface_upload"]["point_bytes"], 16);
        assert_ne!(frame(&mut s), original_frame);
    }
    let after = s.bundle.as_ref().unwrap().surfels.clone();
    assert_ne!(before, after);
    assert_eq!(s.sim.as_ref().unwrap().bundle.surfels, after);
    apply(&mut s, paint(2));
    assert_eq!(undo(&mut s)["depth"], 1);
    assert_eq!(s.bundle.as_ref().unwrap().surfels, after);
    assert_eq!(fs::read(&index).unwrap(), original);
    assert!(!scene.join("world.json").exists());
    let mut req = stage(&s, lib);
    assert!(edit(&mut s, &req).is_err());
    req["operation_id"] = json!("paint_ground");
    let result = edit(&mut s, &req).unwrap();
    assert_eq!(result["kind"], "entity_trial");
    assert_eq!(
        edit(&mut s, &req).unwrap()["entry"]["candidate_revision"],
        result["entry"]["candidate_revision"]
    );
    let accept = json!({"mode":"accept","operation_id":"paint_ground","base_revision":result["entry"]["base_revision"],"candidate_revision":result["entry"]["candidate_revision"]});
    dispatch(true, &entity, accept, None).unwrap();
    assert!(edit(&mut s, &req).is_err());
    let trial = dispatch(true, lib, result["after_entity_accept"].clone(), None).unwrap();
    let candidate =
        voxlet_authoring::scene::Scene::open(Path::new(trial["candidate_path"].as_str().unwrap()))
            .unwrap();
    assert_eq!(candidate.world.surfels, after);
    undo(&mut s);
    assert_eq!(s.bundle.as_ref().unwrap().surfels, before);
    assert_eq!(frame(&mut s), original_frame);
}
#[test]
#[ignore = "manual developer GPU timing for a running session"]
fn measure_live_world() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let scene = lib.join("scenes/grid");
    let mut s = setup(
        lib,
        64,
        4,
        Some(VoxletGpuRenderer::new_headless(1).unwrap()),
    );
    let sync = |s: &McpSession| {
        let gpu = s.renderer.as_ref().unwrap();
        gpu.queue.submit([]);
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
    };
    sync(&s);
    let mut enqueue = Duration::ZERO;
    let mut commit = Duration::ZERO;
    let now = Instant::now();
    for i in 0..12 {
        let step = Instant::now();
        let id = start(
            &mut s,
            json!({"actors":{(format!("extra{i}")):{
            "asset":format!("tile{}",i%4),"position":[64*(i%4),64*(1+i/4),0]}}}),
        );
        enqueue += step.elapsed();
        assert_eq!(wait(&mut s)["job"]["state"], "ready");
        let step = Instant::now();
        let result = edit(&mut s, &json!({"op":"apply","job_id":id})).unwrap();
        sync(&s);
        commit += step.elapsed();
        assert_eq!(result["actors"], 5 + i);
    }
    let elapsed = now.elapsed();
    assert!(!scene.join("revisions").exists());
    eprintln!("12 resident additions {elapsed:?} ({:.2}/s), enqueue={enqueue:?}, apply + queue={commit:?}",12./elapsed.as_secs_f64());
    let now = Instant::now();
    let req = stage(&s, lib);
    let trial = edit(&mut s, &req).unwrap();
    let accepted=dispatch(true,lib,json!({"mode":"world_accept","scene":"scenes/grid",
        "base_revision":trial["trial"]["base_revision"],"candidate_revision":trial["trial"]["candidate_revision"]}),None).unwrap();
    let saved = now.elapsed();
    assert_eq!(accepted["cast"]["actors"], status(&mut s)["actors"]);
    let now = Instant::now();
    let base = status(&mut s);
    let patch = dispatch(
        false,
        &scene,
        json!({"op":"world_delta","base_scene_id":base["base_scene_id"]}),
        None,
    )
    .unwrap();
    load(
        &mut s,
        scene.to_str().unwrap(),
        &json!({"base_scene_id":base["base_scene_id"],"delta":patch["delta"]}),
    )
    .unwrap();
    sync(&s);
    let refresh = now.elapsed();
    eprintln!(
        "one final stage + accept {saved:?}, delta + refresh {refresh:?}, total {:?}",
        elapsed + saved + refresh
    );
    let original = fs::read(lib.join("grid/entity-build.json")).unwrap();
    let now = Instant::now();
    let mut bytes = 0;
    for i in 0..12 {
        let reply = apply(&mut s, paint(i));
        sync(&s);
        bytes += reply["surface_upload"]["point_bytes"].as_u64().unwrap();
    }
    let painted = now.elapsed();
    assert_eq!(bytes, 12 * 16);
    assert_eq!(
        fs::read(lib.join("grid/entity-build.json")).unwrap(),
        original
    );
    eprintln!(
        "12 single-point previews {painted:?} ({:.2}/s), {bytes} GPU point bytes",
        12. / painted.as_secs_f64()
    );
}
#[test]
fn color_locks_and_visual_review_still_apply() {
    for locked in [true, false] {
        let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
        let lib = tmp.path();
        let path = lib.join("grid");
        let locks = if locked { vec!["color"] } else { vec![] };
        dispatch(true,&path,json!({"mode":"create","policy":{"visual_review":true},"source":{
            "schema_version":5,"entity_id":"grid","parts":{"tile":{"role":"tile","locked":locks}},
            "representations":{"dots":{"kind":"surface","spacing":0.5,"nodes":{
                "tile":{"patches":{"ink":{"material":{"rgb":[8,40,80]},"shape":{"kind":"points","points":{
                    "p1_0":{"pos":[-1,0,0],"normal":[0,-1,0],"radius":0.6},
                    "p2_0":{"pos":[1,0,0],"normal":[0,-1,0],"radius":0.6}
                }}}}}
            }}}
        }}),None).unwrap();
        dispatch(true,lib,json!({"mode":"compose","output":"scenes/grid","cast":{"id":"grid",
            "assets":{"tile0":{"directory":"grid","rep":"dots"}},"actors":{"a":{"asset":"tile0"},"b":{"asset":"tile0"}}}}),None).unwrap();
        let mut s = McpSession::default();
        load(
            &mut s,
            lib.join("scenes/grid").to_str().unwrap(),
            &json!({}),
        )
        .unwrap();
        let mut stroke = paint(1);
        stroke["paint"]["part"] = json!("tile");
        if locked {
            let id = start(&mut s, stroke);
            assert_eq!(wait(&mut s)["job"]["state"], "failed");
            assert!(edit(&mut s, &json!({"op":"apply","job_id":id}))
                .unwrap_err()
                .contains("locked"));
            assert_eq!(status(&mut s)["depth"], 0);
        } else {
            apply(&mut s, stroke);
            let mut req = stage(&s, lib);
            req["operation_id"] = json!("review");
            let result = edit(&mut s, &req).unwrap();
            let accept = json!({"mode":"accept","operation_id":"review","base_revision":result["entry"]["base_revision"],
                "candidate_revision":result["entry"]["candidate_revision"]});
            assert!(dispatch(true, &path, accept, None).is_err());
            assert!(dispatch(true, lib, result["after_entity_accept"].clone(), None).is_err());
            assert_eq!(status(&mut s)["depth"], 1);
        }
    }
}

#[test]
fn resident_edits_require_no_source_reads_and_cannot_overwrite_hidden_actors() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let scene = lib.join("scenes/grid");
    let mut s = setup(lib, 8, 2, None);
    load(
        &mut s,
        scene.to_str().unwrap(),
        &json!({"region":{"min":[0,-1,-1],"max":[8,1,1]}}),
    )
    .unwrap();
    fs::rename(lib.join("grid"), lib.join("away")).unwrap();
    let hidden = start(&mut s, json!({"actors":{"tile1":{"asset":"tile0"}}}));
    assert_eq!(wait(&mut s)["job"]["state"], "failed");
    assert!(edit(&mut s, &json!({"op":"apply","job_id":hidden})).is_err());
    assert_eq!(
        apply(
            &mut s,
            json!({"actors":{"local":{"asset":"tile0","position":[4,0,0]}}})
        )["actors"],
        2
    );
    let request = stage(&s, lib);
    assert!(edit(&mut s, &request).is_err());
    assert_eq!(status(&mut s)["depth"], 1);
    assert_eq!(undo(&mut s)["depth"], 0);
    assert_eq!(apply(&mut s, paint(1))["painted"], 1);
    assert_eq!(undo(&mut s)["depth"], 0);
}
