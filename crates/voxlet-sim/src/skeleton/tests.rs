use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use super::*;
use crate::packet::HostPacket;
use crate::VoxletSimulation;
use voxlet_format::{
    ActorBehavior, BoneTrack, BundleMetadata, CameraPreset, EasingKind, EnvironmentSpec, LoopMode,
    MaterialPalette, MotionClip3D, RigBoneSpec, SurfaceMode, VoxletWorldBundle,
};

fn make_rig_with_clips(clip_ids: &[&str], multi_frame: bool) -> RigTemplate {
    RigTemplate {
        id: "dir_rig".into(),
        bones: vec![RigBoneSpec {
            id: "root".into(),
            parent_index: None,
            rest_offset: [0.0; 3],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0; 3],
            visual: BoneVisual::Empty,
        }],
        clips: clip_ids
            .iter()
            .map(|id| MotionClip3D {
                id: (*id).into(),
                duration_ms: 1000,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: if multi_frame {
                    vec![BoneTrack {
                        bone_id: "root".into(),
                        keyframes: vec![
                            BoneKeyframe {
                                t: 0.0,
                                frame_index: 0,
                                easing: EasingKind::Linear,
                                ..Default::default()
                            },
                            BoneKeyframe {
                                t: 0.5,
                                frame_index: 1,
                                easing: EasingKind::Linear,
                                ..Default::default()
                            },
                        ],
                    }]
                } else {
                    vec![BoneTrack {
                        bone_id: "root".into(),
                        keyframes: vec![BoneKeyframe {
                            t: 0.0,
                            frame_index: 0,
                            easing: EasingKind::Linear,
                            ..Default::default()
                        }],
                    }]
                },
            })
            .collect(),
        walk_reference_speed: 12.0,
        sockets: Vec::new(),
        extensions: None,
    }
}

fn make_card(id: &str, frame_count: usize) -> PixelCardAsset {
    PixelCardAsset {
        id: id.into(),
        width: 4,
        height: 4,
        pivot_uv: [0.5, 0.0],
        facing: CardFacing::CameraBillboardYaw,
        frames: vec![vec![1u8; 16]; frame_count],
        rgba_frames: Vec::new(),
        card_palette: Vec::new(),
        indexed_delta_frames: Vec::new(),
    }
}

#[test]
fn directional_8_and_4_clip_and_card_sector_selection() {
    // 8-direction prefixed clips: {base}_dir0..7
    let rig8 = make_rig_with_clips(
        &[
            "walk_dir0",
            "walk_dir1",
            "walk_dir2",
            "walk_dir3",
            "walk_dir4",
            "walk_dir5",
            "walk_dir6",
            "walk_dir7",
        ],
        false,
    );
    for sector in 0..8u32 {
        let rel = sector as f32 * FRAC_PI_4;
        let (clip, offset) = select_directional_clip_or_frame(&rig8, "walk", None, rel, 0.0);
        assert_eq!(clip, format!("walk_dir{sector}"));
        assert_eq!(offset, 0);
        // Also works when clip_id already has a directional suffix
        let (clip2, _) = select_directional_clip_or_frame(&rig8, "walk_dir0", None, rel, 0.0);
        assert_eq!(clip2, format!("walk_dir{sector}"));
    }

    // 8-direction bare clips: dir_0..dir_7
    let rig8_bare = make_rig_with_clips(
        &[
            "dir_0", "dir_1", "dir_2", "dir_3", "dir_4", "dir_5", "dir_6", "dir_7",
        ],
        false,
    );
    assert_eq!(
        select_directional_clip_or_frame(&rig8_bare, "dir_0", None, PI, 0.0),
        ("dir_4".into(), 0)
    );

    // 4-direction cardinal clips: {base}_front/right/back/left
    let rig4 = make_rig_with_clips(
        &["idle_front", "idle_right", "idle_back", "idle_left"],
        false,
    );
    assert_eq!(
        select_directional_clip_or_frame(&rig4, "idle", None, 0.0, 0.0),
        ("idle_front".into(), 0)
    );
    assert_eq!(
        select_directional_clip_or_frame(&rig4, "idle_front", None, FRAC_PI_2, 0.0),
        ("idle_right".into(), 0)
    );
    assert_eq!(
        select_directional_clip_or_frame(&rig4, "idle", None, PI, 0.0),
        ("idle_back".into(), 0)
    );
    assert_eq!(
        select_directional_clip_or_frame(&rig4, "idle", None, -FRAC_PI_2, 0.0),
        ("idle_left".into(), 0)
    );

    // 4-direction bare clips: dir_0..dir_3
    let rig4_bare = make_rig_with_clips(&["dir_0", "dir_1", "dir_2", "dir_3"], false);
    assert_eq!(
        select_directional_clip_or_frame(&rig4_bare, "dir_0", None, -FRAC_PI_2, 0.0),
        ("dir_3".into(), 0)
    );

    // Card _dir4 and _dir8 frame offsets on 1-frame static hold clips
    let rig_static = make_rig_with_clips(&["idle"], false);
    let card4 = make_card("sprite_dir4", 4);
    let card8 = make_card("sprite_dir8", 8);
    assert_eq!(
        select_directional_clip_or_frame(&rig_static, "idle", Some(&card4), FRAC_PI_2, 0.0),
        ("idle".into(), 1)
    );
    assert_eq!(
        select_directional_clip_or_frame(&rig_static, "idle", Some(&card8), 3.0 * FRAC_PI_4, 0.0),
        ("idle".into(), 3)
    );

    // Multi-frame animated clip does NOT apply static-hold directional frame offset
    let rig_anim = make_rig_with_clips(&["walk"], true);
    assert_eq!(
        select_directional_clip_or_frame(&rig_anim, "walk", Some(&card4), FRAC_PI_2, 0.0),
        ("walk".into(), 0)
    );
}

fn panel() -> SurfelAsset {
    SurfelAsset {
        id: "panel".into(),
        bounds_min: [0.; 3],
        bounds_max: [1.; 3],
        radius_scale: 1.,
        surface_area: 1.,
        points: vec![[0; 4]].into(),
        skin: None,
        lod_levels: Vec::new(),
        outline_enabled: false,
        double_sided: false,
        unlit_shading: false,
        morph_table: None,
    }
}

#[test]
fn importing_draws_replaces_the_precomputed_skin_fields() {
    let mut world = directional_bundle();
    let mut sim = crate::VoxletSimulation::new(world.clone());
    world.surfels.push(panel());
    sim.reconcile_members(world);
    assert_eq!(sim.weight_ramps.len(), 1);
    assert_eq!(
        sim.weight_ramps[0],
        ramp::from_asset(&sim.bundle.surfels[0])
    );
    sim.reconcile_members(directional_bundle());
    assert!(sim.weight_ramps.is_empty());
}

