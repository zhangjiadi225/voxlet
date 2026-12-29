use super::*;
use crate::packet::{ClipMarker, HostPacket, TimedActorPoseLayer};
use serde_json::json;
use voxlet_format::{BoneKeyframe, BoneTrack};

fn scene() -> VoxletSimulation {
    let mut bundle = crate::agent_rt::tests::make_test_bundle();
    let rig = &mut bundle.rigs[0];
    for (id, parent, length) in [("joint", 0, 0.), ("side", 0, 20.), ("tip", 1, 160.)] {
        let mut bone = rig.bones[0].clone();
        bone.id = id.into();
        bone.parent_index = Some(parent);
        bone.rest_offset = [length, 0., 0.];
        rig.bones.push(bone);
    }
    rig.clips[1].tracks.push(BoneTrack {
        bone_id: "joint".into(),
        keyframes: vec![BoneKeyframe {
            rotation_quat: Quat::from_rotation_z(0.5).to_array(),
            ..Default::default()
        }],
    });
    let mut peer = bundle.actors[0].clone();
    peer.id = "other".into();
    bundle.actors.push(peer);
    let mut sim = VoxletSimulation::new(bundle);
    sim.drain_events();
    sim
}

fn release() -> JointSpring {
    JointSpring {
        bone_id: "joint".into(),
        axis: [0., 0., 4.],
        rest_deg: 0.,
        initial_deg: 0.,
        max_deg: 40.,
        frequency_hz: 2.,
        damping_ratio: 0.35,
        velocity_deg_s: 420.,
        start_ms: None,
    }
}

fn update(joints: Vec<JointSpring>) -> HostPacket {
    HostPacket::SetActorJointSprings {
        actor_id: "pet_0".into(),
        joints,
    }
}

fn tip(sim: &VoxletSimulation) -> Vec3 {
    sim.peek_world().actors[0].bones[3].w_axis.truncate()
}

#[test]
fn abrupt_stop_matches_over_three_seconds_at_30_60_and_120_hz() {
    let trace = |hz: usize| {
        let mut sim = scene();
        sim.try_apply_packet(update(vec![release()])).unwrap();
        let mut positions = Vec::new();
        for _ in 0..90 {
            for _ in 0..hz / 30 {
                sim.step(1000. / hz as f32);
            }
            positions.push(tip(&sim));
        }
        assert_eq!(sim.time_ms, 3000);
        positions
    };
    let reference = trace(30);
    assert!(reference[2].y > 40.);
    assert!(reference[10].y < -5.);
    assert!(reference[89].distance(Vec3::X * 160.) < 0.01);
    for hz in [60, 120] {
        let error = reference
            .iter()
            .zip(trace(hz))
            .map(|(a, b)| a.distance(b))
            .fold(0.0_f32, f32::max);
        eprintln!("30 vs {hz} Hz over 90 positions: peak tip deviation {error} px");
        assert!(error <= 0.5, "{hz} Hz tip deviation {error} px");
    }
}

