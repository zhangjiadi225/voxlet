#![cfg(not(target_arch = "wasm32"))]

mod reference;

use image::{Rgba, RgbaImage};
use reference::{chart, compare, compose};
use voxlet_format::{
    ActorBehavior, BoneVisual, BundleMetadata, CameraPreset, LayerSampling, LayerTile, LiveLayer,
    LiveLayers, LoopMode, MotionClip3D, PixelCardAsset, RigBoneSpec, RigExtensions, RigTemplate,
    SceneActorSpec, SurfaceMode, VoxletWorldBundle,
};
use voxlet_gpu::{GpuError, VoxletGpuRenderer};
use voxlet_sim::{layers::LayerOverride, VoxletSimulation};

const W: u32 = 120;
const H: u32 = 32;
// Exercise a source camera smaller than the legacy 16-world-unit zoom floor.
const UNIT: f32 = 0.25;

fn scene(back: &RgbaImage, front: &RgbaImage) -> VoxletSimulation {
    let mut cards = Vec::new();
    let mut bones = Vec::new();
    let mut layers = Vec::new();
    for (name, image, sampling) in [
        ("back", back, LayerSampling::Nearest),
        ("front", front, LayerSampling::Linear),
    ] {
        cards.push(PixelCardAsset {
            id: name.into(),
            width: W as u16,
            height: H as u16,
            pivot_uv: [0., 0.],
            facing: Default::default(),
            frames: vec![],
            rgba_frames: vec![image.as_raw().clone()],
            card_palette: vec![],
            indexed_delta_frames: vec![],
        });
        layers.push(LiveLayer {
            bone_index: bones.len() as u16,
            pivot: [0., 0.],
            frames: vec![LayerTile {
                card_id: name.into(),
                origin: [0, 0],
            }],
            anchors: Default::default(),
            mask_bone: None,
            mask_only: false,
            sampling,
        });
        bones.push(RigBoneSpec {
            id: name.into(),
            parent_index: None,
            rest_offset: [0.; 3],
            rest_rotation_quat: [0., 0., 0., 1.],
            rest_scale: [1.; 3],
            visual: BoneVisual::Empty,
        });
    }
    let actor = |id: &str, x| SceneActorSpec {
        id: id.into(),
        role_tag: String::new(),
        rig_id: "shared".into(),
        initial_position: [x * UNIT, 0., 0.],
        initial_yaw: 0.,
        scale: 1.,
        surface_mode: SurfaceMode::Free3D,
        outline_group: 0,
        palette_remap: vec![],
        visual_overrides: vec![],
        behavior: ActorBehavior::Stationary {
            clip_id: "rest".into(),
            phase_offset_ms: 0,
        },
    };
    let rig = RigTemplate {
        id: "shared".into(),
        bones,
        clips: vec![MotionClip3D {
            id: "rest".into(),
            duration_ms: 1000,
            art_tick_hz: 0,
            mode: LoopMode::Hold,
            tracks: vec![],
        }],
        walk_reference_speed: 0.,
        sockets: vec![],
        extensions: Some(RigExtensions {
            live_layers: Some(LiveLayers {
                canvas: [W as u16, H as u16],
                world_height: H as f32 * UNIT,
                layers,
            }),
            ..Default::default()
        }),
    };
    let mut sim = VoxletSimulation::new(VoxletWorldBundle {
        meta: BundleMetadata {
            id: "layers".into(),
            title: String::new(),
            author: String::new(),
            description: String::new(),
        },
        camera_presets: vec![CameraPreset {
            target: [0., 0., H as f32 * UNIT * 0.5],
            yaw_rad: 0.,
            pitch_rad: 0.,
            ortho_height_voxels: H as f32 * UNIT,
            ..Default::default()
        }],
        cards,
        rigs: vec![rig],
        actors: vec![
            actor("left", -(W as f32) * 0.5),
            actor("right", W as f32 * 0.5),
        ],
        palette: Default::default(),
        environment: Default::default(),
        chunks: vec![],
        bricks: vec![],
        placed_cards: vec![],
        splines: vec![],
        director_cues: vec![],
        scroll_tour: vec![],
        surfels: vec![],
        surfel_bindings: vec![],
    });
    sim.transparent_bg = true;
    sim
}

