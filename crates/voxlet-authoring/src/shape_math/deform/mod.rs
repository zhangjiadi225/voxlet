//! Local, pre-skinning deformations of actual editable particle surfaces.
mod analytic;
mod edges;
mod emit;
pub(super) use edges::combined;
pub use edges::{coupling, EdgeGuard, Endpoint};
mod field;
mod landmarks;
mod quality;
mod sampling;
mod wave;
pub use field::{Field, Mask, Step};
pub use landmarks::Control;
pub use sampling::Tolerance;

use super::{
    profile::Sections,
    source::{sample_ids, Point, Region, Target},
};
use crate::guard::Mutation;
use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;
use voxlet_compiler::entity::Document;
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deformation {
    pub target: Target,
    /// Extra disjoint patches of the same part share the field and parameter samples.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub companions: Vec<Companion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_guard: Option<EdgeGuard>,
    /// Relative to linearly interpolating the cube roots of endpoint volume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_blend_volume_ratio: Option<f64>,
    pub steps: Vec<Step>,
    /// Named witnesses also become critical points in the generated targets.
    #[serde(default)]
    pub anchors: Vec<String>,
    #[serde(default)]
    pub sections: Option<Sections>,
    /// Absent for a measurement without an edit.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub binding: Option<Binding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Companion {
    pub patch: String,
    pub region: Region,
    #[serde(default)]
    pub anchors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub param: String,
    /// The parameter default is neutral. Either direction away from it is allowed.
    pub end: f32,
    pub segments: usize,
    /// When present, segments is a maximum. Split the worst interval first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<Tolerance>,
}

struct Sample<'a> {
    point: Point<'a>,
    determinant: f64,
    jac: DMat3,
    blend_n: DVec3,
}

// Keep the original point order and borrow names until nonempty targets are known.
#[derive(Serialize)]
struct Anchor<'a> {
    patch: &'a str,
    id: &'a str,
    from: DVec3,
    to: DVec3,
    normal: DVec3,
    radius: f64,
    jacobian_determinant: f64,
}

fn evaluate<'a>(
    point: &Point<'a>,
    steps: &[field::Prepared],
    t: f64,
) -> Result<Sample<'a>, String> {
    traced(point, steps, t, |_, _, _| {})
}

fn traced<'a>(
    point: &Point<'a>,
    steps: &[field::Prepared],
    t: f64,
    mut visit: impl FnMut(usize, DVec3, f64),
) -> Result<Sample<'a>, String> {
    let mut p = point.p;
    let mut jac = DMat3::IDENTITY;
    for (i, map) in steps.iter().enumerate() {
        let (q, j, angle) = map
            .map(p, t)
            .map_err(|e| format!("{} at {t} step {i}: {e}", point.id))?;
        visit(i, p, angle);
        p = q;
        jac = j * jac;
    }
    let decoded = glam::Vec3::from(voxlet_format::decode_octahedral_normal(point.source_oct));
    if t == 0. {
        return Ok(Sample {
            point: *point,
            determinant: 1.,
            jac,
            blend_n: decoded.as_dvec3(),
        });
    }
    let determinant = jac.determinant();
    if !determinant.is_finite() || determinant <= 1e-9 || !p.as_vec3().is_finite() {
        return Err(format!("{} at {t}: invalid combined transform", point.id));
    }
    let (n, radius) = point.mapped_disc(jac).map_err(|e| format!("{e} at {t}"))?;
    Ok(Sample {
        point: Point {
            patch: point.patch,
            id: point.id,
            source_oct: point.source_oct,
            p,
            n,
            radius,
        },
        determinant,
        jac,
        blend_n: (decoded + (n - point.n).as_vec3()).as_dvec3(),
    })
}

struct Selection<'a> {
    cloud: super::source::Cloud<'a>,
    anchors: BTreeSet<(&'a str, &'a str)>,
    used_patches: BTreeSet<&'a str>,
}

fn select<'a>(
    input: &'a Deformation,
    doc: &'a Document,
    revision: &str,
) -> Result<Selection<'a>, String> {
    let limits = VoxletLimits::default();
    let mut candidates = super::source::NEIGHBOR_CANDIDATES;
    let mut cloud = input
        .target
        .cloud_with_budget(doc, revision, &mut candidates)?;
    let mut used_patches = BTreeSet::from([input.target.patch.as_str()]);
    let mut anchors = BTreeSet::new();
    for id in sample_ids(&cloud.points, &input.anchors)? {
        anchors.insert((input.target.patch.as_str(), id));
    }
    for layer in &input.companions {
        if !used_patches.insert(layer.patch.as_str()) {
            return Err("a joint deformation needs disjoint patches".into());
        }
        let target = Target {
            rep: input.target.rep.clone(),
            part: input.target.part.clone(),
            patch: layer.patch.clone(),
            region: layer.region.clone(),
        };
        let other = target.cloud_with_budget(doc, revision, &mut candidates)?;
        if cloud.points.len().saturating_add(other.points.len())
            > limits.max_surfel_points_per_asset
        {
            return Err("combined patch selection exceeds the point budget".into());
        }
        for id in sample_ids(&other.points, &layer.anchors)? {
            anchors.insert((layer.patch.as_str(), id));
        }
        cloud.points.extend(other.points);
    }
    Ok(Selection {
        cloud,
        anchors,
        used_patches,
    })
}

