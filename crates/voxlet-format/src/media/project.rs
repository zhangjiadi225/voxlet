use super::{
    BlendMode, ColorSpaceTag, FrameStamp, LayerKind, MediaTimeBase, ParticleFieldState,
    VideoLayerTrack,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceMediaMeta {
    pub src_path: String,
    pub width: u32,
    pub height: u32,
    pub time_base: MediaTimeBase,
    pub frame_count: u32,
    pub duration_us: i64,
    pub color_space: ColorSpaceTag,
    pub audio_tracks: u32,
    /// Reported rates are metadata only. FrameStamp owns playback timing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r_frame_rate: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avg_frame_rate: Option<[u32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioTrackSpec {
    pub id: String,
    pub rel_path: String,
    pub sample_rate: u32,
    pub channels: u16,
    /// In video time-base ticks, including any nonzero video origin.
    pub start_pts: i64,
    pub duration_samples: u64,
}

/// Half-open interval [start_frame, end_frame).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShotSpec {
    pub id: String,
    pub start_frame: u32,
    pub end_frame: u32,
    pub keyframe_id: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnnotationPrompt {
    pub frame: u32,
    pub bbox_xywh: Option<[u32; 4]>,
    #[serde(default)]
    pub positive_points: Vec<[f32; 2]>,
    #[serde(default)]
    pub negative_points: Vec<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnnotationTarget {
    pub track_id: String,
    pub entity_id: String,
    pub label: String,
    pub kind: LayerKind,
    pub blend: BlendMode,
    pub prompts: Vec<AnnotationPrompt>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MediaEdit {
    LayerTransform {
        layer_id: String,
        transform_2d: [f32; 6],
        opacity: f32,
    },
    LayerVisibility {
        layer_id: String,
        visible: bool,
    },
    LayerParticle {
        field: ParticleFieldState,
    },
}

impl MediaEdit {
    /// Validate authored edits and live operations with the same numeric bounds.
    pub fn checked_layer_id(&self) -> Result<&str, &'static str> {
        match self {
            Self::LayerTransform {
                layer_id,
                transform_2d,
                opacity,
            } => {
                if !transform_2d.iter().all(|v| v.is_finite()) || !(0.0..=1.0).contains(opacity) {
                    return Err("invalid layer transform or opacity");
                }
                Ok(layer_id)
            }
            Self::LayerVisibility { layer_id, .. } => Ok(layer_id),
            Self::LayerParticle { field } if field.is_valid() => Ok(&field.layer_id),
            Self::LayerParticle { .. } => Err("invalid particle field"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrectionMode {
    None,
    Residual,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoProject {
    pub schema_version: u32,
    pub id: String,
    pub revision: u32,
    pub source: SourceMediaMeta,
    pub canvas: [u32; 2],
    pub time_base: MediaTimeBase,
    pub frames: Vec<FrameStamp>,
    pub audio: Vec<AudioTrackSpec>,
    pub shots: Vec<ShotSpec>,
    pub annotations: Vec<AnnotationTarget>,
    pub layers: Vec<VideoLayerTrack>,
    pub edits: Vec<MediaEdit>,
    /// Reserved for a future correction pass. Absent on lossless layer projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction_mode: Option<CorrectionMode>,
}
