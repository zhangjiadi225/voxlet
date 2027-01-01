//! Discrete rest neighbours can collapse even when every sampled spatial
//! derivative is regular. Bound the *whole* linear time segment of each chord.
mod graph;
mod shared;
use super::{sampling::Knot, Point};
use glam::{DVec3, Vec3};
use graph::Graph;
use serde::{Deserialize, Serialize};
pub(in crate::shape_math) use shared::combined;
pub use shared::coupling;
use std::collections::BTreeMap;
use voxlet_compiler::pipelines::surface::Patch;
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub patch: String,
    pub point_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeGuard {
    /// None infers links within each affected patch. Explicit pairs may
    /// bridge two patches, including a fixed endpoint outside the selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairs: Option<Vec<[Endpoint; 2]>>,
    #[serde(default)]
    pub min_ratio: Option<f64>,
    #[serde(default)]
    pub max_ratio: Option<f64>,
}

#[derive(Serialize)]
struct Extremum {
    ratio: f64,
    basis: &'static str,
    pair: [Endpoint; 2],
    t: f64,
    segment: usize,
}

#[derive(Serialize)]
pub(super) struct Report {
    inferred: bool,
    links: usize,
    boundary_links: usize,
    minimum: Option<Extremum>,
    maximum: Option<Extremum>,
    pub met: Option<bool>,
}

/// A time span may have edge compression even when both endpoint
/// maps are perfect rotations. Reuse one rest graph over all trial splits.
pub(super) struct Tracks<'a> {
    graph: Graph<'a>,
    min: f64,
    max: f64,
    inferred: bool,
    displacements: Vec<Vec3>,
    remaining: usize,
}

impl<'a> Tracks<'a> {
    pub fn new(
        guard: &EdgeGuard,
        points: &[Point<'a>],
        patches: &'a BTreeMap<String, Patch>,
    ) -> Result<Self, String> {
        let min = guard.min_ratio.unwrap_or(0.);
        let max = guard.max_ratio.unwrap_or(f64::MAX);
        if !(0.0..=1.).contains(&min) || !max.is_finite() || max < 1. {
            return Err("edge guard ratios must bracket 1 and be nonnegative".into());
        }
        let graph = Graph::new(guard, points, patches)?;
        Ok(Self {
            graph,
            min,
            max,
            inferred: guard.pairs.is_none(),
            displacements: Vec::new(),
            remaining: 64_000_000,
        })
    }

    pub fn begin(&mut self, count: usize) -> Result<(), String> {
        let n = self.graph.moving.saturating_mul(count);
        if n > VoxletLimits::default().max_morph_total_deltas {
            return Err("too many edge samples; narrow the selection or reduce segments".into());
        }
        self.displacements.clear();
        self.displacements.reserve(n);
        Ok(())
    }

    pub fn push(&mut self, delta: Vec3) {
        self.displacements.push(delta);
    }

    fn reserve_intervals(&mut self, count: usize) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(self.graph.links.len().saturating_mul(count))
            .ok_or("edge interval budget exceeded; supply fewer pairs or reduce the selection")?;
        Ok(())
    }

    /// During adaptive planning, two endpoints are explicitly supplied.
    /// On the final pass the first sample is the reference pose.
    pub fn check(&mut self, knots: &[Knot], rest_first: bool) -> Result<Report, String> {
        self.reserve_intervals(knots.len() - 1)?;
        let start = usize::from(rest_first);
        let stride = knots.len() - start;
        let delta = |id: usize, k: usize| {
            if id >= self.graph.moving || k < start {
                Vec3::ZERO
            } else {
                self.displacements[id * stride + k - start]
            }
        };

        self.measure(knots, false, |id, i, f| {
            let weights = super::quality::weights(f, knots[i].parameter, knots[i + 1].parameter);
            let mut p = self.graph.nodes[id].rest.as_vec3();
            for (j, w) in weights.into_iter().enumerate() {
                if w > 1e-6 {
                    p += delta(id, i + j) * w;
                }
            }
            p.as_dvec3()
        })
    }

