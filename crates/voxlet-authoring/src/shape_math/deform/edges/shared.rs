//! Check one explicitly guarded interval against the union of scalar knots
//! already in the source and staged for the same representation and part.
//! Rest coordinates only. Other parameters, animation and skinning require playback.
pub mod coupling;
mod influences;
use super::{Knot, Tracks};
use crate::guard::Mutation;
use crate::shape_math::deform::{select, Deformation};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_compiler::{
    entity::{Change, Document, DriverInputSpec, DriverSpec, DriverTargetSpec},
    pipelines::surface::MorphTargetSpec,
};
use voxlet_format::{RigDriverCombine, RigDriverSampleValue, RigDriverScope};

struct Curve<'a> {
    keys: Vec<(f32, f32)>,
    target: &'a MorphTargetSpec,
}

impl<'a> Curve<'a> {
    fn new(driver: &DriverSpec, target: &'a MorphTargetSpec) -> Option<Self> {
        if driver.scope != RigDriverScope::ActorShared
            || driver.combine != RigDriverCombine::Exclusive
            || driver.samples.is_empty()
        {
            return None;
        }
        let mut keys = Vec::with_capacity(driver.samples.len());
        for sample in &driver.samples {
            let RigDriverSampleValue::Scalar { value } = sample.value else {
                return None;
            };
            if !(0.0..=1.).contains(&value) || !sample.input.is_finite() {
                return None;
            }
            keys.push((sample.input, value));
        }
        if keys.windows(2).any(|p| {
            let span = p[1].0 - p[0].0;
            !span.is_finite() || span < 1e-6
        }) {
            return None;
        }
        Some(Self { keys, target })
    }

    fn weight(&self, input: f32) -> f32 {
        let i = self.keys.partition_point(|&(x, _)| x <= input);
        if i == 0 {
            return self.keys[0].1;
        }
        let (a, first) = self.keys[i - 1];
        let Some(&(b, last)) = self.keys.get(i) else {
            return first;
        };
        let u = ((input - a) / (b - a)).clamp(0., 1.);
        (first + (last - first) * u).clamp(0., 1.)
    }
    /// The runtime skips weights <= 1e-6. On each monotone piece find
    /// the adjacent representable inputs on either side of that jump.
    /// Bisection on ordered float bits takes at most 32 steps.
    fn switches(&self, lo: f32, hi: f32, params: &mut Vec<f32>) {
        for pair in self.keys.windows(2) {
            let (a, b) = (pair[0].0.max(lo), pair[1].0.min(hi));
            if let Some(edge) = super::super::quality::cutoff(a, b, |x| self.weight(x)) {
                params.extend(edge);
            }
        }
    }
}

fn grid<'a, 'b: 'a>(
    start: f32,
    end: f32,
    curves: impl IntoIterator<Item = &'a Curve<'b>>,
) -> Vec<Knot> {
    let mut params = vec![start, end];
    for curve in curves {
        curve.switches(start.min(end), start.max(end), &mut params);
        params.extend(
            curve
                .keys
                .iter()
                .map(|s| s.0)
                .filter(|&x| x > start.min(end) && x < start.max(end)),
        );
    }
    params.sort_unstable_by(f32::total_cmp);
    params.dedup();
    if end < start {
        params.reverse();
    }
    let span = f64::from(end) - f64::from(start);
    params
        .into_iter()
        .map(|parameter| Knot {
            t: (f64::from(parameter) - f64::from(start)) / span,
            parameter,
        })
        .collect()
}

