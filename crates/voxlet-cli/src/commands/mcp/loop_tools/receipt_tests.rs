use super::{call_send_packet, needs_particle_step, schema, McpSession};
use crate::commands::mcp::call_craft_pixel;
use serde_json::{json, Value};
use voxlet_format::{RigExtensions, RigParamKind, RigParamSpec, RigSocketSpec, SocketPartOption};
use voxlet_sim::VoxletSimulation;

/// Same drawing on two rigs. Only the first has the action, socket and parameter.
pub(super) fn session() -> McpSession {
    let mut session = McpSession::default();
    let recipe = (schema::lookup("pixel-grid").unwrap().example)();
    let result = call_craft_pixel(&mut session, &recipe);
    assert_eq!(result["isError"], false, "{result}");
    let bundle = session.bundle.as_mut().unwrap();
    bundle.actors[0].id = "first".into();
    let mut other = bundle.actors[0].clone();
    let mut other_rig = bundle.rigs[0].clone();
    other_rig.id = "other_rig".into();
    other.id = "other".into();
    other.rig_id = other_rig.id.clone();
    bundle.actors.push(other);
    bundle.rigs.push(other_rig);
    let rig = &mut bundle.rigs[0];
    let mut wave = rig.clips[0].clone();
    wave.id = "wave".into();
    rig.clips.push(wave);
    rig.sockets.push(RigSocketSpec {
        id: "mount".into(),
        label: "Mount".into(),
        bone_id: rig.bones[0].id.clone(),
        category: String::new(),
        local_offset: [0.; 3],
        local_rotation_quat: [0., 0., 0., 1.],
        local_scale: [1.; 3],
        default_part_id: None,
        hides_bones: Vec::new(),
        allowed_parts: vec![SocketPartOption {
            id: "marker".into(),
            label: "Marker".into(),
            visual: rig.bones[0].visual.clone(),
        }],
    });
    rig.extensions = Some(RigExtensions {
        params: vec![RigParamSpec {
            id: "energy".into(),
            kind: RigParamKind::Scalar,
            unit: String::new(),
            default_value: 0.25,
            min: 0.,
            max: 1.,
            allow_action: true,
            allow_host: true,
        }],
        ..Default::default()
    });
    session.sim = Some(VoxletSimulation::new(bundle.clone()));
    session
}

pub(super) fn send(session: &mut McpSession, args: Value) -> Value {
    let result = call_send_packet(session, &args);
    assert_eq!(result["isError"], false, "{result}");
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn unknown_actor_and_fallback_are_never_counted_as_playback() {
    let mut scene = session();
    let reply = send(
        &mut scene,
        json!({
            "packets": [
                {"cmd":"playActorClip","actor_id":"gone","clip_id":"idle"},
                {"cmd":"playActorClip","actor_id":"first","clip_id":"missing"}
            ],
            "observe":["other"]
        }),
    );
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["received"], 2);
    assert_eq!(reply["applied"], 0);
    assert_eq!(reply["accepted"], 0);
    let rows = &reply["receipts"];
    assert_eq!(rows[0]["targets"][0]["reason"], "unknown_actor");
    assert_eq!(rows[1]["targets"][0]["reason"], "unknown_clip");
    assert_eq!(rows[1]["status"], "unresolved");
    let observed = &reply["observations"];
    assert_eq!(observed["gone"]["status"], "unknown_actor");
    assert_eq!(observed["first"]["requested_clip"], "missing");
    assert_eq!(observed["first"]["status"], "unresolved");
    assert!(observed["first"]["resolved_clip"].is_null());
    assert_eq!(observed["first"]["sampled_clip"], "idle");
    assert_eq!(observed["other"]["resolved_clip"], "idle");
}

#[test]
fn transient_preview_reports_actual_set_repeat_and_clear() {
    let mut scene = session();
    let bone = scene.bundle.as_ref().unwrap().rigs[0].bones[0].id.clone();
    let mut packet = json!({"cmd":"setBonePreview","actor_id":"first","bone_id":bone,
        "rotation_quat":[0,0,1,0]});
    for enabled in [true, false] {
        if !enabled {
            packet["rotation_quat"] = Value::Null;
        }
        let result = send(&mut scene, json!({"packets":[packet,packet]}));
        assert_eq!(result["ok"], true);
        assert_eq!(result["applied"], 1);
        assert_eq!(result["accepted"], 2);
        assert_eq!(result["receipts"][0]["bone_id"], bone);
        assert_eq!(result["receipts"][1]["status"], "unchanged");
        assert_eq!(scene.sim.as_ref().unwrap().has_pose_preview(), enabled);
    }
}

