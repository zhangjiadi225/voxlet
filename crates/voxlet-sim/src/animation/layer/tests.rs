use super::*;
use crate::packet::{ClipMarker, EngineEvent, HostPacket};
use voxlet_format::{BoneKeyframe, BoneTrack, BoneVisual, TwoBoneIkSpec};

fn actor_layer(root: &str, weight: f32) -> HostPacket {
    HostPacket::SetActorPoseLayer {
        actor_id: "pet_0".into(),
        layer: Some(ActorPoseLayer {
            root_bone_id: root.into(),
            clip_id: "work_typing".into(),
            weight,
        }),
    }
}

fn clear() -> HostPacket {
    HostPacket::SetActorPoseLayer {
        actor_id: "pet_0".into(),
        layer: None,
    }
}

#[test]
fn replacing_a_rig_rebinds_the_pose_by_clip_and_root_name() {
    let mut sim = scene();
    sim.try_apply_packet(actor_layer("arm", 1.)).unwrap();
    let mut revised = sim.bundle.clone();
    revised.rigs[0].clips.swap(0, 1);
    revised.rigs[0].bones.swap(2, 3);
    revised.rigs[0].bones[4].parent_index = Some(3);
    sim.reconcile_members(revised);
    let rebound = sim.actors[0].pose_layers.as_ref().unwrap();
    assert_eq!(rebound.layers[0].clip, 0);
    assert_eq!(rebound.keyed[3], Some(0));
    assert_eq!(rebound.keyed[2], None);
    let mut revised = sim.bundle.clone();
    revised.rigs[0].clips.remove(0);
    sim.reconcile_members(revised);
    assert!(sim.actors[0].pose_layers.is_none());
}

fn scene() -> VoxletSimulation {
    let mut world = crate::agent_rt::tests::make_test_bundle();
    let rig = &mut world.rigs[0];
    let root = rig.bones[0].clone();
    for (id, parent) in [("torso", 0), ("arm", 1), ("leg", 0), ("hand", 2)] {
        let mut bone = root.clone();
        bone.id = id.into();
        bone.parent_index = Some(parent);
        rig.bones.push(bone);
    }
    rig.bones[1].rest_offset = [1., 0., 0.];
    rig.bones[2].visual = BoneVisual::IkLimb(TwoBoneIkSpec {
        upper_len: 2.,
        lower_len: 2.,
        rest_target: [2., 0., 0.],
        pole_hint: [0., 1., 0.],
        upper_brick_id: "upper".into(),
        lower_brick_id: "lower".into(),
    });
    rig.bones[4].rest_offset = [1., 0., 0.];
    let track = |id: &str, key| BoneTrack {
        bone_id: id.into(),
        keyframes: vec![key],
    };
    rig.clips[0].tracks = vec![
        track(
            "arm",
            BoneKeyframe {
                translation: [2., 0., 0.],
                ik_target_delta: [0.5, 0., 0.],
                ..Default::default()
            },
        ),
        track(
            "hand",
            BoneKeyframe {
                translation: [0., 1., 0.],
                ..Default::default()
            },
        ),
    ];
    let overlay = &mut rig.clips[1];
    overlay.duration_ms = 200;
    overlay.art_tick_hz = 10;
    overlay.tracks = vec![
        BoneTrack {
            bone_id: "arm".into(),
            keyframes: vec![
                BoneKeyframe::default(),
                BoneKeyframe {
                    t: 0.5,
                    translation: [10., 0., 0.],
                    rotation_quat: (-Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)).to_array(),
                    scale: [3.; 3],
                    // The overlay must not take over the base contact target.
                    ik_target_delta: [12., 0., 0.],
                    ..Default::default()
                },
            ],
        },
        track(
            "leg",
            BoneKeyframe {
                translation: [99., 0., 0.],
                ..Default::default()
            },
        ),
    ];
    let mut peer = world.actors[0].clone();
    peer.id = "other".into();
    world.actors.push(peer);
    let mut sim = VoxletSimulation::new(world);
    sim.secondary_motion_enabled = false;
    sim.drain_events();
    sim
}

