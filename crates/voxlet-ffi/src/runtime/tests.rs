use super::*;
use voxlet_format::{
    ActorBehavior, BoneKeyframe, BoneTrack, BundleMetadata, CameraPreset, CardFacing,
    EnvironmentSpec, LoopMode, MaterialPalette, MotionClip3D, RigBoneSpec, SurfaceMode,
};

fn solid_rgba_frame(width: usize, height: usize, rgba: [u8; 4]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(width * height * 4);
    for _ in 0..(width * height) {
        buf.extend_from_slice(&rgba);
    }
    buf
}

fn build_two_actor_bundle() -> VoxletWorldBundle {
    let red_frame0 = solid_rgba_frame(2, 2, [255, 0, 0, 255]);
    let mut red_frame1 = red_frame0.clone();
    red_frame1[0..4].copy_from_slice(&[0, 0, 255, 255]); // 1 pixel changed

    let green_frame0 = solid_rgba_frame(4, 3, [0, 255, 0, 255]);
    let mut green_frame1 = green_frame0.clone();
    for p in 0..4 {
        green_frame1[p * 4..(p + 1) * 4].copy_from_slice(&[255, 255, 0, 255]); // 4 pixels changed
    }
    let green_frame2 = solid_rgba_frame(4, 3, [0, 0, 0, 0]); // all 12 pixels cleared

    let card_a = PixelCardAsset {
        id: "card_a".into(),
        width: 2,
        height: 2,
        pivot_uv: [0.5, 0.0],
        facing: CardFacing::CameraBillboardYaw,
        frames: vec![],
        rgba_frames: vec![red_frame0, red_frame1],
        card_palette: vec![],
        indexed_delta_frames: vec![],
    };
    let card_b = PixelCardAsset {
        id: "card_b".into(),
        width: 4,
        height: 3,
        pivot_uv: [0.5, 0.0],
        facing: CardFacing::CameraBillboardYaw,
        frames: vec![],
        rgba_frames: vec![green_frame0, green_frame1, green_frame2],
        card_palette: vec![],
        indexed_delta_frames: vec![],
    };

    let rig_a = RigTemplate {
        id: "rig_a".into(),
        bones: vec![RigBoneSpec {
            id: "body_a".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::PixelCard {
                card_id: "card_a".into(),
                size_voxels: [10.0, 10.0],
            },
        }],
        clips: vec![MotionClip3D {
            id: "idle_a".into(),
            duration_ms: 800,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "body_a".into(),
                keyframes: vec![
                    BoneKeyframe {
                        t: 0.0,
                        frame_index: 0,
                        ..Default::default()
                    },
                    BoneKeyframe {
                        t: 0.5,
                        frame_index: 1,
                        ..Default::default()
                    },
                ],
            }],
        }],
        walk_reference_speed: 10.0,
        sockets: vec![],
    };

    let rig_b = RigTemplate {
        id: "rig_b".into(),
        bones: vec![RigBoneSpec {
            id: "body_b".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::PixelCard {
                card_id: "card_b".into(),
                size_voxels: [16.0, 12.0],
            },
        }],
        clips: vec![
            MotionClip3D {
                id: "dance_b".into(),
                duration_ms: 1200,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "body_b".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            frame_index: 0,
                            ..Default::default()
                        },
                        BoneKeyframe {
                            t: 0.33,
                            frame_index: 1,
                            ..Default::default()
                        },
                        BoneKeyframe {
                            t: 0.66,
                            frame_index: 2,
                            ..Default::default()
                        },
                    ],
                }],
            },
            MotionClip3D {
                id: "wave_b".into(),
                duration_ms: 600,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "body_b".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            frame_index: 1,
                            ..Default::default()
                        },
                        BoneKeyframe {
                            t: 0.5,
                            frame_index: 2,
                            ..Default::default()
                        },
                    ],
                }],
            },
        ],
        walk_reference_speed: 10.0,
        sockets: vec![],
    };

    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "two-actor-test".into(),
            title: "Two Actor Inspection Test".into(),
            author: "Voxlet".into(),
            description: "Synthetic multi-actor test bundle".into(),
        },
        palette: MaterialPalette::default(),
        environment: EnvironmentSpec::default(),
        chunks: vec![],
        bricks: vec![],
        cards: vec![card_a, card_b],
        placed_cards: vec![],
        rigs: vec![rig_a, rig_b],
        surfels: vec![],
        surfel_bindings: vec![],
        splines: vec![],
        actors: vec![
            SceneActorSpec {
                id: "actor_a".into(),
                role_tag: "lead".into(),
                rig_id: "rig_a".into(),
                initial_position: [-12.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Ground,
                outline_group: 1,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: ActorBehavior::Stationary {
                    clip_id: "idle_a".into(),
                    phase_offset_ms: 0,
                },
            },
            SceneActorSpec {
                id: "actor_b".into(),
                role_tag: "companion".into(),
                rig_id: "rig_b".into(),
                initial_position: [12.0, 0.0, 0.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Ground,
                outline_group: 2,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: ActorBehavior::Stationary {
                    clip_id: "dance_b".into(),
                    phase_offset_ms: 0,
                },
            },
        ],
        director_cues: vec![],
        camera_presets: vec![CameraPreset {
            id: "two_shot".into(),
            name: "Two actors".into(),
            ..Default::default()
        }],
        scroll_tour: vec![],
    }
}

