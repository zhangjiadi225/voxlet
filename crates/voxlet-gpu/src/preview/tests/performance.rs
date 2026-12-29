//! One shared layered rig for recording input and replaying independently at
//! an output time. Only the original committed pass performs pointer queries.
use super::*;
use glam::{Quat, Vec3};
use voxlet_format::{
    ActorBehavior, BoneKeyframe, BoneTrack, BoneVisual, LayerSampling, LayerTile, LiveLayer,
    LiveLayers, RigBoneSpec,
};
use voxlet_sim::packet::{ClipMarker, EngineEvent, JointSpring, TimedActorPoseLayer};

pub(super) fn world() -> VoxletWorldBundle {
    let mut world = make_card_test_bundle();
    let camera = &mut world.camera_presets[0];
    camera.pitch_rad = 0.;
    camera.target[2] = 8.;
    camera.ortho_height_voxels = 32.;
    world.actors[0].initial_position[0] = -6.;
    let mut front = world.actors[0].clone();
    front.id = "front".into();
    front.initial_position = [0.; 3];
    front.behavior = ActorBehavior::Stationary {
        clip_id: "idle".into(),
        phase_offset_ms: 250,
    };
    world.actors.push(front);

    let card = world.cards[0].clone();
    for (id, color) in [("window", [20, 145, 240]), ("reply", [40, 225, 65])] {
        let mut tile = card.clone();
        tile.id = id.into();
        for (index, pixel) in tile.rgba_frames[0]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            pixel[..3].copy_from_slice(&color);
            if id == "window" && (6..10).contains(&(index % 16)) && (6..10).contains(&(index / 16))
            {
                pixel[3] = 0;
            }
        }
        world.cards.push(tile);
    }
    for (id, w, h) in [("head", 6, 6), ("arm", 3, 9)] {
        let mut tile = card.clone();
        tile.id = id.into();
        tile.width = w;
        tile.height = h;
        tile.rgba_frames = vec![[246, 187, 53, 255].repeat(usize::from(w * h))];
        world.cards.push(tile);
    }
    let rig = &mut world.rigs[0];
    rig.bones[0].visual = BoneVisual::Empty;
    rig.bones[0].rest_offset = [12., 24., 0.];
    let mut layers = Vec::new();
    for (id, [x, y], origin, frames) in [
        (
            "sleeve",
            [12., 16.],
            [4, 8],
            vec!["hero_card", "window", "reply"],
        ),
        ("head", [6., 6.], [3, 3], vec!["head"]),
        ("arm.r", [18., 12.], [18, 8], vec!["arm"]),
    ] {
        layers.push(LiveLayer {
            bone_index: rig.bones.len() as u16,
            pivot: [x, y],
            frames: frames
                .into_iter()
                .map(|card_id| LayerTile {
                    card_id: card_id.into(),
                    origin,
                })
                .collect(),
            anchors: Default::default(),
            sampling: LayerSampling::Nearest,
            mask_bone: None,
            mask_only: false,
        });
        rig.bones.push(RigBoneSpec {
            id: id.into(),
            parent_index: Some(0),
            rest_offset: [x - 12., y - 24., 0.],
            ..rig.bones[0].clone()
        });
    }
    rig.extensions.get_or_insert_default().live_layers = Some(LiveLayers {
        canvas: [24, 24],
        world_height: 24.,
        layers,
    });
    let base = rig.clips.pop().unwrap();
    for (id, part, duration_ms, dy, angle) in [
        ("idle", "sleeve", 1000, 1., 0.),
        ("turn", "head", 1000, -1., 0.6),
        ("wave", "arm.r", 950, 0., -0.65),
    ] {
        let mut clip = base.clone();
        clip.id = id.into();
        clip.duration_ms = duration_ms;
        clip.tracks = vec![BoneTrack {
            bone_id: part.into(),
            keyframes: vec![
                BoneKeyframe::default(),
                BoneKeyframe {
                    t: 0.5,
                    translation: [0., dy, 0.],
                    rotation_quat: Quat::from_rotation_z(angle).to_array(),
                    ..Default::default()
                },
                BoneKeyframe {
                    t: 1.,
                    ..Default::default()
                },
            ],
        }];
        rig.clips.push(clip);
    }
    VoxletWorldBundle::decode_vxc(&world.encode_vxc().unwrap(), &Default::default()).unwrap()
}

