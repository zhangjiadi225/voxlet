use super::*;
use crate::media::storage::*;
use crate::media::{
    validate_asset_library, validate_media_asset, validate_video_project, AnchorMode,
};
use image::{GrayImage, Luma, Rgba, RgbaImage};
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;
use voxlet_format::media::*;

fn project(root: &Path) -> VideoProject {
    let dark = RgbaImage::from_pixel(8, 4, Rgba([0, 0, 0, 255]));
    let light = RgbaImage::from_pixel(8, 4, Rgba([255; 4]));
    ingest_frames_as_video_project(
        &[dark.clone(), dark, light.clone(), light],
        root,
        MediaTimeBase { num: 1, den: 25 },
        &IngestOptions::default(),
    )
    .unwrap()
}

fn target(id: &str) -> AnnotationTarget {
    AnnotationTarget {
        track_id: id.into(),
        entity_id: format!("{id}_entity"),
        label: id.into(),
        kind: LayerKind::Subject,
        blend: BlendMode::Over,
        prompts: [0, 2]
            .map(|frame| AnnotationPrompt {
                frame,
                bbox_xywh: Some([2, 1, 4, 2]),
                ..Default::default()
            })
            .into(),
    }
}

#[test]
fn cuts_are_half_open_and_sheet_maps_only_thumbnail_pixels() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.0.join("project.vxvideo");
    let p = project(&root);
    assert_eq!(
        p.shots
            .iter()
            .map(|s| (s.start_frame, s.end_frame))
            .collect::<Vec<_>>(),
        [(0, 2), (2, 4)]
    );
    assert_eq!(p.source.duration_us, 160000);
    assert!(validate_video_project(&root).is_valid());
    let out = tmp.0.join("review.png");
    let sheet =
        render_review_contact_sheet(&root, ShotOrRange::Shot(&p.shots[1].id), &out).unwrap();
    assert_eq!(
        sheet,
        read_json::<ReviewSheet>(&out.with_extension("json")).unwrap()
    );
    assert_eq!(sheet.cells.len(), 2);
    let cell = &sheet.cells[1];
    assert_eq!(cell.frame_id, 3);
    let r = cell.sheet_rect;
    assert_eq!(
        cell.canvas_point([r.x as u32 + r.width / 2, r.y as u32 + r.height / 2]),
        Some([4, 2])
    );
    assert_eq!(cell.canvas_point([r.x as u32, r.y as u32 + r.height]), None);
    assert!(render_review_contact_sheet(&root, ShotOrRange::Range(2..5), &out).is_err());
}