#[test]
fn switching_inspection_target_updates_meta_frames_particles_and_telemetry() {
    let bytes = build_two_actor_bundle()
        .encode_vxc()
        .expect("encode synthetic 2-actor bundle");
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bytes).expect("load bundle");

    // Initial inspection targets actor_a (primary actor)
    let meta_a: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta_a["actorId"], "actor_a");
    assert_eq!(
        meta_a["cameraPresets"],
        json!([{ "id": "two_shot", "label": "Two actors" }])
    );
    assert_eq!(meta_a["cardWidth"], 2);
    assert_eq!(meta_a["cardHeight"], 2);
    assert_eq!(meta_a["totalFrames"], 2);
    assert_eq!(meta_a["clips"].as_array().unwrap().len(), 1);
    assert_eq!(meta_a["clips"][0]["id"], "idle_a");
    assert_eq!(meta_a["frameDeltas"], json!([0, 1]));
    assert_eq!(meta_a["actors"].as_array().unwrap().len(), 2);
    assert_eq!(meta_a["sceneStats"]["actors"], 2);
    assert_eq!(meta_a["sceneStats"]["cards"], 2);
    assert_eq!(meta_a["sceneStats"]["totalFrames"], 5);

    let rgba_a0 = rt.frame_rgba_bytes(0);
    assert_eq!(rgba_a0.len(), 2 * 2 * 4);
    assert_eq!(&rgba_a0[0..4], &[255, 0, 0, 255]);

    let particles_a0: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
    assert_eq!(particles_a0["width"], 2);
    assert_eq!(particles_a0["height"], 2);
    assert_eq!(particles_a0["activeCount"], 4);
    assert_eq!(particles_a0["dominantColors"][0]["hex"], "#ff0000");

    let telem_a: Value = serde_json::from_str(&rt.playback_telemetry_json()).unwrap();
    assert_eq!(telem_a["actorId"], "actor_a");
    assert_eq!(telem_a["clipId"], "idle_a");

    // Switch target to actor_b
    rt.set_actor_inspection_target("actor_b");

    let meta_b: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta_b["actorId"], "actor_b");
    assert_eq!(meta_b["cameraPresets"], meta_a["cameraPresets"]);
    assert_eq!(meta_b["cardWidth"], 4);
    assert_eq!(meta_b["cardHeight"], 3);
    assert_eq!(meta_b["totalFrames"], 3);
    assert_eq!(meta_b["clips"].as_array().unwrap().len(), 2);
    assert_eq!(meta_b["clips"][0]["id"], "dance_b");
    assert_eq!(meta_b["clips"][1]["id"], "wave_b");
    assert_eq!(meta_b["frameDeltas"], json!([0, 4, 12]));
    assert_eq!(meta_b["actors"].as_array().unwrap().len(), 2);
    assert_eq!(meta_b["sceneStats"]["totalFrames"], 5);

    let rgba_b0 = rt.frame_rgba_bytes(0);
    assert_eq!(rgba_b0.len(), 4 * 3 * 4);
    assert_eq!(&rgba_b0[0..4], &[0, 255, 0, 255]);

    // Particle cache must have been invalidated when switching actors
    let particles_b0: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
    assert_eq!(particles_b0["width"], 4);
    assert_eq!(particles_b0["height"], 3);
    assert_eq!(particles_b0["activeCount"], 12);
    assert_eq!(particles_b0["dominantColors"][0]["hex"], "#00ff00");

    let particles_b1: Value = serde_json::from_str(&rt.frame_particles_json(1)).unwrap();
    assert_eq!(particles_b1["deltaFromPrev"], 4);

    let telem_b: Value = serde_json::from_str(&rt.playback_telemetry_json()).unwrap();
    assert_eq!(telem_b["actorId"], "actor_b");
    assert_eq!(telem_b["clipId"], "dance_b");

    // Resetting target back to empty restores primary actor_a cleanly
    rt.set_actor_inspection_target("");
    let meta_reset: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta_reset["actorId"], "actor_a");
    assert_eq!(meta_reset["cardWidth"], 2);
    assert_eq!(meta_reset["frameDeltas"], json!([0, 1]));
    assert_eq!(rt.frame_rgba_bytes(0).len(), 2 * 2 * 4);
}

#[test]
fn step_deterministic_advances_exact_dt_while_paused_without_overdraining_speech_bubbles() {
    let bytes = build_two_actor_bundle()
        .encode_vxc()
        .expect("encode synthetic bundle");
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bytes).expect("load bundle");

    rt.receive_packet(r#"{"cmd":"setPaused","paused":true}"#)
        .expect("pause sim");
    rt.receive_packet(
        r#"{"cmd":"setSpeechBubble","actor_id":"actor_a","text":"Hello deterministic!","emoji":"✨","duration_ms":1000}"#,
    )
    .expect("set speech bubble");

    // Frame 0 (dt_ms = 0.0): evaluates snapshot without advancing time or draining speech bubbles
    let ev0_json = rt
        .step_deterministic(0.0)
        .expect("deterministic evaluate at t=0");
    let ev0: Value = serde_json::from_str(&ev0_json).expect("valid events JSON");
    assert!(ev0.is_array());
    {
        let sim = rt.sim.as_ref().unwrap();
        assert!(sim.paused, "paused state must be preserved");
        assert_eq!(sim.time_ms, 0);
        assert_eq!(sim.active_speech_bubbles().len(), 1);
        assert_eq!(sim.active_speech_bubbles()[0].remaining_ms, 1000);
    }

    // Fixed integer steps (25ms each): exact advancement while paused, never over-draining bubbles
    let mut prev_rem = 1000u32;
    for step_idx in 1..=3u64 {
        let ev_json = rt
            .step_deterministic(25.0)
            .expect("deterministic step 25ms");
        assert_eq!(ev_json, "[]");
        let sim = rt.sim.as_ref().unwrap();
        assert!(sim.paused, "paused state must remain true after step");
        assert_eq!(sim.time_ms, step_idx * 25);
        let bubbles = sim.active_speech_bubbles();
        assert_eq!(bubbles.len(), 1);
        let drained = prev_rem - bubbles[0].remaining_ms;
        assert!(
            drained <= 25,
            "speech bubble drained by {drained}ms > dt_ms (25ms)"
        );
        assert_eq!(drained, 25);
        prev_rem = bubbles[0].remaining_ms;
    }

    // 30fps step (33.333ms): advances time while paused and drains by at most dt_ms
    let dt_30fps = 1000.0_f32 / 30.0;
    let prev_time = rt.sim.as_ref().unwrap().time_ms;
    rt.step_deterministic(dt_30fps)
        .expect("deterministic step 30fps");
    let sim = rt.sim.as_ref().unwrap();
    assert!(sim.paused);
    assert_eq!(sim.time_ms - prev_time, dt_30fps.round() as u64);
    let drained = prev_rem - sim.active_speech_bubbles()[0].remaining_ms;
    assert!(
        (drained as f32) <= dt_30fps,
        "speech bubble drained by {drained}ms > dt_ms ({dt_30fps}ms)"
    );
}

