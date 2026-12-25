use crate::media::storage::*;
use crate::media::validate::check_target;
use crate::media::{save_sample, write_asset, AnchorMode, SampleInput};
use crate::pipelines::video::adapter::*;
use std::io;
use std::path::Path;
use voxlet_format::media::*;

pub struct HdImageOptions<'a> {
    pub id: String,
    pub entity_id: Option<String>,
    pub tags: Vec<String>,
    pub pad_px: u32,
    pub anchor: AnchorMode,
    pub adapter: Option<&'a dyn VideoAdapter>,
    pub prompts: Vec<AnnotationPrompt>,
    /// Optional border flood-fill chroma keying tolerance (e.g. `Some(38.0)`) reusing Voxlet's
    /// sprite background remover when no external matte adapter is provided.
    pub bg_tolerance: Option<f32>,
}

impl Default for HdImageOptions<'_> {
    fn default() -> Self {
        Self {
            id: "image".into(),
            entity_id: None,
            tags: vec![],
            pad_px: 0,
            anchor: AnchorMode::default(),
            adapter: None,
            prompts: vec![],
            bg_tolerance: None,
        }
    }
}

/// Preserve native pixel dimensions and straight color. A matte is opt-in even for opaque files.
pub fn dissect_hd_image(
    input_path: &Path,
    out_asset_dir: &Path,
    opts: &HdImageOptions<'_>,
) -> io::Result<MediaAsset> {
    let entity_id = opts.entity_id.as_ref().unwrap_or(&opts.id);
    check_id(&opts.id)?;
    check_id(entity_id)?;
    let mut image = load_rgba8(input_path)?;
    let tmp = ScratchDir::new(out_asset_dir.parent().unwrap_or(Path::new(".")))?;
    let mut provenance = AssetProvenance::default();
    let mut confidence = 1.0;
    let mut visibility = Visibility::Visible;
    let mut emission = None;
    if let Some(adapter) = opts.adapter {
        let dir = tmp.0.canonicalize()?;
        let frames = ScratchDir::new(&dir)?;
        let outputs = ScratchDir::new(&dir)?;
        save_rgba8(&frames.0.join("f_00000.png"), &image)?;
        let target = AnnotationTarget {
            track_id: opts.id.clone(),
            entity_id: entity_id.clone(),
            label: opts.id.clone(),
            kind: LayerKind::Subject,
            blend: BlendMode::Over,
            prompts: opts.prompts.clone(),
        };
        let canvas = [image.width(), image.height()];
        check_target(&target, canvas, 1)?;
        let req = AdapterRequest {
            protocol: ADAPTER_PROTOCOL,
            frames_dir: &frames.0,
            output_dir: &outputs.0,
            canvas,
            time_base: MediaTimeBase { num: 1, den: 1 },
            frames: &[FrameStamp {
                frame_id: 0,
                pts: 0,
                duration: 1,
            }],
            shot: &ShotSpec {
                id: "still".into(),
                start_frame: 0,
                end_frame: 1,
                keyframe_id: 0,
            },
            target: &target,
        };
        let result = run_checked(adapter, &req)?;
        let frame = &result.frames[0];
        image =
            apply_matte(&req, frame, image)?.ok_or_else(|| invalid("image completely occluded"))?;
        emission = rgba_output(req.output_dir, frame.emission.as_ref())?;
        confidence = frame.confidence;
        visibility = frame.visibility;
        provenance.adapter_id = Some(adapter.id().to_owned());
        provenance.adapter_version = Some(result.adapter_version);
    } else if let Some(tol) = opts.bg_tolerance.filter(|t| t.is_finite() && *t > 0.0) {
        let _ = crate::pipelines::sprite::remove_background_floodfill(&mut image, tol);
        provenance.adapter_id = Some("builtin_floodfill".into());
    }
    let sample = save_sample(
        &tmp.0,
        "",
        SampleInput {
            frame_id: 0,
            revision: None,
            rgba: &image,
            emission: emission.as_ref(),
            confidence,
            visibility,
            background: false,
            provenance: if opts.adapter.is_some() || provenance.adapter_id.is_some() {
                ProvenanceKind::Estimated
            } else {
                ProvenanceKind::Observed
            },
        },
        opts.pad_px,
        opts.anchor,
    )?;
    let mut asset = MediaAsset {
        schema_version: MEDIA_SCHEMA_VERSION,
        id: opts.id.clone(),
        revision: 1,
        entity_id: entity_id.clone(),
        kind: MediaAssetKind::ImageLayer,
        tags: opts.tags.clone(),
        dominant_colors: vec![],
        preview_rel_path: "preview.png".into(),
        payload: MediaPayload::Image(sample),
        particle: None,
        quality: AssetQuality {
            status: QualityStatus::Draft,
            mean_confidence: confidence,
            psnr_db: None,
            ssim: None,
        },
        provenance,
    };
    write_asset(&tmp.0, &mut asset)?;
    tmp.publish(out_asset_dir)?;
    Ok(asset)
}
