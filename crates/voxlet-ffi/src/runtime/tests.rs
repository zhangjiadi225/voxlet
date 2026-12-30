mod live_control;
mod pick_identity;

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
        extensions: None,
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
        extensions: None,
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
        camera_presets: vec![CameraPreset::default()],
        scroll_tour: vec![],
    }
}

#[test]
fn inspection_distinguishes_a_camera_glide_from_manual_framing() {
    let mut bundle = build_two_actor_bundle();
    bundle.camera_presets[0].id = "overview".into();
    bundle.camera_presets[0].yaw_rad = 0.75;
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bundle.encode_vxc().unwrap()).unwrap();
    rt.sim.as_mut().unwrap().camera.yaw_rad = 0.25;
    rt.receive_packet(r#"{"cmd":"selectPreset","id":"overview"}"#)
        .unwrap();
    let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta["camera"]["yaw_rad"], 0.25);
    assert_eq!(meta["cameraGoal"]["yaw_rad"], 0.75);
    rt.receive_packet(r#"{"cmd":"zoomCamera","factor":1.1}"#)
        .unwrap();
    let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert!(meta["cameraGoal"].is_null());
}

#[test]
fn project_inputs_use_explicit_clips_and_paused_clocks_across_inspection_changes() {
    let data = build_two_actor_bundle().encode_vxc().unwrap();
    let mut rt = VoxletEngineRuntime::new(64, 1);
    let edits = |rt: &VoxletEngineRuntime| -> Value {
        serde_json::from_str(&rt.actor_overrides_json()).unwrap()
    };
    rt.load_vxc_bytes(&data).unwrap();
    assert_eq!(edits(&rt)["actors"], json!([]));
    rt.receive_packet(
        r#"{"cmd":"seekActorTimeMs","actor_id":"actor_b","clip_id":"dance_b","time_ms":9876}"#,
    )
    .unwrap();
    rt.receive_packet(r#"{"cmd":"setPaused","paused":true}"#)
        .unwrap();
    let pinned = edits(&rt);
    assert_eq!(
        pinned["actors"],
        json!([{
            "actorId":"actor_b", "clipId":"dance_b", "timeMs":9876,
            "layers":{}, "equipment":{}, "palette":[], "params":{}
        }])
    );
    rt.set_actor_inspection_target("actor_b");
    assert_eq!(edits(&rt), pinned);
    rt.receive_packet(r#"{"cmd":"setPaused","paused":false}"#)
        .unwrap();
    assert_eq!(edits(&rt)["actors"][0]["timeMs"], 0);
    rt.load_vxc_bytes(&data).unwrap();
    assert_ne!(edits(&rt)["loadGeneration"], pinned["loadGeneration"]);
    assert_eq!(edits(&rt)["actors"], json!([]));
}

#[test]
fn live_layer_picking_requires_a_submitted_draw_and_valid_coordinates() {
    let pick = |rt: &VoxletEngineRuntime, x, y| -> Value {
        serde_json::from_str(&rt.pick_live_layer_at_json(x, y)).unwrap()
    };
    let mut rt = VoxletEngineRuntime::new(64, 1);
    assert_eq!(pick(&rt, 0., 0.)["reason"], "noScene");
    rt.load_vxc_bytes(&build_two_actor_bundle().encode_vxc().unwrap())
        .unwrap();
    assert_eq!(pick(&rt, f32::NAN, 0.)["reason"], "invalidPoint");
    assert_eq!(pick(&rt, 0., -1.01)["reason"], "invalidPoint");
    assert_eq!(pick(&rt, 0., 0.)["reason"], "noFrame");
    rt.step_deterministic(0.).unwrap();
    // CPU inspector poses do not prove that a surface received a frame.
    assert_eq!(pick(&rt, 0., 0.)["reason"], "noFrame");
}

#[test]
fn live_layer_edits_are_temporary_actor_scoped_and_do_not_outlive_a_load() {
    use voxlet_format::{LayerSampling, LayerTile, LiveLayer, LiveLayers};

    let mut bundle = build_two_actor_bundle();
    let legacy = bundle.encode_vxc().unwrap();
    let rig = &mut bundle.rigs[0];
    rig.bones[0].visual = BoneVisual::Empty;
    bundle.cards[0].rgba_frames.truncate(1);
    rig.extensions.get_or_insert_default().live_layers = Some(LiveLayers {
        canvas: [16, 17],
        world_height: 10.,
        layers: vec![LiveLayer {
            bone_index: 0,
            pivot: [4., 5.],
            frames: [[0, 0], [2, 3]]
                .map(|origin| LayerTile {
                    card_id: "card_a".into(),
                    origin,
                })
                .into(),
            anchors: Default::default(),
            sampling: LayerSampling::Linear,
            mask_bone: None,
            mask_only: false,
        }],
    });
    let data = bundle.encode_vxc().unwrap();
    let mut rt = VoxletEngineRuntime::new(64, 1);
    let layers = |rt: &VoxletEngineRuntime| -> Value {
        serde_json::from_str(&rt.live_layers_json("actor_a")).unwrap()
    };
    let edit = r#"{"dx":3,"angle":30,"frame":1,"hidden":false}"#;
    assert!(rt
        .set_layer_override_json("actor_a", "body_a", edit)
        .is_err());
    rt.load_vxc_bytes(&legacy).unwrap();
    rt.sim.as_mut().unwrap().camera.yaw_rad = 2.;
    rt.morph_to_vxc_bytes(&data, 500., 0).unwrap();
    let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(meta["actors"][0]["layerCanvas"], json!([16, 17]));
    assert_ne!(meta["camera"]["yaw_rad"], 2.);
    assert_eq!(rt.live_layers_json("actor_b"), "[]");
    let baseline = layers(&rt);
    assert_eq!(baseline[0]["part"], "body_a");
    assert_eq!(baseline[0]["pivot"], json!([4., 5.]));
    assert_eq!(baseline[0]["frames"], 2);
    rt.step_deterministic(0.).unwrap();
    rt.set_layer_override_json("actor_a", "body_a", edit)
        .unwrap();
    assert!(rt.actor_sample("actor_a").is_none());
    assert!(rt.actor_sample("actor_b").is_some());
    let adjusted = layers(&rt);
    assert_eq!(adjusted[0]["dx"], 3.);
    assert_eq!(adjusted[0]["scale"], 1.);
    assert_eq!(adjusted[0]["angle"], 30.);
    assert_eq!(adjusted[0]["frameOverride"], 1);
    assert_eq!(adjusted[0]["hiddenOverride"], false);
    let edits: Value = serde_json::from_str(&rt.actor_overrides_json()).unwrap();
    let part = &edits["actors"][0]["layers"]["body_a"];
    assert_eq!(part["hidden"], false);
    assert_eq!(part["frame"], 1);
    assert_eq!(part["dx"], 3.);
    for invalid in ["{", r#"{"frame":2}"#] {
        assert!(rt
            .set_layer_override_json("actor_a", "body_a", invalid)
            .is_err());
        assert_eq!(layers(&rt), adjusted);
    }
    let snapshot = inspect(&mut rt, json!({"op":"observeActors"}));
    let frame = |op: &str, frame: Value| {
        json!({"op":op,"cursor":snapshot["cursor"],"actorId":"actor_a",
         "edit":{"cmd":"setLayerFrame","part":"body_a","frame":frame}})
    };
    assert_eq!(
        inspect(&mut rt, frame("checkSessionEdit", json!(2)))["ok"],
        false
    );
    assert_eq!(
        inspect(&mut rt, frame("checkSessionEdit", Value::Null))["ok"],
        true
    );
    assert_eq!(layers(&rt), adjusted);
    let reply = inspect(&mut rt, frame("applySessionEdit", Value::Null));
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(reply["edit"]["frame"].is_null());
    assert_ne!(reply["cursor"], snapshot["cursor"]);
    let unpinned = layers(&rt);
    assert_eq!(unpinned[0]["hiddenOverride"], false);
    assert_eq!(unpinned[0]["angle"], 30.);
    assert!(unpinned[0]["frameOverride"].is_null());
    let mut repeated = frame("applySessionEdit", Value::Null);
    repeated["cursor"] = reply["cursor"].clone();
    let same = inspect(&mut rt, repeated.clone());
    assert_eq!(same["ok"], true);
    assert_ne!(same["cursor"], reply["cursor"]);
    assert_eq!(inspect(&mut rt, repeated)["reason"], "staleState");
    assert_eq!(layers(&rt), unpinned);
    assert_eq!(
        inspect(&mut rt, frame("applySessionEdit", json!(1)))["reason"],
        "staleState"
    );
    rt.set_layer_override_json("actor_a", "body_a", "null")
        .unwrap();
    assert_eq!(layers(&rt), baseline);
    rt.set_layer_override_json("actor_a", "body_a", r#"{"dx":4}"#)
        .unwrap();
    let edits: Value = serde_json::from_str(&rt.actor_overrides_json()).unwrap();
    let part = &edits["actors"][0]["layers"]["body_a"];
    assert!(part.get("frame").is_none() && part.get("hidden").is_none());
    rt.set_layer_override_json("actor_a", "body_a", edit)
        .unwrap();
    rt.set_layer_override_json("actor_a", "*", "null").unwrap();
    assert_eq!(layers(&rt), baseline);
    rt.set_layer_override_json("actor_a", "body_a", edit)
        .unwrap();
    rt.morph_to_vxc_bytes(&legacy, 500., 0).unwrap();
    assert_eq!(layers(&rt), json!([]));
    rt.load_vxc_bytes(&data).unwrap();
    assert_eq!(layers(&rt), baseline);
}

#[test]
fn actor_placement_preserves_motion_and_rejects_other_controllers() {
    let mut bundle = build_two_actor_bundle();
    // Deliberately share a rig to guard against writing through an asset ID.
    bundle.actors[1].rig_id = bundle.actors[0].rig_id.clone();
    bundle.actors[1].behavior = bundle.actors[0].behavior.clone();
    let mut sim = VoxletSimulation::new(bundle);
    sim.receive_packet_json(
        r#"{"cmd":"setSecondaryMotion","enabled":false,"breathing_amp":0,"sway_amp":0}"#,
    )
    .unwrap();
    sim.receive_packet_json(r#"{"cmd":"setPaused","paused":false}"#)
        .unwrap();
    let initial = sim.step_observed(100.);
    let a = initial.actor("actor_a").unwrap();
    let b = initial.actor("actor_b").unwrap();
    sim.receive_packet_json(
        r#"{"cmd":"setActorTransform","actor_id":"actor_a","position":[5,6,7],"yaw":1.5}"#,
    )
    .unwrap();
    let observed = sim.evaluate_rendered();
    let moved = observed.actor("actor_a").unwrap();
    assert_eq!(observed.frame.time_ms, initial.frame.time_ms);
    assert_eq!(moved.clock_ms, a.clock_ms);
    assert_eq!(moved.root.w_axis.truncate().to_array(), [5., 6., 7.]);
    assert_eq!(observed.actor("actor_b").unwrap().root, b.root);
    assert!(sim
        .validate_packet(&HostPacket::SetActorTransform {
            actor_id: "actor_a".into(),
            position: [0., f32::NAN, 0.],
            yaw: 0.,
            scale: None,
            duration_ms: 0,
        })
        .is_err());
    for id in ["*", "unknown"] {
        assert!(sim
            .validate_packet(&HostPacket::ResetActorTransform {
                actor_id: id.into()
            })
            .is_err());
    }
    sim.receive_packet_json(r#"{"cmd":"resetActorTransform","actor_id":"actor_a"}"#)
        .unwrap();
    let restored = sim.evaluate_rendered();
    assert_eq!(restored.actor("actor_a").unwrap().root, a.root);
    assert_eq!(restored.actor("actor_a").unwrap().clock_ms, a.clock_ms);
    sim.bundle.actors[1].behavior = ActorBehavior::FormationFollow {
        leader_actor_id: "actor_a".into(),
        spline_id: "path".into(),
        progress_delta_u: 0.,
        lateral_offset: 0.,
        active_clip_id: "idle_a".into(),
    };
    assert!(sim
        .receive_packet_json(
            r#"{"cmd":"setActorTransform","actor_id":"actor_b","position":[1,2,3],"yaw":0}"#,
        )
        .is_err());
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
        extensions: None,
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
    rt.load_vxc_bytes(&bytes)
        .expect("load indexed+socket bundle");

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
            "defaultPartId": "wizard",
            "explicit": false,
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
    assert_eq!(meta_after["sockets"][0]["explicit"], true);
    let clear = HostPacket::ClearSocketPart {
        actor_id: "hero_0".into(),
        socket_id: "head_top".into(),
    };
    for expected in [
        voxlet_sim::PacketEffect::Changed,
        voxlet_sim::PacketEffect::Unchanged,
    ] {
        let receipts = rt.apply_host_packet(clear.clone(), true).unwrap();
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0].actor_id.as_deref(), Some("hero_0"));
        assert_eq!(receipts[0].effect, expected);
    }
    let restored: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    assert_eq!(restored["sockets"], meta["sockets"]);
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
        points: pts.into(),
        skin: None,
        lod_levels: vec![SurfelLodLevel {
            count: 2,
            radius_multiplier: 1.0,
        }],
        outline_enabled: false,
        double_sided: false,
        unlit_shading: false,
        morph_table: None,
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
        extensions: None,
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
        assert!(rt.actor_joints_json("echo").is_none());
        rt.step_and_render(16.).unwrap();
        assert!(rt.actor_joints_json("missing").is_none());
        for (actor, ms, origin) in [("hero_0", a, 0.), ("echo", b, 14.)] {
            rt.set_actor_inspection_target(actor);
            let status = data(rt.playback_telemetry_json());
            let joints = data(rt.actor_joints_json(actor).unwrap());
            let now = pose(&mut rt, actor, "hand_patch");
            assert_eq!(joints["actorId"], actor);
            assert_eq!(joints["sampleId"], now["sampleId"]);
            assert_eq!(joints["loadGeneration"], now["loadGeneration"]);
            assert_eq!(joints["bones"][1]["world"], now["bones"][1]["world"]);
            assert_eq!(joints["resolvedParams"], now["resolvedParams"]);
            assert!(joints.get("samples").is_none());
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
    assert!(rt
        .receive_packet(r#"{"cmd":"nonExistentCommand"}"#)
        .is_err());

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

#[test]
fn view_pose_cache_is_order_invariant_and_reports_capabilities() {
    let bytes = build_two_actor_bundle().encode_vxc().unwrap();
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bytes).unwrap();
    rt.step_deterministic(0.0).unwrap();

    let caps: serde_json::Value = serde_json::from_str(&rt.runtime_capabilities_json()).unwrap();
    assert_eq!(caps["rigDrivers"], true);
    assert_eq!(caps["sparseMorph"], true);
    assert_eq!(caps["discreteAppearance"], true);
    assert_eq!(caps["viewPoseReadback"], true);

    let view_front = r#"{"view_id":"front","camera_version":1,"target":[0,0,0],"yaw_rad":0,"pitch_rad":0,"ortho_height_voxels":40}"#;
    let view_side = r#"{"view_id":"side","camera_version":2,"target":[0,0,0],"yaw_rad":0.785398,"pitch_rad":0,"ortho_height_voxels":40}"#;
    let f1: serde_json::Value =
        serde_json::from_str(&rt.actor_pose_for_view_json("actor_a", "", view_front)).unwrap();
    let s1: serde_json::Value =
        serde_json::from_str(&rt.actor_pose_for_view_json("actor_a", "", view_side)).unwrap();
    let f2: serde_json::Value =
        serde_json::from_str(&rt.actor_pose_for_view_json("actor_a", "", view_front)).unwrap();
    assert_eq!(f1["scope"], "view");
    assert_eq!(s1["scope"], "view");
    assert_eq!(f1["sampleId"], s1["sampleId"]);
    assert_eq!(f1["bones"], f2["bones"]);

    // World scope stays isolated from view cache.
    let w: serde_json::Value = serde_json::from_str(&rt.actor_pose_json("actor_a", "")).unwrap();
    assert_eq!(w["scope"], "world");

    // SetAgentParam + ClearAgentParam work cleanly via packet protocol.
    rt.receive_packet(
        r#"{"cmd":"setAgentParam","actor_id":"actor_a","name":"legacy_x","value":0.0}"#,
    )
    .unwrap();
    assert_eq!(
        rt.sim.as_ref().unwrap().agent_param("actor_a", "legacy_x"),
        Some(0.0)
    );
    rt.receive_packet(r#"{"cmd":"clearAgentParam","actor_id":"actor_a","name":"legacy_x"}"#)
        .unwrap();
    assert_eq!(
        rt.sim.as_ref().unwrap().agent_param("actor_a", "legacy_x"),
        None
    );
}

fn inspect(rt: &mut VoxletEngineRuntime, request: Value) -> Value {
    serde_json::from_str(&VoxletEngineRuntime::inspect_json(
        Some(rt),
        &request.to_string(),
    ))
    .unwrap()
}

fn two_actor_view_morph_scene() -> Vec<u8> {
    use voxlet_format::{
        DirectionVariantSpec, RigDriverCombine, RigDriverInput, RigDriverSample,
        RigDriverSampleValue, RigDriverScope, RigDriverSpec, RigDriverTarget, RigExtensions,
        RigParamKind, RigParamSpec, SurfelMorphDelta, SurfelMorphTable, SurfelMorphTarget,
    };
    let mut bundle = build_surfel_bundle();
    let mut second = bundle.actors[0].clone();
    second.id = "echo".into();
    bundle.actors.push(second);
    let mut extra = bundle.surfels[0].clone();
    extra.id = "extra".into();
    bundle.surfels.push(extra);
    let mut extra = bundle.surfel_bindings[0].clone();
    extra.surfel_id = "extra".into();
    bundle.surfel_bindings.push(extra);
    let mut side = bundle.rigs[0].clips[0].clone();
    side.id = "portrait".into();
    bundle.rigs[0].clips.push(side);
    bundle.rigs[0].clips[0].mode = LoopMode::PingPong;
    let driver = |id: &str, scope, input, end: f32, target_index| RigDriverSpec {
        id: id.into(),
        scope,
        input,
        target: RigDriverTarget::MorphWeight {
            surfel_index: 0,
            target_index,
        },
        combine: RigDriverCombine::Exclusive,
        samples: [0., 1.]
            .map(|value| RigDriverSample {
                input: value * end,
                value: RigDriverSampleValue::Scalar { value },
            })
            .to_vec(),
    };
    bundle.rigs[0].extensions = Some(RigExtensions {
        params: vec![RigParamSpec {
            id: "blink".into(),
            unit: String::new(),
            kind: RigParamKind::Scalar,
            min: 0.,
            max: 1.,
            default_value: 0.25,
            allow_host: true,
            allow_action: true,
        }],
        direction_variants: vec![DirectionVariantSpec {
            logical_clip: "idle".into(),
            sectors: 4,
            variants: vec![(3, "portrait".into())],
        }],
        drivers: vec![
            driver(
                "blink",
                RigDriverScope::ActorShared,
                RigDriverInput::Param { param_index: 0 },
                1.,
                0,
            ),
            driver(
                "side",
                RigDriverScope::ViewRelative,
                RigDriverInput::ViewAzimuthDeg {
                    reference_bone_index: 0,
                    front_axis: [0., -1., 0.],
                    right_axis: [1., 0., 0.],
                    zero_offset_deg: 0.,
                    transition_deg: 10.,
                },
                90.,
                1,
            ),
        ],
        ..Default::default()
    });
    let target = |name: &str, pos_delta| SurfelMorphTarget {
        name: name.into(),
        max_displacement: 2.,
        deltas: vec![SurfelMorphDelta {
            point_index: 0,
            pos_delta,
            normal_delta: [0.; 3],
            radius_delta: 0.,
        }],
    };
    bundle.surfels[0].morph_table = Some(SurfelMorphTable {
        targets: vec![target("blink", [0., 0., 1.]), target("side", [2., 0., 0.])],
        max_influences_per_point: 2,
    });
    bundle.encode_vxc().unwrap()
}

#[test]
fn pending_parameter_preserves_all_morph_endpoints_until_next_draw_or_replay() {
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&two_actor_view_morph_scene()).unwrap();
    rt.step_and_render(0.).unwrap();
    let capture = |actor: &str| json!({"op":"captureTake","actorId":actor});
    let before = inspect(&mut rt, capture("hero_0"));
    let echo = inspect(&mut rt, capture("echo"));
    assert_eq!(before["ok"], true);
    assert_eq!(echo["ok"], true);
    let change = r#"{"cmd":"setAgentParam","actor_id":"hero_0","name":"blink","value":1}"#;
    rt.receive_packet(change).unwrap();
    // The same source snapshot used by morph_to_vxc_bytes must include both
    // actors in their last presented poses even before the next stage tick.
    let sim = rt.sim.as_ref().unwrap();
    let draw = sim.main_view_frame(rt.observed.as_ref().unwrap());
    assert_eq!(draw.surfel_instances.len(), 4);
    assert_eq!(draw.surfel_morph_weights[0], 0.25);
    let source =
        voxlet_gpu::morph::extract_surfel_morph_points_for(&sim.bundle, &draw, 0, "hero_shell", 2);
    assert_eq!(json!(source[0].pos), before["pose"]["samples"][0]["world"]);
    for op in ["actorPose", "actorPoseForView", "captureTake"] {
        assert_eq!(
            inspect(&mut rt, json!({"op":op,"actorId":"hero_0"}))["reason"],
            "noSample"
        );
    }
    assert_eq!(inspect(&mut rt, capture("echo")), echo);
    let mut replay = json!({"op":"replayTake","actorId":"hero_0","take":before["take"]});
    replay["take"]["variant"] = json!("unknown");
    assert_eq!(
        inspect(&mut rt, replay.clone())["reason"],
        "variantMismatch"
    );
    assert_eq!(inspect(&mut rt, capture("hero_0"))["reason"], "noSample");
    rt.step_deterministic(0.).unwrap();
    assert_eq!(
        inspect(&mut rt, capture("hero_0"))["take"]["overrides"]["blink"],
        1.
    );
    rt.receive_packet(change).unwrap();
    replay["take"] = before["take"].clone();
    let restored = inspect(&mut rt, replay);
    assert_eq!(restored["take"], before["take"]);
    assert_eq!(inspect(&mut rt, capture("hero_0")), restored);
}

#[test]
fn take_reopens_with_real_camera_morph_weights_and_independent_actor_inputs() {
    let bytes = two_actor_view_morph_scene();
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&bytes).unwrap();
    rt.sim.as_mut().unwrap().secondary_motion_enabled = false;
    rt.receive_packet(r#"{"cmd":"setCamera","target":[3,0,0],"yaw_rad":1.5707963,"pitch_rad":0,"ortho_height_voxels":42}"#).unwrap();
    rt.receive_packet(r#"{"cmd":"setAgentParam","actor_id":"hero_0","name":"blink","value":0}"#)
        .unwrap();
    rt.receive_packet(r#"{"cmd":"setAgentParam","actor_id":"echo","name":"blink","value":1}"#)
        .unwrap();
    rt.receive_packet(
        r#"{"cmd":"seekActorTimeMs","actor_id":"hero_0","clip_id":"idle","time_ms":1100}"#,
    )
    .unwrap();
    rt.step_and_render(16.25).unwrap();
    let capture = json!({"op":"captureTake","actorId":"hero_0","surfaceId":"hero_shell"});
    let first = inspect(&mut rt, capture.clone());
    assert_eq!(first["ok"], true, "{first}");
    let take = &first["take"];
    let pose = &first["pose"];
    assert_eq!(take["timeMs"], 1116.25);
    assert_eq!(pose["sampledTimeMs"], 883.75);
    assert_eq!(take["overrides"]["blink"], 0.);
    let meta: Value = serde_json::from_str(&rt.inspection_meta_json()).unwrap();
    let blink = meta["resolvedParams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "blink")
        .unwrap();
    assert_eq!(blink["source"], "host_override");
    assert_eq!(blink["value"], 0.);
    assert_eq!(take["variant"], "portrait");
    assert_eq!(pose["variantBasis"], "direction_variant:idle:sector_3");
    assert_eq!(pose["morphWeights"][0]["weight"], 0.);
    assert!(pose["morphWeights"][1]["weight"].as_f64().unwrap() > 0.99);
    let view = |rt: &mut VoxletEngineRuntime, actor, surface| {
        inspect(
            rt,
            json!({"op":"actorPoseForView","actorId":actor,"surfaceId":surface}),
        )
    };
    let echo = view(&mut rt, "echo", "hero_shell");
    assert_eq!(echo["morphWeights"][0]["weight"], 1.);
    assert_eq!(view(&mut rt, "hero_0", "extra")["morphWeights"], json!([]));
    let world = inspect(
        &mut rt,
        json!({"op":"actorPose","actorId":"hero_0","surfaceId":"hero_shell"}),
    );
    assert_eq!(world["morphWeights"][1]["weight"], 0.);
    let sim = rt.sim.as_ref().unwrap();
    let draw = sim.main_view_frame(rt.observed.as_ref().unwrap());
    let start =
        voxlet_gpu::morph::extract_surfel_morph_points_for(&sim.bundle, &draw, 0, "hero_shell", 2);
    assert_eq!(json!(start[0].pos), pose["samples"][0]["world"]);
    rt.receive_packet(r#"{"cmd":"orbitCamera","dyaw":-1,"dpitch":0}"#)
        .unwrap();
    assert_eq!(inspect(&mut rt, capture.clone()), first);
    rt.load_vxc_bytes(&bytes).unwrap();
    assert_eq!(inspect(&mut rt, capture.clone())["reason"], "noSample");
    let replay = |rt: &mut VoxletEngineRuntime, take: &Value, surface| {
        inspect(
            rt,
            json!({"op":"replayTake","actorId":"hero_0","surfaceId":surface,"take":take}),
        )
    };
    let after = replay(&mut rt, take, "hero_shell");
    assert_eq!(after["ok"], true, "{after}");
    assert_eq!(after["take"], *take);
    for key in [
        "samples",
        "bounds",
        "camera",
        "resolvedParams",
        "morphWeights",
        "viewDiagnostics",
        "variantBasis",
        "sampledTimeMs",
    ] {
        assert_eq!(after["pose"][key], pose[key], "{key}");
    }
    assert_eq!(
        view(&mut rt, "echo", "hero_shell")["morphWeights"][0]["weight"],
        0.25
    );
    for (key, bad) in [
        ("actorId", json!("echo")),
        ("overrides", json!({"blink":2})),
        ("overrides", json!({"missing":0})),
        ("timeMs", json!(-1)),
        ("clip", json!("missing")),
        ("variant", json!("idle")),
    ] {
        let mut invalid = take.clone();
        invalid[key] = bad;
        assert_eq!(replay(&mut rt, &invalid, "")["ok"], false);
        assert_eq!(inspect(&mut rt, capture.clone()), after);
    }
    let mut modified = take.clone();
    modified["timeMs"] = json!(700.);
    modified["overrides"] = json!({});
    modified["camera"]["target"] = json!([1., 2., 3.]);
    assert_eq!(
        replay(&mut rt, &modified, "absent")["reason"],
        "unknownSurface"
    );
    rt.step_and_render(0.).unwrap();
    assert_eq!(inspect(&mut rt, capture)["take"], *take);
    let cleared = replay(&mut rt, &modified, "hero_shell");
    assert_eq!(cleared["pose"]["resolvedParams"][0]["source"], "default");
    assert_eq!(cleared["pose"]["morphWeights"][0]["weight"], 0.25);
}

#[test]
fn take_rejects_unsaved_previews_and_capabilities_reflect_the_linked_compiler() {
    let caps: Value = serde_json::from_str(&VoxletEngineRuntime::inspect_json(
        None,
        r#"{"op":"capabilities"}"#,
    ))
    .unwrap();
    assert_eq!(caps["sparseMorphExport"], cfg!(feature = "native-compiler"));
    assert_eq!(caps["rigDriverExport"], cfg!(feature = "native-compiler"));
    assert_eq!(caps["replayTake"], true);
    let mut rt = VoxletEngineRuntime::new(64, 1);
    let mut world = build_two_actor_bundle();
    let mut alt = world.rigs[0].clips[0].clone();
    alt.id = "switch".into();
    world.rigs[0].clips.push(alt);
    rt.load_vxc_bytes(&world.encode_vxc().unwrap()).unwrap();
    rt.receive_packet(r#"{"cmd":"setBonePreview","actor_id":"actor_a","bone_id":"body_a","rotation_quat":[0,0,0,1]}"#).unwrap();
    rt.step_and_render(0.).unwrap();
    let capture = json!({"op":"captureTake","actorId":"actor_a"});
    assert_eq!(inspect(&mut rt, capture.clone())["reason"], "previewActive");
    rt.receive_packet(r#"{"cmd":"playActorClip","actor_id":"actor_a","clip_id":"switch"}"#)
        .unwrap();
    rt.step_and_render(24.).unwrap();
    assert_eq!(inspect(&mut rt, capture)["reason"], "transitionActive");
    let pose = inspect(
        &mut rt,
        json!({"op":"actorPoseForView","actorId":"actor_a"}),
    );
    assert_eq!(pose["transition"]["toClipId"], "switch");
    assert_eq!(
        inspect(&mut rt, json!({"op":"captureTake","actorId":"actor_b"}))["ok"],
        true
    );
}

#[test]
fn take_keeps_legacy_directional_playback_but_rejects_inferred_variants() {
    let mut world = build_surfel_bundle();
    for direction in ["front", "right", "back", "left"] {
        let mut clip = world.rigs[0].clips[0].clone();
        clip.id = format!("idle_{direction}");
        world.rigs[0].clips.push(clip);
    }
    let mut rt = VoxletEngineRuntime::new(64, 1);
    rt.load_vxc_bytes(&world.encode_vxc().unwrap()).unwrap();
    rt.step_and_render(0.).unwrap();
    let read = json!({"op":"actorPoseForView","actorId":"hero_0"});
    let pose = inspect(&mut rt, read.clone());
    assert!(pose["resolvedClipId"]
        .as_str()
        .unwrap()
        .starts_with("idle_"));
    let response = inspect(&mut rt, json!({"op":"captureTake","actorId":"hero_0"}));
    assert_eq!(response["reason"], "undeclaredVariant");
    let replay = inspect(
        &mut rt,
        json!({"op":"replayTake","actorId":"hero_0","take":{
            "clip":"idle","timeMs":300,"camera":pose["camera"],"overrides":{},"variant":pose["resolvedClipId"]
        }}),
    );
    assert_eq!(replay["reason"], "undeclaredVariant");
    assert_eq!(inspect(&mut rt, read), pose);
}

#[test]
fn empty_stage_schedules_a_burst_once_at_time_zero_and_has_no_geometry() {
    let mut rt = VoxletEngineRuntime::new(256, 1);
    rt.load_vxc_bytes(&build_two_actor_bundle().encode_vxc().unwrap())
        .unwrap();
    rt.load_empty_stage().unwrap();
    rt.receive_packet(r#"{"cmd":"spawnParticleBurst","count":12,"origin":[0,0,0],"speed":4,"spread":3.14,"lifetime_sec":1.2,"gravity":-1,"size":2,"color_rgba":[255,0,0,255],"end_color_rgba":[255,255,255,0],"emissive":1,"drag":0.1,"bounce":0}"#).unwrap();
    rt.step_deterministic(0.).unwrap();
    let frame = &rt.observed.as_ref().unwrap().frame;
    assert!(frame.card_instances.is_empty() && frame.brick_instances.is_empty());
    assert!(frame.surfel_instances.is_empty() && frame.layer_instances.is_empty());
    assert_eq!(frame.particle_bursts.len(), 1);
    assert_eq!(frame.time_ms, 0);
    rt.step_deterministic(0.).unwrap();
    assert!(rt
        .observed
        .as_ref()
        .unwrap()
        .frame
        .particle_bursts
        .is_empty());
}