#[test]
fn substeps_keep_the_scene_clock_aligned_with_playback() {
    let mut scene = session();
    let mut total = 0u64;
    for dt in [300, 16, 317, 50, 1000] {
        let reply = send(&mut scene, json!({"observe":["first"],"step_ms":dt}));
        total += dt;
        assert_eq!(reply["time_ms"], total);
        let clock = reply["observations"]["first"]["clock_ms"].as_f64().unwrap();
        assert!((clock - total as f64).abs() < 0.001);
    }
    let sim = scene.sim.as_mut().unwrap();
    sim.reset_and_seek(0);
    sim.step(0.4);
    sim.step(0.4);
    assert_eq!(sim.time_ms, 1);
    sim.reset_and_seek(42);
    sim.step(0.6);
    assert_eq!(sim.time_ms, 43);
}

#[test]
fn camera_receipts_reflect_actual_framing_and_manual_takeover() {
    let mut scene = session();
    let camera = json!({
        "cmd":"setCamera","target":[0,0,13],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":36
    });
    let reply = send(
        &mut scene,
        json!({"packets":[
            camera,camera,{"cmd":"setTourPlaying","playing":true},camera,
            {"cmd":"zoomCamera","factor":0.25},{"cmd":"zoomCamera","factor":0.25}
        ]}),
    );
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["accepted"], 6);
    assert_eq!(reply["applied"], 4);
    assert_eq!(reply["receipts"][1]["status"], "unchanged");
    assert_eq!(reply["receipts"][3]["status"], "applied");
    assert_eq!(reply["receipts"][5]["status"], "unchanged");
    assert_eq!(reply["camera"]["ortho_height_voxels"], 16.0);
    let missing = send(
        &mut scene,
        json!({"packet":{"cmd":"selectPreset","id":"gone"}}),
    );
    assert_eq!(missing["ok"], false);
    assert_eq!(
        missing["receipts"][0]["targets"][0]["reason"],
        "unknown_preset"
    );
    assert_eq!(missing["camera"], reply["camera"]);
}

#[test]
fn read_after_timeout_does_not_replay_or_advance() {
    let mut scene = session();
    let play = json!({"cmd":"playActorClip","actor_id":"first","clip_id":"wave"});
    let start = send(
        &mut scene,
        json!({"packet":play,"step_ms":64,"observe":["other"]}),
    );
    let first = &start["observations"]["first"];
    assert_eq!(start["receipts"][0]["targets"][0]["status"], "changed");
    assert_eq!(first["status"], "transitioning");
    assert_eq!(first["transition"]["from"], "idle");
    assert_eq!(first["transition"]["to"], "wave");
    assert!(first["clock_ms"].as_f64().unwrap() > 0.);
    let read = send(&mut scene, json!({"observe":["first","other"]}));
    assert_eq!(read["received"], 0);
    assert_eq!(read["time_ms"], start["time_ms"]);
    assert_eq!(read["observations"], start["observations"]);
    let settled = send(
        &mut scene,
        json!({"observe":["first","other"],"step_ms":600}),
    );
    assert_eq!(settled["observations"]["first"]["status"], "sampled");
    assert_eq!(settled["observations"]["first"]["resolved_clip"], "wave");
    assert_eq!(settled["observations"]["other"]["resolved_clip"], "idle");
    let repeat = send(&mut scene, json!({"packet":play}));
    assert_eq!(repeat["receipts"][0]["targets"][0]["status"], "retriggered");
    assert_eq!(repeat["applied"], 1);
    assert_eq!(repeat["observations"]["first"]["clock_ms"], 0.);
}

#[test]
fn identical_bubble_only_counts_again_after_its_timer_changes() {
    let mut scene = session();
    let mut bubble = json!({"cmd":"setSpeechBubble","actor_id":"*","text":"Hi","duration_ms":2000});
    let primary = bubble.clone();
    bubble["actor_id"] = json!("first");
    let result = send(
        &mut scene,
        json!({"packets":[primary,bubble],"step_ms":100}),
    );
    assert_eq!(result["applied"], 1);
    assert_eq!(result["accepted"], 2);
    assert_eq!(result["receipts"][1]["status"], "unchanged");
    let refreshed = send(&mut scene, json!({"packet":bubble}));
    assert_eq!(refreshed["applied"], 1);
    assert_eq!(refreshed["active_speech_bubbles"][0]["remaining_ms"], 2000);
}

