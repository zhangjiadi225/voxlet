//! Two actors share a rig and its drawings. Bone order follows the joints,
//! drawing order deliberately puts the hand behind its ancestors.
use glam::Vec3;
use voxlet_format::{
    ActorBehavior, BoneKeyframe, BoneTrack, BoneVisual, BundleMetadata, LayerSampling, LayerTile,
    LiveLayer, LiveLayers, LoopMode, MotionClip3D, PixelCardAsset, RigBoneSpec, RigExtensions,
    RigTemplate, SceneActorSpec, SurfaceMode, VoxletLimits, VoxletWorldBundle,
};
use voxlet_sim::{layers::LayerOverride, VoxletSimulation};

fn simulation() -> VoxletSimulation {
    let bone = |id: &str, parent_index, rest_offset| RigBoneSpec {
        id: id.into(),
        parent_index,
        rest_offset,
        rest_rotation_quat: [0., 0., 0., 1.],
        rest_scale: [1.; 3],
        visual: BoneVisual::Empty,
    };
    let tile = |card: &str, origin| LayerTile {
        card_id: card.into(),
        origin,
    };
    let layer = |bone_index, pivot, frames| LiveLayer {
        bone_index,
        pivot,
        frames,
        anchors: Default::default(),
        sampling: LayerSampling::Linear,
    };
    let layers = vec![
        layer(
            2,
            [17., 8.],
            vec![tile("open", [17, 8]), tile("closed", [16, 9])],
        ),
        layer(0, [10., 8.], vec![tile("arm", [10, 8])]),
        layer(1, [14., 8.], vec![tile("arm", [14, 8])]),
    ];
    let rig = RigTemplate {
        id: "shared".into(),
        bones: vec![
            bone("upper", None, [10., 8., 0.]),
            bone("fore", Some(0), [4., 0., 0.]),
            bone("hand", Some(1), [3., 0., 0.]),
        ],
        clips: vec![MotionClip3D {
            id: "wave".into(),
            duration_ms: 1000,
            mode: LoopMode::Hold,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "hand".into(),
                keyframes: [(0., 0), (0.5, 1), (0.75, u16::MAX), (1., 0)]
                    .map(|(t, frame_index)| BoneKeyframe {
                        t,
                        frame_index,
                        ..Default::default()
                    })
                    .into(),
            }],
        }],
        walk_reference_speed: 0.,
        sockets: vec![],
        extensions: Some(RigExtensions {
            live_layers: Some(LiveLayers {
                canvas: [20, 20],
                world_height: 10.,
                layers,
            }),
            ..Default::default()
        }),
    };
    let actor = |id: &str, x| SceneActorSpec {
        id: id.into(),
        role_tag: String::new(),
        rig_id: "shared".into(),
        initial_position: [x, 0., 0.],
        initial_yaw: 0.,
        scale: 1.,
        surface_mode: SurfaceMode::Free3D,
        outline_group: 0,
        palette_remap: vec![],
        visual_overrides: vec![],
        behavior: ActorBehavior::Stationary {
            clip_id: "wave".into(),
            phase_offset_ms: 0,
        },
    };
    let bundle = VoxletWorldBundle {
        meta: BundleMetadata {
            id: "test".into(),
            title: String::new(),
            author: String::new(),
            description: String::new(),
        },
        cards: [("arm", 10), ("open", 20), ("closed", 30)]
            .map(|(id, r)| PixelCardAsset {
                id: id.into(),
                width: 1,
                height: 1,
                pivot_uv: [0.; 2],
                facing: Default::default(),
                frames: vec![],
                rgba_frames: vec![vec![r, 0, 0, 255]],
                card_palette: vec![],
                indexed_delta_frames: vec![],
            })
            .into(),
        actors: vec![actor("a", 0.), actor("b", 20.)],
        rigs: vec![rig],
        environment: Default::default(),
        palette: Default::default(),
        camera_presets: vec![],
        chunks: vec![],
        splines: vec![],
        bricks: vec![],
        surfels: vec![],
        placed_cards: vec![],
        director_cues: vec![],
        scroll_tour: vec![],
        surfel_bindings: vec![],
    };
    let bytes = bundle.encode_vxc().unwrap();
    VoxletSimulation::new(VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).unwrap())
}