fn directional_bundle() -> VoxletWorldBundle {
    let mut rig = make_rig_with_clips(&["idle"], false);
    rig.bones[0].visual = BoneVisual::PixelCard {
        card_id: "hero_dir4".into(),
        size_voxels: [10.0, 12.0],
    };
    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "dir_test".into(),
            title: "Dir Test".into(),
            author: "test".into(),
            description: String::new(),
        },
        palette: MaterialPalette::default(),
        environment: EnvironmentSpec::default(),
        chunks: Vec::new(),
        bricks: Vec::new(),
        cards: vec![make_card("hero_dir4", 4)],
        placed_cards: Vec::new(),
        rigs: vec![rig],
        splines: Vec::new(),
        actors: vec![SceneActorSpec {
            id: "hero".into(),
            role_tag: "agent".into(),
            rig_id: "dir_rig".into(),
            initial_position: [0.0; 3],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 1,
            palette_remap: Vec::new(),
            visual_overrides: Vec::new(),
            behavior: ActorBehavior::Stationary {
                clip_id: "idle".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: Vec::new(),
        camera_presets: vec![CameraPreset {
            id: "front".into(),
            name: "Front".into(),
            target: [0.0, 0.0, 6.0],
            yaw_rad: 0.0,
            pitch_rad: 0.3,
            ortho_height_voxels: 40.0,
        }],
        scroll_tour: Vec::new(),
        surfels: Vec::new(),
        surfel_bindings: Vec::new(),
    }
}

#[test]
fn clock_preserves_endpoints_return_direction_and_art_cadence() {
    let mut clip = MotionClip3D {
        id: "idle".into(),
        duration_ms: 1200,
        art_tick_hz: 0,
        mode: LoopMode::Once,
        tracks: vec![],
    };
    for mode in [LoopMode::Once, LoopMode::Hold] {
        clip.mode = mode;
        for ms in [1200., 1300.] {
            let sample = clip_time(&clip, ms);
            assert_eq!(sample.requested_ms, ms);
            assert_eq!(sample.sampled_ms, 1200.);
            assert_eq!(sample.progress, 1.);
        }
    }
    clip.mode = LoopMode::Loop;
    assert_eq!(clip_time(&clip, 1200.).sampled_ms, 0.);
    clip.mode = LoopMode::PingPong;
    assert_eq!(clip_time(&clip, 1200.).sampled_ms, 1200.);
    let back = clip_time(&clip, 1300.);
    assert_eq!(back.sampled_ms, 1100.);
    assert_eq!(back.direction, -1);
    clip.art_tick_hz = 4;
    assert_eq!(clip_time(&clip, 249.).sampled_ms, 0.);
    assert_eq!(clip_time(&clip, 250.).sampled_ms, 250.);
    assert_eq!(clip_time(&clip, 1201.).sampled_ms, 1200.);
    assert_eq!(clip_time(&clip, 1450.).sampled_ms, 1150.);
    assert_eq!(clip_time(&clip, 2400.).sampled_ms, 0.);
    clip.mode = LoopMode::Loop;
    assert_eq!(clip_time(&clip, 1201.).sampled_ms, 0.);
    assert_eq!(clip_time(&clip, 1250.).sampled_ms, 50.);
    assert!(!clip_time(&clip, 2700.).follows(clip_time(&clip, 1250.)));
}

#[test]
fn exact_seek_validates_before_mutating_and_does_not_depend_on_track_order() {
    let mut world = directional_bundle();
    let mut other = world.actors[0].clone();
    other.id = "other".into();
    world.actors.push(other);
    let rig = &mut world.rigs[0];
    let mut child = rig.bones[0].clone();
    child.id = "child".into();
    child.parent_index = Some(0);
    child.visual = BoneVisual::Empty;
    rig.bones.push(child);
    rig.bones[0].visual = BoneVisual::Empty;
    let clip = &mut rig.clips[0];
    clip.duration_ms = 1200;
    clip.mode = LoopMode::Once;
    clip.tracks[0].keyframes.clear();
    clip.tracks.push(BoneTrack {
        bone_id: "child".into(),
        keyframes: vec![
            BoneKeyframe::default(),
            BoneKeyframe {
                t: 1.,
                translation: [12., 0., 0.],
                easing: EasingKind::Linear,
                ..Default::default()
            },
        ],
    });
    for order in 0..3 {
        let mut copy = world.clone();
        let tracks = &mut copy.rigs[0].clips[0].tracks;
        if order == 1 {
            tracks.reverse();
        } else if order == 2 {
            tracks.clear();
        }
        let mut sim = VoxletSimulation::new(copy);
        sim.apply_packet(HostPacket::SetPaused { paused: true });
        let seek = |id: &str| HostPacket::SeekActorTimeMs {
            actor_id: id.into(),
            clip_id: "idle".into(),
            time_ms: 250,
        };
        sim.try_apply_packet(seek("hero")).unwrap();
        assert!(sim.validate_packet(&seek("missing")).is_err());
        assert!(sim.try_apply_packet(seek("*")).is_err());
        assert!(sim.seek_actor_time_ms("hero", "missing", 0).is_err());
        let observed = sim.step_observed(0.);
        let state = sim.actor_playback_at("hero", Some(&observed)).unwrap();
        assert_eq!(state.clip_clock_ms, 250.);
        assert_eq!(state.frame_count, 0);
        assert_eq!(state.progress, 250. / 1200.);
        assert_eq!(observed.actor("other").unwrap().clock_ms, 0.);
        assert_eq!(observed.frame.time_ms, 0);
        let x = observed.actor("hero").unwrap().bones[1].w_axis.x;
        assert!((x - if order == 2 { 0. } else { 2.5 }).abs() < 1e-5);
        sim.seek_actor_time_ms("hero", "idle", 1200).unwrap();
        let end = sim.actor_playback("hero").unwrap();
        assert_eq!(end.clip_clock_ms, 0.);
        assert_eq!(end.sample.sampled_ms, 1200.);
    }
}

#[test]
fn observed_point_blends_the_draws_joint_palette_after_inverse_bind() {
    let mut world = directional_bundle();
    let rig = &mut world.rigs[0];
    let mut child = rig.bones[0].clone();
    child.id = "child".into();
    child.parent_index = Some(0);
    child.rest_offset = [4., 0., 0.];
    child.visual = BoneVisual::Empty;
    rig.bones.push(child);
    let mut surface = panel();
    surface.skin = Some(voxlet_format::SurfelSkinStream {
        joint_palette: vec![0, 1],
        influences: vec![[
            u32::from_le_bytes([0, 1, 0, 0]),
            u32::from_le_bytes([85, 170, 0, 0]),
        ]],
        extended_joints: vec![],
        bone_weighted_centroids: vec![],
        bone_local_bounds: vec![],
    });
    world.surfels.push(surface);
    world.surfel_bindings.push(SurfelRigBinding {
        rig_id: rig.id.clone(),
        surfel_id: "panel".into(),
        root_bone_id: None,
        inverse_bind_matrices: vec![
            Mat4::IDENTITY.to_cols_array(),
            Mat4::from_translation(-Vec3::X).to_cols_array(),
        ],
    });
    let mut sim = VoxletSimulation::new(world);
    let sample = sim.evaluate_rendered();
    let draw = sample.actor("hero").unwrap().surfels.start;
    let world = sample.world_point(&sim.bundle, draw, 0).unwrap();
    assert!(world.distance(2. * Vec3::X) < 1e-5);
    assert_eq!(sample.world_point(&sim.bundle, draw, 1), None);
}

#[test]
fn hiding_visuals_preserves_child_cards_sockets_and_contact_solutions() {
    use voxlet_format::{
        ClipExtensions, DiscreteAppearanceTrack, RigExtensions, RigSocketSpec, TwoBoneIkSpec,
    };
    let mut world = directional_bundle();
    let rig = &mut world.rigs[0];
    let mut child = rig.bones[0].clone();
    child.id = "child".into();
    child.parent_index = Some(0);
    child.rest_offset = [3., 0., 0.];
    let mut arm = child.clone();
    arm.id = "arm".into();
    arm.visual = BoneVisual::IkLimb(TwoBoneIkSpec {
        upper_len: 2.,
        lower_len: 2.,
        rest_target: [2., 0., 0.],
        pole_hint: [0., 1., 0.],
        upper_brick_id: "upper".into(),
        lower_brick_id: "lower".into(),
    });
    rig.bones.extend([child, arm]);
    rig.sockets.push(RigSocketSpec {
        id: "marker".into(),
        label: "Marker".into(),
        bone_id: "root".into(),
        category: String::new(),
        local_offset: [1., 0., 0.],
        local_rotation_quat: Quat::IDENTITY.to_array(),
        local_scale: [1.; 3],
        default_part_id: None,
        allowed_parts: vec![],
        hides_bones: vec![],
    });
    let appearance_tracks = ["root", "arm"]
        .into_iter()
        .map(|bone| DiscreteAppearanceTrack {
            bone_id: bone.into(),
            visibility_keys: vec![(0.5, false), (0.75, true)],
            material_keys: vec![],
        })
        .collect();
    let clip = ClipExtensions {
        appearance_tracks,
        ..Default::default()
    };
    rig.extensions = Some(RigExtensions {
        clip_extensions: [("idle".into(), clip)].into(),
        ..Default::default()
    });
    let mut sim = VoxletSimulation::new(world);
    let start = sim.evaluate_rendered();
    let reference = start.actor("hero").unwrap();
    assert_eq!(reference.sockets.len(), 1);
    assert_eq!(reference.ik.len(), 1);
    for (ms, hidden) in [(499, false), (500, true), (749, true), (750, false)] {
        sim.seek_actor_time_ms("hero", "idle", ms).unwrap();
        let frame = sim.evaluate_rendered();
        let pose = frame.actor("hero").unwrap();
        assert_eq!(pose.cards.len(), if hidden { 1 } else { 2 });
        assert_eq!(pose.hidden_bones.contains(&0), hidden);
        assert_eq!(pose.hidden_bones.contains(&2), hidden);
        assert_eq!(pose.sockets, reference.sockets);
        assert_eq!(pose.ik[0].1.end_pos, reference.ik[0].1.end_pos);
        assert_eq!(
            frame.frame.card_instances.last().unwrap().anchor_world,
            start.frame.card_instances[1].anchor_world
        );
    }
}

#[test]
fn pose_layer_moves_the_card_without_replacing_its_drawing_or_deformation() {
    let mut world = directional_bundle();
    let rig = &mut world.rigs[0];
    let mut overlay = rig.clips[0].clone();
    overlay.id = "lift".into();
    let key = &mut overlay.tracks[0].keyframes[0];
    key.translation = [0., 0., 8.];
    key.frame_index = 3;
    key.bend = 0.75;
    rig.clips.push(overlay);
    let mut sim = VoxletSimulation::new(world);
    sim.secondary_motion_enabled = false;
    let before = sim.peek_world();
    sim.try_apply_packet(HostPacket::SetActorPoseLayer {
        actor_id: "hero".into(),
        layer: Some(crate::packet::ActorPoseLayer {
            root_bone_id: "root".into(),
            clip_id: "lift".into(),
            weight: 0.5,
        }),
    })
    .unwrap();
    let after = sim.peek_world();
    let a = &before.frame.card_instances[0];
    let b = &after.frame.card_instances[0];
    assert_eq!(b.anchor_world.z, a.anchor_world.z + 4.);
    assert_eq!(b.frame_index, a.frame_index);
    assert_eq!(b.prev_frame_index, a.prev_frame_index);
    assert_eq!(b.ffd_bend, a.ffd_bend);
}

#[test]
fn observed_anchors_and_ik_follow_blended_and_previewed_transforms() {
    use voxlet_format::{RigSocketSpec, TwoBoneIkSpec};
    let mut world = directional_bundle();
    let mut rig = make_rig_with_clips(&["idle", "reach"], false);
    rig.bones[0].rest_offset = [1., 0., 0.];
    rig.bones[0].visual = BoneVisual::IkLimb(TwoBoneIkSpec {
        upper_len: 2.,
        lower_len: 2.,
        rest_target: [2., 0., 0.],
        pole_hint: [0., 1., 0.],
        upper_brick_id: "upper".into(),
        lower_brick_id: "lower".into(),
    });
    let key = &mut rig.clips[1].tracks[0].keyframes[0];
    key.translation = [4., 0., 0.];
    key.scale = [2., 1., 1.];
    key.ik_target_delta = [1., 0., 0.];
    rig.sockets.push(RigSocketSpec {
        id: "grip".into(),
        label: "Grip".into(),
        bone_id: "root".into(),
        category: String::new(),
        local_offset: [1., 0., 0.],
        local_rotation_quat: Quat::IDENTITY.to_array(),
        local_scale: [1.; 3],
        default_part_id: None,
        allowed_parts: vec![],
        hides_bones: vec![],
    });
    world.rigs[0] = rig;
    let mut sim = VoxletSimulation::new(world);
    sim.apply_packet(HostPacket::PlayActorClip {
        actor_id: "hero".into(),
        clip_id: "reach".into(),
    });
    let blended = sim.step_observed(120.);
    let pose = blended.actor("hero").unwrap();
    let t = pose.transition.as_ref().unwrap();
    assert_eq!(t.from_clip_id, "idle");
    assert_eq!(t.to_clip_id, "reach");
    assert!(t.weight > 0. && t.weight < 1.);
    let root = 1. + 4. * t.weight;
    assert!((pose.sockets[0].1.x - root - 1. - t.weight).abs() < 1e-5);
    assert!((pose.ik[0].1.end_pos.x - root - 2. - t.weight).abs() < 1e-5);
    sim.apply_packet(HostPacket::SetBonePreview {
        actor_id: "hero".into(),
        bone_id: "root".into(),
        rotation_quat: Some([0., 0., 1., 0.]),
    });
    let preview = sim.evaluate_rendered();
    let pose = preview.actor("hero").unwrap();
    assert!((pose.sockets[0].1.x - root + 1. + t.weight).abs() < 1e-5);
    assert!((pose.ik[0].1.end_pos.x - root + 2. + t.weight).abs() < 1e-5);
    assert_eq!(pose.clock_ms, 120.);
    sim.seek_actor_time_ms("hero", "reach", 500).unwrap();
    let settled = sim.evaluate_rendered();
    let pose = settled.actor("hero").unwrap();
    assert!(pose.transition.is_none());
    assert_eq!(pose.sockets[0].1.x, 7.);
}

#[test]
fn paused_preview_updates_only_one_actor_and_its_child_draw() {
    let mut world = directional_bundle();
    let mut other = world.actors[0].clone();
    other.id = "other".into();
    world.actors.push(other);
    let rig = &mut world.rigs[0];
    let mut child = rig.bones[0].clone();
    child.id = "child".into();
    child.parent_index = Some(0);
    child.rest_offset = Vec3::X.to_array();
    child.visual = BoneVisual::Empty;
    rig.bones.push(child);
    rig.bones[0].rest_rotation_quat = Quat::from_rotation_z(FRAC_PI_2).to_array();
    world.surfels.push(panel());
    world.surfel_bindings.push(SurfelRigBinding {
        rig_id: rig.id.clone(),
        surfel_id: "panel".into(),
        root_bone_id: Some("child".into()),
        inverse_bind_matrices: vec![],
    });
    let original = world.encode_vxc().unwrap();
    let mut sim = VoxletSimulation::new(world);
    sim.apply_packet(HostPacket::SetPaused { paused: true });
    let before = sim.step(0.);
    let set = |quat| HostPacket::SetBonePreview {
        actor_id: "hero".into(),
        bone_id: "root".into(),
        rotation_quat: quat,
    };
    for (rotation, offset) in [([0., 0., 0., 2.], Vec3::X), ([0., 0., 1., 0.], -Vec3::X)] {
        sim.apply_packet(set(Some(rotation)));
        let preview = sim.step_observed(10.);
        let pose = preview.actor("hero").unwrap();
        assert_eq!(pose.clock_ms, 0.);
        assert!(pose.bones[1].w_axis.truncate().abs_diff_eq(offset, 1e-5));
        let matrices = &preview.frame.surfel_skin_matrices;
        assert_eq!(matrices[0], mat4_to_affine3x4(pose.bones[1]));
        assert_eq!(matrices[1], before.surfel_skin_matrices[1]);
        assert_eq!(sim.step(0.).surfel_skin_matrices, *matrices);
        assert_eq!(sim.bundle.encode_vxc().unwrap(), original);
    }
    sim.apply_packet(set(None));
    assert_eq!(
        sim.step(0.).surfel_skin_matrices,
        before.surfel_skin_matrices
    );
}

#[test]
fn bad_previews_do_not_mutate_a_valid_preview_and_replay_clears_it() {
    let mut world = directional_bundle();
    world.rigs[0].clips = make_rig_with_clips(&["idle", "move"], false).clips;
    let mut sim = VoxletSimulation::new(world);
    let packet =
        r#"{"cmd":"setBonePreview","actor_id":"hero","bone_id":"root","rotation_quat":[0,0,1,0]}"#;
    let bone = |sim: &mut VoxletSimulation| sim.step_observed(0.).actor("hero").unwrap().bones[0];
    let rest = bone(&mut sim);
    sim.receive_packet_json(packet).unwrap();
    let preview = bone(&mut sim);
    assert_ne!(preview, rest);
    for bad in [
        packet.replace("hero", "*"),
        packet.replace("hero", "absent"),
        packet.replace("root", "absent"),
        packet.replace("[0,0,1,0]", "[0,0,0,0]"),
        packet.replace(r#","rotation_quat":[0,0,1,0]"#, ""),
    ] {
        assert!(sim.receive_packet_json(&bad).is_err());
    }
    sim.apply_packet(HostPacket::SetBonePreview {
        actor_id: "hero".into(),
        bone_id: "root".into(),
        rotation_quat: Some([f32::NAN; 4]),
    });
    assert_eq!(bone(&mut sim), preview);
    sim.receive_packet_json(&packet.replace("[0,0,1,0]", "null"))
        .unwrap();
    assert_eq!(bone(&mut sim), rest);
    for command in [
        HostPacket::PlayActorClip {
            actor_id: "hero".into(),
            clip_id: "move".into(),
        },
        HostPacket::SeekActorClip {
            actor_id: "*".into(),
            clip_id: "idle".into(),
            progress: 0.,
            frame_index: None,
        },
        HostPacket::SeekTimeMs { time_ms: 0 },
    ] {
        sim.receive_packet_json(packet).unwrap();
        sim.apply_packet(command);
        assert_eq!(bone(&mut sim), rest);
    }
}

#[test]
fn preview_survives_a_paused_director_reaction() {
    use voxlet_format::{DirectorAction, DirectorCueSpec, DirectorTrigger};
    let mut world = directional_bundle();
    world.rigs[0].clips = make_rig_with_clips(&["idle", "move"], false).clips;
    world.director_cues.push(DirectorCueSpec {
        id: "reaction".into(),
        name: "Reaction".into(),
        trigger: DirectorTrigger::TimeWindow {
            cycle_ms: 1000,
            start_ms: 0,
            peak_start_ms: 10,
            peak_end_ms: 500,
            end_ms: 800,
        },
        actions: vec![DirectorAction::CrowdReaction {
            role_tag_match: world.actors[0].role_tag.clone(),
            reaction_clip_id: "move".into(),
            look_at_actor_id: None,
        }],
    });
    let mut sim = VoxletSimulation::new(world);
    sim.step(100.);
    sim.apply_packet(HostPacket::SetPaused { paused: true });
    let before = sim.step_observed(0.);
    assert_eq!(
        before.actor("hero").unwrap().resolved.as_deref(),
        Some("move")
    );
    let status = sim.actor_playback_at("hero", Some(&before)).unwrap();
    assert_eq!(status.requested_clip_id, "idle");
    assert_eq!(status.resolved_clip_id.as_deref(), Some("move"));
    sim.apply_packet(HostPacket::SetBonePreview {
        actor_id: "hero".into(),
        bone_id: "root".into(),
        rotation_quat: Some([0., 0., 1., 0.]),
    });
    let after = sim.step_observed(0.);
    assert_ne!(
        before.actor("hero").unwrap().bones[0],
        after.actor("hero").unwrap().bones[0]
    );
}

#[test]
fn body_and_socket_wind_follow_the_instance_across_compaction_and_view_replay() {
    use voxlet_format::{RigSocketSpec, SocketPartOption};

    let mut world = directional_bundle();
    world.cards[0].facing = CardFacing::HangingBanner;
    let rig = &mut world.rigs[0];
    rig.sockets.push(RigSocketSpec {
        id: "mount".into(),
        label: "Mount".into(),
        bone_id: "root".into(),
        category: String::new(),
        local_offset: [1., 0., 0.],
        local_rotation_quat: Quat::IDENTITY.to_array(),
        local_scale: [1.; 3],
        default_part_id: Some("banner".into()),
        allowed_parts: vec![SocketPartOption {
            id: "banner".into(),
            label: "Banner".into(),
            visual: rig.bones[0].visual.clone(),
        }],
        hides_bones: Vec::new(),
    });
    let mut sim = VoxletSimulation::new(world);
    for id in ["earlier", "survivor"] {
        sim.try_apply_packet(HostPacket::SpawnActor {
            actor_id: id.into(),
            template_id: "hero".into(),
            position: [0.; 3],
            yaw: 0.,
        })
        .unwrap();
    }
    let phases = |frame: &crate::SimFrameSnapshot, pose: &crate::observation::ActorPose| {
        let cards = &frame.card_instances[pose.cards.clone()];
        assert_eq!(cards.len(), 2);
        [cards[0].wind_phase, cards[1].wind_phase]
    };
    let before = sim.peek_world();
    let expected = phases(&before.frame, before.actor("survivor").unwrap());
    assert_ne!(
        expected,
        phases(&before.frame, before.actor("earlier").unwrap())
    );

    sim.try_apply_packet(HostPacket::DespawnActor {
        actor_id: "earlier".into(),
    })
    .unwrap();
    let frozen = sim.peek_world();
    let survivor = frozen.actor("survivor").unwrap();
    assert_eq!(survivor.actor_index, 1);
    assert_eq!(phases(&frozen.frame, survivor), expected);

    // The same roster freshly loaded assigns a different seed to slot 1.
    // Re-evaluating the frozen directional drawing must use its original seed.
    let fresh = VoxletSimulation::new(sim.bundle.clone());
    let view = fresh.evaluate_view(
        &frozen,
        &crate::ViewSpec {
            view_id: "side".into(),
            camera: crate::CameraState {
                yaw_rad: FRAC_PI_2,
                ..sim.camera
            },
            camera_version: 1,
            parallax_strength: 0.,
            lod_bias: 1.,
        },
    );
    assert_eq!(phases(&view.frame, &view.actors[1]), expected);
}

#[test]
fn observed_pose_is_the_selected_direction_and_own_draw_range() {
    let mut world = directional_bundle();
    let mut rig = make_rig_with_clips(
        &["idle", "idle_front", "idle_right", "idle_back", "idle_left"],
        false,
    );
    rig.bones[0].visual = world.rigs[0].bones[0].visual.clone();
    world.rigs[0] = rig;
    let mut other = world.actors[0].clone();
    other.id = "other".into();
    world.actors.push(other);
    let mut replay = VoxletSimulation::new(world);
    assert!(replay.start_observation("*", "idle").is_err());
    assert!(replay.start_observation("hero", "missing").is_err());
    replay.start_observation("hero", "idle").unwrap();
    let front = replay.step_observed(0.0);
    let pose = front.actor("hero").unwrap();
    assert_eq!(pose.resolved.as_deref(), Some("idle_front"));
    assert_eq!(pose.cards, 0..1);
    assert_eq!(front.actor("other").unwrap().cards, 1..2);
    assert_eq!(pose.bones.len(), 1);
    replay.camera.yaw_rad = PI;
    let back = replay.step_observed(10.0);
    assert_eq!(
        back.actor("hero").unwrap().resolved.as_deref(),
        Some("idle_back")
    );
    assert_eq!(back.frame.time_ms, 10);
}

#[test]
fn compiled_tracks_keep_step_hold_boundaries_and_missing_tracks() {
    let mut rig = make_rig_with_clips(&["idle", "move"], true);
    let mut extra = rig.bones[0].clone();
    extra.id = "extra".into();
    rig.bones.push(extra);
    let clip = &mut rig.clips[1];
    clip.tracks.insert(
        0,
        BoneTrack {
            bone_id: "unused".into(),
            keyframes: Vec::new(),
        },
    );
    let keys = &mut clip.tracks[1].keyframes;
    keys[1].easing = EasingKind::StepHold;
    keys[1].translation = [2.0; 3];
    keys.push(BoneKeyframe {
        t: 1.0,
        frame_index: 2,
        easing: EasingKind::Linear,
        ..Default::default()
    });
    clip.mode = LoopMode::PingPong;
    clip.art_tick_hz = 4;
    let compiled = CompiledRig::new(&rig, &[]);
    assert_eq!(compiled.tracks, [vec![Some(0), None], vec![Some(1), None]]);
    let clip = &rig.clips[1];
    assert_eq!(sample_bone_track(clip, "root", 500.0).translation, [0.0; 3]);
    assert_eq!(sample_bone_frame_blend(clip, "root", 500.0), (0, 1, 1.0));
    assert_eq!(sample_bone_frame_blend(clip, "root", 1250.0), (1, 2, 0.5));
    assert_eq!(sample_bone_track(clip, "root", 799.0).translation, [1.0; 3]);
    assert_eq!(sample_bone_frame_blend(clip, "extra", 500.0), (0, 0, 0.0));
}

#[test]
fn affine_bounds_match_all_eight_corners_with_shear_and_reflection() {
    let min = Vec3::new(-5.0, 1.0, -2.0);
    let max = Vec3::new(2.0, 8.0, 3.0);
    let m = Mat4::from_scale_rotation_translation(
        Vec3::new(3.0, -2.0, 0.25),
        Quat::from_rotation_z(0.82),
        Vec3::new(4.0, 7.0, -3.0),
    ) * Mat4::from_rotation_y(-0.61);
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = -lo;
    for x in [min.x, max.x] {
        for y in [min.y, max.y] {
            for z in [min.z, max.z] {
                let pt = m.transform_point3(Vec3::new(x, y, z));
                lo = lo.min(pt);
                hi = hi.max(pt);
            }
        }
    }
    let (actual_lo, actual_hi) = transform_aabb(m, min, max);
    assert!(actual_lo.abs_diff_eq(lo, 1e-5));
    assert!(actual_hi.abs_diff_eq(hi, 1e-5));
}

#[test]
fn crowd_culling_preserves_patrol_cues_clocks_overlays_and_reentry() {
    use voxlet_format::{DirectorAction, DirectorCueSpec, DirectorTrigger, NavSpline};
    let mut bundle = directional_bundle();
    let mut far = bundle.actors[0].clone();
    far.id = "far".into();
    far.initial_position[0] = 2000.0;
    bundle.actors.push(far.clone());
    assert_eq!(
        VoxletSimulation::new(bundle.clone())
            .evaluate_snapshot()
            .card_instances
            .len(),
        2
    );
    far.id = "patrol".into();
    far.behavior = ActorBehavior::SplinePatrol {
        spline_id: "path".into(),
        speed_vps: 12.0,
        initial_progress_u: 0.0,
        lateral_offset: 0.0,
        walk_clip_id: "idle".into(),
        stops: vec![],
    };
    bundle.splines.push(NavSpline {
        id: "path".into(),
        waypoints: vec![[1000.0, 0.0, 0.0], [1100.0, 0.0, 0.0]],
        closed_loop: false,
        surface_mode: SurfaceMode::Free3D,
    });
    bundle.actors.push(far);
    bundle.director_cues.push(DirectorCueSpec {
        id: "turn".into(),
        name: "turn".into(),
        trigger: DirectorTrigger::ActorXWindow {
            actor_id: "patrol".into(),
            x_enter: 1001.0,
            x_peak_start: 1002.0,
            x_peak_end: 1070.0,
            x_exit: 1090.0,
        },
        actions: vec![DirectorAction::BoneRotationOverride {
            actor_id: "patrol".into(),
            bone_id: "root".into(),
            target_euler_zyx: [0.75, 0.0, 0.0],
        }],
    });
    let mut sim = VoxletSimulation::new(bundle);
    let start = sim.actor_playback("patrol").unwrap().clip_clock_ms;
    assert_eq!(sim.evaluate_snapshot().card_instances.len(), 1);
    let snap = sim.step(500.0);
    assert_eq!(snap.card_instances.len(), 1);
    assert_eq!(snap.active_cues, ["turn"]);
    assert_ne!(sim.actor_playback("patrol").unwrap().clip_clock_ms, start);
    sim.apply_packet(HostPacket::SetSpeechBubble {
        actor_id: "far".into(),
        text: "hi".into(),
        emoji: None,
        duration_ms: 1000,
    });
    sim.apply_packet(HostPacket::SetEmotion {
        actor_id: "patrol".into(),
        emotion: "spark".into(),
        intensity: 1.0,
    });
    let annotated = sim.step(50.0);
    assert_eq!(annotated.card_instances.len(), 3);
    assert_eq!(annotated.speech_bubbles.len(), 1);
    assert_eq!(annotated.emotion_bursts.len(), 1);
    let expired = sim.step(1600.0);
    assert_eq!(expired.card_instances.len(), 1);
    assert!(expired.speech_bubbles.is_empty() && expired.emotion_bursts.is_empty());
    sim.apply_packet(HostPacket::SetShatter { amount: 0.5 });
    assert_eq!(sim.evaluate_snapshot().card_instances.len(), 3);
    sim.apply_packet(HostPacket::SetShatter { amount: 0.0 });
    sim.camera.target.x = 1025.0;
    let reentered = sim.evaluate_snapshot();
    assert_eq!(reentered.card_instances.len(), 1);
    let card = &reentered.card_instances[0];
    assert!((card.anchor_world.x - 1025.8).abs() < 0.01);
    assert!((card.yaw - 0.75).abs() < 0.001);
}

#[test]
fn actor_reach_includes_animated_parent_scale_and_overridden_bricks() {
    use voxlet_format::{BoneVisualOverride, VoxelBrickFrame};
    let mut bundle = directional_bundle();
    let rig = &mut bundle.rigs[0];
    let mut child = rig.bones[0].clone();
    child.id = "child".into();
    child.parent_index = Some(0);
    child.rest_offset[0] = -250.0;
    rig.bones[0].visual = BoneVisual::Empty;
    rig.bones[0].rest_scale = [2.0; 3];
    rig.clips[0].tracks[0].keyframes[0].translation[0] = -500.0;
    rig.bones.push(child);
    bundle.bricks.push(VoxelBrickAsset {
        id: "extension".into(),
        dims: [600, 1, 1],
        pivot: [1.0, 0.5, 0.5],
        frames: vec![VoxelBrickFrame {
            name: "one".into(),
            voxels: vec![1; 600],
            sparse_surface: None,
        }],
    });
    let mut actor = bundle.actors[0].clone();
    actor.initial_position[0] = 2000.0;
    actor.scale = 2.0;
    actor.id = "shifted".into();
    bundle.actors.push(actor.clone());
    actor.initial_position[0] = 3000.0;
    actor.id = "extended".into();
    actor.visual_overrides.push(BoneVisualOverride {
        bone_id: "root".into(),
        brick_id: "extension".into(),
    });
    bundle.actors.push(actor);
    let snap = VoxletSimulation::new(bundle).evaluate_snapshot();
    assert!(snap
        .card_instances
        .iter()
        .any(|ci| ci.anchor_world.x.abs() < 0.001));
    assert_eq!(snap.brick_instances.len(), 1);
}

#[test]
fn palette_is_per_actor_preserved_by_view_replay_and_validated_before_writes() {
    let mut bundle = directional_bundle();
    let mut prop = bundle.rigs[0].bones[0].clone();
    prop.id = "prop".into();
    prop.visual = BoneVisual::Brick {
        brick_id: "badge".into(),
        default_frame: 0,
    };
    bundle.rigs[0].bones.push(prop);
    bundle.bricks.push(VoxelBrickAsset {
        id: "badge".into(),
        dims: [2, 1, 1],
        pivot: [0.5; 3],
        frames: vec![voxlet_format::VoxelBrickFrame {
            name: "one".into(),
            voxels: vec![1, 2],
            sparse_surface: None,
        }],
    });
    for (index, slot) in (1..=4).zip(&mut bundle.palette.slots[1..=4]) {
        slot.albedo_rgba = [index, 0, 0, 255];
    }
    bundle.actors[0].palette_remap = vec![(1, 3)];
    let mut second = bundle.actors[0].clone();
    second.id = "friend".into();
    bundle.actors.push(second);
    let mut sim = VoxletSimulation::new(bundle);
    let apply = |actor: &str, remap| HostPacket::SetActorPalette {
        actor_id: actor.into(),
        remap,
    };
    let before = sim.actor_palette("hero").unwrap();
    assert_eq!(before.slots.iter().filter(|s| s.used).count(), 2);
    assert_eq!(before.defaults, [(1, 3)]);
    sim.try_apply_packet(apply("hero", vec![(1, 4), (2, 3)]))
        .unwrap();
    let sample = sim.step_observed(0.);
    assert_eq!(sample.frame.brick_instances[0].remap_pair0, [1, 4, 2, 3]);
    assert_eq!(sample.frame.brick_instances[1].remap_pair0, [1, 3, 0, 0]);
    assert_eq!(sim.bundle.actors[0].palette_remap, [(1, 3)]);
    for bad in [
        vec![(0, 2)],
        vec![(3, 1)],
        vec![(1, 0)],
        vec![(1, 5)],
        vec![(1, 2), (1, 3)],
        vec![(1, 2); 5],
    ] {
        assert!(sim.try_apply_packet(apply("*", bad)).is_err());
    }
    assert!(sim.try_apply_packet(apply("missing", vec![])).is_err());
    assert_eq!(
        sim.actor_palette("hero").unwrap().overrides,
        [(1, 4), (2, 3)]
    );
    assert!(sim.actor_palette("friend").unwrap().overrides.is_empty());
    sim.reconcile_members(sim.bundle.clone());
    assert_eq!(
        sim.actor_palette("hero").unwrap().overrides,
        [(1, 4), (2, 3)]
    );
    let receipts = sim
        .try_apply_packet_with_receipt(apply("*", vec![]))
        .unwrap();
    assert_eq!(receipts.len(), 2);
    assert_eq!(receipts[0].actor_id.as_deref(), Some("hero"));
    assert_eq!(receipts[0].effect, crate::PacketEffect::Changed);
    assert_eq!(receipts[1].actor_id.as_deref(), Some("friend"));
    assert_eq!(receipts[1].effect, crate::PacketEffect::Unchanged);
    assert_eq!(
        sim.evaluate_snapshot().brick_instances[0].remap_pair0,
        [1, 3, 0, 0]
    );
    let view = sim.evaluate_view(
        &sample,
        &crate::ViewSpec {
            view_id: "side".into(),
            camera_version: 1,
            camera: crate::CameraState {
                yaw_rad: -FRAC_PI_2,
                ..sample.frame.camera
            },
            parallax_strength: 0.,
            lod_bias: 1.,
        },
    );
    assert_eq!(view.frame.brick_instances[0].remap_pair0, [1, 4, 2, 3]);
    assert_eq!(view.frame.brick_instances[1].remap_pair0, [1, 3, 0, 0]);
    let mut card = VoxletSimulation::new(directional_bundle());
    assert!(card.actor_palette("hero").is_none());
    assert!(card.try_apply_packet(apply("hero", vec![(1, 2)])).is_err());
}

#[test]
fn orbiting_camera_switches_dir4_card_frame_index() {
    let mut sim = VoxletSimulation::new(directional_bundle());
    let base = sim.step_observed(0.);
    for (angle, frame) in [(0., 0), (-FRAC_PI_2, 1), (PI, 2), (FRAC_PI_2, 3), (0., 0)] {
        let view = sim.evaluate_view(
            &base,
            &crate::ViewSpec {
                view_id: "angle".into(),
                camera_version: frame.into(),
                camera: crate::CameraState {
                    yaw_rad: angle,
                    ..base.frame.camera
                },
                parallax_strength: 0.,
                lod_bias: 1.,
            },
        );
        assert_eq!(view.frame.card_instances[0].frame_index, frame);
    }
    assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 0);

    // Orbit camera by -90 deg -> rel_yaw = actor(0) - cam(-PI/2) = +PI/2 -> sector 1
    sim.apply_packet(HostPacket::OrbitCamera {
        dyaw: -FRAC_PI_2,
        dpitch: 0.0,
    });
    assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 1);

    // Orbit another -90 deg -> rel_yaw = PI -> sector 2
    sim.apply_packet(HostPacket::OrbitCamera {
        dyaw: -FRAC_PI_2,
        dpitch: 0.0,
    });
    assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 2);

    // Orbit another -90 deg -> rel_yaw = -PI/2 -> sector 3
    sim.apply_packet(HostPacket::OrbitCamera {
        dyaw: -FRAC_PI_2,
        dpitch: 0.0,
    });
    assert_eq!(sim.evaluate_snapshot().card_instances[0].frame_index, 3);
}

