//! Only the explicit benchmark requires an adapter. Both paths exercise
//! persisted projects, publication, delta generation and the session loader.
use super::{dispatch, json, load, payload, McpSession, Rgba, RgbaImage, ScratchDir, Value};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use voxlet_gpu::{GpuError, VoxletGpuRenderer};

pub(super) fn split(lib: &Path, size: u32) -> Value {
    let image = lib.join("grid.png");
    RgbaImage::from_fn(size, size, |x, y| {
        Rgba([(x * 3) as u8, (y * 5) as u8, (x ^ y) as u8, 255])
    })
    .save(&image)
    .unwrap();
    dispatch(
        true,
        &lib.join("grid"),
        json!({"mode":"split","entity_id":"grid",
        "policy":{"visual_review":false},
        "input":{"kind":"segments","parts":[
            {"image":image,"id":"tile","role":"floor","tile_size":size/2,"pivot":[0,0]}
        ]}}),
        None,
    )
    .unwrap()
}

fn publish(lib: &Path, base: &Value, edits: Value) -> Value {
    let mut trial =
        json!({"mode":"world_trial","scene":"scenes/grid","base_revision":base["base_revision"]});
    trial
        .as_object_mut()
        .unwrap()
        .extend(edits.as_object().unwrap().clone());
    let draft = dispatch(true, lib, trial, None).unwrap();
    dispatch(
        true,
        lib,
        json!({"mode":"world_accept","scene":"scenes/grid","base_revision":base["base_revision"],
        "candidate_revision":draft["candidate_revision"]}),
        None,
    )
    .unwrap()
}

fn delta(scene: &Path, base: &Value) -> Value {
    dispatch(
        false,
        scene,
        json!({"op":"world_delta","base_scene_id":base["scene_id"]}),
        None,
    )
    .unwrap()
}

#[test]
fn point_revision_reaches_only_its_bound_actor_and_buffer() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let original = split(lib, 32);
    let root = lib.join("grid");
    let scene = lib.join("scenes/grid");
    let path = scene.to_str().unwrap();
    dispatch(
        true,
        lib,
        json!({"mode":"compose","output":"scenes/grid","cast":{"id":"grid",
        "assets":{"one":{"directory":"grid","rep":"dots"},"two":{"directory":"grid","rep":"dots"}},
        "actors":{"a":{"asset":"one"},"b":{"asset":"two","position":[16,0,0]}}}}),
        None,
    )
    .unwrap();
    let base = dispatch(false, &scene, json!({"op":"world_history"}), None).unwrap();
    let mut session = McpSession {
        renderer: match VoxletGpuRenderer::new_headless(1) {
            Ok(renderer) => Some(renderer),
            Err(GpuError::NoAdapter) => None,
            Err(e) => panic!("failed to initialize GPU: {e}"),
        },
        ..Default::default()
    };
    load(&mut session, path, &json!({})).unwrap();
    let sample = dispatch(
        false,
        &root,
        json!({"op":"source","rep":"dots","part":"tile.tile.0.0",
        "patch":"ink","point_id":"p3_3"}),
        None,
    )
    .unwrap();
    let mut point = sample["evidence"]["source"]["data"]["point"].clone();
    point["material"] = json!({"rgb":[254,0,151]});
    let change=dispatch(true,&root,json!({"mode":"trial","base_revision":original["revision"],
        "operation_id":"dot","changes":[{"rep":"dots","ops":[{"op":"update_point","part":"tile.tile.0.0",
        "patch":"ink","point_id":"p3_3","point":point}]}]}),None).unwrap();
    let revision = &change["entry"]["candidate_revision"];
    dispatch(
        true,
        &root,
        json!({"mode":"accept","base_revision":original["revision"],
        "operation_id":"dot","candidate_revision":revision}),
        None,
    )
    .unwrap();
    let updated = publish(
        lib,
        &base,
        json!({"assets":{"one":{"directory":"grid","rep":"dots","revision":revision}}}),
    );
    let update = delta(&scene, &base);
    let report = payload(
        load(
            &mut session,
            path,
            &json!({"base_scene_id":base["scene_id"],"delta":update["delta"]}),
        )
        .unwrap(),
    );
    assert_eq!(report["scene_id"], updated["scene_id"]);
    assert_eq!(report["reset_actors"], json!(["a"]));
    assert_eq!(report["resident_surfaces"], 8);
    assert!(update["delta_bytes"].as_u64().unwrap() < update["full_bytes"].as_u64().unwrap());
    if session.renderer.is_some() {
        assert_eq!(report["surface_upload"]["point_bytes"], 16);
        assert_eq!(report["surface_upload"]["unchanged"], 7);
    }
    eprintln!(
        "one edited point: {} of {} bytes, gpu={}",
        update["delta_bytes"], update["full_bytes"], report["surface_upload"]
    );
    let window = payload(
        load(
            &mut session,
            path,
            &json!({"base_scene_id":updated["scene_id"],
        "region":{"min":[16,0,0],"max":[32,1,1]}}),
        )
        .unwrap(),
    );
    assert_eq!(window["resident_surfaces"], 4);
    assert_eq!(window["unloaded_actors"], json!(["a"]));
    assert_eq!(window["reset_actors"], json!([]));
    if session.renderer.is_some() {
        assert_eq!(window["surface_upload"]["point_bytes"], 0);
        assert_eq!(window["surface_upload"]["unchanged"], 4);
    }
}