#[test]
fn ordered_layers_match_linear_light_reference_and_clear_without_stale_pixels() {
    let mut gpu = match VoxletGpuRenderer::new_headless(1) {
        Err(GpuError::NoAdapter) => {
            eprintln!("no adapter, skipping live layer comparison");
            return;
        }
        result => result.unwrap(),
    };
    eprintln!("layer adapter: {:?}", gpu.adapter_info);
    // Use the chart's 20-pixel orange bands at alpha 0, 1, 127, 128, 254
    // and 255. Green under zero alpha must never bleed through blue stripes.
    let chart = chart();
    // The bottom rows interleave white stripes across disjoint drawings.
    // Filtering them separately before compositing would leave 25% gaps.
    let split_white = |opaque| Rgba([255, 255, 255, if opaque { 255 } else { 0 }]);
    let back = RgbaImage::from_fn(W, H, |x, y| {
        if y >= 24 {
            split_white(x % 2 == 1)
        } else {
            chart[(x, 50)]
        }
    });
    let front = RgbaImage::from_fn(W, H, |x, y| {
        if y >= 24 {
            split_white(x % 2 == 0)
        } else if x % 2 == 0 {
            Rgba([7, 32, 226, 128])
        } else {
            Rgba([0, 255, 0, 0])
        }
    });
    let mut sim = scene(&back, &front);
    gpu.try_upload_bundle(&sim.bundle).unwrap();
    let mut check = |sim: &mut VoxletSimulation, left: &RgbaImage, right: &RgbaImage| {
        let (w, h) = left.dimensions();
        let expected = RgbaImage::from_fn(2 * w, h, |x, y| {
            if x < w {
                left[(x, y)]
            } else {
                right[(x - w, y)]
            }
        });
        let frame = sim.evaluate_snapshot();
        let (bytes, stats) = gpu
            .render_rgba8_frame(&sim.bundle, &frame, 2 * w, h)
            .unwrap();
        assert_eq!(stats.card_instances, frame.layer_instances.len());
        let actual = RgbaImage::from_raw(2 * w, h, bytes).unwrap();
        let delta = compare(&expected, &actual, [1; 4]);
        if let Some(p) = delta.first {
            panic!(
                "at {p:?}: {:?} vs {:?}, peak {:?}, count {}, map {:?}",
                actual[p], expected[p], delta.peak, delta.count, delta.map[p]
            );
        }
        eprintln!(
            "{}x{h}, {} layers, peak {:?}",
            2 * w,
            stats.card_instances,
            delta.peak
        );
    };
    let native = compose((W, H), [0; 4], &[(&back, [0.; 2]), (&front, [0.; 2])]);
    check(&mut sim, &native, &native);

    // Above the white rows each 2x2 footprint has a constant background and two blue texels.
    // Source-over therefore reduces exactly to blue at half its coverage.
    let reduced_back = RgbaImage::from_fn(W / 2, H / 2, |x, y| back[(2 * x, 2 * y)]);
    let reduced_front = RgbaImage::from_fn(W / 2, H / 2, |_, y| {
        if 2 * y >= 24 {
            Rgba([255; 4])
        } else {
            Rgba([7, 32, 226, 64])
        }
    });
    let reduced = compose(
        (W / 2, H / 2),
        [0; 4],
        &[(&reduced_back, [0.; 2]), (&reduced_front, [0.; 2])],
    );
    check(&mut sim, &reduced, &reduced);

    let hide = Some(LayerOverride {
        hidden: Some(true),
        ..Default::default()
    });
    sim.set_layer_override("left", "front", hide).unwrap();
    let uncovered = compose((W, H), [0; 4], &[(&back, [0.; 2])]);
    check(&mut sim, &uncovered, &native);

    // A sub-half-pixel shift preserves nearest pixels. The foreground must
    // instead interpolate coverage and colour at the half-texel boundary.
    for (part, dx) in [("back", 0.375), ("front", 0.5)] {
        sim.set_layer_override(
            "right",
            part,
            Some(LayerOverride {
                dx,
                ..Default::default()
            }),
        )
        .unwrap();
    }
    let shifted = compose((W, H), [0; 4], &[(&back, [0.; 2]), (&front, [0.5, 0.])]);
    check(&mut sim, &uncovered, &shifted);

    for (actor, part) in [("left", "back"), ("right", "front"), ("right", "back")] {
        sim.set_layer_override(actor, part, hide).unwrap();
    }
    let blank = RgbaImage::new(W, H);
    check(&mut sim, &blank, &blank);
}
