//! The live MCP session must make the same decisions before and after a retry.
use super::{
    call_save_scene, call_send_packet, placement,
    receipt_tests::{send, session},
    McpSession,
};
use crate::commands::mcp::{call_actor_update, call_camera_frame, call_camera_frame_object};
use serde_json::{json, Value};
use voxlet_compiler::{estimate_actor_aabb, media::storage::ScratchDir};
use voxlet_format::{SurfaceMode, VoxletLimits, VoxletWorldBundle};
use voxlet_sim::VoxletSimulation;

fn payload(response: Value) -> Value {
    assert_eq!(response["isError"], false, "{response}");
    serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn stale(scene: &mut McpSession, args: &Value) {
    let result = call_send_packet(scene, args);
    assert_eq!(result["isError"], true, "{result}");
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("staleState"));
}

#[test]
fn guarded_observations_are_read_only_and_explicit_pass_is_consumed_once() {
    let mut scene = session();
    let start = send(&mut scene, json!({"observe":["first","other"]}));
    let read = send(
        &mut scene,
        json!({"expected_cursor":start["cursor"],"observe":["first"]}),
    );
    assert_eq!(start["cursor"], read["cursor"]);
    let pass = json!({"expected_cursor":read["cursor"],"packets":[]});
    let passed = send(&mut scene, pass.clone());
    assert_eq!(passed["received"], 0);
    assert_ne!(passed["cursor"], start["cursor"]);
    assert_eq!(passed["time_ms"], start["time_ms"]);
    stale(&mut scene, &pass);

    let world = scene.bundle.as_ref().unwrap().clone();
    scene.replace_scene(world, None).unwrap();
    // Reload returns to the same time and local revision as the first observation.
    stale(
        &mut scene,
        &json!({"expected_cursor":start["cursor"],"packets":[]}),
    );
}

#[test]
fn malformed_envelopes_do_not_dispatch_or_consume_a_turn() {
    let mut scene = session();
    let start = send(&mut scene, json!({"observe":["first"]}));
    let packet = json!({"cmd":"setPaused","paused":true});
    let mut wrong = vec![json!({"expected_curser":start["cursor"], "packet":packet})];
    for dt in [json!(null), json!("25"), json!(-1), json!(10001)] {
        wrong.push(json!({"expected_cursor":start["cursor"], "packet":packet, "step_ms":dt}));
        wrong.push(json!({"expected_cursor":start["cursor"], "packets":[], "step_ms":dt}));
    }
    for args in wrong {
        let result = call_send_packet(&mut scene, &args);
        assert_eq!(result["isError"], true, "{result}");
        let read = send(&mut scene, json!({"observe":["first"]}));
        assert_eq!(read["paused"], start["paused"]);
        assert_eq!(read["cursor"], start["cursor"]);
        assert_eq!(read["time_ms"], start["time_ms"]);
    }
    let retry = send(
        &mut scene,
        json!({"expected_cursor":start["cursor"], "packet":packet}),
    );
    assert_eq!(retry["paused"], true);
    assert_ne!(retry["cursor"], start["cursor"]);
}