#[test]
fn indexed_inspection_preserves_clip_order_alpha_and_rgb_thresholds() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        fn require_send_sync<T: Send + Sync>() {}
        require_send_sync::<VoxletEngineRuntime>();
    }
    let mut bundle = build_two_actor_bundle();
    let card = &mut bundle.cards[0];
    card.rgba_frames.clear();
    card.card_palette = vec![
        [0; 4],
        [100, 10, 10, 128],
        [136, 10, 10, 255],
        [137, 10, 10, 255],
        [100, 10, 10, 127],
    ];
    card.indexed_delta_frames = vec![vec![0; 4]; 50];
    card.indexed_delta_frames[0] = vec![1, 1, 4, 1];
    card.indexed_delta_frames[24] = vec![1 ^ 2, 1 ^ 3, 4, 1 ^ 4];
    let expected = card.decode_all_true_color_frames_rgba();
    // Compare 0 -> 24 -> 1, then overwrite the last delta with a repeated frame.
    bundle.rigs[0].clips[0].tracks[0].keyframes = [0, 24, 1, 49, 49, 999]
        .into_iter()
        .enumerate()
        .map(|(i, frame_index)| BoneKeyframe {
            t: i as f32 / 5.0,
            frame_index,
            ..Default::default()
        })
        .collect();
    bundle.cards[1].encode_indexed_delta(255);
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
    let mut deltas = vec![0; 50];
    // RGB changes of 36 and hidden RGB changes are ignored. 37 and crossing alpha 128 count.
    deltas[24] = 2;
    deltas[1] = 2;
    assert_eq!(rt.frame_deltas, deltas);
    for i in [49, 1, 24, 0, 23, 25] {
        assert_eq!(rt.frame_rgba_bytes(i), expected[i as usize]);
    }
    assert!(rt.frame_rgba_bytes(50).is_empty());
    assert_eq!(rt.frame_particles_json(50), "null");
    let particles: Value = serde_json::from_str(&rt.frame_particles_json(24)).unwrap();
    assert_eq!(particles["deltaFromPrev"], 2);
    assert_eq!(particles["activeCount"], 2);
    rt.set_actor_inspection_target("actor_b");
    assert_eq!(rt.frame_deltas, [0, 4, 12]);
    assert_eq!(rt.frame_particles_json(24), "null");
    rt.set_actor_inspection_target("actor_a");
    assert_eq!(rt.frame_deltas, deltas);
    assert_eq!(rt.frame_rgba_bytes(24), expected[24]);

    bundle.rigs.clear();
    bundle.actors.clear();
    rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
    deltas[1] = 0;
    assert_eq!(rt.frame_deltas, deltas);
}

#[test]
fn rejected_upload_keeps_actor_selection_and_cached_frames_without_a_surface() {
    let mut rt = VoxletEngineRuntime::new(64, 1);
    let mut bundle = build_two_actor_bundle();
    bundle.cards[1].encode_indexed_delta(255);
    rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
    rt.set_actor_inspection_target("actor_b");
    let meta = rt.inspection_meta_json();
    let rgba = rt.frame_rgba_bytes(1);
    let particles = rt.frame_particles_json(1);
    bundle.meta.id = "rejected".into();
    bundle.actors.truncate(1);
    let result = rt.replace_bundle(&bundle.encode_vxc().unwrap(), |_, _| {
        Err(GpuError::PoolTooLarge {
            bytes: 8192,
            limit: 4096,
        })
    });
    assert!(result.is_err_and(|err| err.contains("8192")));
    assert_eq!(rt.inspection_meta_json(), meta);
    assert_eq!(rt.frame_rgba_bytes(1), rgba);
    assert_eq!(rt.frame_particles_json(1), particles);
}