#[test]
fn patrol_movement_does_not_mask_a_repeated_override() {
    let mut scene = session();
    let world = scene.bundle.as_mut().unwrap();
    world.splines.push(voxlet_format::NavSpline {
        id: "path".into(),
        waypoints: vec![[0., 0., 0.], [30., 0., 0.]],
        closed_loop: false,
        surface_mode: voxlet_format::SurfaceMode::Free3D,
    });
    world.actors[0].behavior = voxlet_format::ActorBehavior::SplinePatrol {
        spline_id: "path".into(),
        speed_vps: 5.,
        initial_progress_u: 0.,
        lateral_offset: 0.,
        walk_clip_id: "idle".into(),
        stops: vec![],
    };
    scene.sim = Some(VoxletSimulation::new(world.clone()));
    for (id, clip, expected) in [
        ("first", "wave", "changed"),
        ("first", "wave", "retriggered"),
        ("*", "idle", "changed"),
    ] {
        let result = send(
            &mut scene,
            json!({
                "packet":{"cmd":"playActorClip","actor_id":id,"clip_id":clip},"step_ms":600
            }),
        );
        assert_eq!(result["receipts"][0]["targets"][0]["status"], expected);
        assert_eq!(result["observations"]["first"]["requested_clip"], clip);
    }
    // Patrols are observed at their current position but retain their path on export.
    let sim = scene.sim.as_ref().unwrap();
    let mut actor = sim.bundle.actors[0].clone();
    let initial = actor.initial_position;
    assert_ne!(sim.actor_transform(&actor.id).unwrap().0, initial);
    assert!(super::placement::video_packet(sim, &actor).is_none());
    super::placement::persist(sim, &mut actor);
    assert_eq!(actor.initial_position, initial);
}

#[test]
fn exact_seek_retains_unwrapped_time_and_uncertified_commands_are_excluded() {
    let mut scene = session();
    let seek = json!({"cmd":"seekActorTimeMs","actor_id":"first","clip_id":"wave","time_ms":1700});
    let result = send(
        &mut scene,
        json!({
            "packets":[seek,seek,{"cmd":"setShatter","amount":0.5}]
        }),
    );
    assert_eq!(result["ok"], false);
    assert_eq!(result["applied"], 1);
    assert_eq!(result["accepted"], 2);
    assert_eq!(result["receipts"][1]["status"], "unchanged");
    assert_eq!(result["receipts"][2]["status"], "unverified");
    assert_eq!(result["time_ms"], 0);
    assert_eq!(result["observations"]["first"]["clock_ms"], 1700.);
    assert!(result["observations"]["first"]["transition"].is_null());
}

#[test]
fn timeline_seek_reports_and_observes_the_complete_group() {
    let mut scene = session();
    let world = scene.bundle.as_mut().unwrap();
    for (index, actor) in world.actors.iter_mut().enumerate() {
        actor.behavior = voxlet_format::ActorBehavior::Synced {
            group: "cast".into(),
            clip_id: "idle".into(),
            phase_offset_ms: index as u32 * 100,
        };
    }
    scene.sim = Some(VoxletSimulation::new(world.clone()));
    let packet = json!({"cmd":"seekTimeline", "group":"cast", "time_ms":500});
    let reply = send(&mut scene, json!({"packets":[packet,packet]}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["time_ms"], 500);
    assert_eq!(reply["receipts"][0]["group"], "cast");
    assert_eq!(reply["receipts"][1]["status"], "unchanged");
    assert_eq!(reply["observations"]["first"]["clock_ms"], 500.);
    assert_eq!(reply["observations"]["other"]["clock_ms"], 600.);
}

#[test]
fn pending_particle_inputs_survive_readback_until_the_next_clock_step() {
    let mut scene = session();
    let mut particle = json!({
        "cmd":"spawnParticleBurst","count":8,"origin":[0.,0.,0.],
        "speed":1.,"spread":1.,"lifetime_sec":1.,"gravity":-1.,"size":1.,
        "color_rgba":[255,255,255,255],"end_color_rgba":[255,255,255,0],
        "emissive":0.,"drag":0.,"bounce":0.
    });
    let queued = send(&mut scene, json!({"packet":particle}));
    assert_eq!(queued["receipts"][0]["targets"][0]["status"], "queued");
    send(&mut scene, json!({"observe":["first"]}));
    assert!(scene.renderer.is_none());
    let sim = scene.sim.as_mut().unwrap();
    sim.peek_world();
    // The decision is made before the snapshot drains the burst. No GPU is
    // needed to check that a later, unrelated call would hand off that frame.
    assert!(needs_particle_step(sim, None));
    assert_eq!(sim.step(16.).particle_bursts.len(), 1);
    assert!(!needs_particle_step(sim, None));
    particle.as_object_mut().unwrap().remove("count");
    particle["cmd"] = json!("setParticleEmitter");
    particle["rate"] = json!(16.);
    particle["enabled"] = json!(true);
    send(&mut scene, json!({"packet":particle}));
    send(
        &mut scene,
        json!({"packet":{"cmd":"setNightBlend","value":0.5}}),
    );
    let sim = scene.sim.as_mut().unwrap();
    assert!(needs_particle_step(sim, None));
    assert!(sim.step(16.).particle_emitter.is_some());
    assert!(needs_particle_step(sim, None));
    particle["enabled"] = json!(false);
    send(&mut scene, json!({"packet":particle}));
    assert!(!needs_particle_step(scene.sim.as_ref().unwrap(), None));
}

#[test]
fn mixed_broadcast_only_counts_real_writes_and_reports_unchanged_retries() {
    let mut scene = session();
    let reply = send(
        &mut scene,
        json!({"packets":[
            {"cmd":"setSocketPart","actor_id":"*","socket_id":"mount","part_id":"marker"},
            {"cmd":"setSocketPart","actor_id":"first","socket_id":"mount","part_id":"marker"},
            {"cmd":"setSocketPart","actor_id":"first","socket_id":"mount","part_id":"bad"}
        ]}),
    );
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["accepted"], 2);
    assert_eq!(reply["applied"], 1);
    let rows = &reply["receipts"];
    assert_eq!(rows[0]["status"], "partial");
    assert_eq!(rows[0]["targets"][0]["actor_id"], "first");
    assert_eq!(rows[0]["targets"][0]["status"], "changed");
    assert_eq!(rows[0]["targets"][1]["actor_id"], "other");
    assert_eq!(rows[0]["targets"][1]["reason"], "unknown_socket");
    assert_eq!(rows[1]["status"], "unchanged");
    assert_eq!(rows[2]["targets"][0]["reason"], "unknown_part");
    assert_eq!(
        reply["observations"]["first"]["sockets"][0]["active_part_id"],
        "marker"
    );
    let clear =
        json!({"cmd":"setSocketPart","actor_id":"first","socket_id":"mount","part_id":null});
    let reply = send(&mut scene, json!({"packets":[clear,clear]}));
    assert_eq!(reply["ok"], true);
    assert_eq!(reply["applied"], 1);
    assert_eq!(reply["receipts"][0]["status"], "applied");
    assert_eq!(reply["receipts"][1]["status"], "unchanged");
    assert_eq!(
        reply["observations"]["first"]["sockets"][0]["explicit"],
        true
    );
    assert!(reply["observations"]["first"]["sockets"][0]["active_part_id"].is_null());
}

