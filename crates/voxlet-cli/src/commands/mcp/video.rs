//! Trusted adapter resolution is deliberately separate from CLI program flags.
mod jobs;
#[cfg(test)]
mod tests;

pub(super) use jobs::Jobs;

use super::{encode_base64, tool_text_ok};
use crate::commands::video::{self, MediaResult};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use voxlet_compiler::media::storage::local_path;
use voxlet_compiler::pipelines::video::*;
use voxlet_format::media::{AnnotationTarget, MediaAssetKind};

pub(super) const NAMES: [&str; 8] = [
    "voxlet_video_open",
    "voxlet_video_review",
    "voxlet_video_annotate",
    "voxlet_video_extract",
    "voxlet_video_job",
    "voxlet_video_qa",
    "voxlet_asset_promote",
    "voxlet_asset_search",
];

pub(super) fn definitions() -> Vec<Value> {
    let string = json!({"type":"string","minLength":1});
    let integer = json!({"type":"integer","minimum":0});
    let strings = json!({"type":"array","items":string});
    let annotations = json!({"type":"array","items":{"type":"object","required":["track_id","entity_id","label","kind","blend","prompts"],
    "properties":{"track_id":string,"entity_id":string,"label":{"type":"string"},
        "kind":{"enum":["subject","background","effect","overlay"]},"blend":{"enum":["over","add","screen"]},
        "prompts":{"type":"array","items":{"type":"object","required":["frame"],"properties":{
            "frame":integer,"bbox_xywh":{"type":"array","items":integer,"minItems":4,"maxItems":4},
            "positive_points":{"type":"array"},"negative_points":{"type":"array"}
        }}}}}});
    let tool = |index: usize, description: &str, required: &[&str], properties: Value| {
        json!({
            "name":NAMES[index],"description":description,
            "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}
        })
    };
    vec![
        tool(0,"Decode a video, native frames and audio into a new .vxvideo project.",&["input_path","project_dir"],
            json!({"input_path":string,"project_dir":string,"id":string,"max_frames":{"type":"integer","minimum":1},
                "shot_threshold":{"type":"number","minimum":0,"maximum":1}})),
        tool(1,"Return a review PNG and sheet-to-canvas cell map. Choose a shot or half-open frame range.",&["project_dir"],
            json!({"project_dir":string,"shot_id":string,"range":{"type":"array","items":integer,"minItems":2,"maxItems":2},"out_png":string})),
        tool(2,"Replace annotations at the reviewed base_revision. Coordinates are native canvas pixels.",&["project_dir","base_revision","annotations"],
            json!({"project_dir":string,"base_revision":integer,"annotations":annotations})),
        tool(3,"Start asynchronous extraction with builtin-luma, builtin-box or a host-registered adapter id.",&["project_dir"],
            json!({"project_dir":string,"adapter_id":string,"shot_ids":strings,"track_ids":strings,"targets":annotations,
                "anchor":{"enum":["centroid","bottom-center","top-left"]},"pad_px":integer})),
        tool(4,"Read extraction progress and issues, or request cooperative cancellation. Include project_dir for a persisted job from another session.",&["job_id"],
            json!({"project_dir":string,"job_id":string,"cancel":{"type":"boolean"}})),
        tool(5,"Render native GPU media QA and return computed metrics with the comparison PNG.",&["project_dir"],
            json!({"project_dir":string,"out_dir":string,"layer_id":string})),
        tool(6,"Publish explicitly reviewed slices to a .vxlib catalog or set all_tracks to review all extracted shots.",&["project_dir","library_dir"],
            json!({"project_dir":string,"library_dir":string,"slices":{"type":"array","items":{"type":"object",
                "required":["asset_id","track_id","shot_id"],"properties":{"asset_id":string,"track_id":string,"shot_id":string,
                "frame_range":{"type":"array","items":integer,"minItems":2,"maxItems":2},"tags":strings,"action_name":string,"facing":string,"loopable":{"type":"boolean"}}}},
                "all_tracks":{"type":"boolean"}})),
        tool(7,"Search reviewed assets by entity, kind, tags or action.",&["library_dir"],
            json!({"library_dir":string,"entity_id":string,"kind":{"enum":["character_clip","effect_clip","background_plate","image_layer"]},
                "tags":strings,"action":string,"facing":string})),
    ]
}

