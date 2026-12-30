//! Stateless motion in scene time. The CPU binds the two attachment frames,
//! never a particle trajectory. Mesh samples are resolved once at play time.
mod render;
pub(super) use render::Fields;

use super::timeline::{EffectAnchor, EffectTrack};
use glam::Mat4;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use voxlet_format::VoxletWorldBundle;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Source {
    #[default]
    Point,
    Line {
        end: [f32; 3],
    },
    Plane {
        u: [f32; 3],
        v: [f32; 3],
    },
    /// Progressive samples from a named model, in attachment-local space.
    Model {
        asset: String,
    },
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Material {
    #[default]
    Disc,
    Pixel,
    Mist,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Ease {
    #[default]
    Linear,
    Smooth,
    In,
    Out,
}

fn one() -> u32 {
    1
}

/// Distances are world units, velocity and acceleration are per second.
/// Size is a diameter in virtual pixels, spin is radians per cycle.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParticleField {
    pub count: u32,
    pub size: f32,
    #[serde(default)]
    pub seed: u32,
    #[serde(default)]
    pub source: Source,
    pub to: Option<EffectAnchor>,
    pub target_model: Option<String>,
    #[serde(default)]
    pub velocity: [f32; 3],
    #[serde(default)]
    pub acceleration: [f32; 3],
    #[serde(default)]
    pub wind: [f32; 3],
    #[serde(default)]
    pub curve: [f32; 3],
    /// Signed acceleration towards the attractor. Negative values repel.
    #[serde(default)]
    pub attraction: f32,
    #[serde(default)]
    pub vortex: f32,
    #[serde(default)]
    pub turbulence: f32,
    #[serde(default)]
    pub spread: f32,
    #[serde(default)]
    pub glow: f32,
    #[serde(default)]
    pub material: Material,
    pub end_size: Option<f32>,
    pub end_color: Option<u32>,
    pub end_alpha: Option<f32>,
    /// Hold each particle on its source through this fraction of a cycle.
    #[serde(default)]
    pub release: f32,
    #[serde(default)]
    pub stagger: f32,
    /// Distribute lanes around the cycle for seamless continuous emission.
    #[serde(default)]
    pub flow: bool,
    #[serde(default = "one")]
    pub cycles: u32,
    #[serde(default)]
    pub ease: Ease,
}

pub(super) type Cloud = Arc<[[[f32; 4]; 2]]>;

impl ParticleField {
    pub(super) fn bind(
        &self,
        bundle: &VoxletWorldBundle,
        duration_ms: u32,
    ) -> Result<Option<Cloud>, String> {
        let (u, v) = self.axes();
        if self.count == 0
            || self.count as usize > voxlet_format::VoxletLimits::default().max_instances_per_frame
            || self.cycles == 0
            || self.cycles > duration_ms
            || ![
                u,
                v,
                self.velocity,
                self.wind,
                self.curve,
                self.acceleration,
            ]
            .into_iter()
            .flatten()
            .all(f32::is_finite)
            || ![self.size, self.end_size.unwrap_or(self.size)]
                .into_iter()
                .all(|s| s.is_finite() && s > 0.)
            || ![
                self.glow,
                self.spread,
                self.turbulence,
                self.stagger,
                self.release,
            ]
            .into_iter()
            .all(|s| s.is_finite() && s >= 0.)
            || self.stagger + self.release >= 1.
            || !self.attraction.is_finite()
            || !self.vortex.is_finite()
            || self.end_color.is_some_and(|c| c > 0xff_ffff)
            || self.end_alpha.is_some_and(|a| !(0.0..=1.).contains(&a))
            || (self.to.is_none() && self.target_model.is_some())
        {
            return Err("invalid field shape, time, motion or appearance".into());
        }
        let model = |id: &String| {
            bundle
                .surfels
                .iter()
                .find(|a| &a.id == id && !a.points.is_empty())
                .ok_or_else(|| format!("missing or empty field surface {id}"))
        };
        let from = match &self.source {
            Source::Model { asset } => Some(model(asset)?),
            _ => None,
        };
        let to = self.target_model.as_ref().map(model).transpose()?;
        if from.is_none() && to.is_none() {
            return Ok(None);
        }
        let points = (0..self.count as usize)
            .map(|index| {
                [from, to].map(|asset| {
                    asset.map_or([0.; 4], |a| {
                        // Prefix order is progressive, so count is also the LOD budget.
                        let p = a.unpack_point(a.points[index % a.points.len()]);
                        [p.pos[0], p.pos[1], p.pos[2], 1.]
                    })
                })
            })
            .collect();
        Ok(Some(points))
    }

    fn axes(&self) -> ([f32; 3], [f32; 3]) {
        match self.source {
            Source::Line { end } => (end, [0.; 3]),
            Source::Plane { u, v } => (u, v),
            _ => ([0.; 3], [0.; 3]),
        }
    }

    pub(super) fn sample(
        &self,
        track: &EffectTrack,
        cloud: &Option<Cloud>,
        frames: [Mat4; 2],
        age: u64,
        fade: f32,
    ) -> Sample {
        let duration = track.duration_ms as u64;
        let cycle = (age * u64::from(self.cycles)) % duration;
        let phase = cycle as f32 / duration as f32;
        let seconds = duration as f32 / (1000. * self.cycles as f32);
        let row = |m: Mat4, n: usize| m.row(n).to_array();
        let [a, b] = frames;
        let (u, v) = self.axes();
        let vec = |[x, y, z]: [f32; 3], w| [x, y, z, w];
        let flags = self.ease as u32
            + 4 * self.material as u32
            + 16 * u32::from(self.to.is_some())
            + 32 * u32::from(cloud.is_some());
        Sample {
            count: self.count,
            cloud: cloud.clone(),
            data: [
                row(a, 0),
                row(a, 1),
                row(a, 2),
                row(b, 0),
                row(b, 1),
                row(b, 2),
                vec(u, track.depth.unwrap_or(-1.)),
                vec(v, flags as f32),
                vec(self.velocity, phase),
                vec(self.acceleration, seconds),
                vec(self.wind, self.attraction),
                vec(self.curve, self.vortex),
                [self.turbulence, self.spread, self.stagger, self.release],
                [track.color as f32, track.alpha * fade, self.size, self.glow],
                [
                    self.end_color.unwrap_or(track.color) as f32,
                    self.end_alpha.unwrap_or(track.alpha) * fade,
                    self.end_size.unwrap_or(self.size),
                    0.,
                ],
                [
                    (self.seed & 65535) as f32,
                    (self.seed >> 16) as f32,
                    u8::from(self.flow) as f32,
                    0.,
                ],
            ],
        }
    }
}

#[derive(Clone)]
pub(super) struct Sample {
    data: [[f32; 4]; 16],
    cloud: Option<Cloud>,
    count: u32,
}