#[test]
fn oversized_gpu_upload_retains_loaded_scene_and_inspection() {
    let mut renderer = match VoxletGpuRenderer::new_headless(1) {
        Ok(renderer) => renderer,
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping headless GPU test: no compatible wgpu adapter available");
            return;
        }
        Err(err) => panic!("headless renderer failed: {err}"),
    };
    let mut rt = VoxletEngineRuntime::new(64, 1);
    let mut bundle = build_two_actor_bundle();
    bundle.cards[1].encode_indexed_delta(255);
    // Use the same replacement path with a headless renderer in place of a window surface.
    rt.replace_bundle(&bundle.encode_vxc().unwrap(), |_, b| {
        renderer.try_upload_bundle(b)
    })
    .unwrap();
    rt.set_actor_inspection_target("actor_b");
    let meta = rt.inspection_meta_json();
    let rgba = rt.frame_rgba_bytes(1);
    let particles = rt.frame_particles_json(1);
    let sim = rt.sim.as_mut().unwrap();
    let snapshot = sim.evaluate_snapshot();
    let (before, _) = renderer
        .render_rgba8_frame(&sim.bundle, &snapshot, 128, 96)
        .unwrap();

    bundle.meta.id = "too-large".into();
    bundle.actors.truncate(1);
    // Even a short encoded frame must be padded to its declared dimensions.
    bundle.cards[0].width = u16::MAX;
    bundle.cards[0].height = u16::MAX;
    let result = rt.replace_bundle(&bundle.encode_vxc().unwrap(), |_, b| {
        renderer.try_upload_bundle(b)
    });
    assert!(result.is_err_and(|err| err.contains("exceeding the device limit")));
    assert_eq!(rt.inspection_meta_json(), meta);
    assert_eq!(rt.frame_rgba_bytes(1), rgba);
    assert_eq!(rt.frame_particles_json(1), particles);
    let scene = &rt.sim.as_ref().unwrap().bundle;
    let (after, _) = renderer
        .render_rgba8_frame(scene, &snapshot, 128, 96)
        .unwrap();
    assert_eq!(after, before);
}

#[test]
fn indexed_delta_card_inspection_and_socket_metadata_serialize_cleanly() {
    use voxlet_format::{RigSocketSpec, SocketPartOption, VoxelBrickAsset, VoxelBrickFrame};

    let frame0 = solid_rgba_frame(2, 2, [220, 40, 60, 255]);
    let mut frame1 = frame0.clone();
    frame1[0..4].copy_from_slice(&[20, 180, 240, 255]); // 1 pixel changed
    frame1[4..8].copy_from_slice(&[0, 0, 0, 0]); // 1 pixel cleared

    let mut indexed_card = PixelCardAsset {
        id: "indexed_hero".into(),
        width: 2,
        height: 2,
        pivot_uv: [0.5, 0.0],
        facing: CardFacing::CameraBillboardYaw,
        frames: vec![],
        rgba_frames: vec![frame0.clone(), frame1.clone()],
        card_palette: vec![],
        indexed_delta_frames: vec![],
    };
    indexed_card.encode_indexed_delta(255);
    assert!(indexed_card.is_indexed_palette());
    assert!(indexed_card.rgba_frames.is_empty());

    let hat_brick = VoxelBrickAsset {
        id: "wizard_hat".into(),
        dims: [2, 2, 2],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "default".into(),
            voxels: vec![1u8; 8],
            sparse_surface: None,
        }],
    };

    let rig = RigTemplate {
        id: "hero_rig".into(),
        bones: vec![RigBoneSpec {
            id: "body".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::PixelCard {
                card_id: "indexed_hero".into(),
                size_voxels: [10.0, 10.0],
            },
        }],
        clips: vec![MotionClip3D {
            id: "idle".into(),
            duration_ms: 400,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "body".into(),
                keyframes: vec![
                    BoneKeyframe {
                        t: 0.0,
                        frame_index: 0,
                        ..Default::default()
                    },
                    BoneKeyframe {
                        t: 0.5,
                        frame_index: 1,
                        ..Default::default()
                    },
                ],
            }],
        }],
        walk_reference_speed: 10.0,
        sockets: vec![RigSocketSpec {
            id: "head_top".into(),
            label: "Headgear".into(),
            bone_id: "body".into(),
            category: "hat".into(),
            local_offset: [0.0, 0.0, 8.0],
            local_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            local_scale: [1.0, 1.0, 1.0],
            default_part_id: Some("wizard".into()),
            hides_bones: vec![],
            allowed_parts: vec![SocketPartOption {
                id: "wizard".into(),
                label: "Wizard Hat".into(),
                visual: BoneVisual::Brick {
                    brick_id: "wizard_hat".into(),
                    default_frame: 0,
                },
            }],
        }],
    };

    let bundle = VoxletWorldBundle {
        meta: BundleMetadata {
            id: "indexed-socket-test".into(),
            title: "Indexed & Socket Test".into(),
            author: "Voxlet".into(),
            description: String::new(),
        },
        palette: MaterialPalette::default(),
        environment: EnvironmentSpec::default(),
        chunks: vec![],
        bricks: vec![hat_brick],
        cards: vec![indexed_card],
        placed_cards: vec![],
        rigs: vec![rig],
        surfels: vec![],
        surfel_bindings: vec![],
        splines: vec![],
        actors: vec![SceneActorSpec {
            id: "hero_0".into(),
            role_tag: "lead".into(),
            rig_id: "hero_rig".into(),
            initial_position: [0.0, 0.0, 0.0],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 1,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: "idle".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: vec![],
        camera_presets: vec![CameraPreset::default()],
        scroll_tour: vec![],
    };

    let bytes = bundle.encode_vxc().expect("encode indexed+socket bundle");
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bytes).expect("load indexed+socket bundle");

    assert!(rt.card_accessor.lock().unwrap().is_some());

    let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta["cardCodec"], "indexed-delta-256");
    assert_eq!(meta["cardPaletteColors"], 3); // slot 0 transparent + 2 opaque colors
    assert_eq!(meta["totalFrames"], 2);
    assert_eq!(meta["frameDeltas"], json!([0, 2]));
    assert_eq!(
        meta["sockets"],
        json!([{
            "id": "head_top",
            "label": "Headgear",
            "boneId": "body",
            "category": "hat",
            "activePartId": "wizard",
            "options": [{ "id": "wizard", "label": "Wizard Hat" }]
        }])
    );

    // On-demand RGBA inspection matches original lossless frames
    assert_eq!(rt.frame_rgba_bytes(0), frame0);
    assert_eq!(rt.frame_rgba_bytes(1), frame1);

    let p0: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
    assert_eq!(p0["activeCount"], 4);
    assert_eq!(p0["dominantColors"][0]["hex"], "#dc283c");

    let p1: Value = serde_json::from_str(&rt.frame_particles_json(1)).unwrap();
    assert_eq!(p1["activeCount"], 3);
    assert_eq!(p1["deltaFromPrev"], 2);

    // Detaching socket part updates sockets metadata live
    rt.receive_packet(
        r#"{"cmd":"setSocketPart","actor_id":"hero_0","socket_id":"head_top","part_id":null}"#,
    )
    .expect("detach socket part");
    let meta_after: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta_after["sockets"][0]["activePartId"], Value::Null);
}