#[test]
fn discrete_drawings_and_hidden_keys_match_observation_at_boundaries() {
    let mut sim = simulation();
    for (time, selected) in [
        (499, Some(0)),
        (500, Some(1)),
        (749, Some(1)),
        (750, None),
        (1000, Some(0)),
    ] {
        sim.seek_actor_time_ms("a", "wave", time).unwrap();
        let observed = sim.step_observed(0.);
        let draws = &observed.frame.layer_instances;
        let a = &observed.actors[0];
        let b = &observed.actors[1];
        assert!(observed.frame.card_instances.is_empty());
        assert_eq!(a.layers.end, b.layers.start);
        assert_eq!(b.layers.end, draws.len());
        assert!(draws[b.layers.clone()].iter().all(|d| d.actor_index == 1));
        assert_eq!(draws[b.layers.start].frame, 0);
        let info = &sim.live_layers("a")[0];
        assert_eq!(info.parent.as_deref(), Some("fore"));
        assert_eq!(info.hidden, selected.is_none(), "{time} ms");
        assert_eq!(a.hidden_bones.contains(&2), info.hidden);
        let local = &draws[a.layers.clone()];
        let order: Vec<_> = local.iter().map(|d| d.bone_index).collect();
        if let Some(frame) = selected {
            assert_eq!(order, [2, 0, 1]);
            assert_eq!(info.frame, frame);
            assert_eq!(local[0].frame, frame);
            assert_eq!(local[0].card_index, usize::from(frame) + 1);
            let expected = if frame == 0 {
                [3.5, 0., 6.]
            } else {
                [3., 0., 5.5]
            };
            assert_eq!(
                local[0].tile_to_world.transform_point3(Vec3::ZERO),
                Vec3::from(expected)
            );
        } else {
            assert_eq!(order, [0, 1]);
        }
    }
}

#[test]
fn hidden_joint_still_transforms_children_and_edits_are_actor_local() {
    let mut sim = simulation();
    let initial = sim.evaluate_rendered();
    let upper = LayerOverride {
        dx: 2.,
        dy: 1.,
        angle: 90.,
        scale: 2.,
        ..Default::default()
    };
    let fore = LayerOverride {
        angle: -90.,
        hidden: Some(true),
        ..Default::default()
    };
    let hand = LayerOverride {
        frame: Some(1),
        ..Default::default()
    };
    for (part, value) in [("upper", upper), ("fore", fore), ("hand", hand)] {
        sim.set_layer_override("a", part, Some(value)).unwrap();
    }
    let edited = sim.evaluate_rendered();
    assert_eq!(edited.actors[0].layers, 0..2);
    assert_eq!(edited.actors[0].hidden_bones, [1]);
    assert_eq!(edited.actors[1].layers, 2..5);
    assert_eq!(edited.actors[1].bones, initial.actors[1].bones);
    let draws = &edited.frame.layer_instances;
    assert_eq!(draws[0].card_index, 2);
    assert_eq!(draws[1].bone_index, 0);
    assert_eq!(draws[2].card_index, 1);
    // Each canvas pixel is half a world unit. The upper arm doubles that
    // scale, and the forearm cancels its rotation at the second pivot.
    for (bone, expected) in
        edited.actors[0]
            .bones
            .iter()
            .zip([[1., 0., 5.5], [1., 0., 1.5], [4., 0., 1.5]])
    {
        assert!(bone
            .transform_point3(Vec3::ZERO)
            .abs_diff_eq(expected.into(), 1e-5));
    }
    let origin = draws[0].tile_to_world.transform_point3(Vec3::ZERO);
    assert!(origin.abs_diff_eq(Vec3::new(3., 0., 0.5), 1e-5));
    sim.set_layer_override("a", "hand", None).unwrap();
    let reset_one = sim.evaluate_snapshot();
    assert_eq!(reset_one.layer_instances[0].card_index, 1);
    assert_eq!(reset_one.layer_instances.len(), 5);
    sim.set_layer_override("a", "*", None).unwrap();
    let reset = sim.evaluate_rendered();
    assert_eq!(reset.actors[0].bones, initial.actors[0].bones);
    assert_eq!(reset.frame.layer_instances.len(), 6);
}

#[test]
fn invalid_overrides_preserve_existing_edits_and_reset_resamples_the_current_clock() {
    let mut sim = simulation();
    let value = LayerOverride {
        frame: Some(0),
        hidden: Some(false),
        ..Default::default()
    };
    sim.set_layer_override("a", "hand", Some(value)).unwrap();
    for bad in [
        LayerOverride {
            frame: Some(2),
            ..value
        },
        LayerOverride {
            dx: f32::NAN,
            ..value
        },
        LayerOverride { scale: 0., ..value },
    ] {
        assert!(sim.set_layer_override("a", "hand", Some(bad)).is_err());
    }
    for (actor, part) in [("missing", "hand"), ("a", "missing"), ("a", "*")] {
        assert!(sim.set_layer_override(actor, part, Some(value)).is_err());
    }
    sim.seek_actor_time_ms("a", "wave", 750).unwrap();
    assert_eq!(sim.evaluate_snapshot().layer_instances[0].bone_index, 2);
    sim.set_layer_override("a", "*", None).unwrap();
    assert_eq!(sim.evaluate_snapshot().layer_instances[0].bone_index, 0);
    assert!(sim.live_layers("a")[0].hidden);
    assert!(!sim.live_layers("b")[0].hidden);
}

