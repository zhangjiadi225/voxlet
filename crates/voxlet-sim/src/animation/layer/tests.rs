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
    let rebound = sim.actors[0].pose_layer.as_ref().unwrap();
    assert_eq!(rebound.clip, 0);
    assert!(rebound.affected[3]);
    assert!(!rebound.affected[2]);
    let mut revised = sim.bundle.clone();
    revised.rigs[0].clips.remove(0);
    sim.reconcile_members(revised);
    assert!(sim.actors[0].pose_layer.is_none());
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
    assert!(sim.actors[0].pose_layer.is_none());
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
