use super::*;
use crate::{
    agent_rt::tests::make_test_bundle,
    packet::{ClipMarker, EngineEvent, HostPacket, JointSpring},
};
use serde_json::json;
use voxlet_format::{DirectorCueSpec, DirectorTrigger, ParticleMotion};

fn scene() -> VoxletSimulation {
    let mut world = make_test_bundle();
    world.rigs[0].clips[0].duration_ms = 100;
    let mut peer = world.actors[0].clone();
    peer.id = "peer".into();
    world.actors.push(peer);
    world.environment.interactions = serde_json::from_value(json!({
        "contacts": [{
            "source": {"actor":"pet_0"},
            "target": {"actor":"peer"},
            "radius": 2.,
            "response": {"actor":"peer","action":"happy_jump"}
        }]
    }))
    .unwrap();
    world.director_cues.push(DirectorCueSpec {
        id: "test".into(),
        name: "test".into(),
        trigger: DirectorTrigger::TimeWindow {
            cycle_ms: 1000,
            start_ms: 50,
            peak_start_ms: 100,
            peak_end_ms: 200,
            end_ms: 250,
        },
        actions: vec![],
    });
    let mut sim = VoxletSimulation::new(world);
    sim.camera_goal = Some(CameraState {
        yaw_rad: 0.5,
        ortho_height_voxels: 24.,
        ..sim.camera
    });
    for command in [
        HostPacket::SetClipMarkers {
            actor_id: "pet_0".into(),
            clip_id: "idle_breath".into(),
            markers: Some(vec![ClipMarker {
                time_ms: 40,
                name: "beat".into(),
            }]),
        },
        HostPacket::PlayActorSequence {
            actor_id: "pet_0".into(),
            clips: vec!["idle_breath".into(), "work_typing".into()],
            priority: 1,
        },
        HostPacket::SetBonePreview {
            actor_id: "pet_0".into(),
            bone_id: "root".into(),
            rotation_quat: Some([0., 0., 1., 0.]),
        },
        HostPacket::SetSpeechBubble {
            actor_id: "pet_0".into(),
            text: "test".into(),
            emoji: None,
            duration_ms: 1000,
        },
        HostPacket::SetEmotion {
            actor_id: "pet_0".into(),
            emotion: "happy".into(),
            intensity: 1.,
        },
        HostPacket::TriggerShatter,
        HostPacket::PlayActorParticles {
            actor_id: "pet_0".into(),
            motion: ParticleMotion::Eclipse,
            duration_ms: 800,
        },
        HostPacket::SpawnParticleBurst {
            count: 10,
            origin: [0.; 3],
            speed: 10.,
            spread: 0.,
            lifetime_sec: 1.,
            gravity: 0.,
            size: 1.,
            color_rgba: [255; 4],
            end_color_rgba: [0; 4],
            emissive: 0.,
            drag: 0.,
            bounce: 0.,
        },
    ] {
        sim.try_apply_packet(command).unwrap();
    }
    sim
}

fn same_sample(a: &ObservedFrame, b: &ObservedFrame) {
    assert_eq!(a.frame.frame_id, b.frame.frame_id);
    assert_eq!(a.frame.time_ms, b.frame.time_ms);
    assert_eq!(a.frame.camera, b.frame.camera);
    assert_eq!(a.frame.dt_sec, b.frame.dt_sec);
    assert_eq!(a.frame.particle_bursts, b.frame.particle_bursts);
    assert_eq!(a.frame.shatter_amount, b.frame.shatter_amount);
    assert_eq!(a.frame.shatter_phase, b.frame.shatter_phase);
    assert_eq!(a.frame.active_cues, b.frame.active_cues);
    assert_eq!(json!(a.frame.speech_bubbles), json!(b.frame.speech_bubbles));
    assert_eq!(json!(a.frame.emotion_bursts), json!(b.frame.emotion_bursts));
    assert_eq!(a.actors.len(), b.actors.len());
    for (a, b) in a.actors.iter().zip(&b.actors) {
        assert_eq!(a.actor_id, b.actor_id);
        assert_eq!(a.requested, b.requested);
        assert_eq!(a.clock_ms, b.clock_ms);
        assert_eq!(a.frame_remainder_ms, b.frame_remainder_ms);
        assert_eq!(a.bones, b.bones);
    }
}

#[test]
fn replaying_a_take_does_not_consume_the_next_director_notification() {
    let mut sim = scene();
    let first = sim.evaluate_rendered();
    let mut take = sim.capture_take(&first, "peer").unwrap();
    take.frame_time_ms = Some(100);
    sim.drain_events();
    let restored = sim.replay_take("peer", &take, |_, _| Ok(())).unwrap();
    assert_eq!(restored.frame.active_cues, ["test"]);
    assert!(sim.drain_events().is_empty());
    sim.evaluate_rendered();
    assert!(sim.drain_events().iter().any(|event| matches!(
        event, EngineEvent::DirectorCueChanged { cue_id, active: true } if cue_id == "test"
    )));
    sim.evaluate_rendered();
    assert!(sim.drain_events().is_empty());
}