/// Resolve from the actual emitted operations, including explicitly omitted
/// neutral targets, instead of assuming that input segment k is target k.
pub(in crate::shape_math) fn combined(
    input: &Deformation,
    doc: &Document,
    revision: &str,
    changes: &[Mutation],
    index: usize,
) -> Result<Option<Value>, String> {
    let (Some(guard), Some(binding)) = (&input.edge_guard, &input.binding) else {
        return Ok(None);
    };
    let target = &input.target;
    let model = crate::shape_math::source::surface(doc, &target.rep, &target.part)?;
    let mut targets = BTreeMap::new();
    let mut drivers = Vec::new();
    let mut peers = false;
    let mut consider = |d: &DriverSpec, other: bool| {
        if d.rep.as_ref().is_none_or(|r| r == &target.rep)
            && matches!(&d.input,DriverInputSpec::Param{param} if param == &binding.param)
            && matches!(&d.target,DriverTargetSpec::MorphWeight{part,..} if part == &target.part)
        {
            peers |= other;
            true
        } else {
            false
        }
    };
    drivers.extend(doc.drivers.values().filter(|d| consider(d, true)));
    for (i, mutation) in changes
        .iter()
        .enumerate()
        .filter(|(_, m)| m.rep == target.rep)
    {
        for op in &mutation.ops {
            match &op.change {
                Change::UpsertDriver { spec, .. } if consider(spec, i != index) => {
                    drivers.push(spec)
                }
                Change::UpsertMorphTarget { name, spec } if spec.part == target.part => {
                    targets.insert(name.as_str(), spec);
                }
                _ => {}
            }
        }
    }
    if !peers {
        return Ok(None);
    }
    // Preserve the same target-name order as the compiler. Unknown additive,
    // clipped or view-relative curves do not count as evidence of safe motion.
    let mut curves = BTreeMap::new();
    let mut skipped = Vec::new();
    for d in drivers {
        let DriverTargetSpec::MorphWeight { target: name, .. } = &d.target else {
            continue;
        };
        let spec = targets
            .get(name.as_str())
            .copied()
            .or_else(|| model.morph_targets.get(name));
        let spec = spec
            .filter(|s| s.part == target.part)
            .ok_or_else(|| format!("{name}: missing shared morph target on {}", target.part))?;
        if let Some(curve) = Curve::new(d, spec) {
            if curves.insert(name.as_str(), curve).is_some() {
                return Err(format!("{name}: ambiguous writers for shared scalar"));
            }
        } else {
            skipped.push(spec);
        }
    }
    let curves = curves.into_values().collect::<Vec<_>>();
    let parameter = doc
        .params
        .get(&binding.param)
        .ok_or("missing bound parameter")?;
    let start = parameter.default_value;
    // Beyond a driver's last key it holds its final weight, while another
    // driver of the same scalar may still be moving on that side of neutral.
    let end = if binding.end > start {
        parameter.max
    } else {
        parameter.min
    };
    let knots = grid(start, end, &curves);
    let selected = select(input, doc, revision)?;
    let patches = &model.nodes[&target.part].patches;
    let mut path = Tracks::new(guard, &selected.cloud.points, patches)?;
    let all_links = path.graph.links.len();
    let influences = influences::resolve(&mut path.graph, &curves, &skipped, &[], patches).offsets;
    let unresolved = all_links - path.graph.links.len();
    path.reserve_intervals(knots.len() - 1)?;
    let report = path.measure(&knots, true, |id, i, f| {
        let a = f64::from(knots[i].parameter);
        let b = f64::from(knots[i + 1].parameter);
        let scalar = ((1. - f) * a + f * b) as f32;
        let mut p = path.graph.nodes[id].rest.as_vec3();
        for &(k, delta) in &influences[id] {
            let w = curves[k].weight(scalar);
            if w > 1e-6 {
                p += delta * w;
            }
        }
        p.as_dvec3()
    })?;
    if report.met == Some(false) {
        let bad = report
            .minimum
            .as_ref()
            .filter(|e| e.ratio <= 1e-9 || e.ratio < path.min)
            .or(report.maximum.as_ref())
            .ok_or("missing shared edge witness")?;
        let [a, b] = &bad.pair;
        let scalar = (1. - bad.t) * f64::from(start) + bad.t * f64::from(end);
        return Err(format!(
            "combined edge guard failed at {}={scalar}: {}/{} to {}/{} ratio {}; adjust shared motion or join the regions",
            binding.param,a.patch,a.point_id,b.patch,b.point_id,bad.ratio
        ));
    }
    Ok(Some(json!({
        "scope":"same_scalar_part_local","param":binding.param,"range":[start,end],
        "knots":knots, "included_targets":curves.len(),"excluded_drivers":skipped.len(),"unresolved_links":unresolved,
        "complete_for_scalar":unresolved==0,"report":report
    })))
}