fn build_surfel_bundle() -> VoxletWorldBundle {
    use voxlet_format::{SurfelAsset, SurfelLodLevel, SurfelRigBinding, UnpackedSurfel};

    let bounds_min = [-2.0, -2.0, 0.0];
    let bounds_max = [2.0, 2.0, 4.0];
    let radius_scale = 1.0;
    let pts = vec![
        SurfelAsset::pack_point(
            bounds_min,
            bounds_max,
            radius_scale,
            &UnpackedSurfel {
                pos: [0.0, 0.0, 1.0],
                radius: 0.4,
                rgb: [40, 180, 240],
                metallic: 0.2,
                normal: [0.0, -1.0, 0.0],
                roughness: 0.35,
                emissive: 0.0,
            },
        ),
        SurfelAsset::pack_point(
            bounds_min,
            bounds_max,
            radius_scale,
            &UnpackedSurfel {
                pos: [1.0, 0.0, 2.5],
                radius: 0.4,
                rgb: [40, 180, 240],
                metallic: 0.2,
                normal: [0.0, 0.0, 1.0],
                roughness: 0.35,
                emissive: 0.0,
            },
        ),
    ];
    let surfel = SurfelAsset {
        id: "hero_shell".into(),
        bounds_min,
        bounds_max,
        radius_scale,
        surface_area: 16.0,
        points: pts,
        skin: None,
        lod_levels: vec![SurfelLodLevel {
            count: 2,
            radius_multiplier: 1.0,
        }],
        outline_enabled: false,
        double_sided: false,
        unlit_shading: false,
    };
    let rig = RigTemplate {
        id: "hero_rig".into(),
        bones: vec![RigBoneSpec {
            id: "root".into(),
            parent_index: None,
            rest_offset: [0.0; 3],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0; 3],
            visual: BoneVisual::Empty,
        }],
        clips: vec![MotionClip3D {
            id: "idle".into(),
            duration_ms: 1000,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: vec![],
        }],
        walk_reference_speed: 10.0,
        sockets: vec![],
    };
    VoxletWorldBundle {
        meta: BundleMetadata {
            id: "surfel-rt-test".into(),
            title: "Surfel Runtime Test".into(),
            author: "Voxlet".into(),
            description: String::new(),
        },
        palette: MaterialPalette::default(),
        environment: EnvironmentSpec::default(),
        chunks: vec![],
        bricks: vec![],
        cards: vec![],
        placed_cards: vec![],
        rigs: vec![rig],
        surfels: vec![surfel],
        surfel_bindings: vec![SurfelRigBinding {
            rig_id: "hero_rig".into(),
            surfel_id: "hero_shell".into(),
            root_bone_id: Some("root".into()),
            inverse_bind_matrices: vec![],
        }],
        splines: vec![],
        actors: vec![SceneActorSpec {
            id: "hero_0".into(),
            role_tag: "hero".into(),
            rig_id: "hero_rig".into(),
            initial_position: [0.0, 0.0, 0.0],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 1,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: "idle".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: vec![],
        camera_presets: vec![CameraPreset::default()],
        scroll_tour: vec![],
    }
}

#[test]
fn surfel_bundle_inspection_particles_and_style_packet_work() {
    let bundle = build_surfel_bundle();
    let bytes = bundle.encode_vxc().expect("encode surfel v4 bundle");
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bytes).expect("load surfel v4 bundle");

    let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta["sceneStats"]["surfels"], 1);
    assert_eq!(meta["sceneStats"]["surfelPoints"], 2);
    assert_eq!(meta["sceneStats"]["surfelVramBytes"], 32);
    assert_eq!(meta["sceneStats"]["surfelSkinned"], false);
    assert_eq!(meta["hasCard"], false);
    assert_eq!(meta["clips"][0]["frameCount"], 0);
    assert_eq!(meta["clips"][0]["keyframeIndices"], json!([]));

    let particles: Value = serde_json::from_str(&rt.frame_particles_json(0)).unwrap();
    assert_eq!(particles["kind"], "surfel");
    assert_eq!(particles["activeCount"], 2);
    assert_eq!(particles["dominantColors"][0]["hex"], "#28b4f0");

    rt.receive_packet(
        r#"{"cmd":"setSurfelStyle","outline":true,"lod_bias":1.25,"use_compute_skin":true}"#,
    )
    .expect("apply setSurfelStyle");
    let snap = rt.sim.as_mut().unwrap().evaluate_snapshot();
    assert_eq!(snap.surfel_instances.len(), 1);
    assert!(snap.surfel_instances[0].outline_enabled);
    assert!((snap.surfel_lod_bias - 1.25).abs() < 1e-4);
    assert!(snap.surfel_use_compute);

    // Verify morph_to_vxc_bytes preserves secondary_motion_enabled (both default false and opt-in true).
    assert!(!rt.sim.as_ref().unwrap().secondary_motion_enabled);
    rt.morph_to_vxc_bytes(&bytes, 400.0, 0)
        .expect("morph preserving default disabled secondary motion");
    assert!(!rt.sim.as_ref().unwrap().secondary_motion_enabled);

    rt.receive_packet(
        r#"{"cmd":"setSecondaryMotion","enabled":true,"breathing_amp":0.42,"sway_amp":0.05}"#,
    )
    .expect("enable secondary motion");
    rt.morph_to_vxc_bytes(&bytes, 400.0, 0)
        .expect("morph preserving enabled secondary motion");
    let morphed_sim = rt.sim.as_ref().unwrap();
    assert!(morphed_sim.secondary_motion_enabled);
    assert!((morphed_sim.secondary_motion.breathing_amp - 0.42).abs() < 1e-4);
    assert!((morphed_sim.secondary_motion.sway_amp_rad - 0.05).abs() < 1e-4);
}

