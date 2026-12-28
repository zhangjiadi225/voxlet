//! Optional, seekable scene lighting and surface effects.
//! Human-readable projects embed this in the environment. The v6 archive uses
//! a capability-gated chunk so unstaged scenes retain their exact core layout.
use crate::{BoneVisual, FormatError, VoxletLimits, VoxletWorldBundle};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Staging {
    /// Zero holds the final keys indefinitely.
    pub duration_ms: u32,
    pub backdrop: Option<Backdrop>,
    pub lighting: Vec<LightKey>,
    pub surfaces: Vec<SurfaceTrack>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backdrop {
    pub actor: String,
    pub projection: Projection,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    Screen,
    Panorama,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceTrack {
    pub actor: String,
    /// Rig bone whose bound surfaces to affect. Omit for the entire actor.
    pub part: Option<String>,
    /// A resolved rig parameter replaces keyframed progress.
    pub param: Option<String>,
    #[serde(default)]
    pub trail: f32,
    #[serde(default, with = "reveal_wire")]
    pub reveal: Reveal,
    #[serde(default)]
    pub keys: Vec<SurfaceKey>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reveal {
    #[default]
    Horizontal,
    Axis {
        from: [f32; 3],
        to: [f32; 3],
    },
    Radial {
        center: [f32; 3],
        radius: f32,
    },
    Noise {
        seed: u32,
    },
    Mask {
        size: [u32; 2],
        values: Vec<u8>,
    },
    Path {
        points: Vec<[f32; 3]>,
    },
}

fn one() -> f32 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceKey {
    pub ms: u32,
    #[serde(default = "one")]
    pub progress: f32,
    #[serde(default)]
    pub emission: f32,
    #[serde(default)]
    pub flow: f32,
    #[serde(default)]
    pub glow: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightKey {
    pub ms: u32,
    pub night: f32,
    #[serde(default = "one")]
    pub intensity: f32,
}

fn valid_keys<T>(keys: &[T], duration_ms: u32, ms: impl Fn(&T) -> u32) -> bool {
    keys.windows(2).all(|w| ms(&w[0]) < ms(&w[1]))
        && (duration_ms == 0 || keys.last().is_none_or(|k| ms(k) <= duration_ms))
}

fn valid_point(p: &[f32; 3]) -> bool {
    p.iter().all(|v| v.is_finite())
}

fn valid_segment(a: &[f32; 3], b: &[f32; 3]) -> bool {
    let length_sq = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
    length_sq.is_finite() && length_sq > 1e-12
}

impl Reveal {
    fn valid(&self) -> bool {
        match self {
            Self::Axis { from, to } => valid_segment(from, to),
            Self::Radial { center, radius } => {
                valid_point(center) && radius.is_finite() && *radius > 1e-6
            }
            Self::Noise { .. } | Self::Horizontal => true,
            Self::Mask {
                size: [w, h],
                values,
            } => !values.is_empty() && u64::from(*w) * u64::from(*h) == values.len() as u64,
            // Bound the nearest-segment search per point on mobile GPUs.
            Self::Path { points } => {
                (2..=64).contains(&points.len())
                    && points.windows(2).all(|w| valid_segment(&w[0], &w[1]))
            }
        }
    }
}

impl Staging {
    pub fn projection(&self, actor: &str) -> Option<Projection> {
        self.backdrop
            .as_ref()
            .filter(|b| b.actor == actor)
            .map(|b| b.projection)
    }

    pub(crate) fn validate(
        &self,
        world: &VoxletWorldBundle,
        limits: &VoxletLimits,
    ) -> Result<(), FormatError> {
        let invalid = |msg: &str| FormatError::Codec(format!("environment.staging: {msg}"));
        if !valid_keys(&self.lighting, self.duration_ms, |k| k.ms)
            || self
                .lighting
                .iter()
                .any(|k| !(0.0..=1.0).contains(&k.night) || !(0.0..=8.0).contains(&k.intensity))
        {
            return Err(invalid("invalid lighting keys"));
        }
        let rig = |id: &str| {
            world
                .actors
                .iter()
                .find(|a| a.id == id)
                .and_then(|a| world.rigs.iter().find(|r| r.id == a.rig_id))
                .ok_or_else(|| invalid(&format!("missing actor or rig for '{id}'")))
        };
        if let Some(backdrop) = &self.backdrop {
            if rig(&backdrop.actor)?
                .bones
                .iter()
                .filter(|b| matches!(b.visual, BoneVisual::PixelCard { .. }))
                .count()
                != 1
            {
                return Err(invalid("backdrop must reference a single-card actor"));
            }
        }
        if self.surfaces.len() > limits.max_instances_per_frame {
            return Err(FormatError::LimitExceeded("too many surface tracks".into()));
        }
        let mut samples = 0usize;
        let mut targets = HashSet::new();
        let assets: HashMap<_, _> = world.surfels.iter().map(|s| (s.id.as_str(), s)).collect();
        for track in &self.surfaces {
            let actor = &track.actor;
            let rig = rig(actor)?;
            if !track.reveal.valid()
                || !(0.0..=1.0).contains(&track.trail)
                || !valid_keys(&track.keys, self.duration_ms, |k| k.ms)
                || track.keys.iter().any(|k| {
                    !(0.0..=1.0).contains(&k.progress)
                        || !(0.0..=8.0).contains(&k.emission)
                        || !(0.0..=8.0).contains(&k.glow)
                        || !k.flow.is_finite()
                })
            {
                return Err(invalid(&format!("invalid reveal or keys on '{actor}'")));
            }
            samples = samples.saturating_add(match &track.reveal {
                Reveal::Mask { values, .. } => values.len(),
                Reveal::Path { points } if points.len() > 2 => points.len() * 4,
                _ => 0,
            });
            if samples > limits.max_surfel_points_per_frame {
                return Err(FormatError::LimitExceeded(
                    "staging data exceed frame point budget".into(),
                ));
            }
            if let Some(param) = &track.param {
                if !rig
                    .extensions
                    .as_ref()
                    .is_some_and(|ext| ext.params.iter().any(|p| &p.id == param))
                {
                    return Err(invalid(&format!(
                        "unknown parameter '{param}' on '{actor}'"
                    )));
                }
            }
            if let Some(part) = &track.part {
                if !rig.bones.iter().any(|b| &b.id == part) {
                    return Err(invalid(&format!("unknown part '{part}' on '{actor}'")));
                }
            }
            let mut found = false;
            for (index, binding) in world.surfel_bindings.iter().enumerate() {
                if binding.rig_id != rig.id {
                    continue;
                }
                let asset = assets.get(binding.surfel_id.as_str()).ok_or_else(|| {
                    invalid(&format!(
                        "unknown surface '{}' on '{actor}'",
                        binding.surfel_id
                    ))
                })?;
                if track.matches(binding, rig, asset) {
                    found = true;
                    if !targets.insert((actor, index)) {
                        return Err(invalid(&format!("overlapping surface tracks on '{actor}'")));
                    }
                }
            }
            if !found {
                return Err(invalid(&format!(
                    "no bound surface for '{actor}' part {:?}",
                    track.part
                )));
            }
        }
        Ok(())
    }
}

impl SurfaceTrack {
    pub fn matches(
        &self,
        binding: &crate::SurfelRigBinding,
        rig: &crate::RigTemplate,
        asset: &crate::SurfelAsset,
    ) -> bool {
        // A rigid attachment defaults to the first bone. A skin without
        // an explicit appearance owner can only be staged actor-wide.
        let owner = binding.root_bone_id.as_ref().or_else(|| {
            rig.bones
                .first()
                .filter(|_| !asset.is_skinned())
                .map(|b| &b.id)
        });
        self.part.as_ref().is_none_or(|part| Some(part) == owner)
    }
}

pub(crate) mod wire {
    use super::*;
    pub fn serialize<S: serde::Serializer>(v: &Option<Staging>, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            v.serialize(s)
        } else {
            s.serialize_unit()
        }
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Staging>, D::Error> {
        if d.is_human_readable() {
            Option::deserialize(d)
        } else {
            <()>::deserialize(d)?;
            Ok(None)
        }
    }
}

// Bincode needs enum discriminants rather than JSON's inline "kind" tag.
mod reveal_wire {
    use super::*;
    #[derive(Serialize, Deserialize)]
    #[serde(remote = "Reveal")]
    enum Binary {
        Horizontal,
        Axis { from: [f32; 3], to: [f32; 3] },
        Radial { center: [f32; 3], radius: f32 },
        Noise { seed: u32 },
        Mask { size: [u32; 2], values: Vec<u8> },
        Path { points: Vec<[f32; 3]> },
    }
    pub fn serialize<S: serde::Serializer>(v: &Reveal, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            v.serialize(s)
        } else {
            Binary::serialize(v, s)
        }
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Reveal, D::Error> {
        if d.is_human_readable() {
            Reveal::deserialize(d)
        } else {
            Binary::deserialize(d)
        }
    }
}
