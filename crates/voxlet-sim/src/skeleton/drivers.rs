//! Resolve scalar tracks and scoped driver samples before composing local poses.

use std::collections::HashMap;

use glam::{Quat, Vec3};
use voxlet_format::{
    RigDriverCombine, RigDriverInput, RigDriverSample, RigDriverSampleValue, RigDriverScope,
    RigDriverTarget, RigExtensions, ScalarKeyframe,
};

use crate::agent_rt::{ParamValueSource, ResolvedParamValue};

pub(crate) fn sample_scalar_track(kfs: &[ScalarKeyframe], t: f32) -> Option<f32> {
    let first = kfs.first()?;
    if t <= first.t || kfs.len() == 1 {
        return Some(first.value);
    }
    let last = kfs.last()?;
    if t >= last.t {
        return Some(last.value);
    }
    let right = kfs.partition_point(|k| k.t < t).clamp(1, kfs.len() - 1);
    let (a, b) = (kfs[right - 1], kfs[right]);
    let span = (b.t - a.t).max(1e-6);
    let u = ((t - a.t) / span).clamp(0.0, 1.0);
    Some(a.value + (b.value - a.value) * u)
}

pub(crate) fn sample_driver_value(
    samples: &[RigDriverSample],
    input: f32,
) -> Option<(RigDriverSampleValue, [f32; 2], f32)> {
    let first = samples.first()?;
    if samples.len() == 1 || input <= first.input {
        return Some((first.value.clone(), [first.input, first.input], 0.0));
    }
    let last = samples.last()?;
    if input >= last.input {
        return Some((last.value.clone(), [last.input, last.input], 1.0));
    }
    let right = samples
        .partition_point(|s| s.input <= input)
        .clamp(1, samples.len() - 1);
    let (a, b) = (&samples[right - 1], &samples[right]);
    let u = ((input - a.input) / (b.input - a.input).max(1e-6)).clamp(0.0, 1.0);
    let value = match (&a.value, &b.value) {
        (
            RigDriverSampleValue::Scalar { value: v0 },
            RigDriverSampleValue::Scalar { value: v1 },
        ) => RigDriverSampleValue::Scalar {
            value: v0 + (v1 - v0) * u,
        },
        (
            RigDriverSampleValue::Trs {
                translation: t0,
                rotation_quat: r0,
                scale: s0,
            },
            RigDriverSampleValue::Trs {
                translation: t1,
                rotation_quat: r1,
                scale: s1,
            },
        ) => {
            let q0 = Quat::from_array(*r0).normalize();
            let mut q1 = Quat::from_array(*r1).normalize();
            if q0.dot(q1) < 0.0 {
                q1 = -q1;
            }
            RigDriverSampleValue::Trs {
                translation: Vec3::from_array(*t0)
                    .lerp(Vec3::from_array(*t1), u)
                    .to_array(),
                rotation_quat: q0.slerp(q1, u).normalize().to_array(),
                scale: Vec3::from_array(*s0)
                    .lerp(Vec3::from_array(*s1), u)
                    .to_array(),
            }
        }
        (RigDriverSampleValue::Bool { value: v0 }, _) => RigDriverSampleValue::Bool { value: *v0 },
        (RigDriverSampleValue::MaterialIndex { index }, _) => {
            RigDriverSampleValue::MaterialIndex { index: *index }
        }
        _ => a.value.clone(),
    };
    Some((value, [a.input, b.input], u))
}

pub(crate) fn resolve_rig_params(
    ext: &RigExtensions,
    clip_id: &str,
    time: f32,
    overrides: &HashMap<String, f32>,
    interactions: Option<&HashMap<String, f32>>,
) -> (Vec<f32>, Vec<ResolvedParamValue>) {
    let cext = ext.clip_extensions.get(clip_id);
    let mut values = Vec::with_capacity(ext.params.len());
    let mut resolved = Vec::with_capacity(ext.params.len());
    for p in &ext.params {
        let mut val = p.default_value;
        let mut src = ParamValueSource::Default;
        if p.allow_action {
            if let Some(track) =
                cext.and_then(|c| c.param_tracks.iter().find(|t| t.param_name == p.id))
            {
                let sampled = match p.kind {
                    voxlet_format::RigParamKind::Scalar => {
                        sample_scalar_track(&track.keyframes, time)
                    }
                    _ => {
                        let next = track.keyframes.partition_point(|k| k.t <= time);
                        track.keyframes.get(next.saturating_sub(1)).map(|k| k.value)
                    }
                };
                if let Some(v) = sampled {
                    val = v.clamp(p.min, p.max);
                    src = ParamValueSource::ActionTrack;
                }
            }
        }
        if let Some(&input) = interactions.and_then(|inputs| inputs.get(&p.id)) {
            val = input;
            src = ParamValueSource::Interaction;
        }
        if p.allow_host {
            if let Some(&ov) = overrides.get(&p.id) {
                if ov.is_finite() {
                    val = ov.clamp(p.min, p.max);
                    src = ParamValueSource::HostOverride;
                }
            }
        }
        values.push(val);
        resolved.push(ResolvedParamValue {
            id: p.id.clone(),
            value: val,
            min: p.min,
            max: p.max,
            allow_host: p.allow_host,
            kind: p.kind,
            source: src,
        });
    }
    (values, resolved)
}