#[test]
fn live_edits_follow_the_instance_when_the_cast_changes() {
    use voxlet_sim::packet::HostPacket;

    let mut sim = simulation();
    let spawn = |id: &str| HostPacket::SpawnActor {
        actor_id: id.into(),
        template_id: "a".into(),
        position: [0.; 3],
        yaw: 0.,
    };
    sim.apply_packet(spawn("first"));
    sim.apply_packet(spawn("second"));
    sim.set_layer_override(
        "second",
        "hand",
        Some(LayerOverride {
            frame: Some(1),
            ..Default::default()
        }),
    )
    .unwrap();
    sim.apply_packet(HostPacket::DespawnActor {
        actor_id: "first".into(),
    });
    sim.apply_packet(spawn("third"));
    assert_eq!(sim.live_layers("second")[0].frame, 1);
    assert_eq!(sim.live_layers("third")[0].frame, 0);
    let previous = sim.evaluate_rendered();
    let mut bundle = sim.bundle.clone();
    bundle.actors.swap(0, 2);
    sim.reconcile_members(bundle);
    // A frame captured before the swap contains another actor at each slot.
    assert_eq!(sim.live_layers_at("second", Some(&previous))[0].frame, 1);
    assert_eq!(sim.live_layers_at("a", Some(&previous))[0].frame, 0);
    sim.reset_and_seek(0);
    assert_eq!(sim.live_layers("second")[0].frame, 1);
    assert_eq!(sim.live_layers("a")[0].frame, 0);
}

#[test]
fn layer_edits_rebind_by_bone_name_and_reject_obsolete_drawings() {
    let mut sim = simulation();
    sim.set_layer_override(
        "a",
        "hand",
        Some(LayerOverride {
            frame: Some(1),
            ..Default::default()
        }),
    )
    .unwrap();
    let mut revised = sim.bundle.clone();
    let rig = &mut revised.rigs[0];
    // Insert a sibling before the edited hand. Both layers can display frame 1.
    let mut sibling = rig.bones[2].clone();
    sibling.id = "palm".into();
    rig.bones.insert(2, sibling);
    let live = rig
        .extensions
        .as_mut()
        .unwrap()
        .live_layers
        .as_mut()
        .unwrap();
    let palm = live.layers[0].clone();
    live.layers[0].bone_index = 3;
    live.layers.push(palm);
    let previous = sim.evaluate_rendered();
    sim.reconcile_members(revised);
    let layers = sim.live_layers_at("a", Some(&previous));
    assert_eq!(layers[0].frame, 1);
    assert_eq!(layers[3].frame, 0);
    assert_eq!(layers[0].part, "hand");
    assert_eq!(layers[0].frame_override, Some(1));
    assert_eq!(layers[3].part, "palm");
    assert_eq!(layers[3].frame_override, None);
    assert_eq!(sim.actor_edits()[0].layers["hand"].frame, Some(1));

    let mut revised = sim.bundle.clone();
    let rig = &mut revised.rigs[0];
    let live = rig
        .extensions
        .as_mut()
        .unwrap()
        .live_layers
        .as_mut()
        .unwrap();
    live.layers[0].frames.truncate(1);
    rig.clips[0].tracks[0].keyframes[1].frame_index = 0;
    let previous = sim.evaluate_rendered();
    sim.reconcile_members(revised);
    assert_eq!(sim.live_layers_at("a", Some(&previous))[0].frame, 0);
    assert!(sim.actor_edits().is_empty());
    assert_eq!(sim.live_layers("a")[0].frame_override, None);
}

#[test]
fn replay_cannot_silently_record_an_unsaved_layer_preview() {
    let mut sim = simulation();
    let first = sim.evaluate_rendered();
    let take = sim.capture_take(&first, "a").unwrap();
    sim.set_layer_override(
        "a",
        "fore",
        Some(LayerOverride {
            hidden: Some(true),
            ..Default::default()
        }),
    )
    .unwrap();
    let observed = sim.evaluate_rendered();
    assert_eq!(
        sim.capture_take(&observed, "a").unwrap_err(),
        "previewActive"
    );
    assert!(sim.capture_take(&observed, "b").is_ok());
    assert!(sim
        .replay_take("a", &take, |_, _| Err("lost".into()))
        .is_err());
    assert!(sim.live_layers("a")[2].hidden);
    sim.replay_take("a", &take, |_, _| Ok(())).unwrap();
    assert!(!sim.live_layers("a")[2].hidden);
}