#[test]
fn shot_and_track_rework_is_local_and_opaque_black_can_be_occluded() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.0.join("p");
    let mut p = project(&root);
    p.annotations = vec![target("a"), target("b")];
    write_json(&root.join("project.json"), &p).unwrap();
    let before = extract_video_layers(
        &root,
        &[],
        &BuiltinBoxGrabAdapter,
        &ExtractOptions {
            anchor: AnchorMode::BottomCenter,
            ..Default::default()
        },
    )
    .unwrap();
    let s = &before.layers[0].samples[0];
    assert_eq!(s.anchor_px, [2., 2.]);
    assert_eq!(
        s.rect,
        PixelRect {
            x: 2,
            y: 1,
            width: 4,
            height: 2
        }
    );
    let after = extract_video_layers(
        &root,
        &[p.shots[0].id.clone()],
        &BuiltinLumaMatteAdapter,
        &ExtractOptions {
            track_ids: vec!["a".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(after.revision, p.revision + 2);
    assert_eq!(after.layers[1], before.layers[1]);
    assert_eq!(after.layers[0].samples[2..], before.layers[0].samples[2..]);
    assert_eq!(after.layers[0].samples[0].visibility, Visibility::Occluded);
    assert!(after.layers[0].samples[0].color.is_none());
    assert_eq!(after.layers[0].adapters[&p.shots[1].id].id, "builtin_box");
    assert_eq!(after.layers[0].adapters[&p.shots[0].id].id, "builtin_luma");
    assert_eq!(
        read_json::<VideoProject>(&root.join("project.json")).unwrap(),
        after
    );
    assert!(validate_video_project(&root).is_valid());
}

struct PlateAdapter;

impl VideoAdapter for PlateAdapter {
    fn id(&self) -> &str {
        "plate"
    }
    fn run(&self, req: &AdapterRequest<'_>) -> io::Result<AdapterResult> {
        let mut result = BuiltinBoxGrabAdapter.run(req)?;
        let mut alpha = GrayImage::from_pixel(8, 4, Luma([255]));
        alpha.put_pixel(2, 1, Luma([1]));
        save_alpha8(&req.output_dir.join("a.png"), &alpha)?;
        save_rgba8(
            &req.output_dir.join("e.png"),
            &RgbaImage::from_pixel(8, 4, Rgba([90, 10, 4, 255])),
        )?;
        for f in &mut result.frames {
            f.alpha = Some("a.png".into());
            f.foreground = Some("e.png".into());
            f.emission = Some("e.png".into());
            f.background = Some("e.png".into());
            f.confidence = 0.8;
        }
        Ok(result)
    }
}

#[test]
fn promoted_clip_and_plate_are_searchable_without_source_and_include_every_channel() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.0.join("p.vxvideo");
    let lib = tmp.0.join("out.vxlib");
    let p = project(&root);
    let shot_id = p.shots[1].id.clone();
    let mut t = target("a");
    t.kind = LayerKind::Effect;
    t.blend = BlendMode::Add;
    let mut p = extract_video_layers(
        &root,
        std::slice::from_ref(&shot_id),
        &PlateAdapter,
        &ExtractOptions {
            targets: vec![t],
            ..Default::default()
        },
    )
    .unwrap();
    let track = &mut p.layers[0];
    let s = &mut track.samples[0];
    s.depth = s.alpha.clone();
    s.flow = s.color.clone();
    track.particle = Some(ParticleFieldSpec {
        seed: 0,
        radius_px: 2.,
        opacity: 1.,
        sampling: ParticleSampling::Stride(2),
        mask: s.alpha.clone(),
    });
    write_json(&root.join("project.json"), &p).unwrap();
    let slice = ReviewedSlice {
        asset_id: "clip".into(),
        track_id: "a".into(),
        shot_id: shot_id.clone(),
        tags: vec!["blue".into(), "small".into()],
        action_name: "turn".into(),
        facing: "left".into(),
        ..Default::default()
    };
    let opts = PromoteOptions {
        slices: vec![
            slice,
            ReviewedSlice {
                asset_id: "bg".into(),
                track_id: "a.background".into(),
                shot_id,
                ..Default::default()
            },
        ],
    };
    let dirs = promote_assets_to_library(&root, &lib, &opts).unwrap();
    assert!(promote_assets_to_library(&root, &lib, &opts).is_err());
    fs::remove_dir_all(&root).unwrap();
    let report = validate_asset_library(&lib);
    assert!(report.is_valid(), "{:?}", report.errors);
    assert_eq!(rebuild_asset_catalog(&lib).unwrap().assets.len(), 2);
    let a: MediaAsset = read_json(&dirs[0].join("asset.json")).unwrap();
    assert_eq!(a.provenance.source_frame_range, Some([2, 4]));
    let MediaPayload::Clip(c) = a.payload else {
        panic!()
    };
    assert_eq!(c.blend, BlendMode::Add);
    assert_eq!(
        c.frames[0],
        FrameStamp {
            frame_id: 0,
            pts: 0,
            duration: 1
        }
    );
    let s = &c.samples[0];
    assert_eq!(s.blobs().count(), 5);
    assert_eq!(s.rect.x, -(s.anchor_px[0].round() as i32));
    let alpha = dirs[0].join(&s.alpha.as_ref().unwrap().rel_path);
    assert_eq!(load_alpha8(&alpha).unwrap().get_pixel(0, 0)[0], 1);
    let query = AssetQuery {
        entity_id: Some("a_entity".into()),
        kind: Some(MediaAssetKind::EffectClip),
        tags: vec!["small".into()],
        action: Some("turn".into()),
        facing: Some("left".into()),
    };
    assert_eq!(search_asset_library(&lib, &query).unwrap()[0].id, "clip");
    assert!(search_asset_library(
        &lib,
        &AssetQuery {
            facing: Some("right".into()),
            ..query
        }
    )
    .unwrap()
    .is_empty());
    fs::remove_file(alpha).unwrap();
    assert!(!validate_media_asset(&dirs[0]).is_valid());
    assert!(!validate_asset_library(&lib).is_valid());
}

struct BadAdapter(u8);
impl VideoAdapter for BadAdapter {
    fn id(&self) -> &str {
        "bad"
    }
    fn run(&self, req: &AdapterRequest<'_>) -> io::Result<AdapterResult> {
        let mut result = BuiltinBoxGrabAdapter.run(req)?;
        let f = &mut result.frames[0];
        match self.0 {
            0 => f.mask = Some("../outside.png".into()),
            1 => f.confidence = f32::NAN,
            2 => f.frame_id = req.shot.end_frame,
            3 => f.foreground = Some("missing.png".into()),
            4 => save_alpha8(
                &req.output_dir.join(f.mask.as_ref().unwrap()),
                &GrayImage::new(1, 1),
            )?,
            5 => result.protocol = "voxlet.video.adapter/2".into(),
            6 => f.foreground.clone_from(&f.mask),
            _ => {
                result.frames.pop();
            }
        }
        Ok(result)
    }
}

#[test]
fn malformed_adapter_outputs_cannot_publish_partial_rework() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.0.join("p");
    project(&root);
    let before = extract_video_layers(
        &root,
        &[],
        &BuiltinBoxGrabAdapter,
        &ExtractOptions {
            targets: vec![target("a")],
            ..Default::default()
        },
    )
    .unwrap();
    for n in 0..8 {
        assert!(
            extract_video_layers(&root, &[], &BadAdapter(n), &ExtractOptions::default()).is_err()
        );
        assert_eq!(
            read_json::<VideoProject>(&root.join("project.json")).unwrap(),
            before
        );
    }
    assert!(validate_video_project(&root).is_valid());
}