#[derive(Default)]
pub(super) struct DriverBoneOffset {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

impl DriverBoneOffset {
    pub(super) fn apply(&self, pos: &mut Vec3, rotation: &mut Quat, scale: &mut Vec3) {
        *pos += self.translation;
        *rotation = (*rotation * self.rotation).normalize();
        *scale *= self.scale;
    }

    fn identity() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    fn apply_scalar_angle(&mut self, axis: [f32; 3], deg: f32) {
        let ax = Vec3::from_array(axis).normalize_or_zero();
        if ax.length_squared() > 0.0 && deg.is_finite() {
            let dq = Quat::from_axis_angle(ax, deg.to_radians());
            self.rotation = (self.rotation * dq).normalize();
        }
    }

    fn apply_trs(&mut self, t: [f32; 3], r: [f32; 4], s: [f32; 3]) {
        self.translation += Vec3::from_array(t);
        self.rotation = (self.rotation * Quat::from_array(r).normalize()).normalize();
        self.scale *= Vec3::from_array(s);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_scope_drivers(
    ext: &RigExtensions,
    scope: RigDriverScope,
    param_values: &[f32],
    view_values: Option<&HashMap<String, RigDriverSampleValue>>,
    bone_offsets: &mut HashMap<usize, DriverBoneOffset>,
    morph_weights: &mut HashMap<(u16, u16), f32>,
    bone_vis: &mut HashMap<usize, bool>,
    bone_mat: &mut HashMap<usize, u16>,
) {
    let mut matching: Vec<_> = ext.drivers.iter().filter(|d| d.scope == scope).collect();
    matching.sort_by_key(|d| match d.combine {
        RigDriverCombine::Exclusive => (0u8, 0u32),
        RigDriverCombine::Additive { order, .. } => (1u8, order),
    });
    for drv in matching {
        let value = match drv.input {
            RigDriverInput::Param { param_index } => param_values
                .get(param_index as usize)
                .and_then(|&p| sample_driver_value(&drv.samples, p))
                .map(|s| s.0),
            RigDriverInput::ViewAzimuthDeg { .. } => {
                view_values.and_then(|v| v.get(&drv.id)).cloned()
            }
        };
        let Some(val) = value else {
            continue;
        };
        let clamped_scalar = |v: f32| match drv.combine {
            RigDriverCombine::Additive {
                clamp: Some([lo, hi]),
                ..
            } => v.clamp(lo, hi),
            _ => v,
        };
        match (&drv.target, val) {
            (
                RigDriverTarget::BoneAngle { bone_index, axis },
                RigDriverSampleValue::Scalar { value },
            ) => {
                bone_offsets
                    .entry(*bone_index as usize)
                    .or_insert_with(DriverBoneOffset::identity)
                    .apply_scalar_angle(*axis, clamped_scalar(value));
            }
            (
                RigDriverTarget::BoneTrs { bone_index },
                RigDriverSampleValue::Trs {
                    translation,
                    rotation_quat,
                    scale,
                },
            ) => {
                bone_offsets
                    .entry(*bone_index as usize)
                    .or_insert_with(DriverBoneOffset::identity)
                    .apply_trs(translation, rotation_quat, scale);
            }
            (
                RigDriverTarget::MorphWeight {
                    surfel_index,
                    target_index,
                },
                RigDriverSampleValue::Scalar { value },
            ) => {
                let entry = morph_weights
                    .entry((*surfel_index, *target_index))
                    .or_insert(0.0);
                match drv.combine {
                    RigDriverCombine::Exclusive => *entry = value.clamp(0.0, 1.0),
                    RigDriverCombine::Additive { .. } => {
                        *entry += clamped_scalar(value);
                    }
                }
            }
            (
                RigDriverTarget::PartVisibility { bone_index },
                RigDriverSampleValue::Bool { value },
            ) => {
                bone_vis.insert(*bone_index as usize, value);
            }
            (
                RigDriverTarget::PartMaterial { bone_index },
                RigDriverSampleValue::MaterialIndex { index },
            ) => {
                bone_mat.insert(*bone_index as usize, index);
            }
            _ => {}
        }
    }
}