fn wait(session: &McpSession) {
    let gpu = session.renderer.as_ref().unwrap();
    gpu.queue.submit([]);
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
}

#[test]
#[ignore = "manual repeated publication + GPU residency benchmark"]
fn measure_growing_cast() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    split(lib, 64);
    let scene = lib.join("scenes/grid");
    let path = scene.to_str().unwrap();
    let mut cast = json!({"id":"grid","assets":{},"actors":{}});
    for i in 0..4 {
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
    let mut base = dispatch(false, &scene, json!({"op":"world_history"}), None).unwrap();
    let mut session = McpSession {
        renderer: Some(VoxletGpuRenderer::new_headless(1).expect("requires GPU")),
        ..Default::default()
    };
    load(&mut session, path, &json!({})).unwrap();
    wait(&session);
    let mut published = Duration::ZERO;
    let mut generated = Duration::ZERO;
    let mut refreshed = Duration::ZERO;
    let mut sizes = [0u64; 2];
    let start = Instant::now();
    for i in 0..12 {
        let t = Instant::now();
        let next = publish(
            lib,
            &base,
            json!({"actors":{(format!("extra{i}")):{
            "asset":format!("tile{}",i%4),"position":[64*(i%4),64*(1+i/4),0]}}}),
        );
        published += t.elapsed();
        let t = Instant::now();
        let patch = delta(&scene, &base);
        generated += t.elapsed();
        sizes[0] += patch["delta_bytes"].as_u64().unwrap();
        sizes[1] += patch["full_bytes"].as_u64().unwrap();
        let t = Instant::now();
        let result = payload(
            load(
                &mut session,
                path,
                &json!({"base_scene_id":base["scene_id"],"delta":patch["delta"]}),
            )
            .unwrap(),
        );
        wait(&session);
        refreshed += t.elapsed();
        assert_eq!(result["actors"], 5 + i);
        assert_eq!(result["surface_upload"]["unchanged"], 16);
        base = next;
    }
    let elapsed = start.elapsed();
    eprintln!("12 additions, actors 4 -> 16 in {elapsed:?} ({:.2}/s), publish={published:?}, delta={generated:?}, refresh={refreshed:?}, delta/full bytes={sizes:?}",12.0/elapsed.as_secs_f64());
    let focus = |x| json!({"base_scene_id":base["scene_id"],"region":{"min":[x,-1,-1],"max":[x+128,256,1]}});
    load(&mut session, path, &focus(0)).unwrap();
    wait(&session);
    let t = Instant::now();
    for i in 0..32 {
        let reply = payload(load(&mut session, path, &focus(64 * ((i + 1) % 2))).unwrap());
        wait(&session);
        assert_eq!(reply["actors"], 8);
        assert_eq!(reply["resident_surfaces"], 8);
        assert_eq!(reply["surface_upload"]["unchanged"], 4);
        assert_eq!(reply["surface_upload"]["allocated"], 4);
        assert_eq!(reply["surface_upload"]["point_bytes"], 4096 * 16);
    }
    let moved = t.elapsed();
    eprintln!(
        "32 overlapping window moves (2 of 4 aliases, 8 of 16 actors) in {moved:?} ({:.2}/s)",
        32.0 / moved.as_secs_f64()
    );
    let result = dispatch(
        true,
        lib,
        json!({"mode":"world_compact","scene":"scenes/grid","base_revision":base["base_revision"]}),
        None,
    )
    .unwrap();
    assert_eq!(result["compact"]["packed"].as_array().unwrap().len(), 11);
    eprintln!(
        "11 archived revisions, saved {} bytes",
        result["compact"]["bytes_saved"]
    );
}
#[test]
fn removing_a_staged_actor_keeps_other_tracks() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    split(lib, 8);
    let scene = lib.join("scenes/grid");
    let mut env = json!(voxlet_format::EnvironmentSpec::default());
    env["staging"] = json!({"surfaces":[
        {"actor":"a","keys":[{"ms":0,"progress":0.4}]},
        {"actor":"b","keys":[{"ms":0,"progress":0.6}]}
    ]});
    dispatch(
        true,
        lib,
        json!({"mode":"compose","output":"scenes/grid","cast":{"id":"grid","environment":env,
        "assets":{"one":{"directory":"grid","rep":"dots"}},
        "actors":{"a":{"asset":"one"},"b":{"asset":"one","position":[16,0,0]}}}}),
        None,
    )
    .unwrap();
    let base = dispatch(false, &scene, json!({"op":"world_history"}), None).unwrap();
    let mut session = McpSession::default();
    load(
        &mut session,
        scene.to_str().unwrap(),
        &json!({"region":{"min":[0,0,0],"max":[1,1,1]}}),
    )
    .unwrap();
    let staging = session
        .bundle
        .as_ref()
        .unwrap()
        .environment
        .staging
        .as_ref()
        .unwrap();
    assert_eq!(staging.surfaces.len(), 1);
    assert_eq!(staging.surfaces[0].actor, "a");
    let next = publish(lib, &base, json!({"remove_actors":["a"]}));
    let remaining = &next["cast"]["environment"]["staging"]["surfaces"];
    assert_eq!(remaining.as_array().unwrap().len(), 1);
    assert_eq!(remaining[0]["actor"], "b");
}
