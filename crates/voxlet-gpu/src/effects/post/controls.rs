//! Validated display and analytic light-field inputs. Nothing here depends on
//! a particular actor, camera, score, or palette.
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use voxlet_format::VoxletLimits;

type Color = [f32; 3];

fn unit() -> f32 {
    1.
}

fn full_frame() -> [f32; 4] {
    [0., 0., 1., 1.]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColorGrade {
    #[serde(default = "unit")]
    pub contrast: f32,
    #[serde(default = "unit")]
    pub saturation: f32,
    #[serde(default = "unit")]
    pub brightness: f32,
    #[serde(default)]
    pub sepia: f32,
    /// Widths of linear fades from the left, top, right and bottom edges.
    #[serde(default)]
    pub feather: [f32; 4],
    /// A second mask applied after all shadows.
    #[serde(default)]
    pub frame_feather: [f32; 4],
    /// Visible region in normalized output coordinates, x, y, width, height.
    #[serde(default = "full_frame")]
    pub crop: [f32; 4],
    /// Successive shadows, as Gaussian sigma in output pixels, RGB and opacity.
    #[serde(default)]
    pub shadows: Vec<(f32, u32, f32)>,
}

impl Default for ColorGrade {
    fn default() -> Self {
        Self {
            contrast: 1.,
            saturation: 1.,
            brightness: 1.,
            sepia: 0.,
            feather: [0.; 4],
            frame_feather: [0.; 4],
            crop: full_frame(),
            shadows: Vec::new(),
        }
    }
}

fn reference_height() -> f32 {
    1080.
}
fn direct() -> Vec<[f32; 2]> {
    vec![[0., 1.]]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightField {
    /// Orbit, spread, intensity, initial angle, radial/vertical biases, speed.
    #[serde(default)]
    pub tracks: Vec<[f32; 7]>,
    /// Coordinates in image heights, positive Y pointing up the image.
    #[serde(default)]
    pub anchors: Vec<[f32; 2]>,
    /// Pairs of mip level and linear weight.
    #[serde(default = "direct")]
    pub diffusion: Vec<[f32; 2]>,
    #[serde(default = "reference_height")]
    pub reference_height: f32,
    #[serde(default = "unit")]
    pub response: f32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[repr(u32)]
pub enum EmitterKind {
    Filaments,
    Dust,
    Rim,
    Shell,
    Streaks,
    Release,
    Fan,
    Stars,
    Gather,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightEmitter {
    pub kind: EmitterKind,
    pub count: u32,
    #[serde(default)]
    pub seed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples: Option<u32>,
    #[serde(default = "unit")]
    pub gain: f32,
    pub colors: Vec<Color>,
    /// Per-family age, expansion or history, and modulation parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<[f32; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightFlare {
    pub center: [f32; 2],
    pub color: Color,
    /// Rotation, span, width, gain.
    pub rays: Vec<[f32; 4]>,
    pub glow: [[f32; 2]; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Atmosphere {
    pub intensity: f32,
    pub power: f32,
    pub gradient: [Color; 2],
    pub horizon: Color,
    pub cloud: Color,
    pub penumbra: [Color; 2],
    pub accents: [Color; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightSample {
    pub time: f32,
    #[serde(default)]
    pub center: [f32; 2],
    #[serde(default)]
    pub radius: f32,
    #[serde(default)]
    pub angle: f32,
    #[serde(default)]
    pub tilt: f32,
    #[serde(default)]
    pub stretch: f32,
    #[serde(default)]
    pub flatten: f32,
    #[serde(default)]
    pub collapse: f32,
    pub emitters: Vec<LightEmitter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atmosphere: Option<Atmosphere>,
    #[serde(default)]
    pub flares: Vec<LightFlare>,
}

fn nonnegative(v: f32) -> bool {
    v.is_finite() && v >= 0.
}
fn positive(v: f32) -> bool {
    v.is_finite() && v > 0.
}
fn color(rgb: &Color) -> bool {
    rgb.iter().copied().all(nonnegative)
}

impl ColorGrade {
    pub(crate) fn check(&self) -> Result<(), String> {
        if ![self.brightness, self.saturation, self.contrast]
            .into_iter()
            .all(nonnegative)
            || !(0.0..=1.0).contains(&self.sepia)
            || !self
                .feather
                .iter()
                .chain(&self.frame_feather)
                .chain(&self.crop)
                .all(|v| (0.0..=1.0).contains(v))
            || self.shadows.len() > 3
            || !self.shadows.iter().all(|&(sigma, rgb, alpha)| {
                positive(sigma) && rgb <= 0xffffff && (0.0..=1.0).contains(&alpha)
            })
        {
            return Err("invalid color grade".into());
        }
        Ok(())
    }
}

impl LightField {
    /// Enforce device limits before replacing a valid recipe or sample.
    pub(crate) fn check_device(
        &self,
        limits: &wgpu::Limits,
        sample: Option<&LightSample>,
    ) -> Result<(), String> {
        let capacity = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        let source_bytes = (self.tracks.len() as u64 * 2 + self.anchors.len() as u64).max(1) * 16;
        let points = sample.map_or(0, |s| {
            s.emitters
                .iter()
                .fold(0u64, |n, e| n.saturating_add(e.points(self) as u64))
        });
        if source_bytes > capacity
            || points.max(1).saturating_mul(32) > capacity
            || points.div_ceil(128) > u64::from(limits.max_compute_workgroups_per_dimension)
        {
            return Err("light field exceeds device storage or dispatch limits".into());
        }
        Ok(())
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        let max = VoxletLimits::default().max_instances_per_frame;
        if self.tracks.len() > max
            || self.anchors.len() > max
            || !self.tracks.iter().all(|p| {
                p[..3].iter().all(|v| (0.0..=1.0).contains(v))
                    && p[3..].iter().all(|v| v.is_finite())
            })
            || !self.anchors.iter().flatten().all(|v| v.is_finite())
            || self.diffusion.len() > 6
            || !self
                .diffusion
                .iter()
                .all(|[lod, weight]| (0.0..=31.0).contains(lod) && nonnegative(*weight))
            || !positive(self.response)
            || self.reference_height < 1.
            || !self.reference_height.is_finite()
        {
            return Err("invalid light field sources or diffusion".into());
        }
        Ok(())
    }
}

impl LightEmitter {
    pub(super) fn points(&self, field: &LightField) -> usize {
        use EmitterKind::*;
        let sources = match self.kind {
            Release | Gather => field.anchors.len(),
            Filaments => field.tracks.len(),
            _ => 1,
        };
        sources
            .saturating_mul(self.count as usize)
            .saturating_mul(self.samples.unwrap_or(1) as usize)
    }

    fn valid(&self) -> bool {
        use EmitterKind::*;
        let colors = match self.kind {
            Filaments | Release | Gather => 6,
            Rim => 4,
            _ => 2,
        };
        let samples = match self.kind {
            Release | Gather | Streaks => self.samples.is_some_and(|n| n >= 2),
            _ => self.samples.is_none(),
        };
        let controls = match (self.kind, self.controls) {
            (Rim, None) => true,
            (Rim, Some(_)) | (_, None) => false,
            (kind, Some(values)) => {
                values.into_iter().all(f32::is_finite)
                    && (matches!(kind, Stars)
                        || (values[3] == 0. && (matches!(kind, Filaments) || values[2] == 0.)))
            }
        };
        self.count > 0
            && (!matches!(self.kind, Filaments) || self.count >= 2)
            && self.colors.len() == colors
            && self.colors.iter().all(color)
            && samples
            && nonnegative(self.gain)
            && controls
    }
}

impl LightSample {
    pub(crate) fn check(&self, field: Option<&LightField>) -> Result<(), String> {
        let valid_flare = |flare: &LightFlare| {
            flare.center.into_iter().all(f32::is_finite)
                && color(&flare.color)
                && flare.rays.len() <= 6
                && flare.rays.iter().all(|&[a, s, w, g]| {
                    a.is_finite() && positive(s) && positive(w) && nonnegative(g)
                })
                && flare
                    .glow
                    .iter()
                    .all(|&[r, g]| positive(r) && nonnegative(g))
        };
        let valid_sky = |s: &Atmosphere| {
            nonnegative(s.intensity)
                && nonnegative(s.power)
                && s.gradient
                    .iter()
                    .chain(&s.penumbra)
                    .chain(&s.accents)
                    .all(color)
                && color(&s.horizon)
                && color(&s.cloud)
        };
        if ![
            self.time,
            self.center[0],
            self.center[1],
            self.angle,
            self.tilt,
        ]
        .into_iter()
        .all(f32::is_finite)
            || !nonnegative(self.radius)
            || ![self.stretch, self.flatten, self.collapse]
                .iter()
                .all(|v| (0.0..=1.0).contains(v))
            || self.emitters.len() > 8
            || self.flares.len() > 4
            || !self.flares.iter().all(valid_flare)
            || !self.atmosphere.as_ref().is_none_or(valid_sky)
        {
            return Err("invalid light sample, flare or atmosphere".into());
        }
        let mut budget = VoxletLimits::default().max_surfel_points_per_frame;
        for e in &self.emitters {
            if !e.valid() {
                return Err("invalid emitter controls, colors or sample count".into());
            }
            // A standalone recording preflight cannot assume a previous field.
            // At dispatch recheck the product with all actual source counts.
            let n = field.map_or_else(
                || (e.count as usize).saturating_mul(e.samples.unwrap_or(1) as usize),
                |f| e.points(f),
            );
            if n == 0 || n > budget {
                return Err("missing light source or light-field point budget exceeded".into());
            }
            budget -= n;
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
pub(crate) struct PostState {
    pub grade: ColorGrade,
    pub field: Option<Arc<LightField>>,
    pub sample: Option<Arc<LightSample>>,
}

impl PostState {
    pub(crate) fn active(&self) -> bool {
        self.grade != ColorGrade::default() || self.sample.is_some()
    }
}
