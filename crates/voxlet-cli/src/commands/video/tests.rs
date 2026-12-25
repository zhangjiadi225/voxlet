use crate::commands;
use image::{Rgba, RgbaImage};
use serde_json::{json, Value};
use std::path::Path;
use voxlet_compiler::{
    media::storage::{read_json, save_rgba8, write_json, ScratchDir},
    pipelines::video::{ingest_frames_as_video_project, IngestOptions},
};
use voxlet_format::media::{MediaAsset, MediaTimeBase};

fn run(args: &[&str]) -> Result<(), String> {
    commands::dispatch(
        args[0],
        &args[1..].iter().map(|v| (*v).into()).collect::<Vec<_>>(),
    )
}

#[test]
fn image_and_batch_dispatch_native_artifacts_and_check_all_planes() {
    let stage = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = stage.path();
    let still = root.join("layer.png");
    let img = RgbaImage::from_pixel(7, 5, Rgba([173, 160, 137, 20]));
    save_rgba8(&still, &img).unwrap();
    let asset = root.join("still.vxasset");
    run(&[
        "image",
        "dissect",
        still.to_str().unwrap(),
        "--out",
        asset.to_str().unwrap(),
        "--entity",
        "detail",
        "--tag",
        "a",
        "--tag",
        "b",
    ])
    .unwrap();
    let path = asset.join("asset.json");
    run(&["check", path.to_str().unwrap()]).unwrap();
    let data: MediaAsset = read_json(&path).unwrap();
    assert_eq!(data.tags, ["a", "b"]);
    assert_eq!(data.entity_id, "detail");
    assert_eq!(
        image::open(asset.join(data.preview_rel_path))
            .unwrap()
            .into_rgba8(),
        img
    );
    let manifest = root.join("batch.json");
    let output = root.join("output");
    write_json(&manifest,&json!({"jobs":[{"id":"detail","kind":"image_hd","src":"layer.png","adapter_id":"builtin-luma"}]})).unwrap();
    run(&[
        "batch",
        manifest.to_str().unwrap(),
        "--out",
        output.to_str().unwrap(),
    ])
    .unwrap();
    let result: Value = read_json(&output.join("factory-report.json")).unwrap();
    assert_eq!(result["jobs"][0]["frames"], 1);
    assert_eq!(result["jobs"][0]["vxc_bytes"], 0);
    let published = Path::new(result["jobs"][0]["media_dir"].as_str().unwrap());
    assert!(published.join("asset.json").exists());
    assert!(!output.join("bundles/detail.vxc").exists());
    std::fs::remove_file(asset.join("alpha/f_00000.png")).unwrap();
    assert!(run(&["check", asset.to_str().unwrap()]).is_err());
}

#[test]
fn annotated_shot_can_be_reviewed_and_promoted_as_an_explicit_slice() {
    let stage = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let p = stage.path().join("clip.vxvideo");
    let dir = p.to_str().unwrap();
    let frame = RgbaImage::from_pixel(7, 5, Rgba([180, 170, 145, 255]));
    ingest_frames_as_video_project(
        &[frame.clone(), frame],
        &p,
        MediaTimeBase {
            num: 1001,
            den: 30000,
        },
        &IngestOptions::default(),
    )
    .unwrap();
    let shot = "shot_0000";
    let sheet = p.join("sheet.png");
    run(&[
        "video",
        "review",
        dir,
        "--shot",
        shot,
        "--out",
        sheet.to_str().unwrap(),
    ])
    .unwrap();
    assert!(sheet.with_extension("json").exists());
    let annotations = p.join("targets.json");
    write_json(&annotations,&json!([{"track_id":"item","entity_id":"object","label":"detail","kind":"subject","blend":"over",
        "prompts":[{"frame":0,"bbox_xywh":[0,0,4,4]}]}])).unwrap();
    run(&[
        "video",
        "annotate",
        dir,
        "--file",
        annotations.to_str().unwrap(),
    ])
    .unwrap();
    run(&[
        "video",
        "extract",
        dir,
        "--shot",
        shot,
        "--adapter",
        "builtin-box",
        "--anchor",
        "bottom-center",
    ])
    .unwrap();
    run(&["check", p.join("project.json").to_str().unwrap()]).unwrap();
    let slices = p.join("slices.json");
    write_json(
        &slices,
        &json!({"slices":[{"asset_id":"segment","track_id":"item","shot_id":shot,
        "frame_range":[1,2],"tags":["test"],"action_name":"hold"}]}),
    )
    .unwrap();
    let library = stage.path().join("catalog.vxlib");
    let lib = library.to_str().unwrap();
    run(&[
        "video",
        "promote",
        dir,
        "--library",
        lib,
        "--slices",
        slices.to_str().unwrap(),
    ])
    .unwrap();
    run(&["check", lib]).unwrap();
    run(&[
        "video",
        "search",
        lib,
        "--entity",
        "object",
        "--kind",
        "character_clip",
        "--tag",
        "test",
        "--action",
        "hold",
        "--json",
    ])
    .unwrap();
    let asset: MediaAsset = read_json(&library.join("assets/segment.vxasset/asset.json")).unwrap();
    assert_eq!(asset.samples().len(), 1);
    assert_eq!(asset.samples()[0].anchor_px, [2., 4.]);
    assert_eq!(asset.provenance.source_frame_range, Some([1, 2]));
}
