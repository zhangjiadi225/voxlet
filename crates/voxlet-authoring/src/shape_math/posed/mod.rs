//! Distances between selected decoded sample centers on an isolated animation clock.
//! Surface support, pixel occlusion and solid penetration require different evidence.
mod nearest;
mod schedule;
mod selection;
pub use schedule::AutomaticSampling;

use crate::{
    playback::{Marker, Replay},
    scene::Frame,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use voxlet_compiler::{
    entity::{Product, SourceMap},
    pipelines::surface::probes::Detail,
};

// The shared frame decodes entire part draws even when inspecting one point.
// Bound cumulative decoding and worst-case search independently.
const MAX_DECODED: usize = 8_000_000;
const MAX_VISITS: usize = 64_000_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub rep: String,
    pub action: String,
    pub first: Selection,
    pub second: Selection,
    #[serde(default)]
    pub detail: Detail,
    /// Omit for decoded motion keys, interval midpoints and driver crossings.
    #[serde(default)]
    pub times_ms: Vec<u32>,
    #[serde(default)]
    pub expected_gap: Option<f64>,
    /// Maximum acceptable absolute deviation from expected_gap, in world units.
    #[serde(default)]
    pub gap_tolerance: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub part: String,
    #[serde(default)]
    pub patch: Option<String>,
    #[serde(default)]
    pub point_ids: Option<BTreeSet<String>>,
}

#[derive(Debug, Serialize)]
pub struct Output {
    pub rep: String,
    pub actor: String,
    pub action: String,
    pub detail: Detail,
    pub space: &'static str,
    pub metric: &'static str,
    pub time_source: &'static str,
    pub automatic_sampling: Option<AutomaticSampling>,
    pub expected_counts: [usize; 2],
    pub expected_gap: Option<f64>,
    pub gap_tolerance: Option<f64>,
    pub samples: Vec<Sample>,
    pub measured_frames: usize,
    pub unknown_frames: usize,
    pub closest: Option<Extremum>,
    pub widest: Option<Extremum>,
    pub worst_absolute_error: Option<Extremum>,
    pub largest_hausdorff_distance: Option<Extremum>,
    pub worst_point_absolute_error: Option<Extremum>,
}

#[derive(Debug, Serialize)]
pub struct Extremum {
    pub time_ms: u32,
    pub value: f64,
}

#[derive(Debug, Serialize)]
pub struct Sample {
    pub time_ms: u32,
    pub resolved_clip: Option<String>,
    pub progress: f32,
    pub counts: [usize; 2],
    pub missing: [Option<String>; 2],
    pub nearest: Option<Nearest>,
}

#[derive(Debug, Serialize)]
pub struct Nearest {
    pub first: Witness,
    pub second: Witness,
    pub gap: f64,
    pub signed_error: Option<f64>,
    /// Directional distribution. A single coincident point can hide an open seam.
    pub first_to_second_p50: f64,
    pub first_to_second_p95: f64,
    pub first_to_second_max: Farthest,
    pub first_to_second_error: Option<Deviation>,
    pub second_to_first_p50: f64,
    pub second_to_first_p95: f64,
    pub second_to_first_max: Farthest,
    pub second_to_first_error: Option<Deviation>,
    /// Symmetric Hausdorff distance of the two finite center sets.
    pub hausdorff_distance: f64,
}