#[test]
fn actor_milliseconds_and_sampled_points_are_scoped_to_the_evaluated_frame() {
    let mut world = build_surfel_bundle();
    let mut hand = world.rigs[0].bones[0].clone();
    hand.id = "hand".into();
    hand.parent_index = Some(0);
    world.rigs[0].bones.push(hand);
    let mut shell = world.surfels[0].clone();
    shell.id = "hand_patch".into();
    world.surfels.push(shell);
    let mut binding = world.surfel_bindings[0].clone();
    binding.surfel_id = "hand_patch".into();
    binding.root_bone_id = Some("hand".into());
    world.surfel_bindings.push(binding);
    let clip = &mut world.rigs[0].clips[0];
    clip.duration_ms = 1200;
    clip.mode = LoopMode::Once;
    clip.tracks.push(BoneTrack {
        bone_id: "hand".into(),
        keyframes: vec![
            BoneKeyframe::default(),
            BoneKeyframe {
                t: 1.,
                translation: [12., 0., 0.],
                easing: voxlet_format::EasingKind::Linear,
                ..Default::default()
            },
        ],
    });
    let mut second = world.actors[0].clone();
    second.id = "echo".into();
    second.initial_position[0] = 14.;
    world.actors.push(second);
    let mut rt = VoxletEngineRuntime::new(64, 1);
    let bytes = world.encode_vxc().unwrap();
    rt.load_vxc_bytes(&bytes).unwrap();
    let data = |s: String| serde_json::from_str::<Value>(&s).unwrap();
    let pose = |rt: &mut VoxletEngineRuntime, id: &str, selection: &str| {
        data(rt.actor_pose_json(id, selection))
    };
    let seek = |rt: &mut VoxletEngineRuntime, actor: &str, ms: u32| {
        rt.receive_packet(
            &json!({
                "cmd": "seekActorTimeMs", "actor_id": actor, "clip_id": "idle", "time_ms": ms
            })
            .to_string(),
        )
    };
    let meta = data(rt.inspection_meta_json());
    assert_eq!(meta["surfaces"].as_array().unwrap().len(), 2);
    assert_eq!(meta["uniquePointCount"], 4);
    assert_eq!(meta["instancePointCount"], 8);
    assert!(seek(&mut rt, "unknown", 100).is_err());
    rt.receive_packet(r#"{"cmd":"setPaused","paused":true}"#)
        .unwrap();
    for (a, b) in [(200, 300), (300, 200)] {
        seek(&mut rt, "hero_0", a).unwrap();
        seek(&mut rt, "echo", b).unwrap();
        assert_eq!(pose(&mut rt, "echo", "")["reason"], "noSample");
        rt.step_and_render(16.).unwrap();
        for (actor, ms, origin) in [("hero_0", a, 0.), ("echo", b, 14.)] {
            rt.set_actor_inspection_target(actor);
            let status = data(rt.playback_telemetry_json());
            let now = pose(&mut rt, actor, "hand_patch");
            assert_eq!(now["ok"], true);
            assert_eq!(now["sampleId"], status["sampleId"]);
            assert_eq!(now["loadGeneration"], meta["loadGeneration"]);
            assert_eq!(now["sampledTimeMs"].as_f64(), Some(ms as f64));
            assert_eq!(now["transformedPointCount"], 2);
            assert!(now["previousTimeMs"].is_null());
            let offset = ms as f64 / 100.;
            assert!((now["bones"][1]["local"][0].as_f64().unwrap() - offset).abs() < 1e-5);
            let x = now["samples"][0]["world"][0].as_f64().unwrap();
            assert!((x - origin - offset).abs() < 1e-4);
            assert_eq!(pose(&mut rt, actor, "hand_patch"), now);
            let all = pose(&mut rt, actor, "");
            assert_eq!(all["transformedPointCount"], 4);
            assert!(all["meanDisplacement"].is_null());
        }
        assert_eq!(rt.sim.as_ref().unwrap().time_ms, 0);
    }
    let pending = data(rt.drain_events_json().unwrap());
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["event"], "ready");
    rt.step_deterministic(100.).unwrap();
    let next = pose(&mut rt, "echo", "");
    assert_eq!(next["previousTimeMs"].as_f64(), Some(200.));
    assert!((next["meanDisplacement"].as_f64().unwrap() - 0.5).abs() < 1e-4);
    assert_eq!(pose(&mut rt, "echo", ""), next);
    assert!(rt.drain_events_json().is_none());
    rt.receive_packet(
        r#"{"cmd":"setBonePreview","actor_id":"echo","bone_id":"hand","rotation_quat":[0,0,1,0]}"#,
    )
    .unwrap();
    assert_eq!(data(rt.playback_telemetry_json())["sampleId"], 0);
    assert_eq!(pose(&mut rt, "echo", "")["reason"], "noSample");
    rt.step_deterministic(0.).unwrap();
    let preview = pose(&mut rt, "echo", "");
    assert_ne!(preview["sampleId"], next["sampleId"]);
    assert_eq!(preview["sampledTimeMs"], next["sampledTimeMs"]);
    assert!(preview["previousTimeMs"].is_null());
    seek(&mut rt, "echo", 1200).unwrap();
    assert_eq!(data(rt.playback_telemetry_json())["sampleId"], 0);
    rt.step_deterministic(0.).unwrap();
    let end = pose(&mut rt, "echo", "");
    assert_ne!(end["sampleId"], preview["sampleId"]);
    assert_eq!(end["sampledTimeMs"].as_f64(), Some(1200.));
    let telemetry = data(rt.playback_telemetry_json());
    assert_eq!(telemetry["clipClockMs"].as_f64(), Some(0.));
    assert_eq!(telemetry["sampledTimeMs"].as_f64(), Some(1200.));
    assert!(end["previousTimeMs"].is_null());
    assert_eq!(pose(&mut rt, "echo", "bogus")["reason"], "unknownSurface");
    assert_eq!(pose(&mut rt, "bogus", "")["reason"], "unknownActor");
    world.rigs[0].bones[1].rest_offset[0] = 7.;
    rt.load_vxc_bytes(&world.encode_vxc().unwrap()).unwrap();
    rt.step_deterministic(0.).unwrap();
    let reloaded = pose(&mut rt, "echo", "");
    assert_ne!(reloaded["loadGeneration"], meta["loadGeneration"]);
    assert!(reloaded["previousTimeMs"].is_null());
    assert_eq!(reloaded["bones"][1]["local"][0].as_f64(), Some(7.));
}