    fn measure(
        &self,
        knots: &[Knot],
        discrete_inputs: bool,
        position: impl Fn(usize, usize, f64) -> DVec3,
    ) -> Result<Report, String> {
        let graph = &self.graph;
        let mut report = Report {
            inferred: self.inferred,
            links: self.graph.links.len(),
            boundary_links: self.graph.boundary_links,
            minimum: None,
            maximum: None,
            met: None,
        };
        // Combined guards already insert these switches into their knot grid.
        let cutoffs = if discrete_inputs {
            Vec::new()
        } else {
            knots
                .windows(2)
                .map(|p| super::quality::cutoff_probes(p[0].parameter, p[1].parameter))
                .collect::<Vec<_>>()
        };
        for &[a, b] in &graph.links {
            let (a, b) = (a as usize, b as usize);
            let length = graph.nodes[a].rest.distance(graph.nodes[b].rest);
            let mut v = position(b, 0, 0.) - position(a, 0, 0.);
            for (i, span) in knots.windows(2).enumerate() {
                let end = position(b, i, 1.) - position(a, i, 1.);
                let shift = end - v;
                // Adjacent scalar inputs can straddle a weight cutoff. There
                // is no representable pose between them. Do not invent one.
                let (x, y) = (span[0].parameter, span[1].parameter);
                let jump = discrete_inputs && x.min(y).next_up() >= x.max(y);
                let u = if jump {
                    if end.length_squared() < v.length_squared() {
                        1.
                    } else {
                        0.
                    }
                } else if shift.length_squared() > 0. {
                    (-v.dot(shift) / shift.length_squared()).clamp(0., 1.)
                } else {
                    0.
                };
                let ratio = (v * (1. - u) + end * u).length() / length;
                let (peak, t) = if v.length_squared() >= end.length_squared() {
                    (v.length() / length, 0.)
                } else {
                    (end.length() / length, 1.)
                };
                if !ratio.is_finite() || !peak.is_finite() {
                    return Err("non-finite edge strain".into());
                }
                let stamp = |ratio, fraction, basis| Extremum {
                    ratio,
                    basis,
                    segment: i + 1,
                    t: span[0].t + (span[1].t - span[0].t) * fraction,
                    pair: [a, b].map(|k| graph.nodes[k].address()),
                };
                let basis = if jump {
                    "sampled_f32"
                } else {
                    "endpoint_chord"
                };
                if report.minimum.as_ref().is_none_or(|e| ratio < e.ratio) {
                    report.minimum = Some(stamp(ratio, u, basis));
                }
                if report.maximum.as_ref().is_none_or(|e| peak > e.ratio) {
                    report.maximum = Some(stamp(peak, t, basis));
                }
                if jump {
                    v = end;
                    continue;
                }
                // Rounding the accumulated f32 position can close an edge
                // even when both rounded endpoint vectors are identical.
                // Probe at binary quarters, the chord minimum and both sides
                // of each activation jump, even on single-task measurements.
                for f in [0.25, 0.5, 0.75, u]
                    .into_iter()
                    .chain(cutoffs.get(i).into_iter().flatten().copied())
                {
                    if f <= 0. || f >= 1. {
                        continue;
                    }
                    let r = position(a, i, f).distance(position(b, i, f)) / length;
                    if !r.is_finite() {
                        return Err("non-finite rounded edge strain".into());
                    }
                    if report.minimum.as_ref().is_none_or(|e| r < e.ratio) {
                        report.minimum = Some(stamp(r, f, "sampled_f32"));
                    }
                    if report.maximum.as_ref().is_none_or(|e| r > e.ratio) {
                        report.maximum = Some(stamp(r, f, "sampled_f32"));
                    }
                }
                v = end;
            }
        }
        if let (Some(lo), Some(hi)) = (&report.minimum, &report.maximum) {
            report.met = Some(lo.ratio > 1e-9 && lo.ratio >= self.min && hi.ratio <= self.max);
        }
        Ok(report)
    }

    /// An interior chord compression or rounded overshoot may be resolved by
    /// a new sample. Subdivision cannot move an existing endpoint.
    pub fn split(&mut self, a: Knot, b: Knot) -> Result<Option<f64>, String> {
        let report = self.check(&[a, b], false)?;
        for peak in [
            report
                .minimum
                .filter(|lo| lo.ratio < self.min || lo.ratio <= 1e-9),
            report.maximum.filter(|hi| hi.ratio > self.max),
        ]
        .into_iter()
        .flatten()
        {
            let u = (peak.t - a.t) / (b.t - a.t);
            if u > 0. && u < 1. {
                return Ok(Some(u));
            }
        }
        Ok(None)
    }
}
