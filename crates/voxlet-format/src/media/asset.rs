use super::{
    BlendMode, ColorSpaceTag, FrameStamp, LayerKind, LayerSample, MediaTimeBase, ParticleFieldSpec,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaAssetKind {
    CharacterClip,
    EffectClip,
    BackgroundPlate,
    ImageLayer,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetProvenance {
    pub source_project_id: Option<String>,
    pub source_shot_id: Option<String>,
    pub source_frame_range: Option<[u32; 2]>,
    pub adapter_id: Option<String>,
    pub adapter_version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityStatus {
    Draft,
    Reviewed,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssetQuality {
    pub status: QualityStatus,
    pub mean_confidence: f32,
    pub psnr_db: Option<f32>,
    pub ssim: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaClip {
    pub time_base: MediaTimeBase,
    pub color_space: ColorSpaceTag,
    pub layer_kind: LayerKind,
    pub blend: BlendMode,
    pub frames: Vec<FrameStamp>,
    pub samples: Vec<LayerSample>,
    pub action_name: String,
    pub facing: String,
    pub loopable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
// Keep the public Image(LayerSample) contract by value. Catalogs store summaries only.
#[allow(clippy::large_enum_variant)]
pub enum MediaPayload {
    Image(LayerSample),
    Clip(MediaClip),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaAsset {
    pub schema_version: u32,
    pub id: String,
    pub revision: u32,
    pub entity_id: String,
    pub kind: MediaAssetKind,
    pub tags: Vec<String>,
    pub dominant_colors: Vec<[u8; 3]>,
    pub preview_rel_path: String,
    pub payload: MediaPayload,
    pub particle: Option<ParticleFieldSpec>,
    pub quality: AssetQuality,
    pub provenance: AssetProvenance,
}

impl MediaAsset {
    pub fn samples(&self) -> &[LayerSample] {
        match &self.payload {
            MediaPayload::Image(s) => std::slice::from_ref(s),
            MediaPayload::Clip(c) => &c.samples,
        }
    }

    pub fn validate_timeline(&self) -> Result<(), &'static str> {
        if self.schema_version != super::MEDIA_SCHEMA_VERSION {
            return Err("unsupported asset schema");
        }
        let count = match &self.payload {
            MediaPayload::Image(_) if self.kind == MediaAssetKind::ImageLayer => 1,
            MediaPayload::Clip(c) if self.kind != MediaAssetKind::ImageLayer => {
                c.time_base.validate()?;
                super::validate_frames(&c.frames)?;
                c.frames.len()
            }
            _ => return Err("asset kind/payload mismatch"),
        };
        let samples = self.samples();
        if samples.len() != count
            || samples
                .iter()
                .all(|s| s.visibility == super::Visibility::Occluded)
        {
            return Err("missing asset samples");
        }
        super::layer::validate_samples(samples, count, None)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityRecord {
    pub entity_id: String,
    pub display_name: String,
    pub tags: Vec<String>,
    pub asset_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetSummary {
    pub id: String,
    pub revision: u32,
    pub entity_id: String,
    pub kind: MediaAssetKind,
    pub tags: Vec<String>,
    pub action: Option<String>,
    pub facing: Option<String>,
    pub rel_path: String,
}

impl From<&MediaAsset> for AssetSummary {
    fn from(asset: &MediaAsset) -> Self {
        let (action, facing) = match &asset.payload {
            MediaPayload::Image(_) => (None, None),
            MediaPayload::Clip(clip) => (Some(clip.action_name.clone()), Some(clip.facing.clone())),
        };
        Self {
            id: asset.id.clone(),
            revision: asset.revision,
            entity_id: asset.entity_id.clone(),
            kind: asset.kind,
            tags: asset.tags.clone(),
            action,
            facing,
            rel_path: format!("assets/{}.vxasset", asset.id),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetCatalog {
    pub schema_version: u32,
    pub entities: Vec<EntityRecord>,
    pub assets: Vec<AssetSummary>,
}