fn drawing(sim: &mut VoxletSimulation, actor: &str, part: &str, frame: u16) {
    let edit = sim.layer_frame_edit(actor, part, Some(frame)).unwrap();
    sim.set_layer_override(actor, part, edit).unwrap();
}

pub(super) fn stage(world: &VoxletWorldBundle) -> VoxletSimulation {
    let mut sim = moving_actor(world.clone());
    drawing(&mut sim, "front", "sleeve", 1);
    sim.try_apply_packet(HostPacket::SetClipMarkers {
        actor_id: "pet_0".into(),
        clip_id: "idle".into(),
        markers: Some(vec![ClipMarker {
            name: "beat".into(),
            time_ms: 500,
        }]),
    })
    .unwrap();
    sim
}

struct Drawing {
    time_ms: u64,
    actor: String,
    part: String,
    frame: u16,
}

#[derive(Default)]
pub(super) struct Recording {
    commands: Vec<(u64, HostPacket)>,
    selection: Option<Drawing>,
}

impl Recording {
    fn accept(&mut self, sim: &mut VoxletSimulation, mut packet: HostPacket) {
        let receipts = sim.try_apply_packet_with_receipt(packet.clone()).unwrap();
        assert_eq!(receipts.len(), 1);
        assert!(receipts[0].effect.applied());
        let actor = receipts[0].actor_id.as_deref().unwrap();
        match &mut packet {
            HostPacket::SetActorPoseLayers { layers, .. } => {
                *layers = sim.actor_pose_layers(actor).unwrap()
            }
            HostPacket::SetActorJointSprings { joints, .. } => {
                *joints = sim.actor_joint_springs(actor).unwrap()
            }
            _ => {}
        }
        self.commands.push((sim.time_ms, packet));
    }