#[test]
fn shared_clock_blends_only_keyed_descendants_before_ik_and_keeps_base_events() {
    let mut sim = scene();
    for clip in ["idle_breath", "work_typing"] {
        sim.try_apply_packet(HostPacket::SetClipMarkers {
            actor_id: "pet_0".into(),
            clip_id: clip.into(),
            markers: Some(vec![ClipMarker {
                name: "accent".into(),
                time_ms: 125,
            }]),
        })
        .unwrap();
    }
    sim.try_apply_packet(actor_layer("torso", 0.5)).unwrap();
    let observed = sim.step_observed(150.);
    let pose = observed.actor("pet_0").unwrap();
    let peer = observed.actor("other").unwrap();
    assert_eq!(pose.requested, "idle_breath");
    assert_eq!(pose.clock_ms, 150.);
    assert_eq!(pose.bones[3], peer.bones[3]); // keyed sibling outside the subtree
    let origin = Vec3::new(7., 0., 0.);
    let rot = Quat::from_rotation_z(std::f32::consts::FRAC_PI_4);
    let close = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 1e-4), "{a:?} != {b:?}");
    close(pose.bones[2].w_axis.truncate(), origin);
    close(peer.bones[2].w_axis.truncate(), Vec3::new(3., 0., 0.));
    // No overlay keys on the hand. Its own offset and the base translation survive.
    close(
        pose.bones[4].w_axis.truncate(),
        origin + rot * Vec3::new(2., 2., 0.),
    );
    close(pose.ik[0].1.end_pos, origin + rot * Vec3::new(2.5, 0., 0.));
    assert!(matches!(sim.drain_events().as_slice(),
        [EngineEvent::ClipMarker { clip_id, clock_ms: 125, .. }] if clip_id == "idle_breath"));
    sim.seek_actor_time_ms("pet_0", "idle_breath", 200).unwrap();
    let wrapped = sim.peek_world();
    close(
        wrapped.actors[0].bones[2].w_axis.truncate(),
        Vec3::new(2., 0., 0.),
    );
    sim.reset_and_seek(150);
    assert_eq!(sim.peek_world().actors[0].bones, pose.bones);
    assert!(sim.drain_events().is_empty());
}

#[test]
fn changing_the_layer_preserves_the_queue_and_blends_after_its_base_transition() {
    let mut sim = scene();
    sim.try_apply_packet(HostPacket::PlayActorSequence {
        actor_id: "pet_0".into(),
        clips: vec!["happy_jump".into(), "idle_breath".into()],
        priority: 3,
    })
    .unwrap();
    let base = sim.step_observed(150.);
    let before = &base.actors[0];
    let weight = before.transition.as_ref().unwrap().weight;
    assert!(weight > 0. && weight < 1.);
    sim.try_apply_packet(actor_layer("torso", 0.5)).unwrap();
    let layered = sim.peek_world();
    let after = &layered.actors[0];
    assert_eq!(after.transition.as_ref().unwrap().weight, weight);
    assert_eq!(before.clock_ms, after.clock_ms);
    assert_eq!(sim.actors[0].sequence_status(), Some((0, 2, 3)));
    // The fully selected arm would be at x=11 in actor space.
    let expected = (before.bones[2].w_axis.x + 11.) * 0.5;
    assert!((after.bones[2].w_axis.x - expected).abs() < 1e-5);
    sim.step(850.);
    assert_eq!(sim.actors[0].sequence_status(), Some((1, 2, 3)));
    assert_eq!(sim.actors[0].clip_clock_ms, 0.);
    assert!(matches!(
        sim.drain_events().as_slice(),
        [EngineEvent::ClipEnded {
            sequence_index: Some(0),
            ..
        }]
    ));
}

