use super::{BlobRef, ParticleFieldSpec, PixelRect};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Visible,
    Partial,
    Occluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    Subject,
    Background,
    Effect,
    Overlay,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    #[default]
    Over,
    Add,
    Screen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvenanceKind {
    Observed,
    Estimated,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerSample {
    pub frame_id: u32,
    /// Project canvas coordinates, or anchor-relative coordinates in a published clip.
    pub rect: PixelRect,
    /// Local to the cropped image, in pixel-edge coordinates.
    pub anchor_px: [f32; 2],
    pub color: Option<BlobRef>,
    pub alpha: Option<BlobRef>,
    pub emission: Option<BlobRef>,
    pub flow: Option<BlobRef>,
    pub depth: Option<BlobRef>,
    pub visibility: Visibility,
    pub provenance: ProvenanceKind,
    pub confidence: f32,
}

impl LayerSample {
    pub fn occluded(frame_id: u32) -> Self {
        Self {
            frame_id,
            rect: PixelRect::default(),
            anchor_px: [0.0; 2],
            color: None,
            alpha: None,
            emission: None,
            flow: None,
            depth: None,
            visibility: Visibility::Occluded,
            provenance: ProvenanceKind::Unknown,
            confidence: 0.0,
        }
    }

    pub fn blobs(&self) -> impl Iterator<Item = &BlobRef> {
        [
            &self.color,
            &self.alpha,
            &self.emission,
            &self.flow,
            &self.depth,
        ]
        .into_iter()
        .flatten()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderKeyframe {
    pub frame_id: u32,
    pub z_order: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterStamp {
    pub id: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoLayerTrack {
    pub id: String,
    pub entity_id: String,
    pub kind: LayerKind,
    pub blend: BlendMode,
    pub order: Vec<OrderKeyframe>,
    pub samples: Vec<LayerSample>,
    pub particle: Option<ParticleFieldSpec>,
    /// Re-extracting a shot can change its adapter independently of other shots.
    #[serde(default)]
    pub adapters: BTreeMap<String, AdapterStamp>,
}

impl VideoLayerTrack {
    pub fn validate(&self, count: usize, canvas: [u32; 2]) -> Result<(), &'static str> {
        if self.order.iter().any(|k| k.frame_id as usize >= count)
            || self
                .order
                .windows(2)
                .any(|w| w[0].frame_id >= w[1].frame_id)
        {
            return Err("invalid z-order keyframes");
        }
        validate_samples(&self.samples, count, Some(canvas))
    }
}

/// Projects allow sparse tracks. Standalone clips additionally require one sample
/// per stamp, with signed anchor-relative positions instead of canvas positions.
pub(super) fn validate_samples(
    samples: &[LayerSample],
    count: usize,
    canvas: Option<[u32; 2]>,
) -> Result<(), &'static str> {
    let mut previous = None;
    for s in samples {
        if s.frame_id as usize >= count
            || previous.is_some_and(|prev| s.frame_id <= prev)
            || !(0.0..=1.0).contains(&s.confidence)
        {
            return Err("invalid sample id, order or confidence");
        }
        previous = Some(s.frame_id);
        if s.visibility == Visibility::Occluded && s.rect == PixelRect::default() {
            if s.blobs().next().is_some() || s.anchor_px != [0.; 2] {
                return Err("invalid empty occlusion");
            }
            continue;
        }
        let r = s.rect;
        let [x, y] = s.anchor_px;
        if (s.visibility != Visibility::Occluded && s.color.is_none())
            || r.width == 0
            || r.height == 0
            || canvas.is_some_and(|dims| !r.within(dims))
            || !(0.0..=r.width as f32).contains(&x)
            || !(0.0..=r.height as f32).contains(&y)
            || s.blobs()
                .any(|b| [b.width, b.height] != [r.width, r.height])
        {
            return Err("invalid sample color, anchor, rect or blob dimensions");
        }
    }
    Ok(())
}