    pub(super) fn after_submission(
        &mut self,
        sim: &mut VoxletSimulation,
        gpu: &VoxletGpuRenderer,
        sample: &ObservedFrame,
    ) {
        let now = sample.frame.time_ms;
        match now {
            2000 | 2350 | 3000 => {
                let mut layers = vec![TimedActorPoseLayer {
                    root_bone_id: "head".into(),
                    clip_id: "turn".into(),
                    weight: 1.,
                    start_ms: None,
                }];
                if now > 2000 {
                    layers.push(TimedActorPoseLayer {
                        root_bone_id: "arm.r".into(),
                        clip_id: "wave".into(),
                        weight: if now == 3000 { 0.6 } else { 1. },
                        start_ms: None,
                    });
                }
                self.accept(
                    sim,
                    HostPacket::SetActorPoseLayers {
                        actor_id: "pet_0".into(),
                        layers,
                    },
                );
                for layer in sim.actor_pose_layers("pet_0").unwrap() {
                    assert_eq!(
                        layer.start_ms,
                        Some(if layer.clip_id == "turn" { 2000 } else { 2350 })
                    );
                }
                assert_eq!(sim.actor_pose_layers("front"), Some(vec![]));
            }
            4000 => {
                let pick = |x: f32, y: f32| {
                    let ndc = |v| (v + 0.5) * 2. / SIDE as f32 - 1.;
                    gpu.pick_live_layer_at(
                        &sim.bundle,
                        sample.frame.frame_id,
                        SIZE,
                        [ndc(x), -ndc(y)],
                    )
                    .unwrap()
                };
                let front = pick(40., 32.).unwrap();
                assert_eq!(
                    (front.actor_id, front.part, front.frame),
                    ("front", "sleeve", 1)
                );
                assert!(pick(0., 0.).is_none());
                let hit = pick(32., 32.).unwrap();
                assert_eq!((hit.actor_id, hit.part, hit.frame), ("pet_0", "sleeve", 0));
                assert!((4.0..20.0).contains(&hit.local[0]) && (8.0..24.0).contains(&hit.local[1]));
                let (actor, part) = (hit.actor_id.to_owned(), hit.part.to_owned());
                drawing(sim, &actor, &part, 2);
                let frame = sim
                    .live_layers(&actor)
                    .into_iter()
                    .find(|l| l.part == part)
                    .unwrap()
                    .frame_override
                    .unwrap();
                self.selection = Some(Drawing {
                    time_ms: now,
                    actor,
                    part,
                    frame,
                });
            }
            6000 => {
                let actor_id = self.selection.as_ref().unwrap().actor.clone();
                self.accept(
                    sim,
                    HostPacket::SetActorTransform {
                        actor_id,
                        position: [7., 0., 0.],
                        yaw: 0.,
                        scale: None,
                        duration_ms: 6000,
                    },
                );
            }
            9000 => {
                let actor_id = self.selection.as_ref().unwrap().actor.clone();
                self.accept(
                    sim,
                    HostPacket::SetActorPoseLayers {
                        actor_id: actor_id.clone(),
                        layers: vec![],
                    },
                );
                self.accept(
                    sim,
                    HostPacket::SetActorJointSprings {
                        actor_id,
                        joints: vec![JointSpring {
                            bone_id: "arm.r".into(),
                            axis: [0., 0., 1.],
                            initial_deg: 0.,
                            rest_deg: 0.,
                            max_deg: 40.,
                            velocity_deg_s: 320.,
                            frequency_hz: 2.,
                            damping_ratio: 0.35,
                            start_ms: None,
                        }],
                    },
                );
            }
            _ => {}
        }
    }

    pub(super) fn replay_at(&self, sim: &mut VoxletSimulation) {
        if let Some(edit) = self.selection.as_ref().filter(|e| e.time_ms == sim.time_ms) {
            drawing(sim, &edit.actor, &edit.part, edit.frame);
        }
        for (time, command) in &self.commands {
            if *time == sim.time_ms {
                sim.try_apply_packet(command.clone()).unwrap();
            }
        }
    }
}

pub(super) fn check_pose(sample: &ObservedFrame, rgba: &[u8]) {
    let pose = sample.actor("pet_0").unwrap();
    let turn = |bone: usize| {
        (pose.bones[0].inverse() * pose.bones[bone])
            .transform_vector3(Vec3::X)
            .y
    };
    match sample.frame.time_ms {
        2700 => assert!(turn(2) > 0.1 && turn(3) < -0.1),
        4000 => {
            assert_eq!(sample.frame.layer_instances[pose.layers.start].frame, 2);
            let front = sample.actor("front").unwrap();
            assert_eq!(sample.frame.layer_instances[front.layers.start].frame, 1);
            let offset = (32 * SIDE as usize + 32) * 4;
            assert!(rgba[offset..offset + 4]
                .iter()
                .zip([40, 225, 65, 255])
                .all(|(&v, w)| v.abs_diff(w) <= 1));
        }
        9100 => assert!(turn(3) > 0.1),
        11966 => assert!(turn(3).abs() < 0.001),
        _ => {}
    }
}

pub(super) fn check_markers(events: &[EngineEvent]) {
    let beats: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            EngineEvent::ClipMarker { name, at_ms, .. } if name == "beat" => Some(*at_ms),
            _ => None,
        })
        .collect();
    assert_eq!(
        beats,
        (0..12)
            .map(|i| f64::from(500 + 1000 * i))
            .collect::<Vec<_>>()
    );
}