#[test]
fn releases_follow_scene_time_through_pause_rewind_seek_and_retrigger() {
    let mut sim = scene();
    sim.step(100.);
    let mut cue = release();
    cue.initial_deg = 30.;
    sim.try_apply_packet(update(vec![cue.clone()])).unwrap();
    let start = tip(&sim);
    assert!((start.y - 80.).abs() < 0.001);
    assert_eq!(
        sim.actor_joint_springs("pet_0").unwrap()[0].start_ms,
        Some(100)
    );
    sim.step(127.);
    let active = tip(&sim);
    assert_ne!(start, active);
    sim.paused = true;
    sim.step(125.);
    sim.seek_actor_time_ms("pet_0", "idle_breath", 50).unwrap();
    assert_eq!(tip(&sim), active);
    sim.paused = false;
    sim.time_scale = -1.;
    sim.step(128.);
    assert_eq!(sim.time_ms, 99);
    assert_eq!(tip(&sim), Vec3::X * 160.);
    sim.time_scale = 1.;
    sim.step(128.);
    assert_eq!(tip(&sim), active);
    sim.reset_and_seek(227);
    assert_eq!(tip(&sim), active);
    sim.try_apply_packet(HostPacket::SeekTimeline {
        time_ms: 100,
        group: None,
    })
    .unwrap();
    assert_eq!(tip(&sim), start);
    sim.step(17.);
    sim.try_apply_packet(update(vec![cue])).unwrap();
    assert_eq!(tip(&sim), start);
    assert_eq!(
        sim.actor_joint_springs("pet_0").unwrap()[0].start_ms,
        Some(117)
    );
    sim.try_apply_packet(update(vec![])).unwrap();
    assert_eq!(sim.actor_joint_springs("pet_0"), Some(vec![]));
    assert_eq!(sim.actor_joint_springs("absent"), None);
    assert_eq!(tip(&sim), Vec3::X * 160.);
    assert!(sim.drain_events().is_empty());
}

#[test]
fn local_rotation_preserves_other_bones_actor_clocks_overlays_and_events() {
    let mut sim = scene();
    assert_eq!(sim.actor_pose_layers("pet_0"), Some(vec![]));
    assert_eq!(sim.actor_pose_layers("absent"), None);
    sim.try_apply_packet(HostPacket::SetClipMarkers {
        actor_id: "pet_0".into(),
        clip_id: "idle_breath".into(),
        markers: Some(vec![ClipMarker {
            name: "beat".into(),
            time_ms: 10,
        }]),
    })
    .unwrap();
    sim.try_apply_packet(HostPacket::SetActorPoseLayers {
        actor_id: "pet_0".into(),
        layers: vec![TimedActorPoseLayer {
            root_bone_id: "joint".into(),
            clip_id: "work_typing".into(),
            weight: 1.,
            start_ms: None,
        }],
    })
    .unwrap();
    sim.step(5.);
    let base = sim.peek_world();
    let mut joint = release();
    joint.initial_deg = 30.;
    let command = update(vec![joint]);
    assert!(sim.validate_agent_packet(&command).is_err());
    let receipt = sim.try_apply_packet_with_receipt(command.clone()).unwrap();
    assert_eq!(receipt[0].actor_id.as_deref(), Some("pet_0"));
    assert_eq!(receipt[0].effect, PacketEffect::Changed);
    assert_eq!(
        sim.try_apply_packet_with_receipt(command).unwrap()[0].effect,
        PacketEffect::Unchanged
    );
    let frame = sim.peek_world();
    let expected = Quat::from_rotation_z(0.5 + 30_f32.to_radians()) * (Vec3::X * 160.);
    assert!(expected.distance(tip(&sim)) < 0.001);
    for index in [0, 2] {
        assert_eq!(frame.actors[0].bones[index], base.actors[0].bones[index]);
    }
    assert_eq!(frame.actors[1].bones, base.actors[1].bones);
    assert_eq!(frame.actors[0].clock_ms, 5.);
    assert_eq!(sim.actor_pose_layers("pet_0").unwrap()[0].start_ms, Some(0));
    sim.step(10.);
    let events = sim.drain_events();
    assert!(
        matches!(events.as_slice(), [crate::EngineEvent::ClipMarker { name, .. }] if name == "beat")
    );
}

