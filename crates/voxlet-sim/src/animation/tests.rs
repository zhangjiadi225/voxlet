use super::*;
use crate::packet::HostPacket;
use serde_json::{json, Value};

fn scene() -> VoxletSimulation {
    let mut world = crate::agent_rt::tests::make_test_bundle();
    let clips = &mut world.rigs[0].clips;
    clips[1].mode = LoopMode::Once;
    clips[2].mode = LoopMode::PingPong;
    for clip in clips {
        clip.duration_ms = 100;
        clip.art_tick_hz = 5; // Markers can fall between two distinct drawings.
    }
    let mut second = world.actors[0].clone();
    second.id = "other".into();
    world.actors.push(second);
    let mut sim = VoxletSimulation::new(world);
    sim.drain_events();
    sim
}

fn subscribe(sim: &mut VoxletSimulation, actor: &str, clip: &str, times: &[u32]) {
    sim.try_apply_packet(HostPacket::SetClipMarkers {
        actor_id: actor.into(),
        clip_id: clip.into(),
        markers: Some(
            times
                .iter()
                .map(|&time_ms| ClipMarker {
                    time_ms,
                    name: format!("at{time_ms}"),
                })
                .collect(),
        ),
    })
    .unwrap();
}

fn play(sim: &mut VoxletSimulation, clips: &[&str]) {
    sim.receive_packet_json(
        &json!({
            "cmd": "playActorSequence", "actor_id": "pet_0", "clips": clips
        })
        .to_string(),
    )
    .unwrap();
}

fn events(sim: &mut VoxletSimulation) -> Vec<Value> {
    sim.drain_events().into_iter().map(|e| json!(e)).collect()
}

#[test]
fn timeline_seek_and_reverse_are_silent_until_forward_play_crosses_a_marker() {
    let mut sim = scene();
    subscribe(&mut sim, "pet_0", "idle_breath", &[40]);
    sim.try_apply_packet(HostPacket::SeekTimeline {
        time_ms: 80,
        group: Some("*".into()),
    })
    .unwrap();
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: -1. })
        .unwrap();
    sim.step(60.);
    assert!(events(&mut sim).is_empty());
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: 1. })
        .unwrap();
    sim.step(30.);
    let fired = events(&mut sim);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0]["clock_ms"], 40);
}

