use super::*;
use serde_json::json;
use voxlet_format::media::*;

fn project() -> VideoProject {
    let tb = MediaTimeBase { num: 1, den: 1000 };
    let stamps = vec![
        FrameStamp {
            frame_id: 0,
            pts: 7,
            duration: 40,
        },
        FrameStamp {
            frame_id: 1,
            pts: 47,
            duration: 70,
        },
        FrameStamp {
            frame_id: 2,
            pts: 117,
            duration: 30,
        },
    ];
    let track = |id: &str, order: Vec<OrderKeyframe>| VideoLayerTrack {
        id: id.into(),
        entity_id: "entity".into(),
        kind: LayerKind::Subject,
        blend: BlendMode::Over,
        order,
        particle: None,
        adapters: Default::default(),
        samples: (0..3)
            .map(|i| {
                let mut s = LayerSample::occluded(i);
                if i != 2 {
                    s.rect = PixelRect {
                        x: i as i32,
                        y: 0,
                        width: 2,
                        height: 2,
                    };
                    s.visibility = Visibility::Partial;
                    s.color = Some(BlobRef {
                        rel_path: format!("color/{i}.png"),
                        sha256: None,
                        width: 2,
                        height: 2,
                    });
                }
                s
            })
            .collect(),
    };
    VideoProject {
        schema_version: 1,
        id: "p".into(),
        revision: 1,
        source: SourceMediaMeta {
            src_path: "s".into(),
            width: 3,
            height: 2,
            time_base: tb,
            frame_count: 3,
            duration_us: 140000,
            color_space: ColorSpaceTag::Bt709,
            audio_tracks: 0,
            r_frame_rate: None,
            avg_frame_rate: None,
        },
        canvas: [3, 2],
        time_base: tb,
        frames: stamps,
        audio: vec![],
        annotations: vec![],
        correction_mode: None,
        shots: vec![ShotSpec {
            id: "shot".into(),
            start_frame: 0,
            end_frame: 3,
            keyframe_id: 1,
        }],
        layers: vec![
            track(
                "a",
                vec![
                    OrderKeyframe {
                        frame_id: 0,
                        z_order: -1,
                    },
                    OrderKeyframe {
                        frame_id: 1,
                        z_order: 1,
                    },
                ],
            ),
            track("b", vec![]),
        ],
        edits: vec![MediaEdit::LayerVisibility {
            layer_id: "b".into(),
            visible: false,
        }],
    }
}

fn field() -> ParticleFieldState {
    ParticleFieldState {
        layer_id: "a".into(),
        amount: 0.25,
        origin_px: [1.0, 1.0],
        displacement_px: 4.,
        radius_px: 2.,
        start_pts: 47,
        seed: 2,
        effect: FieldEffect::Vortex,
    }
}

#[test]
fn packets_roundtrip_with_typescript_wire_names() {
    let protocol = include_str!("../../../../packages/protocol/src/index.ts");
    let media = protocol
        .split_once("export interface VoxletParticleFieldState")
        .unwrap()
        .1
        .split_once("export type VoxletEngineEvent")
        .unwrap()
        .0;
    assert!(media.contains("VoxletRuntimePacket = VoxletHostPacket | VoxletMediaPacket"));
    let cases = [
        json!({"cmd":"seekMediaFrame","frame_id":1}),
        json!({"cmd":"setLayerTransform","layer_id":"a","transform_2d":[1.0,0.0,0.0,1.0,1.0,0.0],"opacity":0.5}),
        json!({"cmd":"setLayerVisible","layer_id":"a","visible":false}),
        json!({"cmd":"setParticleField","field":{"layer_id":"a","amount":0.25,"origin_px":[1.0,1.0],"displacement_px":4.0,"radius_px":2.0,"start_pts":47,"seed":2,"effect":"vortex"}}),
        json!({"cmd":"restoreReconstruction","mode":"source_reference"}),
    ];
    for v in cases {
        let pkt: MediaPacket = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(serde_json::to_value(pkt).unwrap(), v);
        assert!(media.contains(&format!("cmd: '{}'", v["cmd"].as_str().unwrap())));
        for key in v.as_object().unwrap().keys().chain(
            v.get("field")
                .and_then(|f| f.as_object())
                .into_iter()
                .flat_map(|o| o.keys()),
        ) {
            assert!(media.contains(&format!("{key}:")) || media.contains(&format!("{key}?:")));
        }
        assert!(serde_json::from_value::<crate::packet::HostPacket>(v).is_err());
    }
}

