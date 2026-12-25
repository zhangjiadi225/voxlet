use super::BlobRef;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleSampling {
    #[default]
    Texel,
    Stride(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldEffect {
    Burst,
    Disturb,
    Vortex,
    Reform,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParticleFieldSpec {
    pub seed: u32,
    pub radius_px: f32,
    pub opacity: f32,
    pub sampling: ParticleSampling,
    pub mask: Option<BlobRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParticleFieldState {
    pub layer_id: String,
    pub amount: f32,
    pub origin_px: [f32; 2],
    pub displacement_px: f32,
    pub radius_px: f32,
    pub start_pts: i64,
    pub seed: u32,
    pub effect: FieldEffect,
}

impl ParticleFieldState {
    pub fn is_valid(&self) -> bool {
        (0.0..=1.0).contains(&self.amount)
            && self.origin_px.iter().all(|v| v.is_finite())
            && self.displacement_px.is_finite()
            && self.radius_px.is_finite()
            && self.radius_px >= 0.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReconstructionMode {
    /// Decode straight RGB to linear light, then premultiply once before blending.
    #[default]
    LayersLinear,
    SourceReference,
    /// Render the full canvas natively as weighted 2D Gaussian splat particles
    /// (zero CPU particle buffers; faithful dense particle reconstruction without explosion).
    DenseParticleField,
}