#[test]
fn membership_changes_are_isolated_and_sync_the_saved_roster() {
    let mut scene = session();
    let start = send(&mut scene, json!({"observe":["first"]}));
    let spawn = json!({"cmd":"spawnActor","actor_id":"copy","template_id":"first",
        "position":[10,2,4],"yaw":0.5});
    let remove = json!({"cmd":"despawnActor","actor_id":"copy"});
    let invalid = call_send_packet(
        &mut scene,
        &json!({
            "packets":[{"cmd":"setPaused","paused":true},spawn],"step_ms":100
        }),
    );
    assert_eq!(invalid["isError"], true);
    assert_eq!(scene.bundle.as_ref().unwrap().actors.len(), 2);
    let request = json!({"expected_cursor":start["cursor"],"packet":spawn});
    let created = send(&mut scene, request.clone());
    assert_eq!(created["observations"]["copy"]["control"]["spawned"], true);
    assert_eq!(created["time_ms"], 0);
    assert_eq!(scene.bundle.as_ref().unwrap().actors[2].id, "copy");
    stale(&mut scene, &request);
    let moved = send(
        &mut scene,
        json!({
            "expected_cursor":created["cursor"], "observe":["first"],
            "packet":{"cmd":"setActorTransform","actor_id":"copy","position":[12,2,4],"yaw":1,"scale":2}
        }),
    );
    assert_eq!(moved["observations"]["copy"]["control"]["scale"], 2.);
    assert_eq!(
        moved["observations"]["first"],
        start["observations"]["first"]
    );
    assert_eq!(
        scene.bundle.as_ref().unwrap().actors[2].initial_position,
        [10., 2., 4.]
    );
    let removed = send(
        &mut scene,
        json!({"expected_cursor":moved["cursor"],"packet":remove}),
    );
    assert_eq!(removed["applied"], 1);
    assert_eq!(scene.bundle.as_ref().unwrap().actors.len(), 2);
    assert!(scene
        .sim
        .as_ref()
        .unwrap()
        .actor_transform("copy")
        .is_none());
}

#[test]
fn readback_includes_transient_layers_and_placement_without_a_clip() {
    let mut scene = session();
    let bone = scene.bundle.as_ref().unwrap().rigs[0].bones[0].id.clone();
    let layer = json!({"root_bone_id":bone,"clip_id":"wave","weight":0.5});
    for packet in [
        json!({"cmd":"setActorPoseLayer","actor_id":"first","layer":layer}),
        json!({"cmd":"setActorPoseLayer","actor_id":"first","layer":null}),
        json!({"cmd":"setActorPoseLayers","actor_id":"first","layers":[layer]}),
        json!({"cmd":"setActorPoseLayers","actor_id":"first","layers":[]}),
        json!({"cmd":"setActorJointSprings","actor_id":"first","joints":[{
            "bone_id":bone,"axis":[0,0,1],"initial_deg":12,"rest_deg":0,"max_deg":20,
            "frequency_hz":3,"damping_ratio":0.5
        }]}),
        json!({"cmd":"setActorJointSprings","actor_id":"first","joints":[]}),
    ] {
        let reply = send(&mut scene, json!({"packet":packet}));
        assert_eq!(reply["observations"]["first"]["control"]["id"], "first");
        assert_eq!(reply["applied"], 1);
    }

    let mut world = scene.bundle.as_ref().unwrap().clone();
    world.rigs[1].clips.clear();
    scene.replace_scene(world, None).unwrap();
    let reply = send(
        &mut scene,
        json!({"packet":{
            "cmd":"setActorTransform","actor_id":"other","position":[4,8,12],"yaw":0.5
        }}),
    );
    let prop = &reply["observations"]["other"];
    assert_eq!(prop["status"], "no_visual_evaluation");
    assert_eq!(prop["control"]["position"], json!([4., 8., 12.]));
    assert_eq!(reply["applied"], 1);
    assert_eq!(reply["ok"], false);
}

