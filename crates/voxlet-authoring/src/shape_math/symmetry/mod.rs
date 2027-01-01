//! Optional reflection prior on immutable, named rest points. Measures
//! correspondence, never infers anatomical identity or authorizes a change.
mod coverage;
mod matching;
pub use matching::Grid;

use super::{
    source::{unit, vec, Target},
    Control,
};
use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxlet_compiler::{entity::Document, pipelines::surface::SurfaceModel};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub reference: Target,
    pub target: Target,
    /// Plane in representation rest coordinates, directed towards the target.
    pub plane_origin: [f64; 3],
    pub plane_normal: [f64; 3],
    pub max_distance: f64,
    #[serde(default = "normal_threshold")]
    pub min_normal_dot: f64,
    #[serde(default = "radius_threshold")]
    pub max_radius_ratio: f64,
    #[serde(default = "coverage_threshold")]
    pub min_coverage: f64,
    #[serde(default)]
    pub min_area_coverage: Option<f64>,
    #[serde(default)]
    pub min_spatial_coverage: Option<f64>,
    #[serde(default = "control_count")]
    pub max_controls: usize,
    #[serde(default)]
    pub midline_band: f64,
}

fn normal_threshold() -> f64 {
    0.8
}
fn radius_threshold() -> f64 {
    2.
}
fn coverage_threshold() -> f64 {
    0.5
}
fn control_count() -> usize {
    16
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub status: &'static str,
    pub comparison_space: &'static str,
    pub control_space: &'static str,
    /// Same grid for both sides in target-local coordinates after reflection.
    pub coverage_grid: Option<Grid>,
    pub reference: Side,
    pub target: Side,
    pub matched: usize,
    pub rejected_reference: Rejections,
    pub rms_distance: Option<f64>,
    pub max_observed_distance: Option<f64>,
    pub pairs: Vec<Pair>,
    pub controls: Vec<Control>,
}

#[derive(Debug, Serialize)]
pub struct Side {
    pub rest_origin: [f64; 3],
    pub selected: usize,
    pub eligible: usize,
    pub coverage: Option<f64>,
    pub area_coverage: Option<f64>,
    pub occupied_cells: Option<usize>,
    pub matched_cells: Option<usize>,
    pub spatial_coverage: Option<f64>,
    pub largest_unmatched_id: Option<String>,
    pub area_weighted_rms_distance: Option<f64>,
    pub area_weighted_rms_normal: Option<f64>,
    pub area_weighted_rms_tangential: Option<f64>,
}

#[derive(Debug, Default, Serialize)]
pub struct Rejections {
    pub too_far: usize,
    pub ambiguous: usize,
    pub not_mutual: usize,
    pub normal_mismatch: usize,
    pub radius_mismatch: usize,
}

#[derive(Debug, Serialize)]
pub struct Pair {
    pub reference_id: String,
    pub target_id: String,
    pub distance: f64,
    pub normal_dot: f64,
    pub radius_ratio: f64,
    /// Desired target displacement, before skinning.
    pub delta: [f64; 3],
    pub normal_displacement: f64,
}

// Match surface/rig.rs: ancestors are added from root to leaf, in f32.
// Patches have already applied their own centers and rotations in Target::cloud.
fn origins(
    doc: &Document,
    model: &SurfaceModel,
    input: &Request,
) -> Result<(DVec3, DVec3), String> {
    let mut positions = BTreeMap::<&str, Vec3>::new();
    for part in doc.part_order()? {
        let node = model
            .nodes
            .get(part)
            .ok_or_else(|| format!("{part}: missing rest node"))?;
        let parent = doc.parts[part]
            .parent
            .as_deref()
            .map_or(Vec3::ZERO, |p| positions[p]);
        let position = parent + Vec3::from_array(node.offset);
        if !position.is_finite() {
            return Err(format!("{part}: invalid rest offset"));
        }
        positions.insert(part, position);
    }
    Ok((
        positions[input.reference.part.as_str()].as_dvec3(),
        positions[input.target.part.as_str()].as_dvec3(),
    ))
}