#[test]
fn equal_size_reordered_surfaces_do_not_share_displacement_samples() {
    let mut world = build_surfel_bundle();
    let mut second = world.surfels[0].clone();
    second.id = "other".into();
    let mut binding = world.surfel_bindings[0].clone();
    binding.surfel_id = second.id.clone();
    world.surfels.push(second);
    world.surfel_bindings.push(binding);
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&world.encode_vxc().unwrap()).unwrap();
    rt.step_deterministic(0.).unwrap();
    let before: Value = serde_json::from_str(&rt.actor_pose_json("hero_0", "")).unwrap();
    assert_eq!(before["transformedPointCount"], 4);
    rt.step_deterministic(100.).unwrap();
    rt.observed
        .as_mut()
        .unwrap()
        .frame
        .surfel_instances
        .swap(0, 1);
    let after: Value = serde_json::from_str(&rt.actor_pose_json("hero_0", "")).unwrap();
    assert_eq!(after["transformedPointCount"], 4);
    assert_ne!(
        before["samples"][0]["surfaceId"],
        after["samples"][0]["surfaceId"]
    );
    assert!(after["meanDisplacement"].is_null());
}

#[cfg(all(feature = "native-compiler", not(target_arch = "wasm32")))]
#[test]
fn native_duet_seek_swaps_local_hand_poses_after_reloading_reordered_tracks() {
    use crate::{
        voxlet_runtime_load_vxc, voxlet_runtime_send_packet, voxlet_runtime_step_and_render,
    };
    use glam::Vec3;
    use std::ffi::CString;
    use voxlet_authoring::scene::{Cast, Perform};

    let mut fixture: Value = serde_json::from_str(include_str!(
        "../../../../examples/authoring/inspector/duet-solid.json"
    ))
    .unwrap();
    let cast: Cast = serde_json::from_value(fixture["cast"].take()).unwrap();
    let perform: Perform = serde_json::from_value(fixture["perform"].take()).unwrap();
    let robot = serde_json::from_str(include_str!(
        "../../../../examples/authoring/inspector/entity.json"
    ))
    .unwrap();
    let mut scene = cast
        .compile_sources(&[("robot".into(), robot)].into())
        .unwrap();
    scene.perform(&perform.selection, &perform.action).unwrap();
    let mut rt = VoxletEngineRuntime::new(128, 1);
    let send = |rt: &mut VoxletEngineRuntime, packet: Value| {
        let packet = CString::new(packet.to_string()).unwrap();
        // The runtime and all input buffers outlive each synchronous C call.
        unsafe { voxlet_runtime_send_packet(rt, packet.as_ptr()) }
    };
    let seek = |actor: &str, ms: u32| json!({"cmd":"seekActorTimeMs","actor_id":actor,"clip_id":"wave.r","time_ms":ms});
    let mut reference = None;
    let mut previous_load = None;
    for _ in 0..2 {
        let bytes = scene.world.encode_vxc().unwrap();
        assert_eq!(
            unsafe { voxlet_runtime_load_vxc(&mut rt, bytes.as_ptr(), bytes.len()) },
            0
        );
        let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
        let count = meta["uniquePointCount"].as_u64().unwrap();
        assert!(count > 0);
        assert_eq!(meta["instancePointCount"], 2 * count);
        assert_ne!(previous_load.as_ref(), Some(&meta["loadGeneration"]));
        previous_load = Some(meta["loadGeneration"].clone());
        assert_eq!(send(&mut rt, json!({"cmd":"setPaused","paused":true})), 0);
        assert_eq!(send(&mut rt, seek("unknown", 200)), -3);
        assert!(rt.last_error.as_ref().unwrap().contains("unknown actor"));
        for (a, b) in [(200, 300), (300, 200)] {
            assert_eq!(send(&mut rt, seek("mira", a)), 0);
            assert_eq!(send(&mut rt, seek("echo", b)), 0);
            assert_eq!(unsafe { voxlet_runtime_step_and_render(&mut rt, 0.) }, 0);
            let mut positions = [Vec3::ZERO; 2];
            for (actor, ms) in [("mira", a), ("echo", b)] {
                let pose: Value = serde_json::from_str(&rt.actor_pose_json(actor, "")).unwrap();
                assert_eq!(pose["ok"], true, "{pose}");
                assert_eq!(pose["sampledTimeMs"].as_f64(), Some(f64::from(ms)));
                assert_eq!(pose["transformedPointCount"], count);
                assert!(pose["previousTimeMs"].is_null());
                let local = |id: &str| {
                    let bone = pose["bones"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|bone| bone["id"] == id)
                        .unwrap();
                    Vec3::from_array(serde_json::from_value(bone["local"].clone()).unwrap())
                };
                positions[usize::from(ms == 300)] = local("hand.r") - local("body");
            }
            assert!(positions[0].distance(positions[1]) > 1.);
            let expected = reference.get_or_insert(positions);
            for (actual, target) in positions.iter().zip(expected) {
                assert!(actual.distance(*target) < 1e-4);
            }
            assert_eq!(rt.sim.as_ref().unwrap().time_ms, 0);
        }
        let clip = scene.world.rigs[0]
            .clips
            .iter_mut()
            .find(|c| c.id == "wave.r")
            .unwrap();
        assert!(clip.tracks.len() >= 2);
        clip.tracks.swap(0, 1);
    }
}

