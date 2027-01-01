//! A read-only two-parameter sweep of source or draft morph tables. This
//! intentionally does not infer that an action will reach the requested box.
mod cell;
mod tune;
use self::cell::{Cell, PROBES_PER_CELL};
use super::{grid, influences, Curve, Tracks};
use crate::shape_math::{EdgeGuard, Target};
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use voxlet_compiler::entity::{Document, DriverInputSpec, DriverTargetSpec};
use voxlet_format::RigParamKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub param: String,
    pub range: [f32; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub target: Target,
    pub axes: [Axis; 2],
    pub edge_guard: EdgeGuard,
}

impl Request {
    fn validate(&self, doc: &Document) -> Result<(), String> {
        if self.axes[0].param == self.axes[1].param {
            return Err("coupling needs two distinct scalar parameters".into());
        }
        for axis in &self.axes {
            let p = doc
                .params
                .get(&axis.param)
                .ok_or("unknown coupling parameter")?;
            let [lo, hi] = axis.range;
            if p.kind != RigParamKind::Scalar
                || !lo.is_finite()
                || !hi.is_finite()
                || lo >= hi
                || !(p.min..=p.max).contains(&lo)
                || !(p.min..=p.max).contains(&hi)
            {
                return Err(format!(
                    "{}: expected increasing coupling range within scalar limits",
                    axis.param
                ));
            }
        }
        Ok(())
    }
}

struct Witness {
    pair: [u32; 2],
    parameters: [f64; 2],
    ratio: f64,
}

#[derive(Default)]
struct Extrema {
    minimum: Option<Witness>,
    maximum: Option<Witness>,
}

impl Extrema {
    fn add(&mut self, pair: [u32; 2], parameters: [f64; 2], ratio: f64) {
        let make = || Witness {
            pair,
            parameters,
            ratio,
        };
        if self.minimum.as_ref().is_none_or(|p| ratio < p.ratio) {
            self.minimum = Some(make());
        }
        if self.maximum.as_ref().is_none_or(|p| ratio > p.ratio) {
            self.maximum = Some(make());
        }
    }

    fn exceeds(&self, path: &Tracks<'_>) -> bool {
        self.minimum
            .as_ref()
            .is_some_and(|m| m.ratio <= 1e-9 || m.ratio < path.min)
            || self.maximum.as_ref().is_some_and(|m| m.ratio > path.max)
    }

    fn report(&self, path: &Tracks<'_>, resolved: &influences::Resolved) -> Value {
        let describe = |w: &Witness| {
            json!({
                "ratio":w.ratio, "parameters":w.parameters,
                "affected_by_other_drivers":resolved.affected_by_other_drivers(w.pair),
                "pair":w.pair.map(|i|path.graph.nodes[i as usize].address())
            })
        };
        json!({"minimum":self.minimum.as_ref().map(describe),"maximum":self.maximum.as_ref().map(describe)})
    }
}

/// The order here is global target order, not parameter order. Only the
/// double-precision chord model may separate the two scalar contributions.
struct Motion<'a, 'b> {
    curves: &'a [Curve<'b>],
    axes: &'a [usize],
    offsets: &'a [Vec<(usize, Vec3)>],
}

impl Motion<'_, '_> {
    fn affine_offset(&self, id: usize, axis: usize, x: f32) -> DVec3 {
        let mut delta = DVec3::ZERO;
        for &(i, d) in &self.offsets[id] {
            if self.axes[i] == axis {
                let weight = self.curves[i].weight(x);
                if weight > 1e-6 {
                    delta += d.as_dvec3() * f64::from(weight);
                }
            }
        }
        delta
    }

    fn point(&self, id: usize, rest: DVec3, input: [f32; 2]) -> DVec3 {
        let mut p = rest.as_vec3();
        for &(i, d) in &self.offsets[id] {
            let weight = self.curves[i].weight(input[self.axes[i]]);
            if weight > 1e-6 {
                p += d * weight;
            }
        }
        p.as_dvec3()
    }
}

