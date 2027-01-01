//! Only locate scalar breakpoints here. World positions always come from Replay.
use super::{crossings, key_bracket, AutomaticSampling};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::Product;
use voxlet_format::{
    ClipExtensions, MotionClip3D, RigDriverCombine, RigDriverInput, RigDriverSample,
    RigDriverSampleValue, RigDriverScope, RigDriverSpec, RigDriverTarget, RigExtensions,
    RigParamKind, RigParamSpec, ScalarParamTrack,
};

struct Driver<'a> {
    spec: &'a RigDriverSpec,
    param: &'a RigParamSpec,
    track: Option<&'a ScalarParamTrack>,
}

impl Driver<'_> {
    fn input(&self, t: f32) -> f32 {
        let Some(track) = self.track else {
            return self.param.default_value;
        };
        let value = if self.param.kind == RigParamKind::Scalar {
            track.sample(t)
        } else {
            // resolve_rig_params holds the first key even before its time.
            let n = track.keyframes.partition_point(|k| k.t <= t);
            track.keyframes[n.saturating_sub(1)].value
        };
        value.clamp(self.param.min, self.param.max)
    }

    // Match skeleton::drivers::sample_driver_value for scalar outputs. Unlike
    // an action track, the interval starting at an interior knot owns equality.
    fn scalar(&self, t: f32) -> Result<f32, String> {
        let value = |s: &RigDriverSample| match s.value {
            RigDriverSampleValue::Scalar { value } => Ok(value),
            _ => Err("expected a scalar driver output".to_string()),
        };
        let p = self.input(t);
        let samples = &self.spec.samples;
        let first = samples.first().ok_or("missing posed driver sample")?;
        if p <= first.input || samples.len() == 1 {
            return value(first);
        }
        let right = samples.partition_point(|s| s.input <= p);
        let a = &samples[right.saturating_sub(1)];
        let Some(b) = samples.get(right) else {
            return value(a);
        };
        let u = ((p - a.input) / (b.input - a.input).max(1e-6)).clamp(0., 1.);
        let v = value(a)?;
        Ok(v + (value(b)? - v) * u)
    }
}

impl AutomaticSampling {
    fn clamp_crossings(
        &mut self,
        clock: &MotionClip3D,
        bounds: &BTreeSet<u32>,
        limits: [f32; 2],
        raw: impl Fn(f32) -> Result<f32, String>,
    ) -> Result<(), String> {
        let [low, high] = limits;
        if low == high {
            return Ok(());
        }
        crossings(
            clock,
            bounds,
            |t| {
                let v = raw(t)?;
                // Equality is still inside. A curve that merely touches a
                // limit at an endpoint does not add a spurious extra sample.
                Ok((usize::from(v >= low) + usize::from(v > high), v))
            },
            |i| limits[i],
            &mut self.clamp_brackets_ms,
            &mut self.inexact_clamp_brackets_ms,
        )
    }
}

pub(super) fn collect(
    sampling: &mut AutomaticSampling,
    clock: &MotionClip3D,
    product: &Product,
    rig: &RigExtensions,
    clip: &ClipExtensions,
) -> Result<(), String> {
    let last = sampling.last_before_wrap_ms.unwrap_or(sampling.duration_ms);
    let mut cuts = BTreeSet::from([0, last]);
    let mut morphs = BTreeMap::<(u16, u16), Vec<Driver<'_>>>::new();
    for spec in &rig.drivers {
        if spec.scope == RigDriverScope::ViewRelative
            || matches!(spec.target, RigDriverTarget::PartMaterial { .. })
        {
            continue;
        }
        let RigDriverInput::Param { param_index } = spec.input else {
            continue;
        };
        let param = rig
            .params
            .get(param_index as usize)
            .ok_or("missing posed parameter")?;
        let track = clip
            .param_tracks
            .iter()
            .find(|t| param.allow_action && t.param_name == param.id);
        let driver = Driver { spec, param, track };
        if let Some(track) = track.filter(|t| t.keyframes.len() >= 2 && spec.samples.len() >= 2) {
            let mut bounds = BTreeSet::from([0, last]);
            let held = param.kind != RigParamKind::Scalar;
            for key in &track.keyframes {
                let bracket = key_bracket(clock, key.t, held, last);
                bounds.extend(bracket);
                if held {
                    sampling.record_switch(clock, bracket, |t| driver.input(t))?;
                }
            }
            if !held {
                crossings(
                    clock,
                    &bounds,
                    |t| {
                        let p = driver.input(t);
                        Ok((spec.samples.partition_point(|s| s.input <= p), p))
                    },
                    |i| spec.samples[i].input,
                    &mut sampling.driver_brackets_ms,
                    &mut sampling.inexact_driver_brackets_ms,
                )?;
            }
            if let RigDriverCombine::Additive {
                clamp: Some(limits),
                ..
            } = spec.combine
            {
                if matches!(
                    spec.target,
                    RigDriverTarget::BoneAngle { .. } | RigDriverTarget::MorphWeight { .. }
                ) {
                    bounds.extend(sampling.driver_brackets_ms.iter().flatten().copied());
                    sampling.clamp_crossings(clock, &bounds, limits, |t| driver.scalar(t))?;
                }
            }
            cuts.extend(bounds);
        }
        // Constant and held inputs can shift the saturation point of a sum.
        if let RigDriverTarget::MorphWeight {
            surfel_index,
            target_index,
        } = spec.target
        {
            morphs
                .entry((surfel_index, target_index))
                .or_default()
                .push(driver);
        }
    }

    // The player adds named clip weights *after* all drivers and saturates
    // each final draw weight. Split the sum at every constituent breakpoint.
    cuts.extend(sampling.driver_brackets_ms.iter().flatten().copied());
    cuts.extend(sampling.clamp_brackets_ms.iter().flatten().copied());
    for ((asset, index), mut drivers) in morphs {
        let target = product
            .bundle
            .surfels
            .get(asset as usize)
            .and_then(|s| s.morph_table.as_ref())
            .and_then(|m| m.targets.get(index as usize))
            .ok_or("missing posed morph target")?;
        let action = clip
            .morph_tracks
            .iter()
            .find(|t| t.param_name == target.name);
        if drivers.len() == 1 && action.is_none() {
            continue;
        }
        let mut bounds = cuts.clone();
        if let Some(track) = action {
            for key in &track.keyframes {
                bounds.extend(key_bracket(clock, key.t, false, last));
            }
        }
        drivers.sort_by_key(|d| {
            let order = match d.spec.combine {
                RigDriverCombine::Exclusive => None,
                RigDriverCombine::Additive { order, .. } => Some(order),
            };
            (d.spec.scope == RigDriverScope::ActorShared, order)
        });
        sampling.clamp_crossings(clock, &bounds, [0., 1.], |t| {
            let mut weight = 0.;
            for d in &drivers {
                let v = d.scalar(t)?;
                match d.spec.combine {
                    RigDriverCombine::Exclusive => weight = v.clamp(0., 1.),
                    RigDriverCombine::Additive { clamp, .. } => {
                        weight += clamp.map_or(v, |[lo, hi]| v.clamp(lo, hi));
                    }
                }
            }
            Ok(weight + action.map_or(0., |track| track.sample(t)))
        })?;
    }
    Ok(())
}
