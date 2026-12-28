use crate::{agent_rt::tests::make_test_bundle, packet::HostPacket, VoxletSimulation};
use voxlet_format::{
    ActorBehavior, CameraKeyframe, EasingKind, VoxletLimits, VoxletWorldBundle, CAP_SYNC_GROUPS,
};

fn duet() -> VoxletWorldBundle {
    let mut world = make_test_bundle();
    for (id, offset) in [("first", 0), ("second", 125)] {
        let mut actor = world.actors[0].clone();
        actor.id = id.into();
        actor.behavior = ActorBehavior::Synced {
            group: "duet".into(),
            clip_id: "idle_breath".into(),
            phase_offset_ms: offset,
        };
        world.actors.push(actor);
    }
    for time_ms in [0, 1000] {
        world.scroll_tour.push(CameraKeyframe {
            time_ms,
            target: [time_ms as f32, 0., 0.],
            yaw_rad: 0.,
            pitch_rad: 0.,
            ortho_height_voxels: 40.,
            easing: EasingKind::Linear,
        });
    }
    world
}

fn seek(time_ms: u64, group: Option<&str>) -> HostPacket {
    HostPacket::SeekTimeline {
        time_ms,
        group: group.map(str::to_owned),
    }
}

fn clocks(sim: &VoxletSimulation) -> [f64; 4] {
    let actor = |id| sim.actor_playback(id).unwrap().sample.requested_ms;
    [
        sim.time_ms as f64,
        actor("pet_0"),
        actor("first"),
        actor("second"),
    ]
}

#[test]
fn v6_sync_group_requires_capability_and_keeps_offset_after_decode() {
    let mut world = duet();
    assert_eq!(world.required_v6_capabilities(), CAP_SYNC_GROUPS);
    let mut bytes = world.encode_vxc().unwrap();
    let limits = VoxletLimits::default();
    let copy = VoxletWorldBundle::decode_vxc(&bytes, &limits).unwrap();
    assert_eq!(copy.actors[2].behavior.sync_group(), Some("duet"));
    assert_eq!(copy.actors[2].behavior.phase_ms(), 125);
    bytes[6] = 0;
    assert!(VoxletWorldBundle::decode_vxc(&bytes, &limits).is_err());
    for invalid in ["*", "  "] {
        if let ActorBehavior::Synced { group, .. } = &mut world.actors[1].behavior {
            *group = invalid.into();
        }
        assert!(world.encode_vxc().is_err());
    }
}

#[test]
fn seek_preflights_all_targets_and_preserves_other_actors_and_current_clip() {
    let mut sim = VoxletSimulation::new(duet());
    sim.try_apply_packet(HostPacket::SetTourPlaying { playing: true })
        .unwrap();
    sim.seek_actor_time_ms("pet_0", "idle_breath", 600).unwrap();
    sim.seek_actor_time_ms("second", "work_typing", 33).unwrap();
    sim.try_apply_packet(HostPacket::SetPaused { paused: true })
        .unwrap();
    let result = sim
        .try_apply_packet_with_receipt(seek(300, Some("duet")))
        .unwrap();
    assert_eq!(
        result
            .iter()
            .map(|r| r.actor_id.as_deref())
            .collect::<Vec<_>>(),
        [None, Some("first"), Some("second")]
    );
    assert_eq!(clocks(&sim), [300., 600., 300., 425.]);
    assert_eq!(
        sim.actor_playback("second").unwrap().requested_clip_id,
        "work_typing"
    );
    assert!((sim.camera.target.x - 300.).abs() < 1e-3);
    assert_eq!(sim.step(80.).time_ms, 300);
    for invalid in [
        seek(50, Some("typo")),
        seek((1 << 53) - 1, Some("duet")),
        seek(1 << 53, None),
    ] {
        assert!(sim.validate_packet(&invalid).is_err());
        assert!(sim.try_apply_packet(invalid).is_err());
        assert_eq!(clocks(&sim), [300., 600., 300., 425.]);
    }
    sim.try_apply_packet(seek(100, None)).unwrap();
    assert_eq!(clocks(&sim), [100., 600., 300., 425.]);
    sim.try_apply_packet(seek(400, Some("*"))).unwrap();
    assert_eq!(clocks(&sim), [400., 400., 400., 525.]);
    sim.seek_actor_time_ms("second", "idle_breath", 50).unwrap();
    assert_eq!(clocks(&sim), [400., 400., 400., 50.]);
}

#[test]
fn lights_and_tour_sample_the_same_world_time_on_pause_seek_and_reverse() {
    use voxlet_format::staging::{LightKey, Staging};
    let mut world = duet();
    world.environment.staging = Some(Staging {
        lighting: vec![
            LightKey {
                ms: 0,
                night: 0.,
                intensity: 1.,
            },
            LightKey {
                ms: 1000,
                night: 1.,
                intensity: 2.,
            },
        ],
        ..Default::default()
    });
    let mut sim = VoxletSimulation::new(world);
    sim.try_apply_packet(HostPacket::SetTourPlaying { playing: true })
        .unwrap();
    sim.try_apply_packet(HostPacket::SetPaused { paused: true })
        .unwrap();
    sim.try_apply_packet(seek(750, Some("duet"))).unwrap();
    let a = sim.step(25.);
    assert_eq!(a.night_blend, 0.75);
    assert_eq!(a.camera.target.x, 750.);
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: -1. })
        .unwrap();
    sim.try_apply_packet(HostPacket::SetPaused { paused: false })
        .unwrap();
    let b = sim.step(250.);
    assert_eq!(b.night_blend, 0.5);
    assert_eq!(b.camera.target.x, 500.);
    assert_eq!(b.staging.unwrap().lighting.unwrap().intensity, 1.5);
    assert_eq!(clocks(&sim), [500., 0., 500., 625.]);
}

#[test]
fn reverse_preserves_fractional_clocks_and_resumes_forward_at_authored_phase() {
    let mut sim = VoxletSimulation::new(duet());
    sim.try_apply_packet(seek(400, Some("*"))).unwrap();
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: -0.5 })
        .unwrap();
    for _ in 0..5 {
        sim.step(1.);
    }
    assert_eq!(clocks(&sim), [398., 397.5, 397.5, 522.5]);
    sim.step(1000.);
    sim.step(20.);
    assert_eq!(clocks(&sim), [0., 0., 0., 125.]);
    sim.try_apply_packet(HostPacket::SetTimeScale { scale: 2. })
        .unwrap();
    sim.step(10.);
    assert_eq!(clocks(&sim), [20., 20., 20., 145.]);
    let mut world = duet();
    world.actors[0].behavior = ActorBehavior::SplinePatrol {
        spline_id: "path".into(),
        speed_vps: 1.,
        initial_progress_u: 0.,
        lateral_offset: 0.,
        walk_clip_id: "idle_breath".into(),
        stops: vec![],
    };
    sim.reconcile_members(world);
    assert!(sim
        .try_apply_packet(HostPacket::SetTimeScale { scale: -1. })
        .is_err());
    assert_eq!(sim.time_scale, 2.);
}

#[test]
fn new_group_member_joins_live_scene_time_without_resetting_other_actors() {
    let mut subset = duet();
    subset.actors.pop();
    let mut sim = VoxletSimulation::new(subset);
    sim.try_apply_packet(seek(300, Some("duet"))).unwrap();
    sim.seek_actor_time_ms("pet_0", "idle_breath", 734).unwrap();
    sim.reconcile_members(duet());
    assert_eq!(clocks(&sim), [300., 734., 300., 425.]);
}