#[derive(Deserialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Request {
    VideoOpen {
        input_path: PathBuf,
        project_dir: PathBuf,
        id: Option<String>,
        max_frames: Option<u32>,
        shot_threshold: Option<f32>,
    },
    VideoReview {
        project_dir: PathBuf,
        shot_id: Option<String>,
        range: Option<[u32; 2]>,
        out_png: Option<PathBuf>,
    },
    VideoAnnotate {
        project_dir: PathBuf,
        base_revision: u32,
        annotations: Vec<AnnotationTarget>,
    },
    VideoExtract {
        project_dir: PathBuf,
        adapter_id: Option<String>,
        #[serde(default)]
        shot_ids: Vec<String>,
        #[serde(default)]
        track_ids: Vec<String>,
        #[serde(default)]
        targets: Vec<AnnotationTarget>,
        anchor: Option<String>,
        #[serde(default)]
        pad_px: u32,
    },
    VideoJob {
        project_dir: Option<PathBuf>,
        job_id: String,
        #[serde(default)]
        cancel: bool,
    },
    VideoQa {
        project_dir: PathBuf,
        out_dir: Option<PathBuf>,
        layer_id: Option<String>,
    },
    AssetPromote {
        project_dir: PathBuf,
        library_dir: PathBuf,
        slices: Option<Vec<ReviewedSlice>>,
        #[serde(default)]
        all_tracks: bool,
    },
    AssetSearch {
        library_dir: PathBuf,
        entity_id: Option<String>,
        kind: Option<MediaAssetKind>,
        #[serde(default)]
        tags: Vec<String>,
        action: Option<String>,
        facing: Option<String>,
    },
}

fn with_image(payload: Value, path: &Path) -> MediaResult<Value> {
    let mut response = tool_text_ok(payload);
    response["content"].as_array_mut().unwrap().push(json!({
        "type":"image","mimeType":"image/png","data":encode_base64(&std::fs::read(path)?)
    }));
    Ok(response)
}

pub(super) fn call(jobs: &mut Jobs, name: &str, args: &Value) -> MediaResult<Value> {
    let name = name.strip_prefix("voxlet_").ok_or("unknown media tool")?;
    let request = serde_json::from_value(json!({"name":name,"arguments":args}))?;
    let result = match request {
        Request::VideoOpen {
            input_path,
            project_dir,
            id,
            max_frames,
            shot_threshold,
        } => {
            let defaults = IngestOptions::default();
            let p = ingest_video_project(
                &input_path,
                &project_dir,
                &IngestOptions {
                    id: id.unwrap_or(defaults.id),
                    max_frames,
                    shot_threshold: shot_threshold.unwrap_or(defaults.shot_threshold),
                },
            )?;
            json!({"project_dir":project_dir,"id":p.id,"revision":p.revision,"canvas":p.canvas,
                "time_base":p.time_base,"frame_count":p.frames.len(),"shots":p.shots})
        }
        Request::VideoReview {
            project_dir,
            shot_id,
            range,
            out_png,
        } => {
            let path = match out_png {
                Some(p) => p,
                None => local_path(&project_dir, "work/review.png")?,
            };
            let revision = video::project(&project_dir)?.revision;
            let sheet = video::review(
                &project_dir,
                &path,
                shot_id.as_deref(),
                range.map(|[a, b]| a..b),
            )?;
            return with_image(
                json!({"revision":revision,"out_png":path,"columns":sheet.columns,"rows":sheet.rows,"cells":sheet.cells}),
                &path,
            );
        }
        Request::VideoAnnotate {
            project_dir,
            base_revision,
            annotations,
        } => {
            let revision = video::annotate(&project_dir, annotations, Some(base_revision))?;
            json!({"revision":revision})
        }
        Request::VideoExtract {
            project_dir,
            adapter_id,
            shot_ids,
            track_ids,
            targets,
            anchor,
            pad_px,
        } => {
            let adapter =
                video::registered_adapter(adapter_id.as_deref().unwrap_or("builtin-luma"))?;
            let options = ExtractOptions {
                targets,
                track_ids,
                pad_px,
                anchor: video::anchor(anchor.as_deref())?,
            };
            jobs.start(project_dir, adapter, shot_ids, options)?
        }
        Request::VideoJob {
            project_dir,
            job_id,
            cancel,
        } => jobs.query(project_dir.as_deref(), &job_id, cancel)?,
        Request::VideoQa {
            project_dir,
            out_dir,
            layer_id,
        } => {
            let dir = match out_dir {
                Some(dir) => dir,
                None => local_path(&project_dir, "work/qa")?,
            };
            let report = video::qa::run(&project_dir, &dir, layer_id.as_deref())?;
            return with_image(report, &dir.join("source-vs-reconstruction.png"));
        }
        Request::AssetPromote {
            project_dir,
            library_dir,
            slices,
            all_tracks,
        } => {
            let options = match (slices, all_tracks) {
                (Some(slices), false) => PromoteOptions { slices },
                (None, true) => video::all_tracks(&project_dir)?,
                _ => return Err("choose slices or all_tracks".into()),
            };
            let dirs = promote_assets_to_library(&project_dir, &library_dir, &options)?;
            json!({"asset_dirs":dirs,"library_dir":library_dir})
        }
        Request::AssetSearch {
            library_dir,
            entity_id,
            kind,
            tags,
            action,
            facing,
        } => {
            let assets = search_asset_library(
                &library_dir,
                &AssetQuery {
                    entity_id,
                    kind,
                    tags,
                    action,
                    facing,
                },
            )?;
            json!({"assets":assets})
        }
    };
    Ok(tool_text_ok(result))
}