#[test]
fn mixed_inspection_uses_the_selected_rig_and_the_actual_drawing_track() {
    let mut world = build_two_actor_bundle();
    let mut art = build_surfel_bundle();
    let rig = &mut world.rigs[0];
    let mut parent = rig.bones[0].clone();
    parent.id = "root".into();
    parent.visual = BoneVisual::Empty;
    rig.bones[0].parent_index = Some(0);
    rig.bones.insert(0, parent);
    rig.clips[0].tracks.insert(
        0,
        BoneTrack {
            bone_id: "root".into(),
            keyframes: vec![BoneKeyframe::default()],
        },
    );
    let mut binding = art.surfel_bindings[0].clone();
    binding.rig_id = rig.id.clone();
    world.surfel_bindings.push(binding);
    world.surfel_bindings.append(&mut art.surfel_bindings);
    world.surfels.append(&mut art.surfels);
    world.actors.append(&mut art.actors);
    world.rigs.append(&mut art.rigs);
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&world.encode_vxc().unwrap()).unwrap();
    let data = |s: String| serde_json::from_str::<Value>(&s).unwrap();
    let meta = data(rt.inspection_meta_json());
    assert_eq!(meta["hasCard"], true);
    assert_eq!(meta["surfaces"][0]["id"], "hero_shell");
    assert_eq!(meta["clips"][0]["keyframeIndices"], json!([0, 1]));
    rt.receive_packet(r#"{"cmd":"seekActorClip","actor_id":"actor_a","clip_id":"idle_a","frame_index":1,"progress":0}"#).unwrap();
    rt.step_deterministic(0.).unwrap();
    let telemetry = data(rt.playback_telemetry_json());
    assert_eq!(telemetry["localFrameIdx"], 1);
    assert_eq!(telemetry["sampledTimeMs"].as_f64(), Some(400.));
    assert_eq!(
        data(rt.actor_pose_json("actor_a", "hero_shell"))["transformedPointCount"],
        2
    );
    rt.set_actor_inspection_target("actor_b");
    assert_eq!(data(rt.inspection_meta_json())["surfaces"], json!([]));
    assert_eq!(
        data(rt.actor_pose_json("actor_b", "hero_shell"))["reason"],
        "unknownSurface"
    );
    rt.set_actor_inspection_target("hero_0");
    assert!(rt.frame_rgba_bytes(0).is_empty());
    assert_eq!(data(rt.frame_particles_json(0))["kind"], "surfel");
    rt.set_actor_inspection_target("nonexistent");
    assert_eq!(rt.playback_telemetry_json(), "{}");
    assert_eq!(rt.frame_particles_json(0), "null");
}

#[test]
fn pre_bundle_valid_packets_queue_and_flush_on_load_while_invalid_packets_reject() {
    let bytes = build_two_actor_bundle()
        .encode_vxc()
        .expect("encode synthetic bundle");
    let mut rt = VoxletEngineRuntime::new(64, 1);

    // Invalid packet still fails immediately before a bundle is loaded.
    assert!(rt.receive_packet(r#"{"cmd":"nonExistentCommand"}"#).is_err());

    // Valid HostPackets received before load_vxc_bytes (common in RN prop initialization) queue cleanly.
    rt.receive_packet(r#"{"cmd":"setNightBlend","value":0.75}"#)
        .expect("queue night blend before load");
    rt.receive_packet(
        r#"{"cmd":"setRenderStyle","transparent_bg":true,"parallax_strength":0,"dof_strength":0,"sprite_lighting":0}"#,
    )
    .expect("queue transparent bg before load");
    rt.receive_packet(r#"{"cmd":"playActorClip","actor_id":"actor_b","clip_id":"wave_b"}"#)
        .expect("queue actor clip before load");

    rt.load_vxc_bytes(&bytes).expect("load bundle");
    let sim = rt.sim.as_ref().unwrap();
    assert!((sim.night_blend - 0.75).abs() < 1e-4);
    assert!(sim.transparent_bg);
    assert_eq!(sim.actor_playback("actor_b").unwrap().clip_id, "wave_b");
}