#[test]
fn manual_samples_restore_pending_notifications_preview_and_effects() {
    let mut sim = scene();
    sim.paused = true;
    let cursor = sim.control_cursor(1);
    let camera = sim.camera;
    let goal = sim.camera_goal;
    let events = json!(sim.pending_events);
    let bubbles = json!(sim.speech_bubbles);
    for dt in [0., 130.25, 3200., 130.25, 0.] {
        let sample = sim.preview_rendered(dt);
        let mut reference = scene();
        let expected = if dt > 0. {
            reference.step_rendered(dt)
        } else {
            reference.evaluate_rendered()
        };
        same_sample(&sample, &expected);
        assert_eq!(sample.frame.frame_id, 1);
        assert_eq!(sample.frame.particle_bursts.len(), 1);
        assert_eq!(sample.actor("peer").unwrap().requested, "happy_jump");
        if dt == 0. {
            assert_eq!(sample.frame.camera, camera);
        } else if dt < 200. {
            assert_ne!(sample.frame.camera, camera);
            assert_eq!(sample.frame.active_cues, ["test"]);
            assert_eq!(sample.actor("pet_0").unwrap().requested, "work_typing");
            assert_eq!(sample.frame.actor_particles[0].progress, 130. / 800.);
        } else {
            assert!(sample.frame.speech_bubbles.is_empty());
        }
        assert!(sim.paused);
        assert!(sim.has_pose_preview());
        assert_eq!(sim.time_ms, 0);
        assert_eq!(sim.clock_remainder_ms, 0.);
        assert_eq!(sim.frame_id, 0);
        assert_eq!(sim.control_cursor(1), cursor);
        assert_eq!(sim.camera, camera);
        assert_eq!(sim.camera_goal, goal);
        assert_eq!(sim.shatter_pulse_ms, Some(0.));
        assert_eq!(sim.shatter_phase, 0.);
        assert_eq!(json!(sim.speech_bubbles), bubbles);
        assert_eq!(json!(sim.pending_events), events);
        assert_eq!(sim.active_contacts, [false]);
        assert_eq!(sim.active_cue_flags, [false]);
    }
    sim.paused = false;
    let first = sim.step_rendered(130.25);
    assert_eq!(first.frame.frame_id, 1);
    assert_eq!(first.frame.particle_bursts.len(), 1);
    assert!(!sim.has_pose_preview());
    let events = sim.drain_events();
    assert!(matches!(events.first(), Some(EngineEvent::Ready { .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, EngineEvent::ClipMarker { .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, EngineEvent::ContactChanged { active: true, .. })));
    assert!(events
        .iter()
        .any(|e| matches!(e, EngineEvent::DirectorCueChanged { active: true, .. })));
    assert!(sim.evaluate_rendered().frame.particle_bursts.is_empty());
    assert!(sim.drain_events().is_empty());
}

#[test]
fn preview_uses_draw_culling_without_advancing_hidden_actors_or_joint_springs() {
    let mut world = make_test_bundle();
    for (id, x) in [("near", 1.), ("distant", 5_000.)] {
        let mut other = world.actors[0].clone();
        other.id = id.into();
        other.initial_position[0] = x;
        world.actors.push(other);
    }
    let mut sim = VoxletSimulation::new(world);
    sim.step_rendered(16.25);
    sim.try_apply_packet(HostPacket::SetActorJointSprings {
        actor_id: "pet_0".into(),
        joints: vec![JointSpring {
            bone_id: "root".into(),
            axis: [0., 0., 1.],
            rest_deg: 0.,
            initial_deg: 35.,
            velocity_deg_s: 0.,
            max_deg: 45.,
            frequency_hz: 3.,
            damping_ratio: 0.5,
            start_ms: None,
        }],
    })
    .unwrap();
    let base = sim.peek_world();
    let sample = sim.preview_rendered(85.);
    assert_eq!(base.actors.len(), 3);
    assert_eq!(sample.actors.len(), 2);
    assert!(sample.actor("distant").is_err());
    assert_ne!(sample.actors[0].bones, base.actors[0].bones);
    same_sample(&sim.peek_world(), &base);
    same_sample(&sample, &sim.step_rendered(85.));
    assert_eq!(sim.peek_world().actor("distant").unwrap().clock_ms, 101.25);
}

#[test]
fn reverse_preview_restores_the_fractional_clock_and_original_direction() {
    let mut sim = scene();
    sim.step_rendered(175.375);
    sim.time_scale = -1.5;
    let cursor = sim.control_cursor(1);
    let preview = sim.preview_rendered(40.);
    assert_eq!(preview.frame.time_ms, 115);
    assert_eq!(sim.control_cursor(1), cursor);
    assert_eq!(sim.time_ms, 175);
    assert_eq!(sim.clock_remainder_ms, 0.375);
    assert_eq!(sim.frame_id, 1);
    assert_eq!(sim.time_scale, -1.5);
    assert!(!sim.paused);
    same_sample(&preview, &sim.step_rendered(40.));
}

#[test]
fn three_hundred_sixty_output_samples_preserve_the_original_steps_and_event_order() {
    let mut export = scene();
    let mut playback = scene();
    let mut output = 0;
    // The source advances at 40 Hz. Output at 30 Hz requires both zero and
    // fractional deltas between source samples, without ever splitting a step.
    for step in 0..480 {
        let start = step * 25;
        while output * 1000 < (start + 25) * 30 {
            let target = f64::from(output * 1000) / 30.;
            let sample = export.preview_rendered((target - f64::from(start)) as f32);
            assert_eq!(sample.frame.time_ms, target.round() as u64);
            let actor = sample.actor("pet_0").unwrap();
            let local = if target < 100. { target } else { target - 100. };
            assert!((actor.clock_ms - local).abs() < 1e-4);
            output += 1;
        }
        same_sample(&export.step_rendered(25.), &playback.step_rendered(25.));
        assert_eq!(json!(export.drain_events()), json!(playback.drain_events()));
    }
    assert_eq!(output, 360);
    assert_eq!(export.frame_id, 480);
    assert_eq!(export.time_ms, 12_000);
}
