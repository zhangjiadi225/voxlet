//! Authoring-level parameters, drivers, directional variants, and discrete appearance (M1 / J3).
use super::{Action, Document, Representation, DRIVER_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_format::{
    ClipExtensions, DirectionVariantSpec, DiscreteAppearanceTrack, RigDriverCombine,
    RigDriverInput, RigDriverSample, RigDriverSampleValue, RigDriverScope, RigDriverSpec,
    RigDriverTarget, RigExtensions, RigMaterialEntry, RigParamKind, RigParamSpec, ScalarKeyframe,
    ScalarParamTrack,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamKey {
    pub ms: u32,
    pub value: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamSpec {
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DriverInputSpec {
    Param {
        param: String,
    },
    ViewAzimuthDeg {
        reference_bone: String,
        front_axis: [f32; 3],
        right_axis: [f32; 3],
        #[serde(default)]
        zero_offset_deg: f32,
        #[serde(default = "default_transition_deg")]
        transition_deg: f32,
    },
}

fn default_transition_deg() -> f32 {
    15.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DriverTargetSpec {
    BoneAngle { part: String, axis: [f32; 3] },
    BoneTrs { part: String },
    MorphWeight { part: String, target: String },
    PartVisibility { part: String },
    PartMaterial { part: String },
}

impl DriverTargetSpec {
    pub(crate) fn part(&self) -> &str {
        match self {
            Self::BoneAngle { part, .. }
            | Self::BoneTrs { part }
            | Self::MorphWeight { part, .. }
            | Self::PartVisibility { part }
            | Self::PartMaterial { part } => part,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DriverSpec {
    pub scope: RigDriverScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rep: Option<String>,
    pub input: DriverInputSpec,
    pub target: DriverTargetSpec,
    #[serde(default = "default_exclusive")]
    pub combine: RigDriverCombine,
    pub samples: Vec<RigDriverSample>,
}

fn default_exclusive() -> RigDriverCombine {
    RigDriverCombine::Exclusive
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectionVariantMap {
    pub sectors: u8,
    pub variants: BTreeMap<u8, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisibilityKey {
    pub ms: u32,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialKey {
    pub ms: u32,
    pub material_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppearanceTrack {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub visibility: Vec<VisibilityKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material: Vec<MaterialKey>,
}

impl Document {
    pub(super) fn uses_driver_features(&self) -> bool {
        !self.params.is_empty()
            || !self.drivers.is_empty()
            || !self.direction_variants.is_empty()
            || self.actions.values().any(|a| {
                !a.param_tracks.is_empty()
                    || !a.morph_tracks.is_empty()
                    || !a.appearance_tracks.is_empty()
            })
            || self.representations.values().any(|r| {
                matches!(r, Representation::Surface(m) if !m.morph_targets.is_empty() || !m.materials.is_empty())
            })
    }

    fn is_ancestor_or_self(&self, candidate: &str, bone: &str) -> bool {
        let mut cur = Some(bone);
        while let Some(id) = cur {
            if id == candidate {
                return true;
            }
            cur = self.parts.get(id).and_then(|p| p.parent.as_deref());
        }
        false
    }

    pub(super) fn validate_drivers(&self) -> Result<(), String> {
        if !self.uses_driver_features() {
            return Ok(());
        }
        if self.schema_version < DRIVER_VERSION {
            return Err(format!(
                "parameters, drivers, direction variants, morph targets, and appearance tracks require schema_version {DRIVER_VERSION}"
            ));
        }

        for spec in self.compiled_direction_variants() {
            spec.validate_clips(|id| self.actions.contains_key(id))?;
        }

        // 1. Validate parameters.
        for (name, p) in &self.params {
            if name.trim().is_empty()
                || !p.min.is_finite()
                || !p.max.is_finite()
                || !p.default_value.is_finite()
                || p.min > p.max
                || p.default_value < p.min
                || p.default_value > p.max
            {
                return Err(format!("param '{name}': invalid range or default"));
            }
        }

        // 2. Validate drivers, ownership, reverse-drive prohibition, and multi-writer policy.
        let mut exclusive_writers = BTreeSet::<(String, String)>::new();
        let mut additive_orders = BTreeMap::<(String, String), BTreeSet<u32>>::new();
        for (driver_id, drv) in &self.drivers {
            if let Some(rep) = &drv.rep {
                if !self.representations.contains_key(rep) {
                    return Err(format!(
                        "driver '{driver_id}': unknown representation '{rep}'"
                    ));
                }
            }
            if drv.samples.is_empty() || drv.samples.iter().any(|s| !s.input.is_finite()) {
                return Err(format!("driver '{driver_id}': empty samples"));
            }
            for pair in drv.samples.windows(2) {
                if !pair[0].input.is_finite()
                    || !pair[1].input.is_finite()
                    || pair[0].input >= pair[1].input
                {
                    return Err(format!(
                        "driver '{driver_id}': sample inputs must be finite and strictly ascending"
                    ));
                }
            }
            if let DriverTargetSpec::BoneAngle { axis, .. } = &drv.target {
                let norm_sq: f32 = axis.iter().map(|v| v * v).sum();
                if !norm_sq.is_finite() || norm_sq <= 1e-8 {
                    return Err(format!("driver '{driver_id}': zero rotation axis"));
                }
            }
            let target_part = drv.target.part();
            if !self.parts.contains_key(target_part) {
                return Err(format!(
                    "driver '{driver_id}': unknown target part '{target_part}'"
                ));
            }
            match &drv.input {
                DriverInputSpec::Param { param } => {
                    if !self.params.contains_key(param) {
                        return Err(format!("driver '{driver_id}': unknown parameter '{param}'"));
                    }
                }
                DriverInputSpec::ViewAzimuthDeg {
                    reference_bone,
                    front_axis,
                    right_axis,
                    zero_offset_deg,
                    transition_deg,
                } => {
                    if !self.parts.contains_key(reference_bone) {
                        return Err(format!(
                            "driver '{driver_id}': missing reference bone '{reference_bone}'"
                        ));
                    }
                    if drv.scope != RigDriverScope::ViewRelative {
                        return Err(format!(
                            "driver '{driver_id}': view azimuth input requires view_relative scope"
                        ));
                    }
                    // Reject view-relative drivers modifying their own reference bone or any ancestor.
                    if matches!(
                        drv.target,
                        DriverTargetSpec::BoneAngle { .. } | DriverTargetSpec::BoneTrs { .. }
                    ) && self.is_ancestor_or_self(target_part, reference_bone)
                    {
                        return Err(format!(
                            "driver '{driver_id}': view-relative driver cannot modify reference bone '{reference_bone}' or its ancestor '{target_part}'"
                        ));
                    }
                    let f_len: f32 = front_axis.iter().map(|v| v * v).sum();
                    let r_len: f32 = right_axis.iter().map(|v| v * v).sum();
                    let dot: f32 = front_axis.iter().zip(right_axis).map(|(a, b)| a * b).sum();
                    if !dot.is_finite()
                        || !f_len.is_finite()
                        || !r_len.is_finite()
                        || f_len * r_len - dot * dot <= 1e-10
                        || f_len <= 1e-6
                        || r_len <= 1e-6
                        || !zero_offset_deg.is_finite()
                        || !transition_deg.is_finite()
                        || *transition_deg < 0.0
                    {
                        return Err(format!(
                            "driver '{driver_id}': invalid view azimuth frame or transition"
                        ));
                    }
                }
            }
            for s in &drv.samples {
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
                        return Err(format!("driver '{driver_id}': invalid TRS sample"));
                    }
                }
            }

            let channel_key = (
                drv.rep.clone().unwrap_or_else(|| "*".into()),
                match &drv.target {
                    DriverTargetSpec::BoneAngle { part, .. } => format!("trs:{part}"),
                    DriverTargetSpec::BoneTrs { part } => format!("trs:{part}"),
                    DriverTargetSpec::MorphWeight { part, target } => {
                        format!("morph:{part}:{target}")
                    }
                    DriverTargetSpec::PartVisibility { part } => format!("vis:{part}"),
                    DriverTargetSpec::PartMaterial { part } => format!("mat:{part}"),
                },
            );
            match drv.combine {
                RigDriverCombine::Exclusive => {
                    if additive_orders.contains_key(&channel_key)
                        || !exclusive_writers.insert(channel_key.clone())
                    {
                        return Err(format!(
                            "driver '{driver_id}': conflicting multiple writers on {}:{}",
                            channel_key.0, channel_key.1
                        ));
                    }
                }
                RigDriverCombine::Additive { order, .. } => {
                    if exclusive_writers.contains(&channel_key) {
                        return Err(format!(
                            "driver '{driver_id}': cannot mix additive and exclusive writers on {}:{}",
                            channel_key.0, channel_key.1
                        ));
                    }
                    if !additive_orders
                        .entry(channel_key.clone())
                        .or_default()
                        .insert(order)
                    {
                        return Err(format!(
                            "driver '{driver_id}': duplicate additive order {order} on {}:{}",
                            channel_key.0, channel_key.1
                        ));
                    }
                }
            }
        }

        // 3. Validate action parameter, morph, and discrete appearance tracks.
        for (action_id, action) in &self.actions {
            let dur = action.duration_ms();
            for (param_name, keys) in &action.param_tracks {
                let p = self.params.get(param_name).ok_or_else(|| {
                    format!("{action_id}: param track references unknown param '{param_name}'")
                })?;
                if !p.allow_action {
                    return Err(format!(
                        "{action_id}: param '{param_name}' does not allow action tracks"
                    ));
                }
                validate_scalar_keys(action_id, param_name, keys, dur, p.min, p.max)?;
            }
            for (rep_id, targets) in &action.morph_tracks {
                let Some(Representation::Surface(model)) = self.representations.get(rep_id) else {
                    return Err(format!(
                        "{action_id}/{rep_id}: morph tracks require a surface representation"
                    ));
                };
                for (target_name, keys) in targets {
                    if !model.morph_targets.contains_key(target_name) {
                        return Err(format!(
                            "{action_id}/{rep_id}: unknown morph target '{target_name}'"
                        ));
                    }
                    validate_scalar_keys(action_id, target_name, keys, dur, 0.0, 1.0)?;
                }
            }
            for (rep_id, parts) in &action.appearance_tracks {
                let Some(Representation::Surface(model)) = self.representations.get(rep_id) else {
                    return Err(format!(
                        "{action_id}/{rep_id}: appearance tracks require a surface representation (use named poses for 2D pixel layers)"
                    ));
                };
                for (part_id, ap) in parts {
                    if !self.parts.contains_key(part_id) {
                        return Err(format!(
                            "{action_id}/{rep_id}: appearance track references unknown part '{part_id}'"
                        ));
                    }
                    if ap.visibility.first().is_some_and(|k| k.ms > dur)
                        || ap.material.windows(2).any(|p| p[0].ms >= p[1].ms)
                    {
                        return Err(format!(
                            "{action_id}/{rep_id}/{part_id}: invalid appearance key times"
                        ));
                    }
                    for pair in ap.visibility.windows(2) {
                        if pair[0].ms >= pair[1].ms || pair[1].ms > dur {
                            return Err(format!(
                                "{action_id}/{rep_id}/{part_id}: invalid visibility key times"
                            ));
                        }
                    }
                    for k in &ap.material {
                        if k.ms > dur || !model.materials.contains_key(&k.material_id) {
                            return Err(format!(
                                "{action_id}/{rep_id}/{part_id}: invalid or unknown material '{}'",
                                k.material_id
                            ));
                        }
                    }
                    for pair in ap.material.windows(2) {
                        if pair[0].ms >= pair[1].ms {
                            return Err(format!(
                                "{action_id}/{rep_id}/{part_id}: material key times must ascend"
                            ));
                        }
                    }
                }
            }
        }

        // 4. Validate surface morph target definitions and material palettes.
        for (rep_id, rep) in &self.representations {
            if let Representation::Surface(model) = rep {
                for (mat_id, mat) in &model.materials {
                    mat.validate()
                        .map_err(|e| format!("{rep_id}/materials/{mat_id}: {e}"))?;
                }
                for (target_name, spec) in &model.morph_targets {
                    spec.validate(model, target_name)
                        .map_err(|e| format!("{rep_id}/morph_targets/{target_name}: {e}"))?;
                }
            }
        }

        Ok(())
    }

    pub(crate) fn compiled_direction_variants(&self) -> Vec<DirectionVariantSpec> {
        self.direction_variants
            .iter()
            .map(|(logical, map)| DirectionVariantSpec {
                logical_clip: logical.clone(),
                sectors: map.sectors,
                variants: map
                    .variants
                    .iter()
                    .map(|(&sector, clip)| (sector, clip.clone()))
                    .collect(),
            })
            .collect()
    }

    /// A live 2D rig uses the same part and driver indices as its motion
    /// tracks, without a surface or a morph table.
    pub(crate) fn compile_live_extensions(
        &self,
        rep: &str,
        bones: &BTreeMap<&str, u16>,
        layers: voxlet_format::LiveLayers,
    ) -> Result<RigExtensions, String> {
        let mut ext = self
            .compile_rig_extensions(rep, bones, &BTreeMap::new(), &BTreeMap::new())?
            .unwrap_or_default();
        ext.live_layers = Some(layers);
        Ok(ext)
    }

    pub(crate) fn compile_rig_extensions(
        &self,
        rep: &str,
        bone_indices: &BTreeMap<&str, u16>,
        surfel_indices: &BTreeMap<&str, u16>,
        morph_target_indices: &BTreeMap<(String, String), u16>,
    ) -> Result<Option<RigExtensions>, String> {
        if !self.uses_driver_features() {
            return Ok(None);
        }
        let mut ext = RigExtensions::default();
        let mut param_index_map = BTreeMap::<&str, u16>::new();
        for (id, p) in &self.params {
            param_index_map.insert(id.as_str(), ext.params.len() as u16);
            ext.params.push(RigParamSpec {
                id: id.clone(),
                kind: p.kind,
                unit: p.unit.clone(),
                default_value: p.default_value,
                min: p.min,
                max: p.max,
                allow_action: p.allow_action,
                allow_host: p.allow_host,
            });
        }
        let mat_index_map: BTreeMap<String, u16> =
            if let Some(Representation::Surface(model)) = self.representations.get(rep) {
                let mut map = BTreeMap::new();
                for (id, m) in &model.materials {
                    map.insert(id.clone(), ext.materials.len() as u16);
                    ext.materials.push(RigMaterialEntry {
                        id: id.clone(),
                        rgb: m.rgb,
                        metallic: m.metallic,
                        roughness: m.roughness,
                        emissive: m.emissive,
                    });
                }
                map
            } else {
                BTreeMap::new()
            };

        for (id, drv) in &self.drivers {
            if drv.rep.as_deref().is_some_and(|r| r != rep) {
                continue;
            }
            let input = match &drv.input {
                DriverInputSpec::Param { param } => RigDriverInput::Param {
                    param_index: param_index_map[param.as_str()],
                },
                DriverInputSpec::ViewAzimuthDeg {
                    reference_bone,
                    front_axis,
                    right_axis,
                    zero_offset_deg,
                    transition_deg,
                } => RigDriverInput::ViewAzimuthDeg {
                    reference_bone_index: bone_indices[reference_bone.as_str()],
                    front_axis: *front_axis,
                    right_axis: *right_axis,
                    zero_offset_deg: *zero_offset_deg,
                    transition_deg: *transition_deg,
                },
            };
            let target = match &drv.target {
                DriverTargetSpec::BoneAngle { part, axis } => RigDriverTarget::BoneAngle {
                    bone_index: bone_indices[part.as_str()],
                    axis: *axis,
                },
                DriverTargetSpec::BoneTrs { part } => RigDriverTarget::BoneTrs {
                    bone_index: bone_indices[part.as_str()],
                },
                DriverTargetSpec::MorphWeight { part, target } => {
                    let surfel_index = *surfel_indices.get(part.as_str()).ok_or_else(|| {
                        format!("driver '{id}': target part '{part}' has no compiled surface")
                    })?;
                    let target_index = *morph_target_indices
                        .get(&(part.clone(), target.clone()))
                        .ok_or_else(|| {
                        format!(
                            "driver '{id}': unknown compiled morph target '{target}' on '{part}'"
                        )
                    })?;
                    RigDriverTarget::MorphWeight {
                        surfel_index,
                        target_index,
                    }
                }
                DriverTargetSpec::PartVisibility { part } => RigDriverTarget::PartVisibility {
                    bone_index: bone_indices[part.as_str()],
                },
                DriverTargetSpec::PartMaterial { part } => RigDriverTarget::PartMaterial {
                    bone_index: bone_indices[part.as_str()],
                },
            };
            ext.drivers.push(RigDriverSpec {
                id: id.clone(),
                scope: drv.scope,
                input,
                target,
                combine: drv.combine,
                samples: drv.samples.clone(),
            });
        }

        ext.direction_variants = self.compiled_direction_variants();

        for (action_id, action) in &self.actions {
            let dur = f64::from(action.duration_ms().max(1));
            let mut cext = ClipExtensions::default();
            for (param_name, keys) in &action.param_tracks {
                cext.param_tracks.push(ScalarParamTrack {
                    param_name: param_name.clone(),
                    keyframes: keys
                        .iter()
                        .map(|k| ScalarKeyframe {
                            t: (f64::from(k.ms) / dur) as f32,
                            value: k.value,
                        })
                        .collect(),
                });
            }
            if let Some(morphs) = action.morph_tracks.get(rep) {
                for (name, keys) in morphs {
                    cext.morph_tracks.push(ScalarParamTrack {
                        param_name: name.clone(),
                        keyframes: keys
                            .iter()
                            .map(|k| ScalarKeyframe {
                                t: (f64::from(k.ms) / dur) as f32,
                                value: k.value,
                            })
                            .collect(),
                    });
                }
            }
            if let Some(aps) = action.appearance_tracks.get(rep) {
                for (part_id, ap) in aps {
                    cext.appearance_tracks.push(DiscreteAppearanceTrack {
                        bone_id: part_id.clone(),
                        visibility_keys: ap
                            .visibility
                            .iter()
                            .map(|k| ((f64::from(k.ms) / dur) as f32, k.visible))
                            .collect(),
                        material_keys: ap
                            .material
                            .iter()
                            .map(|k| {
                                (
                                    (f64::from(k.ms) / dur) as f32,
                                    mat_index_map[&k.material_id],
                                )
                            })
                            .collect(),
                    });
                }
            }
            if !cext.param_tracks.is_empty()
                || !cext.morph_tracks.is_empty()
                || !cext.appearance_tracks.is_empty()
            {
                ext.clip_extensions.insert(action_id.clone(), cext);
            }
        }

        if ext.is_empty() {
            Ok(None)
        } else {
            Ok(Some(ext))
        }
    }
}

fn validate_scalar_keys(
    action_id: &str,
    name: &str,
    keys: &[ParamKey],
    dur: u32,
    min: f32,
    max: f32,
) -> Result<(), String> {
    if keys.is_empty() {
        return Err(format!("{action_id}/{name}: empty key list"));
    }
    for pair in keys.windows(2) {
        if pair[0].ms >= pair[1].ms {
            return Err(format!(
                "{action_id}/{name}: key times must strictly ascend"
            ));
        }
    }
    for k in keys {
        if k.ms > dur || !k.value.is_finite() || k.value < min || k.value > max {
            return Err(format!(
                "{action_id}/{name}: key at {} ms value {} outside [{min}, {max}]",
                k.ms, k.value
            ));
        }
    }
    Ok(())
}

// Convenience re-export so callers inspecting an Action can check extensions.
pub(super) fn _has_clip_tracks(action: &Action) -> bool {
    !action.param_tracks.is_empty()
        || !action.morph_tracks.is_empty()
        || !action.appearance_tracks.is_empty()
}