#[test]
fn malformed_joints_and_duplicates_never_partially_replace_the_set() {
    let mut sim = scene();
    sim.try_apply_packet(update(vec![release()])).unwrap();
    sim.step(10.);
    let before = tip(&sim);
    let cursor = sim.control_cursor(1);
    let mut side = release();
    side.bone_id = "side".into();
    for invalid in [
        side.clone(),
        JointSpring {
            bone_id: "missing".into(),
            ..release()
        },
        JointSpring {
            axis: [0.; 3],
            ..release()
        },
        JointSpring {
            axis: [0., f32::INFINITY, 0.],
            ..release()
        },
        JointSpring {
            frequency_hz: 0.,
            ..release()
        },
        JointSpring {
            frequency_hz: 100.,
            ..release()
        },
        JointSpring {
            damping_ratio: 0.,
            ..release()
        },
        JointSpring {
            damping_ratio: f32::NAN,
            ..release()
        },
        JointSpring {
            velocity_deg_s: f32::NEG_INFINITY,
            ..release()
        },
        JointSpring {
            max_deg: 181.,
            ..release()
        },
        JointSpring {
            rest_deg: -181.,
            ..release()
        },
        JointSpring {
            initial_deg: 41.,
            ..release()
        },
        JointSpring {
            start_ms: Some(1 << 53),
            ..release()
        },
    ] {
        let packet = update(vec![side.clone(), invalid]);
        assert!(sim.validate_packet(&packet).is_err());
        assert!(sim.try_apply_packet(packet).is_err());
    }
    for (field, value) in [
        ("start_ms", json!(null)),
        ("start_ms", json!(1.5)),
        ("start_ms", json!(-1)),
        ("velocity_deg_s", json!(null)),
        ("extra", json!(1)),
    ] {
        let mut packet = json!(update(vec![side.clone()]));
        packet["joints"][0][field] = value;
        assert!(sim.receive_packet_json(&packet.to_string()).is_err());
    }
    assert_eq!(tip(&sim), before);
    assert_eq!(sim.control_cursor(1), cursor);
    let mut packet = json!(update(vec![side]));
    packet["start_ms"] = json!(500);
    assert!(sim.receive_packet_json(&packet.to_string()).is_err());
    packet.as_object_mut().unwrap().remove("start_ms");
    packet["joints"][0]
        .as_object_mut()
        .unwrap()
        .remove("velocity_deg_s");
    sim.receive_packet_json(&packet.to_string()).unwrap();
    assert_eq!(
        sim.actor_joint_springs("pet_0").unwrap()[0].velocity_deg_s,
        0.
    );
}

#[test]
fn replay_from_a_frozen_fractional_step_continues_on_the_same_ticks() {
    let mut sim = scene();
    let legacy = sim.capture_take(&sim.peek_world(), "pet_0").unwrap();
    assert!(json!(legacy).get("jointSprings").is_none());
    sim.step(100.);
    sim.try_apply_packet(update(vec![release()])).unwrap();
    let dt = 1000. / 30.;
    let frozen = sim.step_observed(dt);
    let next = sim.step_observed(dt);
    sim.try_apply_packet(update(vec![])).unwrap();
    sim.step(200.);
    let raw = json!(sim.capture_take(&frozen, "pet_0").unwrap());
    assert_eq!(raw["jointSprings"][0]["start_ms"], 100);
    assert!(raw["frameRemainderMs"].as_f64().unwrap() > 0.33);
    let take = serde_json::from_value(raw).unwrap();
    let restored = sim.replay_take("pet_0", &take, |_, _| Ok(())).unwrap();
    assert_eq!(restored.actors[0].bones, frozen.actors[0].bones);
    sim.paused = false;
    let continued = sim.step_observed(dt);
    assert_eq!(continued.frame.time_ms, next.frame.time_ms);
    assert_eq!(continued.actors[0].bones, next.actors[0].bones);
    sim.replay_take("pet_0", &legacy, |_, _| Ok(())).unwrap();
    assert_eq!(sim.actor_joint_springs("pet_0"), Some(vec![]));
}