#[derive(Debug, Serialize)]
pub struct Deviation {
    pub mean_absolute_error: f64,
    pub max_absolute_error: f64,
    pub outside_tolerance: Option<usize>,
    pub outside_fraction: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Farthest {
    pub first: Witness,
    pub second: Witness,
    pub gap: f64,
}

#[derive(Debug, Serialize)]
pub struct Witness {
    pub marker: Marker,
    pub position: [f32; 3],
}

// Query supplies the checked product for the requested representation.
pub(crate) fn solve(input: &Request, product: &Product) -> Result<Output, String> {
    let SourceMap::Surface { parts } = &product.locations else {
        return Err("posed requires a compiled particle representation".into());
    };
    if input.expected_gap.is_some_and(|v| !v.is_finite() || v < 0.) {
        return Err("expected_gap must be a finite nonnegative world distance".into());
    }
    if input
        .gap_tolerance
        .is_some_and(|v| !v.is_finite() || v < 0. || input.expected_gap.is_none())
    {
        return Err("gap_tolerance needs expected_gap and a finite nonnegative tolerance".into());
    }
    if input.first.overlaps(&input.second) {
        return Err("posed requires disjoint parts, patches or named point sets".into());
    }
    let actor = &product
        .bundle
        .actors
        .first()
        .ok_or("missing posed preview actor")?
        .id;
    let first = input.first.bind(actor, parts, product, input.detail)?;
    let second = input.second.bind(actor, parts, product, input.detail)?;
    let mut replay = Replay::new(&product.bundle);
    replay.play(actor, &input.action)?;
    let mut zero = input
        .times_ms
        .is_empty()
        .then(|| replay.at(0))
        .transpose()?;
    let (times, automatic_sampling) = schedule::times(
        input,
        product,
        zero.as_ref().map(|f| f.actor(actor)).transpose()?,
    )?;
    let per_frame = if input.first.part == input.second.part {
        first.work
    } else {
        first.work.saturating_add(second.work)
    };
    if per_frame.saturating_mul(times.len()) > MAX_DECODED {
        return Err(format!(
            "posed exceeds {MAX_DECODED} decoded points; use fewer times or coarse detail"
        ));
    }
    let mut output = Output {
        rep: input.rep.clone(),
        actor: actor.clone(),
        action: input.action.clone(),
        detail: input.detail,
        space: "world",
        metric: "sample_center_distance",
        time_source: if input.times_ms.is_empty() {
            "compiled_keys_and_midpoints"
        } else {
            "explicit"
        },
        automatic_sampling,
        expected_counts: [first.expected, second.expected],
        expected_gap: input.expected_gap,
        gap_tolerance: input.gap_tolerance,
        samples: Vec::with_capacity(times.len()),
        measured_frames: 0,
        unknown_frames: 0,
        closest: None,
        widest: None,
        worst_absolute_error: None,
        largest_hausdorff_distance: None,
        worst_point_absolute_error: None,
    };

    let mut remaining = MAX_VISITS;
    for time_ms in times {
        // World poses precede all camera-specific corrections. Reuse time zero
        // when it was already observed for the resolved clip schedule.
        let observed = match zero.take() {
            Some(observed) => observed,
            None => replay.at(time_ms)?,
        };
        let pose = observed.actor(actor)?;
        if let Some(sampling) = &mut output.automatic_sampling {
            sampling.observe(time_ms, pose);
        }
        let frame = Frame::new(product, &observed, [1, 1], input.detail)?;
        let (mut a, missing_a) = first.centers(&frame);
        let (mut b, missing_b) = second.centers(&frame);
        let nearest = if missing_a.is_none() && missing_b.is_none() {
            let mut measure = |from: &[nearest::Point], to: &mut [nearest::Point]| {
                nearest::measure(
                    from,
                    to,
                    input.expected_gap,
                    input.gap_tolerance,
                    &mut remaining,
                )
            };
            let pair = measure(&a, &mut b)?;
            let reverse = measure(&b, &mut a)?;
            let gap = pair.distance;
            let hausdorff_distance = pair.maximum.max(reverse.maximum);
            let signed_error = input.expected_gap.map(|target| gap - target);
            output.record(time_ms, gap, hausdorff_distance);
            Some(Nearest {
                first: first.witness(pair.first)?,
                second: second.witness(pair.second)?,
                gap,
                signed_error,
                first_to_second_p50: pair.median,
                first_to_second_p95: pair.p95,
                first_to_second_max: Farthest {
                    first: first.witness(pair.farthest.0)?,
                    second: second.witness(pair.farthest.1)?,
                    gap: pair.maximum,
                },
                first_to_second_error: pair.error,
                second_to_first_p50: reverse.median,
                second_to_first_p95: reverse.p95,
                second_to_first_max: Farthest {
                    // Preserve the request's first/second identities in both directions.
                    first: first.witness(reverse.farthest.1)?,
                    second: second.witness(reverse.farthest.0)?,
                    gap: reverse.maximum,
                },
                second_to_first_error: reverse.error,
                hausdorff_distance,
            })
        } else {
            output.unknown_frames += 1;
            None
        };
        output.samples.push(Sample {
            time_ms,
            resolved_clip: pose.resolved.clone(),
            progress: pose.progress,
            counts: [a.len(), b.len()],
            missing: [missing_a, missing_b],
            nearest,
        });
    }
    Ok(output)
}

impl Output {
    fn record(&mut self, time_ms: u32, gap: f64, hausdorff_distance: f64) {
        self.measured_frames += 1;
        if self.closest.as_ref().is_none_or(|e| gap < e.value) {
            self.closest = Some(Extremum {
                time_ms,
                value: gap,
            });
        }
        let record_max = |slot: &mut Option<Extremum>, value| {
            if slot.as_ref().is_none_or(|e| value > e.value) {
                *slot = Some(Extremum { time_ms, value });
            }
        };
        record_max(&mut self.widest, gap);
        record_max(&mut self.largest_hausdorff_distance, hausdorff_distance);
        if let Some(target) = self.expected_gap {
            let error = (gap - target).abs();
            record_max(&mut self.worst_absolute_error, error);
            // Absolute deviation is convex. The worst center is at one end
            // of the union of both directions' distance ranges.
            record_max(
                &mut self.worst_point_absolute_error,
                error.max((hausdorff_distance - target).abs()),
            );
        }
    }
}