pub(super) fn solve(input: &Request, doc: &Document, revision: &str) -> Result<Output, String> {
    if input.reference.rep != input.target.rep {
        return Err("symmetry needs two selections in the same surface representation".into());
    }
    let valid_coverage = |v: f64| v > 0. && v <= 1.;
    if !(input.max_distance > 0. && input.max_distance <= f32::MAX as f64)
        || !(0.0..=1.0).contains(&input.min_normal_dot)
        || !input.max_radius_ratio.is_finite()
        || input.max_radius_ratio < 1.
        || !valid_coverage(input.min_coverage)
        || !input.min_area_coverage.is_none_or(valid_coverage)
        || !input.min_spatial_coverage.is_none_or(valid_coverage)
        || !(1..=128).contains(&input.max_controls)
        || !(0.0..=f32::MAX as f64).contains(&input.midline_band)
    {
        return Err("symmetry needs positive max_distance, normal dot in [0,1], radius ratio >= 1, coverage thresholds in (0,1], 1..128 controls and a nonnegative midline band".into());
    }
    let normal = unit(input.plane_normal)?;
    let center = vec(input.plane_origin)?;
    if !center.as_vec3().is_finite() {
        return Err("symmetry plane is outside source coordinate range".into());
    }
    let mut candidates = super::source::NEIGHBOR_CANDIDATES;
    let mut a = input
        .reference
        .cloud_with_budget(doc, revision, &mut candidates)?;
    let mut b = input
        .target
        .cloud_with_budget(doc, revision, &mut candidates)?;
    let (oa, ob) = origins(doc, a.model, input)?;
    let selected_a = a.points.len();
    let selected_b = b.points.len();
    // Work in target local coordinates throughout the matching stage.
    let plane = center - ob;
    b.points
        .retain(|p| normal.dot(p.p - plane) > input.midline_band);
    a.points.retain_mut(|p| {
        let in_target = p.p + (oa - ob);
        let side = normal.dot(in_target - plane);
        if side >= -input.midline_band {
            return false;
        }
        p.p = in_target - 2. * side * normal;
        p.n -= 2. * p.n.dot(normal) * normal;
        true
    });
    // Anchor to geometry so renaming a point cannot shift the coverage grid.
    let origin = b
        .points
        .iter()
        .chain(&a.points)
        .map(|p| p.p)
        .reduce(DVec3::min)
        .unwrap_or(DVec3::ZERO);
    let coverage_grid = Grid::new(origin, input.max_distance);
    let mut rejected = Rejections::default();
    let matched = matching::find(&a.points, &b.points, &coverage_grid, input, &mut rejected)?;
    // A one-sided request has no common grid. It must remain a missing-side
    // result even if the surviving points span an unrepresentable cell range.
    let coverage_grid = (!a.points.is_empty() && !b.points.is_empty()).then_some(coverage_grid);
    let count = matched.len();
    let delta = |pair: &matching::Match| a.points[pair.reference].p - b.points[pair.target].p;
    let reference = Side::measure(
        oa,
        selected_a,
        &a.points,
        coverage_grid.as_ref(),
        matched.iter().map(|p| (p.reference, -delta(p))),
    )?;
    let target = Side::measure(
        ob,
        selected_b,
        &b.points,
        coverage_grid.as_ref(),
        matched.iter().map(|p| (p.target, delta(p))),
    )?;
    let status = if reference.eligible == 0 || target.eligible == 0 {
        "missing_side"
    } else if count == 0 {
        "no_reliable_pairs"
    } else if !reference.sufficient(input) || !target.sufficient(input) {
        "low_coverage"
    } else {
        "matched"
    };
    let mut pairs = Vec::new();
    let mut controls = Vec::new();
    let mut squared_sum = 0.;
    let mut max_distance = 0.0_f64;
    // Most asymmetric reliable pair first. Enforce a sampling-radius gap so
    // a single densely sampled feature cannot supply adjacent duplicate handles.
    let mut handles = Vec::<(DVec3, f64)>::new();
    for pair in matched {
        squared_sum += pair.distance_squared;
        max_distance = max_distance.max(pair.distance_squared.sqrt());
        let from = &b.points[pair.target];
        if pairs.len() >= input.max_controls
            || handles
                .iter()
                .any(|(p, r)| from.p.distance_squared(*p) <= from.radius.max(*r).powi(2))
        {
            continue;
        }
        let to = &a.points[pair.reference];
        let delta = to.p - from.p;
        pairs.push(Pair {
            reference_id: to.id.into(),
            target_id: from.id.into(),
            distance: delta.length(),
            normal_dot: pair.normal_dot,
            radius_ratio: pair.radius_ratio,
            delta: delta.to_array(),
            normal_displacement: delta.dot(from.n),
        });
        handles.push((from.p, from.radius));
        if status == "matched" {
            controls.push(Control {
                from: from.p.to_array(),
                to: to.p.to_array(),
            });
        }
    }
    Ok(Output {
        status,
        comparison_space: "representation_rest",
        control_space: "target_part_local_pre_skin",
        coverage_grid,
        reference,
        target,
        matched: count,
        rejected_reference: rejected,
        rms_distance: (count > 0).then(|| (squared_sum / count as f64).sqrt()),
        max_observed_distance: (count > 0).then_some(max_distance),
        pairs,
        controls,
    })
}