#[test]
fn validator_rejects_schema_pts_rect_shot_audio_and_unsafe_paths() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.0.join("p");
    project(&root);
    let p = extract_video_layers(
        &root,
        &[],
        &BuiltinBoxGrabAdapter,
        &ExtractOptions {
            targets: vec![target("a")],
            ..Default::default()
        },
    )
    .unwrap();
    for n in 0..6 {
        let mut broken = p.clone();
        match n {
            0 => broken.schema_version = 2,
            1 => broken.frames[1].pts = 0,
            2 => broken.shots[0].keyframe_id = 2,
            3 => broken.layers[0].samples[0].rect.x = 6,
            4 => {
                broken.layers[0].samples[0].color.as_mut().unwrap().rel_path =
                    "../source.png".into()
            }
            _ => {
                broken.source.audio_tracks = 1;
                broken.audio.push(AudioTrackSpec {
                    id: "master".into(),
                    rel_path: "source/audio/master.wav".into(),
                    sample_rate: 48000,
                    channels: 2,
                    start_pts: 2,
                    duration_samples: 3841,
                });
            }
        }
        write_json(&root.join("project.json"), &broken).unwrap();
        let report = validate_video_project(&root);
        assert!(!report.is_valid());
        if n == 5 {
            assert!(report.errors[0].contains("audio bounds"));
        }
    }
}

