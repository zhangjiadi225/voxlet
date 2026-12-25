use super::{
    image::*, registered_spec, resolve_job_path, video::*, PipelineJobContext, PipelineJobOutput,
    PipelineSpec,
};
use crate::media::{storage::check_id, AnchorMode};
use serde::Deserialize;
use std::path::PathBuf;
use voxlet_format::media::{AnnotationPrompt, AnnotationTarget};

/// Preserve the existing world payload by value for callers migrating to typed artifacts.
#[allow(clippy::large_enum_variant)]
pub enum PipelineArtifact {
    World(PipelineJobOutput),
    Video {
        project_dir: PathBuf,
        asset_dirs: Vec<PathBuf>,
    },
    Image {
        asset_dir: PathBuf,
    },
}

pub struct MediaPipelineContext<'a> {
    pub job: PipelineJobContext<'a>,
    pub adapters: &'a [&'a dyn VideoAdapter],
}

const fn media_spec(kind: &'static str, summary: &'static str) -> PipelineSpec {
    PipelineSpec {
        kind,
        summary,
        run: |_| Err("native media output requires run_registered_media_pipeline".into()),
    }
}

pub(super) const IMAGE_HD: PipelineSpec =
    media_spec("image_hd", "Native-resolution image -> .vxasset");
pub(super) const VIDEO_HD: PipelineSpec = media_spec(
    "video_hd",
    "Timestamped video -> .vxvideo and reviewed .vxasset slices",
);

#[derive(Deserialize)]
struct MediaJob {
    src: String,
    adapter_id: Option<String>,
    entity_id: Option<String>,
    max_frames: Option<u32>,
    shot_threshold: Option<f32>,
    #[serde(default)]
    pad_px: u32,
    #[serde(default)]
    bg_tolerance: Option<f32>,
    #[serde(default)]
    anchor: AnchorMode,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    prompts: Vec<AnnotationPrompt>,
    #[serde(default)]
    annotations: Vec<AnnotationTarget>,
    #[serde(default)]
    shot_ids: Vec<String>,
    promote: Option<PromoteOptions>,
}

pub fn run_registered_media_pipeline(
    kind: &str,
    ctx: &MediaPipelineContext<'_>,
) -> Result<PipelineArtifact, String> {
    let spec = registered_spec(kind)?;
    let job = &ctx.job;
    if spec.kind != IMAGE_HD.kind && spec.kind != VIDEO_HD.kind {
        return (spec.run)(job).map(PipelineArtifact::World);
    }
    check_id(job.id).map_err(|e| e.to_string())?;
    let config = MediaJob::deserialize(job.job).map_err(|e| e.to_string())?;
    let src = resolve_job_path(job.base_dir, &config.src);
    let adapter: Option<&dyn VideoAdapter> = match config.adapter_id.as_deref() {
        None => None,
        Some(id) if id == BuiltinBoxGrabAdapter.id() => Some(&BuiltinBoxGrabAdapter),
        Some(id) if id == BuiltinLumaMatteAdapter.id() => Some(&BuiltinLumaMatteAdapter),
        Some(id) => Some(
            ctx.adapters
                .iter()
                .copied()
                .find(|a| a.id() == id)
                .ok_or_else(|| format!("unregistered adapter '{id}'"))?,
        ),
    };
    if spec.kind == IMAGE_HD.kind {
        let asset_dir = job.out_dir.join(format!("{}.vxasset", job.id));
        dissect_hd_image(
            &src,
            &asset_dir,
            &HdImageOptions {
                id: job.id.into(),
                entity_id: config.entity_id,
                tags: config.tags,
                adapter,
                prompts: config.prompts,
                pad_px: config.pad_px,
                anchor: config.anchor,
                bg_tolerance: config.bg_tolerance,
            },
        )
        .map_err(|e| e.to_string())?;
        return Ok(PipelineArtifact::Image { asset_dir });
    }
    let project_dir = job.out_dir.join(format!("{}.vxvideo", job.id));
    let opts = IngestOptions {
        id: job.id.to_string(),
        max_frames: config.max_frames,
        shot_threshold: config
            .shot_threshold
            .unwrap_or_else(|| IngestOptions::default().shot_threshold),
    };
    ingest_video_project(&src, &project_dir, &opts).map_err(|e| e.to_string())?;
    if !config.annotations.is_empty() {
        extract_video_layers(
            &project_dir,
            &config.shot_ids,
            adapter.unwrap_or(&BuiltinLumaMatteAdapter),
            &ExtractOptions {
                targets: config.annotations,
                anchor: config.anchor,
                pad_px: config.pad_px,
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
    }
    let asset_dirs = if let Some(opts) = config.promote {
        promote_assets_to_library(&project_dir, &job.out_dir.join("library.vxlib"), &opts)
            .map_err(|e| e.to_string())?
    } else {
        vec![]
    };
    Ok(PipelineArtifact::Video {
        project_dir,
        asset_dirs,
    })
}
