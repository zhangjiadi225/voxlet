use crate::{agent_rt::tests::make_test_bundle, packet::HostPacket, VoxletSimulation};
use voxlet_format::{
    ActorBehavior, BoneVisual, RigExtensions, RigParamKind, RigParamSpec, RigSocketSpec,
    SocketPartOption,
};

fn spawn(id: &str) -> HostPacket {
    HostPacket::SpawnActor {
        actor_id: id.into(),
        template_id: "pet_0".into(),
        position: [3., 2., 1.],
        yaw: 0.5,
    }
}

#[test]
fn removing_a_middle_slot_and_reusing_its_id_preserves_the_surviving_inputs() {
    let mut bundle = make_test_bundle();
    bundle.rigs[0].extensions = Some(RigExtensions {
        params: vec![RigParamSpec {
            id: "turn".into(),
            kind: RigParamKind::Scalar,
            min: 0.,
            max: 1.,
            unit: String::new(),
            default_value: 0.,
            allow_host: true,
            allow_action: false,
        }],
        ..Default::default()
    });
    bundle.rigs[0].sockets.push(RigSocketSpec {
        id: "slot".into(),
        label: "Slot".into(),
        bone_id: "root".into(),
        category: String::new(),
        local_offset: [0.; 3],
        local_rotation_quat: [0., 0., 0., 1.],
        local_scale: [1.; 3],
        default_part_id: Some("badge".into()),
        allowed_parts: vec![SocketPartOption {
            id: "badge".into(),
            label: "Badge".into(),
            visual: BoneVisual::Empty,
        }],
        hides_bones: vec![],
    });
    let mut sim = VoxletSimulation::new(bundle);
    for packet in [
        spawn("temp"),
        spawn("kept"),
        HostPacket::SetSocketPart {
            actor_id: "kept".into(),
            socket_id: "slot".into(),
            part_id: None,
        },
        HostPacket::SetAudioLevel {
            actor_id: "kept".into(),
            level: 0.6,
        },
        HostPacket::SetAgentParam {
            actor_id: "kept".into(),
            name: "turn".into(),
            value: 0.25,
        },
        HostPacket::SetBonePreview {
            actor_id: "kept".into(),
            bone_id: "root".into(),
            rotation_quat: Some([0., 0., 1., 0.]),
        },
        HostPacket::DespawnActor {
            actor_id: "temp".into(),
        },
        spawn("temp"),
    ] {
        sim.try_apply_packet(packet).unwrap();
    }
    let check = |sim: &VoxletSimulation| {
        let detached = &sim.actor_sockets("kept")[0];
        assert!(detached.explicit && detached.active_part_id.is_none());
        assert_eq!(sim.actor_agent_state("kept").unwrap().audio_level, 0.6);
        let fresh = &sim.actor_sockets("temp")[0];
        assert!(!fresh.explicit);
        assert_eq!(fresh.active_part_id.as_deref(), Some("badge"));
        assert_eq!(sim.actor_agent_state("temp").unwrap().audio_level, 0.);
        let edits = sim.actor_edits();
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].actor_id, "kept");
        assert_eq!(edits[0].equipment.get("slot"), Some(&None));
        assert_eq!(edits[0].params["turn"], 0.25);
    };
    check(&sim);
    sim.try_apply_packet(HostPacket::SetBonePreview {
        actor_id: "temp".into(),
        bone_id: "root".into(),
        rotation_quat: None,
    })
    .unwrap();
    assert!(sim.has_pose_preview());
    let mut reordered = sim.bundle.clone();
    reordered.actors.rotate_left(1);
    sim.reconcile_members(reordered);
    assert!(!sim.has_pose_preview());
    check(&sim);
    sim.reset_and_seek(20);
    check(&sim);
    let receipts = sim
        .try_apply_packet_with_receipt(HostPacket::ClearSocketPart {
            actor_id: "*".into(),
            socket_id: "slot".into(),
        })
        .unwrap();
    let order: Vec<_> = receipts
        .iter()
        .map(|r| r.actor_id.as_deref().unwrap())
        .collect();
    assert_eq!(order, ["kept", "temp", "pet_0"]);
}

#[test]
fn seek_reuses_the_live_roster_and_restarts_the_authored_pose_and_clock() {
    let mut bundle = make_test_bundle();
    bundle.actors[0].behavior = ActorBehavior::Stationary {
        clip_id: "idle_breath".into(),
        phase_offset_ms: 17,
    };
    let mut sim = VoxletSimulation::new(bundle);
    sim.try_apply_packet(spawn("copy")).unwrap();
    let roster = sim.actors.as_ptr();
    let start = sim.actor_transform("copy").unwrap();
    sim.try_apply_packet(HostPacket::SetActorTransform {
        actor_id: "copy".into(),
        position: [10.; 3],
        yaw: 1.,
        scale: Some(2.),
        duration_ms: 200,
    })
    .unwrap();
    sim.try_apply_packet(HostPacket::PlayActorClip {
        actor_id: "copy".into(),
        clip_id: "work_typing".into(),
    })
    .unwrap();
    sim.step(50.);
    assert_ne!(sim.actor_transform("copy").unwrap(), start);
    for target in [130, 0, 130] {
        sim.reset_and_seek(target);
        assert_eq!(sim.actors.as_ptr(), roster);
        assert!(sim.is_runtime_actor("copy"));
        assert_eq!(sim.actor_transform("copy").unwrap(), start);
        let playback = sim.actor_playback("copy").unwrap();
        assert_eq!(playback.clip_id, "work_typing");
        assert!(playback.transition.is_none());
        assert_eq!(playback.clip_clock_ms, (17 + target) as f64);
        assert_eq!(sim.actor_playback("pet_0").unwrap().clip_id, "idle_breath");
    }
}
