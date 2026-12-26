use std::fs;

use image::{Rgba, RgbaImage};
use voxlet_compiler::{
    compile_scene_file, load_asset_pack,
    media::storage::ScratchDir,
    pipelines::sprite::{import_hand_drawn_to_pack, HandDrawnOptions},
    AssetPackManifest,
};
use voxlet_format::{VoxletAssetPack, VoxletLimits, VoxletWorldBundle};

fn options() -> HandDrawnOptions<'static> {
    HandDrawnOptions {
        id: "drawing",
        grid: None,
        fps: 6.0,
        world_height_voxels: 24.0,
    }
}

#[test]
fn still_keeps_empty_canvas_and_hidden_colors_even_with_a_sibling_manifest() {
    let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let src = dir.path().join("drawing.png");
    let out = dir.path().join("out");
    let blank = RgbaImage::from_pixel(20, 9, Rgba([95, 182, 10, 0]));
    blank.save(&src).unwrap();
    fs::write(src.with_extension("json"), b"not a sprite manifest").unwrap();
    let report = import_hand_drawn_to_pack(&src, &out, None, &options()).unwrap();
    assert_eq!(report.frame_size, [20, 9]);
    assert_eq!(report.detected_bg_rgb, None);
    let card = &load_asset_pack(&out, &VoxletLimits::default())
        .unwrap()
        .cards[0];
    assert_eq!(card.rgba_frames, [blank.into_raw()]);
}

#[test]
fn hand_drawn_four_frames_survive_pack_and_scene_without_indexing() {
    let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let src = dir.path().join("drawing.png");
    let pack_dir = dir.path().join("pack");
    let scene_dir = dir.path().join("scene");
    // Each quadrant has 512 distinct opaque colors plus a soft alpha ramp.
    let sample = |x: u32, y: u32, frame: u32| {
        let alpha = [0, 1, 127, 128, 254, 255];
        Rgba([x as u8, y as u8, frame as u8, alpha[(y as usize).min(5)]])
    };
    let sheet = RgbaImage::from_fn(64, 42, |x, y| sample(x % 32, y % 21, x / 32 + 2 * (y / 21)));
    let expected: Vec<_> = (0..4)
        .map(|i| RgbaImage::from_fn(32, 21, |x, y| sample(x, y, i)).into_raw())
        .collect();
    let mut encoder = png::Encoder::new(fs::File::create(&src).unwrap(), 64, 42);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&sheet)
        .unwrap();
    let opts = HandDrawnOptions {
        grid: Some((2, 2)),
        ..options()
    };
    let report = import_hand_drawn_to_pack(&src, &pack_dir, Some(&scene_dir), &opts).unwrap();
    assert_eq!((report.frame_count, report.frame_size), (4, [32, 21]));
    let limits = VoxletLimits::default();
    let manifest_path = pack_dir.join("pack.json");
    let mut manifest: AssetPackManifest =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.cards[0].indexed_delta, Some(false));
    assert_eq!(manifest.meta.license, "NOASSERTION");
    let pack = load_asset_pack(&pack_dir, &limits).unwrap();
    let reopened = VoxletAssetPack::decode_vxpack(&pack.encode_vxpack().unwrap(), &limits).unwrap();
    let world = compile_scene_file(&scene_dir.join("scene.json"), &limits).unwrap();
    let decoded = VoxletWorldBundle::decode_vxc(&world.encode_vxc().unwrap(), &limits).unwrap();
    for card in [&pack.cards[0], &reopened.cards[0], &decoded.cards[0]] {
        assert_eq!(card.codec_name(), "rgba8");
        assert_eq!(
            (card.width, card.height, card.pivot_uv),
            (32, 21, [0.5, 0.0])
        );
        for (i, pixels) in expected.iter().enumerate() {
            assert_eq!(card.decode_true_color_frame_rgba(i).unwrap(), *pixels);
        }
    }
    // The identical PNG files still take the pre-existing automatic codec
    // when the explicit opt-out is absent.
    manifest.cards[0].indexed_delta = None;
    fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let legacy = load_asset_pack(&pack_dir, &limits).unwrap();
    let legacy = VoxletAssetPack::decode_vxpack(&legacy.encode_vxpack().unwrap(), &limits).unwrap();
    assert_eq!(legacy.cards[0].codec_name(), "indexed-delta-256");
    assert_eq!(legacy.cards[0].frame_count(), 4);
}

#[test]
fn invalid_canvases_grids_and_color_are_rejected_before_output() {
    let dir = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let src = dir.path().join("bad.png");
    let out = dir.path().join("pack");
    let rejects = |grid, reason: &str| {
        let opts = HandDrawnOptions { grid, ..options() };
        let err = import_hand_drawn_to_pack(&src, &out, None, &opts)
            .unwrap_err()
            .to_string();
        assert!(err.contains("bad.png") && err.contains(reason), "{err}");
        assert!(!out.exists());
    };
    RgbaImage::new(65_536, 1).save(&src).unwrap();
    rejects(None, "limits");
    RgbaImage::new(5, 5).save(&src).unwrap();
    rejects(Some((2, 1)), "grid");
    rejects(Some((0, 1)), "grid");
    image::RgbImage::new(5, 5).save(&src).unwrap();
    rejects(None, "RGBA8");
    let mut encoder = png::Encoder::new(fs::File::create(&src).unwrap(), 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_source_gamma(png::ScaledFloat::new(1.0));
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[0; 4])
        .unwrap();
    rejects(None, "sRGB");
}