#[test]
fn ffmpeg_ingest_keeps_stream_rate_and_trims_pcm_to_explicit_frame_cap() {
    if ["ffmpeg", "ffprobe"]
        .iter()
        .any(|bin| Command::new(bin).arg("-version").output().is_err())
    {
        return;
    }
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let src = tmp.0.join("source.mp4");
    let video = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=white:s=16x12:r=5:d=1",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=mono:d=1",
            "-c:v",
            "mpeg4",
            "-c:a",
            "aac",
        ])
        .arg(&src)
        .output()
        .unwrap();
    assert!(
        video.status.success(),
        "{}",
        String::from_utf8_lossy(&video.stderr)
    );
    for (n, cap) in [(5, None), (2, Some(2))] {
        use crate::{
            run_registered_media_pipeline, MediaPipelineContext, PipelineArtifact,
            PipelineJobContext,
        };
        let mut annotation = target("a");
        annotation.prompts.truncate(1);
        let job = serde_json::json!({"src":"source.mp4","max_frames":cap,"annotations":[annotation],
            "promote":{"slices":[{"track_id":"a","shot_id":"shot_0000","asset_id":format!("clip{n}")}]}});
        let output = run_registered_media_pipeline(
            "video_hd",
            &MediaPipelineContext {
                job: PipelineJobContext {
                    id: &format!("v{n}"),
                    job: &job,
                    base_dir: &tmp.0,
                    out_dir: &tmp.0,
                    limits: &Default::default(),
                },
                adapters: &[],
            },
        )
        .unwrap();
        let PipelineArtifact::Video {
            project_dir: root,
            asset_dirs,
        } = output
        else {
            panic!()
        };
        let p: VideoProject = read_json(&root.join("project.json")).unwrap();
        assert_eq!(p.source.r_frame_rate, Some([5, 1]));
        assert_eq!(p.canvas, [16, 12]);
        assert_eq!(p.source.frame_count, n);
        assert_eq!(p.audio[0].duration_samples, n as u64 * 9600);
        assert_eq!(p.audio[0].channels, 1);
        assert!(validate_video_project(&root).is_valid());
        assert_eq!(asset_dirs.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }
    fs::remove_file(src).unwrap();
    let lib = tmp.0.join("library.vxlib");
    assert!(validate_asset_library(&lib).is_valid());
    assert_eq!(
        search_asset_library(&lib, &AssetQuery::default())
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn external_adapter_receives_separate_arguments_and_shot_local_prompts() {
    if Command::new("python3").arg("--version").output().is_err() {
        return;
    }
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let root = tmp.0.join("with spaces.vxvideo");
    let p = project(&root);
    let script = tmp.0.join("adapter example.py");
    fs::write(&script,r#"
import json, pathlib, shutil, sys
_, literal, req_flag, req_path, res_flag, res_path = sys.argv
assert (literal, req_flag, res_flag) == ('one & two', '--request', '--result')
req = json.loads(pathlib.Path(req_path).read_text())
assert req['protocol'] == 'voxlet.video.adapter/1'
assert [p['frame'] for p in req['target']['prompts']] == [2]
out = []
for stamp in req['frames']:
    frame_id = stamp['frame_id']
    name = f'f_{frame_id:05}.png'
    shutil.copyfile(pathlib.Path(req['frames_dir']) / name, pathlib.Path(req['output_dir']) / name)
    out.append(dict(frame_id=frame_id, foreground=name, visibility="partial", confidence=0.75))
pathlib.Path(res_path).write_text(json.dumps(dict(protocol=req['protocol'], adapter_version="0.1", frames=out)))
"#).unwrap();
    let spec = VideoAdapterSpec {
        id: "test_adapter".into(),
        program: "python3".into(),
        args: vec![script.to_string_lossy().into_owned(), "one & two".into()],
    };
    let result = extract_video_layers(
        &root,
        &[p.shots[1].id.clone()],
        &spec,
        &ExtractOptions {
            targets: vec![target("a")],
            ..Default::default()
        },
    )
    .unwrap();
    let layer = &result.layers[0];
    assert_eq!(layer.samples[0].frame_id, 2);
    assert_eq!(layer.samples[0].visibility, Visibility::Partial);
    assert_eq!(layer.samples[0].confidence, 0.75);
    assert_eq!(layer.adapters[&p.shots[1].id].version, "0.1");
}
