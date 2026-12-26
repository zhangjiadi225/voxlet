//! Domain-agnostic parameter, driver, directional variant, and discrete appearance
//! specifications stored optionally on `RigTemplate.extensions` (encoded in `.vxc` v6 / `.vxpack` v5).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::{FormatError, VoxletLimits};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigParamKind {
    Scalar,
    Bool,
    Discrete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigParamSpec {
    pub id: String,
    pub kind: RigParamKind,
    #[serde(default)]
    pub unit: String,
    pub default_value: f32,
    pub min: f32,
    pub max: f32,
    #[serde(default = "default_true")]
    pub allow_action: bool,
    #[serde(default = "default_true")]
    pub allow_host: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigDriverScope {
    /// Modifies the actor's real pose before final reference-bone world transforms.
    ActorPose,
    /// Shared across all cameras viewing this actor (e.g. helper bones, expression morph weights).
    ActorShared,
    /// Read-only per-view correction derived from the active camera relative to a reference bone.
    ViewRelative,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigDriverInput {
    Param {
        param_index: u16,
    },
    ViewAzimuthDeg {
        reference_bone_index: u16,
        front_axis: [f32; 3],
        right_axis: [f32; 3],
        zero_offset_deg: f32,
        transition_deg: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RigDriverTarget {
    BoneAngle {
        bone_index: u16,
        axis: [f32; 3],
    },
    BoneTrs {
        bone_index: u16,
    },
    MorphWeight {
        surfel_index: u16,
        target_index: u16,
    },
    PartVisibility {
        bone_index: u16,
    },
    PartMaterial {
        bone_index: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RigDriverCombine {
    Exclusive,
    Additive {
        order: u32,
        #[serde(default)]
        clamp: Option<[f32; 2]>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RigDriverSampleValue {
    Scalar {
        value: f32,
    },
    Trs {
        translation: [f32; 3],
        rotation_quat: [f32; 4],
        scale: [f32; 3],
    },
    Bool {
        value: bool,
    },
    MaterialIndex {
        index: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigDriverSample {
    pub input: f32,
    #[serde(with = "sample_wire")]
    pub value: RigDriverSampleValue,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigDriverSpec {
    pub id: String,
    pub scope: RigDriverScope,
    pub input: RigDriverInput,
    pub target: RigDriverTarget,
    #[serde(with = "combine_wire")]
    pub combine: RigDriverCombine,
    pub samples: Vec<RigDriverSample>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectionVariantSpec {
    pub logical_clip: String,
    pub sectors: u8,
    pub variants: Vec<(u8, String)>,
}

impl DirectionVariantSpec {
    /// Partial mappings are valid. Unmapped sectors keep legacy playback behavior.
    pub fn validate_clips(&self, known: impl Fn(&str) -> bool) -> Result<(), String> {
        let mut seen = std::collections::BTreeSet::new();
        if !known(&self.logical_clip)
            || self.variants.is_empty()
            || self.variants.iter().any(|(sector, target)| {
                *sector >= self.sectors || !seen.insert(*sector) || !known(target)
            })
        {
            return Err(format!(
                "invalid direction variants for {}",
                self.logical_clip
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScalarKeyframe {
    pub t: f32,
    pub value: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScalarParamTrack {
    pub param_name: String,
    pub keyframes: Vec<ScalarKeyframe>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigMaterialEntry {
    pub id: String,
    pub rgb: [u8; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: f32,
}

/// Step-held discrete visibility and material switching keys for one bone (J3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiscreteAppearanceTrack {
    pub bone_id: String,
    #[serde(default)]
    pub visibility_keys: Vec<(f32, bool)>,
    #[serde(default)]
    pub material_keys: Vec<(f32, u16)>,
}

impl DiscreteAppearanceTrack {
    /// Step-hold visibility evaluation at normalized clip time `u` in `[0, 1]`.
    pub fn visible_at(&self, u: f32) -> bool {
        let mut vis = true;
        for &(t, v) in &self.visibility_keys {
            if u >= t {
                vis = v;
            } else {
                break;
            }
        }
        vis
    }

    /// Step-hold material palette index evaluation at normalized clip time `u` in `[0, 1]`.
    pub fn material_at(&self, u: f32) -> Option<u16> {
        let mut active = None;
        for &(t, idx) in &self.material_keys {
            if u >= t {
                active = Some(idx);
            } else {
                break;
            }
        }
        active
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ClipExtensions {
    #[serde(default)]
    pub param_tracks: Vec<ScalarParamTrack>,
    #[serde(default)]
    pub morph_tracks: Vec<ScalarParamTrack>,
    #[serde(default)]
    pub appearance_tracks: Vec<DiscreteAppearanceTrack>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RigExtensions {
    #[serde(default)]
    pub params: Vec<RigParamSpec>,
    #[serde(default)]
    pub drivers: Vec<RigDriverSpec>,
    #[serde(default)]
    pub direction_variants: Vec<DirectionVariantSpec>,
    #[serde(default)]
    pub materials: Vec<RigMaterialEntry>,
    #[serde(default)]
    pub clip_extensions: BTreeMap<String, ClipExtensions>,
    /// Stored separately in v6 scenes and packs to preserve the v5 pack layout.
    #[serde(skip)]
    pub live_layers: Option<crate::LiveLayers>,
}

impl RigExtensions {
    pub fn has_drivers(&self) -> bool {
        !self.params.is_empty()
            || !self.drivers.is_empty()
            || !self.direction_variants.is_empty()
            || self
                .clip_extensions
                .values()
                .any(|c| !c.param_tracks.is_empty() || !c.morph_tracks.is_empty())
    }

    pub fn has_appearance(&self) -> bool {
        !self.materials.is_empty()
            || self
                .clip_extensions
                .values()
                .any(|c| !c.appearance_tracks.is_empty())
    }

    pub fn is_empty(&self) -> bool {
        !self.has_drivers() && !self.has_appearance() && self.live_layers.is_none()
    }

    pub fn validate(&self, bone_count: usize, limits: &VoxletLimits) -> Result<(), FormatError> {
        if self.drivers.len() > limits.max_drivers_per_rig {
            return Err(FormatError::LimitExceeded(format!(
                "rig drivers count {} exceeds limit {}",
                self.drivers.len(),
                limits.max_drivers_per_rig
            )));
        }
        let mut names = std::collections::BTreeSet::new();
        for p in &self.params {
            if p.id.trim().is_empty()
                || !names.insert(&p.id)
                || !p.min.is_finite()
                || !p.max.is_finite()
                || !p.default_value.is_finite()
                || p.min > p.max
                || p.default_value < p.min
                || p.default_value > p.max
            {
                return Err(FormatError::Codec(format!(
                    "invalid range for rig parameter '{}'",
                    p.id
                )));
            }
        }
        names.clear();
        let mut writers = BTreeMap::<_, Vec<RigDriverCombine>>::new();
        for d in &self.drivers {
            use RigDriverTarget::*;
            let key = match d.target {
                BoneAngle { bone_index, axis } => {
                    let sq = axis.iter().map(|v| v * v).sum::<f32>();
                    if !sq.is_finite() || sq <= 1e-8 {
                        return Err(FormatError::Codec("invalid driver axis".into()));
                    }
                    (0, bone_index, 0)
                }
                BoneTrs { bone_index } => (0, bone_index, 0),
                PartVisibility { bone_index } => (1, bone_index, 0),
                PartMaterial { bone_index } => (2, bone_index, 0),
                MorphWeight {
                    surfel_index,
                    target_index,
                } => (3, surfel_index, target_index),
            };
            if key.0 != 3 && key.1 as usize >= bone_count {
                return Err(FormatError::Codec("driver bone out of range".into()));
            }
            let existing = writers.entry(key).or_default();
            if existing.iter().any(|v| !matches!((v,d.combine),
                (RigDriverCombine::Additive{order:a,..},RigDriverCombine::Additive{order:b,..}) if *a!=b)) {
                return Err(FormatError::Codec("conflicting multiple writers".into()));
            }
            existing.push(d.combine);
            if let RigDriverCombine::Additive {
                clamp: Some([lo, hi]),
                ..
            } = d.combine
            {
                if !lo.is_finite() || !hi.is_finite() || lo > hi {
                    return Err(FormatError::Codec("invalid additive clamp".into()));
                }
            }
            if d.id.trim().is_empty() || !names.insert(&d.id) || d.samples.is_empty() {
                return Err(FormatError::Codec(format!(
                    "driver '{}' has no samples",
                    d.id
                )));
            }
            for pair in d.samples.windows(2) {
                if !pair[0].input.is_finite()
                    || !pair[1].input.is_finite()
                    || pair[0].input >= pair[1].input
                {
                    return Err(FormatError::Codec(format!(
                        "driver '{}' sample inputs must be finite and strictly ascending",
                        d.id
                    )));
                }
            }
            if let RigDriverInput::Param { param_index } = d.input {
                if param_index as usize >= self.params.len() {
                    return Err(FormatError::Codec(format!(
                        "driver '{}' references out-of-range param index {param_index}",
                        d.id
                    )));
                }
            }
            if let RigDriverInput::ViewAzimuthDeg {
                reference_bone_index,
                front_axis,
                right_axis,
                transition_deg,
                zero_offset_deg,
            } = d.input
            {
                let [a, b, c] = front_axis;
                let [x, y, z] = right_axis;
                let cross2 =
                    (b * z - c * y).powi(2) + (c * x - a * z).powi(2) + (a * y - b * x).powi(2);
                if !cross2.is_finite()
                    || cross2 <= 1e-10
                    || !transition_deg.is_finite()
                    || transition_deg < 0.0
                    || !zero_offset_deg.is_finite()
                    || d.scope != RigDriverScope::ViewRelative
                    || reference_bone_index as usize >= bone_count
                {
                    return Err(FormatError::Codec(format!(
                        "driver '{}' references out-of-range bone index {reference_bone_index}",
                        d.id
                    )));
                }
            }
            for s in &d.samples {
                use RigDriverSampleValue::*;
                let valid = match (&d.target, &s.value) {
                    (BoneAngle { .. }, Scalar { value }) => value.is_finite(),
                    (MorphWeight { .. }, Scalar { value }) => (0.0..=1.0).contains(value),
                    (PartVisibility { .. }, Bool { .. }) | (BoneTrs { .. }, Trs { .. }) => true,
                    (PartMaterial { .. }, MaterialIndex { index }) => {
                        (*index as usize) < self.materials.len()
                    }
                    _ => false,
                };
                if !valid || !s.input.is_finite() {
                    return Err(FormatError::Codec(format!(
                        "invalid driver sample for {}",
                        d.id
                    )));
                }
                if let RigDriverSampleValue::Trs {
                    translation,
                    rotation_quat,
                    scale,
                } = s.value
                {
                    let len_sq: f32 = rotation_quat.iter().map(|v| v * v).sum();
                    if !translation.iter().all(|v| v.is_finite())
                        || !len_sq.is_finite()
                        || (len_sq - 1.0).abs() > 1e-3
                        || !scale.iter().all(|v| v.is_finite() && *v > 0.0)
                    {
                        return Err(FormatError::Codec(format!(
                            "driver '{}' contains invalid TRS sample",
                            d.id
                        )));
                    }
                }
            }
        }
        for (clip_id, ext) in &self.clip_extensions {
            let mut owners = std::collections::BTreeSet::new();
            for ap in &ext.appearance_tracks {
                if !owners.insert(&ap.bone_id)
                    || ap.material_keys.windows(2).any(|p| p[0].0 >= p[1].0)
                    || ap.visibility_keys.windows(2).any(|p| p[0].0 >= p[1].0)
                {
                    return Err(FormatError::Codec(
                        "duplicate or unordered appearance keys".into(),
                    ));
                }
                for &(t, mat_idx) in &ap.material_keys {
                    if !t.is_finite()
                        || !(0.0..=1.0).contains(&t)
                        || mat_idx as usize >= self.materials.len()
                    {
                        return Err(FormatError::Codec(format!(
                            "clip '{clip_id}' bone '{}' references invalid material key {mat_idx}",
                            ap.bone_id
                        )));
                    }
                }
                for &(t, _) in &ap.visibility_keys {
                    if !t.is_finite() || !(0.0..=1.0).contains(&t) {
                        return Err(FormatError::Codec(format!(
                            "clip '{clip_id}' contains non-normalized visibility key"
                        )));
                    }
                }
            }
        }
        Ok(())
    }
}

impl ScalarParamTrack {
    /// Linearly evaluate a normalized-time scalar track at `u` in `[0, 1]`.
    pub fn sample(&self, u: f32) -> f32 {
        let keys = &self.keyframes;
        if keys.is_empty() {
            return 0.0;
        }
        if keys.len() == 1 || u <= keys[0].t {
            return keys[0].value;
        }
        let last = keys.len() - 1;
        if u >= keys[last].t {
            return keys[last].value;
        }
        let idx = keys.partition_point(|k| k.t < u);
        let a = keys[idx.saturating_sub(1)];
        let b = keys[idx];
        let span = (b.t - a.t).max(1e-6);
        let alpha = ((u - a.t) / span).clamp(0.0, 1.0);
        a.value + (b.value - a.value) * alpha
    }
}

// Authoring JSON uses a named "kind" field. Binary codecs require an enum
// discriminant and a fixed field order, including optional and empty fields.
mod sample_wire {
    use super::*;
    #[derive(Serialize, Deserialize)]
    #[serde(remote = "RigDriverSampleValue")]
    enum Binary {
        Scalar {
            value: f32,
        },
        Trs {
            translation: [f32; 3],
            rotation_quat: [f32; 4],
            scale: [f32; 3],
        },
        Bool {
            value: bool,
        },
        MaterialIndex {
            index: u16,
        },
    }
    pub fn serialize<S: serde::Serializer>(
        v: &RigDriverSampleValue,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            v.serialize(s)
        } else {
            Binary::serialize(v, s)
        }
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<RigDriverSampleValue, D::Error> {
        if d.is_human_readable() {
            RigDriverSampleValue::deserialize(d)
        } else {
            Binary::deserialize(d)
        }
    }
}
mod combine_wire {
    use super::*;
    #[derive(Serialize, Deserialize)]
    #[serde(remote = "RigDriverCombine")]
    enum Binary {
        Exclusive,
        Additive { order: u32, clamp: Option<[f32; 2]> },
    }
    pub fn serialize<S: serde::Serializer>(v: &RigDriverCombine, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            v.serialize(s)
        } else {
            Binary::serialize(v, s)
        }
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<RigDriverCombine, D::Error> {
        if d.is_human_readable() {
            RigDriverCombine::deserialize(d)
        } else {
            Binary::deserialize(d)
        }
    }
}

/// Check references that can only be resolved after loading every extension.
/// The same budget applies to the whole scene or pack, not to each asset.
pub(crate) fn validate_extensions(
    rigs: &[crate::RigTemplate],
    surfels: &[crate::SurfelAsset],
    cards: &[crate::PixelCardAsset],
    limits: &VoxletLimits,
) -> Result<(), FormatError> {
    crate::live_layers::validate(rigs, cards, limits)?;
    let mut remaining = limits.max_morph_total_deltas;
    for s in surfels {
        if let Some(table) = &s.morph_table {
            table.validate(s.point_count(), limits)?;
            for target in &table.targets {
                remaining = remaining.checked_sub(target.deltas.len()).ok_or_else(|| {
                    FormatError::LimitExceeded("combined morph delta budget exceeded".into())
                })?;
            }
        }
    }
    for rig in rigs {
        let Some(ext) = &rig.extensions else { continue };
        ext.validate(rig.bones.len(), limits)?;
        if !ext.direction_variants.is_empty() {
            let clips: std::collections::BTreeSet<_> =
                rig.clips.iter().map(|c| c.id.as_str()).collect();
            let mut logical = std::collections::BTreeSet::new();
            for spec in &ext.direction_variants {
                if !logical.insert(&spec.logical_clip) {
                    return Err(FormatError::Codec(format!(
                        "duplicate direction mapping for {}",
                        spec.logical_clip
                    )));
                }
                spec.validate_clips(|id| clips.contains(id))
                    .map_err(FormatError::Codec)?;
            }
        }
        for (clip, extra) in &ext.clip_extensions {
            if !rig.clips.iter().any(|c| &c.id == clip)
                || extra
                    .appearance_tracks
                    .iter()
                    .any(|t| !rig.bones.iter().any(|b| b.id == t.bone_id))
            {
                return Err(FormatError::Codec(format!(
                    "unknown clip or appearance bone in {clip}"
                )));
            }
            for track in extra.param_tracks.iter().chain(&extra.morph_tracks) {
                let keys = &track.keyframes;
                if keys.is_empty()
                    || keys
                        .iter()
                        .any(|k| !(0.0..=1.0).contains(&k.t) || !k.value.is_finite())
                    || keys.windows(2).any(|p| p[0].t >= p[1].t)
                {
                    return Err(FormatError::Codec(format!("invalid scalar keys in {clip}")));
                }
            }
            for t in &extra.param_tracks {
                if !ext.params.iter().any(|p| {
                    p.id == t.param_name
                        && p.allow_action
                        && t.keyframes
                            .iter()
                            .all(|k| (p.min..=p.max).contains(&k.value))
                }) {
                    return Err(FormatError::Codec(format!(
                        "unknown or invalid parameter in {clip}"
                    )));
                }
            }
            for t in &extra.morph_tracks {
                if t.keyframes.iter().any(|k| !(0.0..=1.0).contains(&k.value))
                    || !surfels
                        .iter()
                        .filter_map(|s| s.morph_table.as_ref())
                        .any(|m| m.targets.iter().any(|v| v.name == t.param_name))
                {
                    return Err(FormatError::Codec(format!(
                        "unknown or invalid morph in {clip}"
                    )));
                }
            }
        }
        for d in &ext.drivers {
            if let RigDriverTarget::MorphWeight {
                surfel_index,
                target_index,
            } = d.target
            {
                if surfels
                    .get(surfel_index as usize)
                    .and_then(|s| s.morph_table.as_ref())
                    .and_then(|t| t.targets.get(target_index as usize))
                    .is_none()
                {
                    return Err(FormatError::Codec(format!(
                        "invalid morph index in {}",
                        d.id
                    )));
                }
            }
        }
    }
    Ok(())
}