#[test]
fn animation_crossing_is_delivered_once_across_substeps_and_retry() {
    let mut scene = session();
    let start = send(&mut scene, json!({"observe":["first"]}));
    let request = json!({"expected_cursor":start["cursor"], "packets":[
        {"cmd":"setClipMarkers","actor_id":"first","clip_id":"wave",
            "markers":[{"name":"contact","time_ms":42}]},
        {"cmd":"playActorSequence","actor_id":"first","clips":["wave","idle"]}
    ],"step_ms":83});
    let stepped = send(&mut scene, request.clone());
    let markers: Vec<_> = stepped["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["event"] == "clipMarker")
        .collect();
    assert_eq!(markers.len(), 1);
    assert_eq!(markers[0]["actor_id"], "first");
    assert_eq!(markers[0]["name"], "contact");
    assert_eq!(markers[0]["clock_ms"], 42);
    stale(&mut scene, &request);
    let read = send(&mut scene, json!({"observe":["first"]}));
    assert_eq!(read["cursor"], stepped["cursor"]);
    assert_eq!(read["time_ms"], 83);
    assert_eq!(read["events"], json!([]));
    let next = send(&mut scene, json!({"observe":["first"],"step_ms":8}));
    assert_eq!(next["events"], json!([]));
}

#[test]
fn camera_uses_live_placement_and_invalidates_only_after_a_valid_write() {
    let mut scene = session();
    let moved = send(
        &mut scene,
        json!({"packet":{
            "cmd":"setActorTransform","actor_id":"first","position":[43,-8,9],"yaw":0.75,"scale":2
        }}),
    );
    let bundle = scene.bundle.as_ref().unwrap();
    let mut placed = bundle.actors[0].clone();
    placed.initial_position = [43., -8., 9.];
    placed.initial_yaw = 0.75;
    placed.scale = 2.;
    let bounds = estimate_actor_aabb(bundle, &placed);
    let preset = bundle.camera_presets[0].id.clone();
    let authored_position = bundle.actors[0].initial_position;
    let error = call_camera_frame_object(&mut scene, &json!({"actor_ids":["first","missing"]}));
    assert_eq!(error["isError"], true);
    assert_eq!(
        scene.bundle.as_ref().unwrap().actors[0].initial_position,
        authored_position
    );
    let read = send(&mut scene, json!({"observe":["first"]}));
    assert_eq!(read["cursor"], moved["cursor"]);
    let framed = payload(call_camera_frame_object(
        &mut scene,
        &json!({"actor_ids":["first"]}),
    ));
    let actual: voxlet_format::WorldAabb = serde_json::from_value(framed["aabb"].clone()).unwrap();
    assert_eq!(actual, bounds);
    let authored = &scene.bundle.as_ref().unwrap().actors[0];
    assert_ne!(authored.initial_position, placed.initial_position);
    assert_ne!(authored.scale, placed.scale);
    stale(
        &mut scene,
        &json!({"expected_cursor":moved["cursor"],"packets":[]}),
    );

    let start = send(&mut scene, json!({"observe":["first"]}));
    let invalid = call_camera_frame(&mut scene, &json!({"preset_id":preset,"target":[1,2]}));
    assert_eq!(invalid["isError"], true);
    payload(call_camera_frame(&mut scene, &json!({})));
    let read = send(&mut scene, json!({"observe":["first"]}));
    assert_eq!(read["cursor"], start["cursor"]);
    assert_eq!(read["camera"], start["camera"]);
    payload(call_camera_frame(&mut scene, &json!({"target":[1,2,3]})));
    stale(
        &mut scene,
        &json!({"expected_cursor":read["cursor"],"packets":[]}),
    );
}

#[test]
fn editing_an_unchanged_authored_field_only_clears_that_live_override() {
    let mut scene = session();
    let original = scene.bundle.as_ref().unwrap().actors[0].clone();
    let reset = scene
        .sim
        .as_ref()
        .unwrap()
        .actor_transform("first")
        .unwrap();
    send(
        &mut scene,
        json!({"packet":{
            "cmd":"setActorTransform","actor_id":"first","position":[12,3,8],"yaw":1,"scale":3
        }}),
    );
    payload(call_actor_update(
        &mut scene,
        &json!({"actor_id":"first","position":original.initial_position}),
    ));
    assert_eq!(
        scene.sim.as_ref().unwrap().actor_transform("first"),
        Some((reset.0, 1., 3.))
    );
    payload(call_actor_update(
        &mut scene,
        &json!({"actor_id":"first","scale":original.scale,"yaw_rad":original.initial_yaw}),
    ));
    assert_eq!(
        scene.sim.as_ref().unwrap().actor_transform("first"),
        Some(reset)
    );
}

#[test]
fn an_in_flight_move_exports_only_its_current_sample_and_manual_edits_cancel_it() {
    let mut scene = session();
    let mut world = scene.bundle.as_ref().unwrap().clone();
    let actor = &mut world.actors[0];
    actor.initial_position = [0.; 3];
    actor.initial_yaw = 0.;
    actor.scale = 1.;
    actor.surface_mode = SurfaceMode::Free3D;
    scene.replace_scene(world.clone(), None).unwrap();
    let motion = json!({
        "cmd":"setActorTransform","actor_id":"first","position":[10,4,2],
        "yaw":1,"scale":3,"duration_ms":100
    });
    send(&mut scene, json!({"packet":motion,"step_ms":50}));
    let sim = scene.sim.as_ref().unwrap();
    let current = sim.actor_transform("first").unwrap();
    assert!((current.0[0] - 5.).abs() < 0.001);
    assert!((current.1 - 0.5).abs() < 0.001);
    assert!((current.2 - 2.).abs() < 0.001);
    let mut saved = world.clone();
    placement::persist(sim, &mut saved.actors[0]);
    assert_eq!(
        VoxletSimulation::new(saved).actor_transform("first"),
        Some(current)
    );
    let mut video = VoxletSimulation::new(world.clone());
    video
        .try_apply_packet(placement::video_packet(sim, &world.actors[0]).unwrap())
        .unwrap();
    video.step(100.);
    assert_eq!(video.actor_transform("first"), Some(current));
    {
        let view = placement::Framing::sample(&mut world, sim);
        let framed = &view.scene().actors[0];
        assert_eq!(
            (framed.initial_position, framed.initial_yaw, framed.scale),
            current
        );
    }
    assert_eq!(world.actors[0].initial_position, [0.; 3]);

    // Stop another move at t=0, before its first sample differs from the authored value.
    scene.replace_scene(world, None).unwrap();
    send(&mut scene, json!({"packet":motion}));
    payload(call_actor_update(
        &mut scene,
        &json!({"actor_id":"first","position":[0,0,0]}),
    ));
    send(&mut scene, json!({"observe":["first"],"step_ms":100}));
    assert_eq!(
        scene.sim.as_ref().unwrap().actor_transform("first"),
        Some(([0.; 3], 0., 1.))
    );
}

#[test]
fn save_and_video_restore_overrides_without_baking_terrain_into_the_source() {
    let mut scene = session();
    let mut world = scene.bundle.as_ref().unwrap().clone();
    world.environment.base_ground_z = 4.;
    world.environment.height_grid_dims = [0, 0];
    world.environment.height_grid_z.clear();
    for actor in &mut world.actors {
        actor.surface_mode = SurfaceMode::Ground;
        actor.initial_position = [-4., 1., 17.];
    }
    scene.replace_scene(world.clone(), None).unwrap();
    send(
        &mut scene,
        json!({"packet":{
            "cmd":"setActorTransform","actor_id":"first","position":[2,3,9],"yaw":1,"scale":2
        }}),
    );
    let sim = scene.sim.as_ref().unwrap();
    let expected = ([2., 3., 9.], 1., 2.);
    let mut video = VoxletSimulation::new(world.clone());
    assert!(placement::video_packet(sim, &world.actors[1]).is_none());
    video
        .try_apply_packet(placement::video_packet(sim, &world.actors[0]).unwrap())
        .unwrap();
    assert_eq!(video.actor_transform("first"), Some(expected));

    let scratch = ScratchDir::new(&std::env::temp_dir()).unwrap();
    for persist in [true, false] {
        let path = scratch.path().join(format!("{persist}.vxc"));
        payload(call_save_scene(
            &mut scene,
            &json!({
                "out_vxc_path":path, "persist_runtime_state":persist
            }),
        ));
        let restored =
            VoxletWorldBundle::decode_vxc(&std::fs::read(path).unwrap(), &VoxletLimits::default())
                .unwrap();
        assert_eq!(restored.actors[1].surface_mode, SurfaceMode::Ground);
        assert_eq!(
            restored.actors[1].initial_position,
            world.actors[1].initial_position
        );
        if persist {
            assert_eq!(restored.actors[0].surface_mode, SurfaceMode::Free3D);
            assert_eq!(
                VoxletSimulation::new(restored).actor_transform("first"),
                Some(expected)
            );
        } else {
            assert_eq!(restored.actors[0].surface_mode, SurfaceMode::Ground);
            assert_eq!(
                restored.actors[0].initial_position,
                world.actors[0].initial_position
            );
        }
    }
    assert_eq!(
        scene.sim.as_ref().unwrap().actor_transform("first"),
        Some(expected)
    );
    send(
        &mut scene,
        json!({"packet":{"cmd":"resetActorTransform","actor_id":"first"}}),
    );
    let sim = scene.sim.as_ref().unwrap();
    assert_eq!(sim.actor_transform("first").unwrap().0, [-4., 1., 4.]);
    assert!(placement::video_packet(sim, &world.actors[0]).is_none());
}

#[test]
fn relative_placement_reads_the_live_anchor_and_preserves_its_reset_position() {
    let mut scene = session();
    let first = scene.bundle.as_ref().unwrap().actors[0].clone();
    send(
        &mut scene,
        json!({"packets":[
            {"cmd":"setActorTransform","actor_id":"first","position":[30,2,1],"yaw":0},
            {"cmd":"setAgentStateMachine","spec":{"default_state":"thinking","rules":[
                {"state":"thinking","clip_id":"wave","motion_boost":1.5,"transition_ms":0}
            ]}}
        ]}),
    );
    let placed = payload(crate::commands::mcp::call_actor_place(
        &mut scene,
        &json!({
            "actor_id":"nearby","rig_id":first.rig_id,
            "relative_to":{"anchor_actor_id":"first","offset":[5,0,0]}
        }),
    ));
    assert_eq!(placed["position"], json!([35., 2., 1.]));
    let sim = scene.sim.as_ref().unwrap();
    assert_eq!(sim.actor_transform("first").unwrap().0, [30., 2., 1.]);
    assert_eq!(sim.actor_transform("nearby").unwrap().0, [35., 2., 1.]);
    assert_eq!(
        sim.control_actor("nearby", false).unwrap()["state"],
        "thinking"
    );
    assert_eq!(
        sim.bundle.actors[0].initial_position,
        first.initial_position
    );
    assert_eq!(
        scene.bundle.as_ref().unwrap().actors[0].initial_position,
        first.initial_position
    );
}

#[test]
fn compact_mcp_read_and_guarded_packet_share_the_scene_version() {
    let mut scene = session();
    let moved = send(
        &mut scene,
        json!({"packets":[
            {"cmd":"setActorTransform","actor_id":"first","position":[2,3,4],"yaw":0},
            {"cmd":"setActorTransform","actor_id":"other","position":[2,3,8],"yaw":0}
        ]}),
    );
    let snapshot = payload(super::call_observe_actors(
        &scene,
        &json!({
            "near":{"actor_id":"first","radius":4,"limit":1},"actor_ids":["other"]
        }),
    ));
    assert_eq!(snapshot["cursor"], moved["cursor"]);
    assert_eq!(snapshot["actors"][0]["id"], "other");
    assert_eq!(snapshot["actors"][0]["distance"], 4.);
    let pass = json!({"packets":[],"expected_cursor":snapshot["cursor"]});
    let written = send(&mut scene, pass.clone());
    assert_ne!(written["cursor"], snapshot["cursor"]);
    stale(&mut scene, &pass);
}