#[test]
fn invalid_or_missing_layers_leave_the_current_selection_intact() {
    let mut sim = scene();
    let packet = actor_layer("torso", 1.);
    let receipts = sim.try_apply_packet_with_receipt(packet.clone()).unwrap();
    assert_eq!(receipts[0].effect, PacketEffect::Changed);
    let receipts = sim.try_apply_packet_with_receipt(packet).unwrap();
    assert_eq!(receipts[0].effect, PacketEffect::Unchanged);
    let original = sim.step_observed(150.);
    for invalid in [
        actor_layer("missing", 0.5),
        actor_layer("hand", 0.5), // no keys on the selected branch
        actor_layer("arm", f32::NAN),
        actor_layer("arm", 1.01),
        HostPacket::SetActorPoseLayer {
            actor_id: "*".into(),
            layer: None,
        },
    ] {
        assert!(sim.validate_packet(&invalid).is_err());
        assert!(sim.try_apply_packet(invalid).is_err());
    }
    assert!(sim
        .receive_packet_json(r#"{"cmd":"setActorPoseLayer","actor_id":"pet_0"}"#)
        .is_err());
    assert_eq!(sim.peek_world().actors[0].bones, original.actors[0].bones);
    sim.try_apply_packet(actor_layer("torso", 0.)).unwrap();
    let muted = sim.peek_world();
    sim.receive_packet_json(r#"{"cmd":"setActorPoseLayer","actor_id":"pet_0","layer":null}"#)
        .unwrap();
    assert_eq!(sim.peek_world().actors[0].bones, muted.actors[0].bones);
    assert_eq!(sim.actors[0].clip_clock_ms, 150.);
    assert!(sim.actors[0].pose_layers.is_none());
}

#[test]
fn capture_replays_the_frozen_layer_old_takes_clear_it_and_failed_replays_roll_back() {
    let mut sim = scene();
    let base = sim.step_observed(150.);
    let legacy = sim.capture_take(&base, "pet_0").unwrap();
    assert!(serde_json::to_value(&legacy)
        .unwrap()
        .get("poseLayer")
        .is_none());
    sim.try_apply_packet(actor_layer("torso", 0.75)).unwrap();
    let layered = sim.peek_world();
    sim.try_apply_packet(clear()).unwrap();
    let take = sim.capture_take(&layered, "pet_0").unwrap();
    let raw = serde_json::to_value(take).unwrap();
    assert_eq!(raw["poseLayer"]["root_bone_id"], "torso");
    let take = serde_json::from_value(raw).unwrap();
    let restored = sim.replay_take("pet_0", &take, |_, _| Ok(())).unwrap();
    assert_eq!(restored.actors[0].bones, layered.actors[0].bones);
    let mut invalid = take.clone();
    invalid.pose_layer.as_mut().unwrap().clip_id = "missing".into();
    assert!(sim.replay_take("pet_0", &invalid, |_, _| Ok(())).is_err());
    assert!(sim
        .replay_take("pet_0", &legacy, |_, _| Err("presentation failed".into()))
        .is_err());
    assert_eq!(sim.peek_world().actors[0].bones, layered.actors[0].bones);
    let restored = sim.replay_take("pet_0", &legacy, |_, _| Ok(())).unwrap();
    assert_eq!(restored.actors[0].bones, base.actors[0].bones);
}

fn timed(root: &str, start_ms: Option<u64>) -> TimedActorPoseLayer {
    TimedActorPoseLayer {
        root_bone_id: root.into(),
        clip_id: "work_typing".into(),
        weight: 1.,
        start_ms,
    }
}

fn selection(layers: Vec<TimedActorPoseLayer>) -> HostPacket {
    HostPacket::SetActorPoseLayers {
        actor_id: "pet_0".into(),
        layers,
    }
}

#[test]
fn disjoint_clocks_survive_reordering_weight_changes_and_local_seeks() {
    let mut sim = scene();
    sim.step(150.);
    let mut arm = timed("torso", None);
    let leg = timed("leg", Some(350));
    let axes = |sim: &VoxletSimulation| {
        let frame = sim.peek_world();
        let bones = &frame.actors[0].bones;
        (bones[2].w_axis.x, bones[3].w_axis.x)
    };
    let packet = selection(vec![arm.clone(), leg.clone()]);
    assert!(sim.validate_agent_packet(&packet).is_err());
    sim.try_apply_packet(packet).unwrap();
    assert_eq!(axes(&sim), (1., 0.));
    sim.step(100.);
    let receipt = sim
        .try_apply_packet_with_receipt(selection(vec![leg.clone(), arm.clone()]))
        .unwrap();
    assert_eq!(receipt[0].effect, PacketEffect::Unchanged);
    sim.seek_actor_time_ms("pet_0", "idle_breath", 0).unwrap();
    assert_eq!(axes(&sim), (11., 0.));
    arm.weight = 0.5;
    sim.try_apply_packet(selection(vec![arm.clone(), leg.clone()]))
        .unwrap();
    assert_eq!(axes(&sim), (7., 0.));
    sim.paused = true;
    sim.step(250.);
    assert_eq!(axes(&sim), (7., 0.));
    assert_eq!(sim.actors[0].clip_clock_ms, 0.);
    let seek = |time_ms| HostPacket::SeekTimeline {
        time_ms,
        group: None,
    };
    sim.try_apply_packet(seek(350)).unwrap();
    assert_eq!(axes(&sim), (2., 99.));
    assert_eq!(sim.peek_world().actors[1].bones[3].w_axis.x, 0.);
    sim.try_apply_packet(seek(149)).unwrap();
    assert_eq!(axes(&sim), (3., 0.));
    sim.try_apply_packet(seek(450)).unwrap();
    assert_eq!(axes(&sim), (7., 99.));
    arm.weight = 0.;
    sim.try_apply_packet(selection(vec![arm.clone(), leg.clone()]))
        .unwrap();
    assert_eq!(axes(&sim), (3., 99.));
    arm.weight = 0.5;
    sim.try_apply_packet(selection(vec![arm.clone(), leg.clone()]))
        .unwrap();
    assert_eq!(axes(&sim), (7., 99.));
    arm.start_ms = Some(450);
    sim.try_apply_packet(selection(vec![arm, leg])).unwrap();
    assert_eq!(axes(&sim), (2., 99.));
    sim.try_apply_packet(selection(Vec::new())).unwrap();
    assert_eq!(axes(&sim), (3., 0.));
    assert!(sim.drain_events().is_empty());
}

#[test]
fn invalid_layer_sets_are_rejected_before_any_write() {
    let mut sim = scene();
    sim.try_apply_packet(actor_layer("torso", 1.)).unwrap();
    let original = sim.step_observed(150.);
    let cursor = sim.control_cursor(1);
    for other in [
        timed("torso", None), // same root
        timed("arm", None),   // nested under the unkeyed torso
        timed("leg", Some(1 << 53)),
        TimedActorPoseLayer {
            weight: f32::NAN,
            ..timed("leg", None)
        },
        TimedActorPoseLayer {
            clip_id: "missing".into(),
            ..timed("leg", None)
        },
    ] {
        let packet = selection(vec![timed("torso", None), other]);
        assert!(sim.validate_packet(&packet).is_err());
        assert!(sim.try_apply_packet(packet).is_err());
    }
    for invalid in ["null", "-1", "0.5"] {
        let raw = format!(
            r#"{{"cmd":"setActorPoseLayers","actor_id":"pet_0","layers":[{{"root_bone_id":"leg","clip_id":"work_typing","weight":1,"start_ms":{invalid}}}]}}"#
        );
        assert!(sim.receive_packet_json(&raw).is_err());
    }
    let mut packet = serde_json::json!(selection(vec![timed("leg", None)]));
    packet["start_ms"] = 500.into();
    assert!(sim.receive_packet_json(&packet.to_string()).is_err());
    assert_eq!(sim.control_cursor(1), cursor);
    assert_eq!(sim.peek_world().actors[0].bones, original.actors[0].bones);
    let scheduled = timed("leg", Some(500));
    let raw = serde_json::to_string(&selection(vec![scheduled.clone()])).unwrap();
    sim.receive_packet_json(&raw).unwrap();
    assert_eq!(sim.actor_pose_layers("pet_0").unwrap(), [scheduled]);
}

#[test]
fn frozen_timed_origins_round_trip_without_inheriting_the_destination_state() {
    let mut sim = scene();
    let plain = sim.capture_take(&sim.peek_world(), "pet_0").unwrap();
    sim.step(125.);
    sim.try_apply_packet(selection(vec![
        timed("torso", None),
        timed("leg", Some(200)),
    ]))
    .unwrap();
    let observed = sim.step_observed(100.);
    sim.try_apply_packet(clear()).unwrap();
    sim.step(120.);
    let take = sim.capture_take(&observed, "pet_0").unwrap();
    let raw = serde_json::to_value(&take).unwrap();
    assert!(raw.get("poseLayer").is_none());
    assert_eq!(raw["poseLayers"][0]["start_ms"], 200);
    assert_eq!(raw["poseLayers"][1]["start_ms"], 125);
    let take = serde_json::from_value(raw).unwrap();
    let restored = sim.replay_take("pet_0", &take, |_, _| Ok(())).unwrap();
    assert_eq!(restored.actors[0].bones, observed.actors[0].bones);
    let mut incomplete = take.clone();
    incomplete.pose_layers.as_mut().unwrap()[0].start_ms = None;
    assert!(sim
        .replay_take("pet_0", &incomplete, |_, _| Ok(()))
        .is_err());
    let mut conflicting = take.clone();
    conflicting.pose_layer = Some(ActorPoseLayer {
        root_bone_id: "arm".into(),
        clip_id: "work_typing".into(),
        weight: 0.5,
    });
    assert!(sim
        .replay_take("pet_0", &conflicting, |_, _| Ok(()))
        .is_err());
    assert!(sim
        .replay_take("pet_0", &plain, |_, _| Err("no frame".into()))
        .is_err());
    assert_eq!(sim.peek_world().actors[0].bones, observed.actors[0].bones);
    sim.replay_take("pet_0", &plain, |_, _| Ok(())).unwrap();
    assert!(sim.actors[0].pose_layers.is_none());
}

#[test]
fn rebind_preserves_cue_origins_or_drops_the_incompatible_set_together() {
    let mut sim = scene();
    sim.step(50.);
    sim.try_apply_packet(selection(vec![timed("arm", None), timed("leg", Some(200))]))
        .unwrap();
    let observed = sim.step_observed(100.);
    let mut bundle = sim.bundle.clone();
    bundle.rigs[0].clips.swap(0, 1);
    sim.reconcile_members(bundle);
    assert_eq!(sim.peek_world().actors[0].bones, observed.actors[0].bones);
    let mut bundle = sim.bundle.clone();
    bundle.rigs[0].bones[3].parent_index = Some(2);
    sim.reconcile_members(bundle);
    assert!(sim.actors[0].pose_layers.is_none());
}