pub(in crate::shape_math) fn solve(
    input: &Request,
    doc: &Document,
    revision: &str,
) -> Result<Value, String> {
    input.validate(doc)?;
    let target = &input.target;
    let cloud = target.cloud(doc, revision)?;
    let model = cloud.model;
    let patches = &model.nodes[&target.part].patches;
    let mut path = Tracks::new(&input.edge_guard, &cloud.points, patches)?;
    let mut selected = BTreeMap::new();
    let mut skipped = Vec::new();
    let mut other_drivers = 0usize;
    let mut other_targets = BTreeMap::new();
    for driver in doc.drivers.values() {
        let DriverTargetSpec::MorphWeight { part, target: name } = &driver.target else {
            continue;
        };
        if part != &target.part || driver.rep.as_ref().is_some_and(|r| r != &target.rep) {
            continue;
        }
        let axis = input.axes.iter().position(
            |a| matches!(&driver.input, DriverInputSpec::Param{param} if param == &a.param),
        );
        let spec = model
            .morph_targets
            .get(name)
            .filter(|s| s.part == target.part)
            .ok_or_else(|| format!("{name}: missing coupling target on {}", target.part))?;
        let Some(axis) = axis else {
            // Several additive writers can refer to the same table.
            // Resolve it once per target and hold its contribution at zero.
            other_drivers += 1;
            other_targets.insert(name.as_str(), spec);
            continue;
        };
        if let Some(curve) = Curve::new(driver, spec) {
            if selected.insert(name.as_str(), (axis, curve)).is_some() {
                return Err(format!("{name}: ambiguous coupling writers"));
            }
        } else {
            skipped.push(spec);
        }
    }
    let (axes, curves): (Vec<_>, Vec<_>) = selected.into_values().unzip();
    let knots = [0, 1].map(|i| {
        let [start, end] = input.axes[i].range;
        grid(
            start,
            end,
            curves
                .iter()
                .zip(&axes)
                .filter_map(|(c, &k)| (k == i).then_some(c)),
        )
        .into_iter()
        .map(|k| k.parameter)
        .collect::<Vec<_>>()
    });
    let requested = path.graph.links.len();
    let others = other_targets.into_values().collect::<Vec<_>>();
    let resolved = influences::resolve(&mut path.graph, &curves, &skipped, &others, patches);
    let offsets = &resolved.offsets;
    let unresolved = requested - path.graph.links.len();
    let cells = (knots[0].len() - 1).saturating_mul(knots[1].len() - 1);
    path.reserve_intervals(cells.saturating_mul(PROBES_PER_CELL))
        .map_err(|_| "coupling search budget exceeded; limit ranges or specify fewer edges")?;
    let motion = Motion {
        curves: &curves,
        axes: &axes,
        offsets,
    };
    let mut sampled = Extrema::default();
    let mut model_bounds = Extrema::default();
    let mut joint_links = 0usize;
    let mut varying_joint_links = 0usize;
    let mut other_morph_links = 0usize;
    let mut first_other_morph_link = None;
    for &pair in &path.graph.links {
        if resolved.affected_by_other_drivers(pair) {
            other_morph_links += 1;
            first_other_morph_link
                .get_or_insert_with(|| pair.map(|i| path.graph.nodes[i as usize].address()));
        }
        let [a, b] = pair.map(|id| id as usize);
        let pa = path.graph.nodes[a].rest;
        let pb = path.graph.nodes[b].rest;
        let rest = pb - pa;
        let length = rest.length();
        let mut touches = [false; 2];
        for &(k, _) in offsets[a].iter().chain(&offsets[b]) {
            touches[axes[k]] = true;
        }
        joint_links += usize::from(touches == [true, true]);
        let mut varies = [false; 2];
        for x in knots[0].windows(2) {
            for y in knots[1].windows(2) {
                let ranges = [[x[0], x[1]], [y[0], y[1]]];
                let mut origin = rest;
                let steps = [0, 1].map(|i| {
                    let [lo, hi] = ranges[i].map(|value| {
                        motion.affine_offset(b, i, value) - motion.affine_offset(a, i, value)
                    });
                    varies[i] |= lo != hi;
                    origin += lo;
                    hi - lo
                });
                let cell = Cell {
                    ranges,
                    origin,
                    steps,
                };
                cell.visit(
                    |at, distance| model_bounds.add(pair, at, distance / length),
                    |at| {
                        let distance = motion.point(b, pb, at).distance(motion.point(a, pa, at));
                        if !distance.is_finite() {
                            return Err("non-finite coupling sample".into());
                        }
                        sampled.add(pair, at.map(f64::from), distance / length);
                        Ok(())
                    },
                )?;
            }
        }
        varying_joint_links += usize::from(varies == [true, true]);
    }
    let defaults = [0, 1].map(|i| doc.params[&input.axes[i].param].default_value);
    let tuning = tune::suggest(&sampled, &mut path, &motion, &knots, defaults);
    let status = if sampled.exceeds(&path) {
        "sampled_violation"
    } else if model_bounds.exceeds(&path) {
        "model_risk"
    } else if unresolved > 0 || requested == 0 {
        "unresolved"
    } else if other_morph_links > 0 {
        "other_drivers_present"
    } else if joint_links == 0 {
        "no_joint_links"
    } else if varying_joint_links == 0 {
        "no_joint_variation"
    } else {
        "no_violation_sampled"
    };
    Ok(json!({
        "scope":"source_two_scalars_pre_skin", "status":status,
        "axes":input.axes,"knots":knots,"cells_per_link":cells,
        "included_targets":([0,1].map(|k| axes.iter().filter(|&&a| a==k).count())),
        "excluded_drivers":skipped.len(),"other_morph_drivers":other_drivers,
        "other_morph_links":other_morph_links,"first_other_morph_link":first_other_morph_link,
        "links":path.graph.links.len(),"joint_links":joint_links,"varying_joint_links":varying_joint_links,"unresolved_links":unresolved,
        "model":model_bounds.report(&path,&resolved),"sampled":sampled.report(&path,&resolved), "tuning":tuning
    }))
}