#[test]
fn incomplete_or_failed_replay_restores_the_previous_joint_selection() {
    let mut sim = scene();
    sim.try_apply_packet(update(vec![release()])).unwrap();
    let captured = sim.step_observed(43.);
    let take = sim.capture_take(&captured, "pet_0").unwrap();
    let mut new = release();
    new.initial_deg = 25.;
    sim.try_apply_packet(update(vec![new])).unwrap();
    let before = tip(&sim);
    let version = sim.control_cursor(1);
    let mut invalid = take.clone();
    invalid.frame_time_ms = None;
    assert!(sim.replay_take("pet_0", &invalid, |_, _| Ok(())).is_err());
    let mut invalid = take.clone();
    invalid.joint_springs.as_mut().unwrap()[0].start_ms = None;
    assert!(sim.replay_take("pet_0", &invalid, |_, _| Ok(())).is_err());
    for remainder in [-0.51, 0.5, f64::NAN] {
        let mut invalid = take.clone();
        invalid.frame_remainder_ms = Some(remainder);
        assert!(sim.replay_take("pet_0", &invalid, |_, _| Ok(())).is_err());
    }
    assert!(sim
        .replay_take("pet_0", &take, |_, sample| {
            assert_eq!(sample.actors[0].bones, captured.actors[0].bones);
            Err("surfaceUnavailable".into())
        })
        .is_err());
    assert_eq!(tip(&sim), before);
    assert_eq!(sim.control_cursor(1), version);
    assert_eq!(
        sim.actor_joint_springs("pet_0").unwrap()[0].start_ms,
        Some(43)
    );
}

#[test]
fn a_reordered_rig_rebinds_by_name_and_a_missing_joint_drops_the_whole_set() {
    let mut sim = scene();
    let mut side = release();
    side.bone_id = "side".into();
    side.start_ms = Some(250);
    sim.try_apply_packet(update(vec![side, release()])).unwrap();
    sim.try_apply_packet(HostPacket::SpawnActor {
        actor_id: "spawn".into(),
        template_id: "pet_0".into(),
        position: [0.; 3],
        yaw: 0.,
    })
    .unwrap();
    assert_eq!(sim.actor_joint_springs("spawn"), Some(vec![]));
    sim.step(100.);
    let original = tip(&sim);
    let mut revised = sim.bundle.clone();
    let bones = &mut revised.rigs[0].bones;
    bones.swap(1, 2);
    bones[3].parent_index = Some(2);
    sim.reconcile_members(revised);
    assert_eq!(tip(&sim), original);
    let mut revised = sim.bundle.clone();
    revised.rigs[0].bones[1].id = "replacement".into();
    sim.reconcile_members(revised);
    assert_eq!(sim.actor_joint_springs("pet_0"), Some(vec![]));
    assert_eq!(tip(&sim), Vec3::X * 160.);
}

#[test]
fn extreme_clocks_and_damping_stay_finite_and_limited() {
    for ratio in [f32::MIN_POSITIVE, 0.9999999, 1., 1.0000001, 4., f32::MAX] {
        for frequency in [f32::MIN_POSITIVE, 2., 99.999] {
            let mut cue = release();
            cue.axis = [0., 0., f32::MAX];
            cue.frequency_hz = frequency;
            cue.damping_ratio = ratio;
            cue.velocity_deg_s = f32::MAX;
            cue.max_deg = 15.;
            let joint = Joint::bind(cue, 0).unwrap();
            for time in [1, 5, 300, MAX_EXACT_MS, u64::MAX] {
                let rotation = joint.rotation_at(time).unwrap_or(Quat::IDENTITY);
                assert!(rotation.is_normalized());
                assert!(rotation.angle_between(Quat::IDENTITY).to_degrees() <= 15.001);
            }
        }
    }
    for ratio in [1., 2.] {
        let mut cue = release();
        cue.initial_deg = 30.;
        cue.rest_deg = 5.;
        cue.velocity_deg_s = 0.;
        cue.damping_ratio = ratio;
        let joint = Joint::bind(cue, 0).unwrap();
        let first = joint.displacement(1);
        assert!(first > joint.displacement(20) && first < 25.);
        assert!(joint.displacement(1000).abs() < 1e-4);
        assert_eq!(
            joint.rotation_at(MAX_EXACT_MS),
            Some(Quat::from_rotation_z(5_f32.to_radians()))
        );
    }
}
