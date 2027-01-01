mod import;

use super::*;
use crate::media::storage::*;
use crate::media::{composite_linear, validate_media_asset};
use crate::pipelines::{
    run_registered_media_pipeline, MediaPipelineContext, PipelineArtifact, PipelineJobContext,
    PIPELINE_REGISTRY,
};
use ::image::{Rgba, RgbaImage};
use voxlet_format::media::*;

#[test]
fn nonzero_alpha_is_lossless_even_at_one_and_padding_clamps() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let src = tmp.0.join("sample.png");
    let out = tmp.0.join("layer.vxasset");
    let mut img = RgbaImage::new(8, 4);
    assert_eq!(tight_alpha_bbox_nonzero(&img, 0), None);
    img.put_pixel(2, 1, Rgba([216, 3, 29, 1]));
    img.put_pixel(3, 1, Rgba([9, 87, 22, 127]));
    img.put_pixel(5, 2, Rgba([1, 2, 3, 255]));
    save_rgba8(&src, &img).unwrap();
    let rect = tight_alpha_bbox_nonzero(&img, u32::MAX).unwrap();
    assert_eq!([rect.width, rect.height], [8, 4]);
    let a = dissect_hd_image(&src, &out, &HdImageOptions::default()).unwrap();
    assert!(validate_media_asset(&out).is_valid());
    assert_eq!(a.dominant_colors[0], [1, 2, 3]);
    let MediaPayload::Image(s) = a.payload else {
        panic!()
    };
    assert_eq!(
        s.rect,
        PixelRect {
            x: 2,
            y: 1,
            width: 4,
            height: 2
        }
    );
    let color = load_rgb8(&out.join(&s.color.unwrap().rel_path)).unwrap();
    let alpha = load_alpha8(&out.join(&s.alpha.unwrap().rel_path)).unwrap();
    assert_eq!(color.get_pixel(0, 0).0, [216, 3, 29]);
    assert_eq!(alpha.get_pixel(0, 0)[0], 1);
    assert_eq!(alpha.get_pixel(1, 0)[0], 127);
    assert_eq!(
        load_rgba8(&out.join("preview.png")).unwrap(),
        ::image::imageops::crop_imm(&img, 2, 1, 4, 2).to_image()
    );
    assert!(dissect_hd_image(&src, &out, &HdImageOptions::default()).is_err());
}

#[test]
fn native_registry_resolves_only_known_adapters_and_decodes_webp_and_jpeg() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let img = RgbaImage::from_pixel(19, 13, Rgba([200, 50, 40, 255]));
    img.save(tmp.0.join("img.webp")).unwrap();
    ::image::DynamicImage::ImageRgba8(img)
        .into_rgb8()
        .save(tmp.0.join("img.jpg"))
        .unwrap();
    for kind in ["image_hd", "video_hd", "sprite_dir", "mesh", "layers"] {
        assert_eq!(
            PIPELINE_REGISTRY.iter().filter(|s| s.kind == kind).count(),
            1
        );
    }
    let run = |id: &str, job: &serde_json::Value| {
        run_registered_media_pipeline(
            "image_hd",
            &MediaPipelineContext {
                job: PipelineJobContext {
                    id,
                    job,
                    base_dir: &tmp.0,
                    out_dir: &tmp.0,
                    limits: &Default::default(),
                },
                adapters: &[],
            },
        )
    };
    assert!(run(
        "bad",
        &serde_json::json!({"src":"img.webp","adapter_id":"not-registered","program":"unknown"})
    )
    .is_err());
    for (id, job, expected) in [
        (
            "webp",
            serde_json::json!({"src":"img.webp","adapter_id":"builtin_box","prompts":[{"frame":0,"bbox_xywh":[1,2,10,5]}]}),
            (10, 5),
        ),
        ("jpeg", serde_json::json!({"src":"img.jpg"}), (19, 13)),
    ] {
        let PipelineArtifact::Image { asset_dir } = run(id, &job).unwrap() else {
            panic!()
        };
        assert_eq!(
            load_rgba8(&asset_dir.join("preview.png"))
                .unwrap()
                .dimensions(),
            expected
        );
    }
}

#[test]
fn straight_color_is_linearized_then_premultiplied_once() {
    let src = [128, 0, 0, 128];
    let p = composite_linear(
        [0., 0., 1., 1.],
        src,
        ColorSpaceTag::Srgb,
        1.,
        BlendMode::Over,
    );
    assert!((p[0] - 0.10835).abs() < 0.0001);
    assert!((p[2] - 127. / 255.).abs() < 1e-6);
    assert_eq!(p[3], 1.);
    for mode in [BlendMode::Over, BlendMode::Add, BlendMode::Screen] {
        assert_eq!(
            composite_linear(p, [255, 255, 255, 0], ColorSpaceTag::Bt709, 1., mode),
            p
        );
    }
}

#[test]
fn bg_tolerance_keys_solid_white_background_and_bridges_to_rgba_frames() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let src = tmp.0.join("mascot.png");
    let out = tmp.0.join("mascot.vxasset");
    let mut img = RgbaImage::from_pixel(24, 24, Rgba([255, 255, 255, 255]));
    for y in 6..18 {
        for x in 8..16 {
            img.put_pixel(x, y, Rgba([230, 95, 65, 255]));
        }
    }
    save_rgba8(&src, &img).unwrap();

    let asset = dissect_hd_image(
        &src,
        &out,
        &HdImageOptions {
            id: "mascot".into(),
            entity_id: Some("voxkit".into()),
            bg_tolerance: Some(38.0),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(validate_media_asset(&out).is_valid());
    assert_eq!(asset.dominant_colors[0], [230, 95, 65]);
    assert_eq!(
        asset.provenance.adapter_id.as_deref(),
        Some("builtin_floodfill")
    );

    let (loaded, frames, fps) = load_vxasset_rgba_frames(&out).unwrap();
    assert_eq!(loaded.entity_id, "voxkit");
    assert_eq!(fps, None);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].dimensions(), (8, 12));
    assert_eq!(frames[0].get_pixel(4, 6).0, [230, 95, 65, 255]);
}

#[test]
fn named_segments_keep_canvas_pivots_and_require_unique_aligned_ownership() {
    use crate::entity::Representation;
    use serde_json::json;
    let import = |parts| {
        let input: LayerInput =
            serde_json::from_value(json!({"kind":"segments","parts":parts})).unwrap();
        input.from_hex("stage".into(), String::new(), [2, 1])
    };
    let root =
        json!({"id":"base","role":"root","image":"111111ff222222ff","pivot":[0,1],"tile_size":1});
    let child = json!({"id":"top","role":"detail","parent":"base","image":"0000000000000000","pivot":[1,0],"fill":"aaaaaaff00000000"});
    let art = import(json!([root, child])).unwrap();
    let Representation::Surface(model) = &art.candidate.representations["dots"] else {
        panic!()
    };
    assert_eq!(model.nodes["base"].offset, [-1., 0., -0.5]);
    assert_eq!(model.nodes["base.tile.1.0"].offset, [0.; 3]);
    assert_eq!(model.nodes["top"].offset, [1., -1.75, 1.]);
    assert_eq!(art.source_point_counts()["top"]["inferred"], 1);
    assert!(import(json!([root, root])).is_err());
    assert!(import(json!([child])).is_err());
    for (key, value) in [
        ("mask", json!("ffffffff")),
        ("tile_size", json!(0)),
        ("pivot", json!([1, 2])),
    ] {
        let mut bad = root.clone();
        bad[key] = value;
        assert!(import(json!([bad])).is_err());
    }
}