#[test]
fn set_socket_part_attaches_and_detaches_rigid_voxel_brick_on_animated_bone() {
    use voxlet_format::{RigSocketSpec, SocketPartOption, VoxelBrickFrame};

    let body_brick = VoxelBrickAsset {
        id: "body_brick".into(),
        dims: [4, 4, 6],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "idle".into(),
            voxels: vec![1u8; 4 * 4 * 6],
            sparse_surface: None,
        }],
    };
    let crown_brick = VoxelBrickAsset {
        id: "crown_brick".into(),
        dims: [2, 2, 2],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "default".into(),
            voxels: vec![2u8; 8],
            sparse_surface: None,
        }],
    };
    let badge_card = make_card("badge_card", 1);

    let rot_90_z = Quat::from_rotation_z(FRAC_PI_2).to_array();
    let rig = RigTemplate {
        id: "modular_rig".into(),
        bones: vec![
            RigBoneSpec {
                id: "root".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::Brick {
                    brick_id: "body_brick".into(),
                    default_frame: 0,
                },
            },
            RigBoneSpec {
                id: "head".into(),
                parent_index: Some(0),
                rest_offset: [0.0, 0.0, 6.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::Empty,
            },
        ],
        clips: vec![MotionClip3D {
            id: "turn_head".into(),
            duration_ms: 1000,
            mode: LoopMode::Hold,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "head".into(),
                keyframes: vec![
                    BoneKeyframe {
                        t: 0.0,
                        translation: [0.0, 0.0, 0.0],
                        rotation_quat: [0.0, 0.0, 0.0, 1.0],
                        easing: EasingKind::Linear,
                        ..Default::default()
                    },
                    BoneKeyframe {
                        t: 1.0,
                        translation: [0.0, 0.0, 4.0],
                        rotation_quat: rot_90_z,
                        easing: EasingKind::Linear,
                        ..Default::default()
                    },
                ],
            }],
        }],
        walk_reference_speed: 12.0,
        sockets: vec![RigSocketSpec {
            id: "head_top".into(),
            label: "Headgear".into(),
            bone_id: "head".into(),
            category: "hat".into(),
            local_offset: [1.0, 0.0, 2.0],
            local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            local_scale: [0.5, 0.5, 0.5],
            default_part_id: None,
            hides_bones: vec![],
            allowed_parts: vec![
                SocketPartOption {
                    id: "crown".into(),
                    label: "Golden Crown".into(),
                    visual: BoneVisual::Brick {
                        brick_id: "crown_brick".into(),
                        default_frame: 0,
                    },
                },
                SocketPartOption {
                    id: "badge".into(),
                    label: "Star Badge".into(),
                    visual: BoneVisual::PixelCard {
                        card_id: "badge_card".into(),
                        size_voxels: [4.0, 4.0],
                    },
                },
            ],
        }],
        extensions: None,
    };

    let bundle = VoxletWorldBundle {
        meta: BundleMetadata {
            id: "socket_test".into(),
            title: "Socket Test".into(),
            author: "test".into(),
            description: String::new(),
        },
        palette: MaterialPalette::default(),
        environment: EnvironmentSpec::default(),
        chunks: Vec::new(),
        bricks: vec![body_brick, crown_brick],
        cards: vec![badge_card],
        placed_cards: Vec::new(),
        rigs: vec![rig],
        splines: Vec::new(),
        actors: vec![SceneActorSpec {
            id: "hero".into(),
            role_tag: "agent".into(),
            rig_id: "modular_rig".into(),
            initial_position: [10.0, 20.0, 0.0],
            initial_yaw: 0.0,
            scale: 2.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 7,
            palette_remap: vec![(1, 5), (2, 9)],
            visual_overrides: Vec::new(),
            behavior: ActorBehavior::Stationary {
                clip_id: "turn_head".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: Vec::new(),
        camera_presets: vec![CameraPreset::default()],
        scroll_tour: Vec::new(),
        surfels: Vec::new(),
        surfel_bindings: Vec::new(),
    };

    let mut sim = VoxletSimulation::new(bundle);
    // Disable ambient breathing/sway for exact deterministic transform assertions.
    sim.secondary_motion_enabled = false;

    let initial_sockets = sim.actor_sockets("hero");
    assert_eq!(initial_sockets.len(), 1);
    assert_eq!(initial_sockets[0].id, "head_top");
    assert_eq!(initial_sockets[0].bone_id, "head");
    assert_eq!(initial_sockets[0].active_part_id, None);
    assert_eq!(initial_sockets[0].options.len(), 2);

    // Initially detached -> only body_brick is emitted.
    let snap0 = sim.evaluate_snapshot();
    assert_eq!(snap0.brick_instances.len(), 1);
    assert_eq!(snap0.card_instances.len(), 0);

    // Attach crown brick via HostPacket::SetSocketPart.
    sim.apply_packet(HostPacket::SetSocketPart {
        actor_id: "hero".into(),
        socket_id: "head_top".into(),
        part_id: Some("crown".into()),
    });
    assert_eq!(
        sim.actor_sockets("hero")[0].active_part_id.as_deref(),
        Some("crown")
    );

    let snap_t0 = sim.evaluate_snapshot();
    assert_eq!(snap_t0.brick_instances.len(), 2);
    let crown_t0 = snap_t0.brick_instances[1];
    assert_eq!(crown_t0.brick_index, 1);
    assert_eq!(crown_t0.outline_group, 7);
    assert_eq!(crown_t0.twist_yaw, 0.0);
    assert_eq!(crown_t0.bend, 0.0);
    assert_eq!(crown_t0.remap_pair0, [1, 5, 2, 9]);
    // At t=0: head_pos = (10,20,0) + (0,0,6)*2 = (10,20,12); offset (1,0,2)*2 = (2,0,4) -> (12,20,16)
    let (scale0, _, pos0) = crown_t0.world_from_local.to_scale_rotation_translation();
    assert!(
        pos0.distance(Vec3::new(12.0, 20.0, 16.0)) < 1e-3,
        "pos0={pos0:?}"
    );
    assert!(scale0.distance(Vec3::ONE) < 1e-3, "scale0={scale0:?}");

    // Advance to end of clip (1000ms): head translated +4Z (world +8Z -> Z=20) & rotated +90° Z.
    // Local offset (1,0,2)*2 = (2,0,4) rotated +90° Z -> (0,2,4) => world pos (10,22,24).
    let snap_t1 = sim.step(1000.0);
    assert_eq!(snap_t1.brick_instances.len(), 2);
    let crown_t1 = snap_t1.brick_instances[1];
    let (_, rot1, pos1) = crown_t1.world_from_local.to_scale_rotation_translation();
    assert!(
        pos1.distance(Vec3::new(10.0, 22.0, 24.0)) < 1e-3,
        "pos1={pos1:?}"
    );
    let expected_rot = Quat::from_rotation_z(FRAC_PI_2);
    assert!(rot1.angle_between(expected_rot) < 1e-3, "rot1={rot1:?}");

    // Swap socket to PixelCard part ("badge") and verify rigid card emission with zero FFD.
    sim.apply_packet(HostPacket::SetSocketPart {
        actor_id: "hero".into(),
        socket_id: "head_top".into(),
        part_id: Some("badge".into()),
    });
    let snap_card = sim.evaluate_snapshot();
    assert_eq!(snap_card.brick_instances.len(), 1);
    assert_eq!(snap_card.card_instances.len(), 1);
    let badge = snap_card.card_instances[0];
    assert!(badge.anchor_world.distance(Vec3::new(10.0, 22.0, 24.0)) < 1e-3);
    assert_eq!(badge.outline_group, 7);
    assert_eq!(badge.ffd_bend, 0.0);
    assert_eq!(badge.ffd_squash, 0.0);
    assert_eq!(badge.ffd_hair_wave, 0.0);
    assert_eq!(badge.ffd_blink, 0.0);

    // Detach using wildcard actor_id = "*" and part_id = None.
    sim.apply_packet(HostPacket::SetSocketPart {
        actor_id: "*".into(),
        socket_id: "head_top".into(),
        part_id: None,
    });
    assert_eq!(sim.actor_sockets("hero")[0].active_part_id, None);
    let snap_detached = sim.evaluate_snapshot();
    assert_eq!(snap_detached.brick_instances.len(), 1);
    assert_eq!(snap_detached.card_instances.len(), 0);
}

#[test]
fn sample_bone_frame_blend_respects_step_hold_without_ghosting() {
    use voxlet_format::BoneTrack;

    let mk_clip = |easing: EasingKind| MotionClip3D {
        id: "wave".into(),
        duration_ms: 1000,
        mode: LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![BoneTrack {
            bone_id: "sprite_body".into(),
            keyframes: vec![
                BoneKeyframe {
                    t: 0.0,
                    frame_index: 4,
                    easing,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 0.5,
                    frame_index: 5,
                    easing,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 1.0,
                    frame_index: 4,
                    easing,
                    ..BoneKeyframe::default()
                },
            ],
        }],
    };

    let step_clip = mk_clip(EasingKind::StepHold);
    assert_eq!(
        sample_bone_frame_blend(&step_clip, "sprite_body", 250.0),
        (4, 4, 0.0),
        "StepHold must hold frame 4 sharply with zero cross-fade weight mid-span"
    );
    assert_eq!(
        sample_bone_frame_blend(&step_clip, "sprite_body", 750.0),
        (5, 5, 0.0),
        "StepHold must hold frame 5 sharply with zero cross-fade weight mid-span"
    );

    let linear_clip = mk_clip(EasingKind::Linear);
    let (prev_f, next_f, blend) = sample_bone_frame_blend(&linear_clip, "sprite_body", 250.0);
    assert_eq!((prev_f, next_f), (4, 5));
    assert!(
        (blend - 0.5).abs() < 1e-4,
        "Linear easing should preserve sub-frame blend"
    );
}