#[test]
fn strict_batch_rejection_runs_neither_earlier_writes_nor_steps() {
    let mut scene = session();
    send(
        &mut scene,
        json!({"packet":{"cmd":"setSocketPart","actor_id":"first","socket_id":"mount","part_id":"marker"}}),
    );
    for invalid in [
        json!({"cmd":"playActorClip","actor_id":"first"}),
        json!({"cmd":"setAgentParam","actor_id":"first","name":"energy","value":3.0}),
        json!({"cmd":"setBonePreview","actor_id":"*","bone_id":"root","rotation_quat":[0,0,0,1]}),
        json!({"cmd":"setSocketPart","actor_id":"first","socket_id":"mount"}),
        json!({"cmd":"setSocketPart","actor_id":"first","socket_id":"mount","partId":"marker"}),
    ] {
        let reply = call_send_packet(
            &mut scene,
            &json!({
                "packet":{"cmd":"playActorClip","actor_id":"first","clip_id":"wave"},
                "packets":[invalid,{"cmd":"setPaused","paused":true}],
                "step_ms":80
            }),
        );
        assert_eq!(reply["isError"], true);
        let body: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body["applied"], 0);
        assert_eq!(body["receipts"][0]["status"], "not_executed");
        assert_eq!(body["receipts"][1]["index"], 1);
        assert_eq!(body["receipts"][1]["status"], "rejected");
        assert_eq!(body["receipts"][2]["status"], "not_executed");
        let sim = scene.sim.as_ref().unwrap();
        assert_eq!(sim.time_ms, 0);
        assert_eq!(
            sim.actor_sockets("first")[0].active_part_id.as_deref(),
            Some("marker")
        );
        assert_eq!(
            sim.actor_playback("first").unwrap().requested_clip_id,
            "idle"
        );
    }
}

#[test]
fn parameter_evidence_distinguishes_explicit_zero_clear_and_unbound_values() {
    let mut scene = session();
    let reply = send(
        &mut scene,
        json!({"packet":{
            "cmd":"setAgentParam","actor_id":"*","name":"energy","value":0.
        }}),
    );
    assert_eq!(reply["receipts"][0]["status"], "partial");
    assert_eq!(
        reply["receipts"][0]["targets"][1]["reason"],
        "unbound_parameter"
    );
    let param = &reply["observations"]["first"]["params"][0];
    assert_eq!(param["source"], "host_override");
    assert_eq!(param["value"], 0.);
    let restored = send(
        &mut scene,
        json!({"packet":{
            "cmd":"clearAgentParam","actor_id":"first","name":"energy"
        }}),
    );
    let param = &restored["observations"]["first"]["params"][0];
    assert_eq!(param["source"], "default");
    assert_eq!(param["value"], 0.25);
}