pub(super) fn solve(
    input: &Deformation,
    doc: &Document,
    revision: &str,
    prior: &[Mutation],
    remaining_bytes: &mut usize,
) -> Result<super::Candidate, String> {
    let limits = VoxletLimits::default();
    let Selection {
        cloud,
        anchors,
        used_patches,
    } = select(input, doc, revision)?;
    let points = &cloud.points;
    let segments = input.binding.as_ref().map_or(1, |b| b.segments);
    if !(1..=limits.max_morph_deltas_per_surfel).contains(&segments) || input.steps.is_empty() {
        return Err("provide at least one deformation and 1..8 segments".into());
    }
    let cost = input
        .steps
        .iter()
        .fold(0usize, |n, s| n.saturating_add(s.cost()));
    // Reserve one pass for final measurements. Additional spans and mask
    // crossings debit the remaining capacity as the sampler visits them.
    let work =
        (64_000_000usize / cost.max(1)).checked_sub(points.len().saturating_mul(2 * segments + 1));
    if work.is_none() || input.steps.len() > 64 {
        return Err(
            "reduce the region, control count, steps or samples for this deformation".into(),
        );
    }
    let steps = input
        .steps
        .iter()
        .map(Step::prepare)
        .collect::<Result<Vec<_>, _>>()?;
    let volume_limit = input.min_blend_volume_ratio.unwrap_or(1. / 16.);
    if !(0.0..=1.0).contains(&volume_limit) {
        return Err("min_blend_volume_ratio must be in [0,1]".into());
    }
    let mut sampler = sampling::Sampler::new(&steps, work.unwrap_or_default(), volume_limit);
    let mut tracks = input
        .edge_guard
        .as_ref()
        .map(|guard| {
            edges::Tracks::new(
                guard,
                points,
                &cloud.model.nodes[&input.target.part].patches,
            )
        })
        .transpose()?;
    let mut plan = sampling::plan(
        input.binding.as_ref(),
        doc,
        points,
        &mut sampler,
        tracks.as_mut(),
    )?;
    if plan.sampled_tolerance_met == Some(false) && input.name.is_some() {
        if !plan.parameter_limited_segments.is_empty() {
            return Err("scalar precision prevents subdivision; widen the binding range or re-center the parameter and measure without name".into());
        }
        return Err("motion exceeds the adaptive segment budget; measure without name, use more segments or move the main rotation to a joint".into());
    }
    let segments = plan.knots.len() - 1;
    let mut proposal = emit::Proposal::new(
        input,
        doc,
        cloud.model,
        &plan,
        revision,
        prior,
        remaining_bytes,
    )?;
    let mut min_relative = f64::INFINITY;
    let mut worst_relative = None;
    let mut worst_linear: Option<quality::Interval<'_>> = None;
    let mut max_midpoint = quality::Error::default();
    let mut peaks = plan.peaks;
    let mut unsafe_segments = plan.unsafe_segments;
    let mut stats = std::mem::take(&mut plan.statistics);
    let mut max_turn = 0.0_f64;
    let mut min_normal_length = 1.0_f64;
    let mut min_normal_alignment = 1.0_f64;
    let mut max_chord_error = 0_f64;
    let mut worst = None;
    let mut worst_patch = None;
    let mut measured = Vec::new();
    let mut final_points = Vec::new();
    if let Some(path) = &mut tracks {
        path.begin(segments)?;
    }
    for (index, point) in points.iter().enumerate() {
        let mut previous = sampler.start(point, 0.)?;
        for k in 1..=segments {
            let (a, b) = (plan.knots[k - 1], plan.knots[k]);
            let t = b.t;
            let mid_t = a.t + (b.t - a.t) * 0.5;
            let (sample, mid, turn) = if plan.adaptive {
                // Adaptive planning already examined the complete probe set
                // for every retained interval. Replay only the reserved pass.
                (
                    evaluate(point, &steps, t)?,
                    evaluate(point, &steps, mid_t)?,
                    0.,
                )
            } else {
                let segment = sampler.segment(point, &previous, a, b, None)?;
                peaks.include(segment.peaks.at_point(index).in_segment(k));
                stats.include(segment.statistics);
                max_turn = max_turn.max(segment.turn);
                (segment.right, segment.midpoint, segment.turn)
            };
            let error = quality::Error::between(
                point,
                &previous,
                &sample,
                &mid,
                quality::weights(0.5, a.parameter, b.parameter),
            );
            max_midpoint.include(error);
            if error.position > max_chord_error {
                max_chord_error = error.position;
                worst = Some((point.id, k));
                worst_patch = Some(point.patch);
            }
            let span = quality::interval(&previous, &sample, k)?;
            min_normal_length = min_normal_length.min(span.minimum_normal_length);
            min_normal_alignment = min_normal_alignment.min(span.minimum_normal_alignment);
            if span.relative_volume < min_relative {
                min_relative = span.relative_volume;
                worst_relative = Some((point.patch, point.id, k, span.relative_fraction));
            }
            if !plan.adaptive && (span.unsafe_blend(volume_limit) || turn >= std::f64::consts::PI) {
                unsafe_segments += 1;
                if proposal.is_some() {
                    return Err(format!("{} segment {k}: unsafe linear morph, cancelling normals or a turn of at least half a revolution; subdivide or use a joint",point.id));
                }
            }
            if worst_linear
                .as_ref()
                .is_none_or(|w| span.determinant < w.determinant)
            {
                worst_linear = Some(span);
            }
            let next = sample.point;
            if let Some(path) = &mut tracks {
                path.push((next.p - point.p).as_vec3());
            }
            if let Some(out) = proposal.as_mut() {
                out.add(k - 1, point, &next)?;
            }
            if k == segments {
                if anchors.contains(&(point.patch, point.id)) {
                    measured.push(Anchor {
                        patch: point.patch,
                        id: point.id,
                        from: point.p,
                        to: next.p,
                        normal: next.n,
                        radius: next.radius,
                        jacobian_determinant: sample.determinant,
                    });
                }
                if input.sections.is_some() {
                    final_points.push(next);
                }
            }
            previous = sample;
        }
    }
    plan.support_probes = sampler.extra;
    let max_turn_deg = plan
        .max_sampled_turn_deg
        .unwrap_or_else(|| max_turn.to_degrees());
    let mut output = json!({
        "space":"part_local_pre_skin","selected":points.len(),
        "segments":segments,"sampling":plan,"sampled_max_shift":stats.max_shift,
        "sampled_determinant_range":[stats.min_det,stats.max_det],
        "max_sampled_turn_deg":max_turn_deg,
        "max_sampled_errors":peaks.errors(),
        "sampled_error_witnesses":peaks.report(points, &plan.knots, input.binding.is_some()),
        "error_basis":"source_rest_f32_deltas_oct_normal_before_position_radius_packing_skinning_and_other_channels",
        "minimum_normal_length":min_normal_length,"minimum_normal_alignment":min_normal_alignment,
        "min_relative_volume":worst_relative.map(|(patch,point,segment,fraction)|json!({
            "patch":patch,"point":point,"segment":segment,"fraction":fraction,"ratio":min_relative,"limit":volume_limit})),
        "min_linear_determinant":worst_linear,"unsafe_point_segments":unsafe_segments,
        "worst_tangent_aspect":stats.worst_stretch,"max_midpoint_errors":max_midpoint,
        "max_midpoint_chord_error":max_chord_error,"worst_point_and_segment":worst,"worst_patch":worst_patch,"patches":used_patches
    });
    if let Some(path) = tracks.as_mut() {
        let report = path.check(&plan.knots, true)?;
        if proposal.is_some() && report.met != Some(true) {
            return Err("edge guard failed or no supported edges; measure without name and check the reported pair or specify explicit pairs".into());
        }
        output["edge_guard"] = json!(report);
    }
    if let Some(sections) = &input.sections {
        output["before"] = sections.measure(points)?;
        output["after"] = sections.measure(&final_points)?;
    }
    let mutation = if let Some(out) = proposal {
        let (mutation, count) = out.finish(&measured)?;
        output["deltas"] = json!(count);
        output["targets"] = json!(mutation
            .ops
            .iter()
            .filter_map(|op| match &op.change {
                voxlet_compiler::entity::Change::UpsertMorphTarget { name, .. } => Some(name),
                _ => None,
            })
            .collect::<Vec<_>>());
        Some(mutation)
    } else {
        None
    };
    output["anchors"] = super::value(measured)?;
    Ok(super::Candidate {
        evidence: output,
        mutation,
    })
}