#[test]
fn exact_seek_order_occlusion_fields_and_restore_are_deterministic() {
    let mut sim = MediaSessionSim::new(project()).unwrap();
    let base = sim.evaluate();
    assert_eq!(base.pts, 7);
    assert_eq!(base.layers[0].layer_id, "a");
    assert!(!base.layers[1].visible);
    sim.apply_packet(MediaPacket::SetParticleField { field: field() })
        .unwrap();
    assert!(sim.evaluate().fields.is_empty());
    sim.apply_packet(MediaPacket::SetLayerTransform {
        layer_id: "a".into(),
        transform_2d: [1., 0., 0., 1., 3., 4.],
        opacity: 0.75,
    })
    .unwrap();
    sim.apply_packet(MediaPacket::SeekMediaFrame { frame_id: 1 })
        .unwrap();
    let at_one = sim.evaluate();
    assert_eq!(at_one.pts, 47);
    assert_eq!(at_one.layers[1].layer_id, "a");
    assert_eq!(at_one.layers[1].opacity, 0.75);
    assert_eq!(at_one.layers[1].transform_2d[4], 3.);
    assert_eq!(at_one.fields[0].mix_factor, 0.15625);
    sim.apply_packet(MediaPacket::SeekMediaFrame { frame_id: 2 })
        .unwrap();
    assert_eq!(sim.pts(), 117);
    assert!(sim.evaluate().layers.is_empty() && sim.evaluate().fields.is_empty());
    sim.apply_packet(MediaPacket::SeekMediaFrame { frame_id: 1 })
        .unwrap();
    assert_eq!(sim.evaluate(), at_one);
    sim.apply_packet(MediaPacket::SetLayerVisible {
        layer_id: "a".into(),
        visible: false,
    })
    .unwrap();
    assert!(sim.evaluate().fields.is_empty());
    sim.apply_packet(MediaPacket::RestoreReconstruction {
        mode: ReconstructionMode::SourceReference,
    })
    .unwrap();
    assert!(sim.evaluate().layers.is_empty());
    sim.apply_packet(MediaPacket::SeekMediaFrame { frame_id: 0 })
        .unwrap();
    sim.apply_packet(serde_json::from_value(json!({"cmd":"restoreReconstruction"})).unwrap())
        .unwrap();
    assert_eq!(sim.evaluate(), base);
}

#[test]
fn invalid_commands_leave_frame_intact() {
    let mut sim = MediaSessionSim::new(project()).unwrap();
    let before = sim.evaluate();
    for packet in [
        MediaPacket::SeekMediaFrame { frame_id: 3 },
        MediaPacket::SetLayerVisible {
            layer_id: "missing".into(),
            visible: false,
        },
        MediaPacket::SetParticleField {
            field: ParticleFieldState {
                amount: f32::NAN,
                ..field()
            },
        },
        MediaPacket::SetLayerTransform {
            layer_id: "a".into(),
            transform_2d: [f32::INFINITY; 6],
            opacity: 0.5,
        },
    ] {
        assert!(sim.apply_packet(packet).is_err());
        assert_eq!(before, sim.evaluate());
    }
}

#[test]
fn standalone_clip_uses_stable_anchor_canvas_and_needs_no_project() {
    let mut p = project();
    let mut samples = p.layers.remove(0).samples;
    samples[0].rect.x = -1;
    samples[1].rect.x = -2;
    let asset = MediaAsset {
        schema_version: 1,
        id: "asset".into(),
        revision: 1,
        entity_id: "e".into(),
        kind: MediaAssetKind::EffectClip,
        tags: vec![],
        dominant_colors: vec![],
        preview_rel_path: "preview.png".into(),
        payload: MediaPayload::Clip(MediaClip {
            time_base: p.time_base,
            frames: p.frames,
            samples,
            action_name: "action".into(),
            facing: "left".into(),
            loopable: false,
            layer_kind: LayerKind::Effect,
            blend: BlendMode::Screen,
            color_space: ColorSpaceTag::Bt709,
        }),
        particle: None,
        quality: AssetQuality {
            status: QualityStatus::Reviewed,
            mean_confidence: 1.,
            psnr_db: None,
            ssim: None,
        },
        provenance: Default::default(),
    };
    let mut sim = MediaSessionSim::from_asset(asset).unwrap();
    assert_eq!(sim.evaluate().canvas, [3, 2]);
    assert_eq!(sim.evaluate().layers[0].sample.rect.x, 1);
    sim.apply_packet(MediaPacket::SeekMediaFrame { frame_id: 1 })
        .unwrap();
    let frame = sim.evaluate();
    assert_eq!(frame.layers[0].sample.rect.x, 0);
    assert_eq!(frame.layers[0].blend, BlendMode::Screen);
    assert!(sim
        .apply_packet(MediaPacket::RestoreReconstruction {
            mode: ReconstructionMode::SourceReference
        })
        .is_err());
}