#[test]
fn repeated_and_ping_pong_boundaries_keep_their_arriving_direction() {
    let mut sim = scene();
    subscribe(&mut sim, "pet_0", "happy_jump", &[100, 0, 40]);
    play(&mut sim, &["happy_jump"]);
    sim.step(400.);
    let trace = events(&mut sim);
    let timed: Vec<_> = trace
        .iter()
        .map(|e| {
            (
                e["clock_ms"].as_u64().unwrap(),
                e["clip_time_ms"].as_u64().unwrap(),
                e["direction"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        timed,
        [
            (0, 0, 1),
            (40, 40, 1),
            (100, 100, 1),
            (160, 40, -1),
            (200, 0, -1),
            (240, 40, 1),
            (300, 100, 1),
            (360, 40, -1),
            (400, 0, -1),
        ]
    );
    sim.step(0.);
    sim.evaluate_snapshot();
    sim.peek_world();
    sim.step(1.);
    assert!(events(&mut sim).is_empty());
}

#[test]
fn simultaneous_markers_keep_source_order_on_the_return_leg() {
    let mut sim = scene();
    sim.try_apply_packet(HostPacket::SetClipMarkers {
        actor_id: "pet_0".into(),
        clip_id: "happy_jump".into(),
        markers: Some(
            ["first", "second"]
                .map(|name| ClipMarker {
                    name: name.into(),
                    time_ms: 40,
                })
                .to_vec(),
        ),
    })
    .unwrap();
    play(&mut sim, &["happy_jump"]);
    sim.step(200.);
    let trace = events(&mut sim);
    let names = trace
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["first", "second", "first", "second"]);
}

#[test]
fn loop_seam_is_ordered_and_a_queued_loop_exits_without_reentering() {
    let mut sim = scene();
    subscribe(&mut sim, "pet_0", "idle_breath", &[0, 100]);
    play(&mut sim, &["idle_breath"]);
    sim.step(100.);
    let trace = events(&mut sim);
    assert_eq!(trace.len(), 3);
    assert_eq!(trace[1]["name"], "at100");
    assert_eq!(trace[2]["name"], "at0");
    sim.step(1.);
    assert!(events(&mut sim).is_empty());
    play(&mut sim, &["idle_breath", "idle_breath"]);
    sim.step(100.);
    let trace = events(&mut sim);
    assert_eq!(trace.len(), 4);
    assert_eq!(trace[2]["event"], "clipEnded");
    assert_eq!(trace[2]["next_clip_id"], "idle_breath");
    assert_eq!(trace[3]["sequence_index"], 1);
    assert_eq!(trace[3]["name"], "at0");
    assert_eq!(trace[3]["at_ms"], 201.);
    sim.step(1.);
    assert!(events(&mut sim).is_empty());
}

#[test]
fn one_large_step_matches_many_with_duplicate_clips_and_offscreen_actors() {
    let run = |steps: &[f32]| {
        let mut sim = scene();
        sim.time_scale = 2.;
        sim.actors[0].position.x = 1_000_000.;
        subscribe(&mut sim, "pet_0", "work_typing", &[15, 98]);
        subscribe(&mut sim, "other", "idle_breath", &[22]);
        play(
            &mut sim,
            &["work_typing", "work_typing", "happy_jump", "work_typing"],
        );
        for &dt in steps {
            sim.step_rendered(dt);
        }
        let playback = sim.actor_playback("pet_0").unwrap();
        assert_eq!(playback.clip_id, "work_typing");
        assert_eq!(playback.sample.requested_ms, 123.);
        assert_eq!(playback.sample.sampled_ms, 100.);
        let trace = events(&mut sim);
        assert_eq!(trace[0]["actor_id"], "pet_0");
        assert_eq!(trace[1]["actor_id"], "other");
        assert_eq!(
            trace.iter().filter(|e| e["event"] == "clipEnded").count(),
            4
        );
        assert!(trace
            .iter()
            .any(|e| e["event"] == "clipEnded" && e["at_ms"] == 400. && e["sequence_index"] == 2));
        assert!(!sim.actors[0].has_sequence());
        trace
    };
    assert_eq!(run(&[261.5]), run(&[50., 50., 100., 20., 41.5]));
}

#[test]
fn exact_seek_reports_cancelling_a_pending_origin_marker_only_once() {
    let mut sim = scene();
    sim.clip_morph = false;
    let clip = "work_typing";
    subscribe(&mut sim, "pet_0", clip, &[40, 0]);
    sim.try_apply_packet(HostPacket::PlayActorClip {
        actor_id: "pet_0".into(),
        clip_id: clip.into(),
    })
    .unwrap();

    for expected in [PacketEffect::Changed, PacketEffect::Unchanged] {
        let result = sim
            .try_apply_packet_with_receipt(HostPacket::SeekActorTimeMs {
                actor_id: "pet_0".into(),
                clip_id: clip.into(),
                time_ms: 0,
            })
            .unwrap();
        assert_eq!(result[0].effect, expected);
    }
    sim.step(40.);
    let trace = events(&mut sim);
    assert_eq!(trace.len(), 1);
    assert_eq!(trace[0]["name"], "at40");
}

#[test]
fn pause_seek_and_replay_never_duplicate_an_edge() {
    let mut sim = scene();
    subscribe(&mut sim, "pet_0", "work_typing", &[0, 40, 80]);
    play(&mut sim, &["work_typing", "happy_jump"]);
    sim.paused = true;
    sim.step(200.);
    assert_eq!(sim.actors[0].transition_elapsed_ms, 0.);
    assert!(events(&mut sim).is_empty());
    sim.paused = false;
    sim.step(39.75);
    assert_eq!(events(&mut sim).len(), 1);
    sim.step(0.25);
    assert_eq!(events(&mut sim)[0]["name"], "at40");
    sim.seek_actor_time_ms("pet_0", "work_typing", 80).unwrap();
    assert!(events(&mut sim).is_empty());
    sim.step(500.);
    let trace = events(&mut sim);
    assert_eq!(trace.len(), 1);
    assert_eq!(trace[0]["event"], "clipEnded");
    assert_eq!(trace[0]["next_clip_id"], Value::Null);
    assert_eq!(sim.actor_playback("pet_0").unwrap().clip_id, "work_typing");
    sim.step(100.);
    assert!(events(&mut sim).is_empty());
    sim.reset_and_seek(40);
    assert!(events(&mut sim).is_empty());
    sim.step(40.);
    assert_eq!(events(&mut sim)[0]["name"], "at80");
    sim.apply_packet(HostPacket::PlayActorClip {
        actor_id: "*".into(),
        clip_id: "work_typing".into(),
    });
    sim.step(40.);
    assert_eq!(events(&mut sim).len(), 2);
}

#[test]
fn invalid_or_lower_priority_replacements_leave_the_original_queue_intact() {
    let mut sim = scene();
    sim.receive_packet_json(r#"{"cmd":"playActorSequence","actor_id":"pet_0","clips":["work_typing","happy_jump"],"priority":5}"#).unwrap();
    assert_eq!(sim.actors[0].sequence_status(), Some((0, 2, 5)));
    sim.step(50.);
    for raw in [
        json!({"cmd":"playActorSequence","actor_id":"pet_0","clips":[]}),
        json!({"cmd":"playActorSequence","actor_id":"pet_0","clips":["idle_breath","missing"]}),
        json!({"cmd":"setClipMarkers","actor_id":"pet_0","clip_id":"work_typing","markers":[{"name":"late","time_ms":101}]}),
        json!({"cmd":"setClipMarkers","actor_id":"*","clip_id":"work_typing","markers":[]}),
    ] {
        let packet = serde_json::from_value(raw).unwrap();
        assert!(sim.validate_packet(&packet).is_err());
        assert!(sim.try_apply_packet(packet).is_err());
    }
    let replacement = |priority| HostPacket::PlayActorSequence {
        actor_id: "pet_0".into(),
        clips: vec!["idle_breath".into()],
        priority,
    };
    let skipped = sim.try_apply_packet_with_receipt(replacement(4)).unwrap();
    assert_eq!(
        skipped[0].effect,
        PacketEffect::Skipped {
            reason: "lower_priority"
        }
    );
    sim.step(50.);
    assert_eq!(sim.actor_playback("pet_0").unwrap().clip_id, "happy_jump");
    assert_eq!(sim.actors[0].sequence_status(), Some((1, 2, 5)));
    assert_eq!(events(&mut sim).len(), 1);
    let accepted = sim.try_apply_packet_with_receipt(replacement(5)).unwrap();
    assert_eq!(accepted[0].effect, PacketEffect::Changed);
    sim.step(220.);
    assert_eq!(sim.actors[0].sequence_status(), Some((0, 1, 5)));
    assert!(events(&mut sim).is_empty());
    sim.apply_packet(HostPacket::PlayActorClip {
        actor_id: "pet_0".into(),
        clip_id: "work_typing".into(),
    });
    sim.step(150.);
    assert!(events(&mut sim).is_empty());
    assert!(sim.actors[0].animation.is_none());
}

#[test]
fn clear_requires_explicit_null_and_replaces_only_one_actor() {
    let mut sim = scene();
    subscribe(&mut sim, "pet_0", "idle_breath", &[20]);
    subscribe(&mut sim, "other", "idle_breath", &[20]);
    let mut packet = json!({"cmd":"setClipMarkers","actor_id":"pet_0","clip_id":"idle_breath"});
    assert!(sim.receive_packet_json(&packet.to_string()).is_err());
    packet["markers"] = Value::Null;
    sim.receive_packet_json(&packet.to_string()).unwrap();
    sim.step(20.);
    let trace = events(&mut sim);
    assert_eq!(trace.len(), 1);
    assert_eq!(trace[0]["actor_id"], "other");
}

#[test]
fn id_reuse_drops_undrained_markers_and_reordering_preserves_the_surviving_queue() {
    let mut sim = scene();
    subscribe(&mut sim, "pet_0", "idle_breath", &[20]);
    let spawn = HostPacket::SpawnActor {
        actor_id: "temp".into(),
        template_id: "pet_0".into(),
        position: [0.; 3],
        yaw: 0.,
    };
    sim.try_apply_packet(spawn.clone()).unwrap();
    subscribe(&mut sim, "temp", "idle_breath", &[10]);
    play(&mut sim, &["work_typing", "happy_jump"]);
    sim.step(10.);
    assert!(
        matches!(sim.pending_events.last(), Some(EngineEvent::ClipMarker { actor_id, .. }) if actor_id == "temp")
    );
    sim.try_apply_packet(HostPacket::DespawnActor {
        actor_id: "temp".into(),
    })
    .unwrap();
    sim.try_apply_packet(spawn).unwrap();
    let mut reordered = sim.bundle.clone();
    reordered.actors.reverse();
    sim.reconcile_members(reordered);
    sim.step(90.);
    let trace = events(&mut sim);
    assert_eq!(trace.len(), 1);
    assert_eq!(trace[0]["event"], "clipEnded");
    assert_eq!(trace[0]["actor_id"], "pet_0");
    let survivor = &sim.actors[sim.actor_lookup["pet_0"]];
    assert_eq!(survivor.sequence_status(), Some((1, 2, 0)));
    assert!(sim.actors[sim.actor_lookup["temp"]].animation.is_none());
}

fn patrol_scene(stop_clip: &str, action_mode: LoopMode) -> VoxletSimulation {
    let mut world = scene().bundle;
    world.rigs[0].walk_reference_speed = 4.;
    world.rigs[0].clips[1].mode = action_mode;
    world.splines.push(voxlet_format::NavSpline {
        id: "path".into(),
        waypoints: vec![[0.; 3], [8., 0., 0.]],
        closed_loop: false,
        surface_mode: voxlet_format::SurfaceMode::Free3D,
    });
    world.actors[0].behavior = ActorBehavior::SplinePatrol {
        spline_id: "path".into(),
        speed_vps: 8.,
        initial_progress_u: 0.,
        lateral_offset: 0.,
        walk_clip_id: "idle_breath".into(),
        stops: vec![voxlet_format::SplineStop {
            progress_u: 0.125,
            hold_ms: 100,
            clip_id: stop_clip.into(),
            face_yaw: None,
        }],
    };
    let mut sim = VoxletSimulation::new(world);
    sim.drain_events();
    sim
}

#[test]
fn a_patrol_stop_keeps_only_crossings_along_the_traveled_portion() {
    let mut sim = patrol_scene("work_typing", LoopMode::Once);
    subscribe(&mut sim, "pet_0", "idle_breath", &[0, 20, 60]);
    subscribe(&mut sim, "pet_0", "work_typing", &[0, 40]);
    // The stop is 125 ms away. Twice-normal stride crosses 250 ms of walk.
    sim.step(250.);
    let trace = events(&mut sim);
    let times: Vec<_> = trace.iter().map(|e| e["at_ms"].as_f64().unwrap()).collect();
    assert_eq!(times, [10., 30., 50., 60., 80., 100., 110., 125.]);
    assert_eq!(trace.last().unwrap()["clip_id"], "work_typing");
    assert_eq!(sim.actors[0].clip_clock_ms, 0.);
    sim.step(40.);
    assert_eq!(events(&mut sim)[0]["name"], "at40");

    // An explicit playlist keeps its own clock while passing the same stop.
    sim.reset_and_seek(0);
    play(&mut sim, &["work_typing", "happy_jump"]);
    sim.step(250.);
    assert_eq!(sim.actors[0].clip_clock_ms, 150.);
    assert_eq!(sim.actors[0].sequence_status(), Some((1, 2, 0)));
}

#[test]
fn a_completed_patrol_sequence_keeps_its_last_pose_without_restarting_at_stops() {
    let run = |mode, steps: &[f32]| {
        let mut sim = patrol_scene("happy_jump", mode);
        subscribe(&mut sim, "pet_0", "work_typing", &[0]);
        sim.try_apply_packet(HostPacket::PlayActorSequence {
            actor_id: "pet_0".into(),
            clips: vec!["work_typing".into()],
            priority: 5,
        })
        .unwrap();
        for &dt in steps {
            sim.step(dt);
        }
        let playback = sim.actor_playback("pet_0").unwrap();
        assert_eq!(playback.clip_id, "work_typing");
        assert_eq!(playback.sample.requested_ms, 250.);
        assert_eq!(playback.sample.sampled_ms, 100.);
        assert_eq!(sim.actors[0].sequence_status(), None);
        let trace = events(&mut sim);
        assert_eq!(trace.len(), 2);
        assert_eq!(trace[0]["name"], "at0");
        assert_eq!(trace[1]["event"], "clipEnded");
        assert_eq!(trace[1]["at_ms"], 100.);
        // A lower-priority replacement may now take over.
        play(&mut sim, &["idle_breath"]);
        assert_eq!(sim.actors[0].sequence_status(), Some((0, 1, 0)));
        trace
    };
    // The action ends at 100 ms, then the patrol reaches its stop at 125 ms.
    for mode in [LoopMode::Once, LoopMode::Hold] {
        assert_eq!(run(mode, &[250.]), run(mode, &[100., 25., 100., 25.]));
    }
}

#[test]
fn removing_the_last_subscription_does_not_hand_a_completed_action_back_to_patrol() {
    let mut sim = patrol_scene("happy_jump", LoopMode::Once);
    sim.clip_morph = false;
    subscribe(&mut sim, "pet_0", "work_typing", &[0]);
    play(&mut sim, &["work_typing"]);
    sim.step(100.);
    sim.try_apply_packet(HostPacket::SetClipMarkers {
        actor_id: "pet_0".into(),
        clip_id: "work_typing".into(),
        markers: None,
    })
    .unwrap();
    sim.step(25.);
    assert_eq!(sim.actors[0].clip_clock_ms, 125.);
    // An explicit seek, even to the same sample, releases the independent clock.
    let receipts = sim
        .try_apply_packet_with_receipt(HostPacket::SeekActorTimeMs {
            actor_id: "pet_0".into(),
            clip_id: "work_typing".into(),
            time_ms: 125,
        })
        .unwrap();
    assert_eq!(receipts[0].effect, PacketEffect::Changed);
    assert!(sim.actors[0].animation.is_none());
}

#[test]
fn extreme_steps_bound_event_output_but_keep_the_clock() {
    let mut sim = scene();
    subscribe(&mut sim, "pet_0", "idle_breath", &[25]);
    sim.step(1e9);
    let trace = sim.drain_events();
    assert!(matches!(trace.last(), Some(EngineEvent::AnimationOverflow)));
    assert_eq!(trace.len(), 4097);
    assert_eq!(
        sim.actor_playback("pet_0").unwrap().sample.requested_ms,
        1e9
    );
    sim.step(25.);
    assert_eq!(events(&mut sim).len(), 1);
}
