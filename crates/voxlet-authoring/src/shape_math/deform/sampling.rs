//! A corrective is a finite table. Select knots on the actual f32 parameter
//! grid and split the worst interval first when an error budget is supplied.
mod peaks;
mod statistics;
use super::{field::Prepared, quality, traced, Binding, Point, Sample};
use glam::DVec3;
use peaks::Peaks;
use serde::{Deserialize, Serialize};
use statistics::Statistics;
use voxlet_compiler::entity::Document;
use voxlet_format::RigParamKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tolerance {
    pub position: f64,
    #[serde(default)]
    pub normal_deg: Option<f64>,
    #[serde(default)]
    pub radius: Option<f64>,
}

impl Tolerance {
    fn validate(&self) -> Result<(), String> {
        if [Some(self.position), self.normal_deg, self.radius]
            .into_iter()
            .flatten()
            .any(|x| !x.is_finite() || x <= 0.)
            || self.normal_deg.is_some_and(|d| d > 180.)
        {
            return Err("tolerances must be positive, with normal_deg at most 180".into());
        }
        Ok(())
    }
    fn score(&self, e: quality::Error) -> f64 {
        (e.position / self.position)
            .max(self.normal_deg.map_or(0., |v| e.normal_deg / v))
            .max(self.radius.map_or(0., |v| e.radius / v))
    }
}

#[derive(Serialize, Clone, Copy)]
pub(super) struct Knot {
    pub t: f64,
    pub parameter: f32,
}

#[derive(Serialize)]
pub(super) struct Plan<'a> {
    pub knots: Vec<Knot>,
    pub adaptive: bool,
    pub sampled_tolerance_met: Option<bool>,
    pub parameter_limited_segments: Vec<usize>,
    pub sampled_errors: Option<quality::Error>,
    pub support_probes: usize,
    pub max_sampled_turn_deg: Option<f64>,
    #[serde(skip)]
    pub peaks: Peaks,
    #[serde(skip)]
    pub statistics: Statistics<'a>,
    #[serde(skip)]
    pub unsafe_segments: usize,
}

struct Domain {
    start: f32,
    end: f32,
}

impl Domain {
    fn knot(&self, t: f64) -> Knot {
        let start = f64::from(self.start);
        let span = f64::from(self.end) - start;
        let parameter = if t == 0. {
            self.start
        } else if t == 1. {
            self.end
        } else {
            (start + span * t) as f32
        };
        Knot {
            t: if t == 0. || t == 1. {
                t
            } else {
                (f64::from(parameter) - start) / span
            },
            parameter,
        }
    }
}

fn distinct(a: Knot, b: Knot) -> Result<(), String> {
    // The runtime floors each scalar interpolation denominator at 1e-6.
    let span = (b.parameter - a.parameter).abs();
    if !span.is_finite() || span < 1e-6 || a.t >= b.t {
        return Err("the scalar interval cannot represent these distinct morph samples".into());
    }
    Ok(())
}

struct Span<'a> {
    a: Knot,
    b: Knot,
    limited: bool,
    score: f64,
    peaks: Peaks,
    statistics: Statistics<'a>,
    split: f64,
    turn: f64,
    unsafe_segments: usize,
}

#[derive(Clone, Copy, Default)]
struct Stage {
    incoming: DVec3,
    angle: f64,
    end_incoming: DVec3,
    end_angle: f64,
}

impl Stage {
    fn advance(&mut self, step: &Prepared, incoming: DVec3, angle: f64) -> f64 {
        // A moving wave can travel both in time and across the incoming
        // surface. Bound the two sampled phase changes without cancellation.
        let turn = step.phase_travel(self.incoming, incoming, angle - self.angle);
        self.incoming = incoming;
        self.angle = angle;
        turn
    }
}

pub(super) struct Segment<'a> {
    pub right: Sample<'a>,
    pub midpoint: Sample<'a>,
    pub peaks: Peaks,
    pub statistics: Statistics<'a>,
    pub turn: f64,
    peak: f64,
    split: f64,
}

/// Reuse the same per-step trace and probe buffers across points and spans.
pub(super) struct Sampler<'s> {
    steps: &'s [Prepared],
    stages: Vec<Stage>,
    volume_limit: f64,
    probes: Vec<f64>,
    turns: Vec<(f64, f64)>,
    remaining: usize,
    arc_budget: usize,
    pub extra: usize,
}

impl<'s> Sampler<'s> {
    pub fn new(steps: &'s [Prepared], remaining: usize, volume_limit: f64) -> Self {
        Self {
            steps,
            stages: vec![Stage::default(); steps.len()],
            volume_limit,
            probes: Vec::new(),
            turns: Vec::new(),
            remaining,
            arc_budget: 64_000_000,
            extra: 0,
        }
    }

    fn spend(&mut self, count: usize) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(count)
            .ok_or("motion sampling budget exceeded; narrow the selection or use fewer controls")?;
        Ok(())
    }

    pub fn start<'a>(&mut self, point: &Point<'a>, t: f64) -> Result<Sample<'a>, String> {
        traced(point, self.steps, t, |i, incoming, angle| {
            self.stages[i].incoming = incoming;
            self.stages[i].angle = angle;
        })
    }

    /// Visit the incoming chord's support events in time order. A point can
    /// enter and leave a mask in a single interval, even with equal end angles.
    pub fn segment<'a>(
        &mut self,
        point: &Point<'a>,
        left: &Sample<'a>,
        a: Knot,
        b: Knot,
        limits: Option<&Tolerance>,
    ) -> Result<Segment<'a>, String> {
        self.probes.clear();
        if limits.is_some() {
            self.probes.extend([0.25, 0.5, 0.75]);
        } else {
            self.probes.push(0.5);
        }
        let base = self.probes.len();
        let right = traced(point, self.steps, b.t, |i, incoming, angle| {
            let stage = &mut self.stages[i];
            if i > 0 {
                self.steps[i].crossings(stage.incoming, incoming, &mut self.probes);
            }
            stage.end_incoming = incoming;
            stage.end_angle = angle;
        })?;
        if !(right.point.p - point.p)
            .as_vec3()
            .length_squared()
            .is_finite()
        {
            return Err(format!(
                "{}: offset exceeds the representable range",
                point.id
            ));
        }
        if let [first, second, ..] = self.steps {
            first.arc_crossings(
                second,
                point.p,
                [a.t, b.t],
                &mut self.probes,
                &mut self.arc_budget,
            )?;
        }
        if self.probes.len() > base {
            self.probes.sort_unstable_by(f64::total_cmp);
            self.probes.dedup();
            let extra = self.probes.len() - base;
            self.spend(extra)?;
            self.extra += extra;
        }
        let compare = |exact: &Sample<'_>, u| {
            quality::Error::between(
                point,
                left,
                &right,
                exact,
                quality::weights(u, a.parameter, b.parameter),
            )
        };
        let mut peaks = Peaks::default();
        let mut statistics = Statistics::default();
        statistics.observe(point, left, a.t)?;
        statistics.observe(point, &right, b.t)?;
        peaks.observe(compare(left, 0.), 0.);
        peaks.observe(compare(&right, 1.), 1.);
        let mut midpoint = None;
        let mut peak = 0.;
        let mut split = 0.5;
        let mut turn = 0.;
        self.turns.clear();
        self.turns.push((0., 0.));
        for &u in &self.probes {
            let t = a.t + (b.t - a.t) * u;
            let exact = traced(point, self.steps, t, |i, incoming, angle| {
                turn += self.stages[i].advance(&self.steps[i], incoming, angle);
            })?;
            self.turns.push((u, turn));
            statistics.observe(point, &exact, t)?;
            let probe = compare(&exact, u);
            if let Some(limits) = limits {
                let score = limits.score(probe);
                if score > peak {
                    peak = score;
                    split = u;
                }
            }
            peaks.observe(probe, u);
            if u == 0.5 {
                midpoint = Some(exact);
            }
        }
        for (stage, step) in self.stages.iter_mut().zip(self.steps) {
            turn += stage.advance(step, stage.end_incoming, stage.end_angle);
        }
        if !turn.is_finite() {
            return Err("non-finite accumulated turn".into());
        }
        if turn >= std::f64::consts::PI && limits.is_some() {
            // A full cycle needs three spans strictly below pi, not four.
            // Divide the angular travel in the ratio of two integer groups
            // of spans, even when it occurs inside a narrow moving mask.
            self.turns.push((1., turn));
            let required = (turn / std::f64::consts::PI).floor() + 1.;
            let cut = turn * ((required * 0.5).floor() / required);
            let i = self.turns.partition_point(|&(_, value)| value < cut);
            let (u0, t0) = self.turns[i - 1];
            let (u1, t1) = self.turns[i];
            split = u0 + (u1 - u0) * ((cut - t0) / (t1 - t0));
        }
        Ok(Segment {
            right,
            midpoint: midpoint.ok_or("missing midpoint probe")?,
            peaks,
            statistics,
            turn,
            peak,
            split,
        })
    }
}

impl<'a> Span<'a> {
    fn measure(
        a: Knot,
        b: Knot,
        points: &[Point<'a>],
        limits: &Tolerance,
        sampler: &mut Sampler<'_>,
        mut tracks: Option<&mut super::edges::Tracks<'_>>,
    ) -> Result<Self, String> {
        distinct(a, b)?;
        let mut peaks = Peaks::default();
        let mut statistics = Statistics::default();
        let mut unsafe_segments = 0;
        let mut turn = 0.0_f64;
        let mut angle_split = 0.5;
        let mut split = 0.5;
        let mut peak = 0.;
        sampler.spend(points.len().saturating_mul(5))?;
        if let Some(path) = tracks.as_deref_mut() {
            path.begin(2)?;
        }
        for (index, p) in points.iter().enumerate() {
            let left = sampler.start(p, a.t)?;
            let segment = sampler.segment(p, &left, a, b, Some(limits))?;
            if let Some(path) = tracks.as_deref_mut() {
                path.push((left.point.p - p.p).as_vec3());
                path.push((segment.right.point.p - p.p).as_vec3());
            }
            peaks.include(segment.peaks.at_point(index));
            statistics.include(segment.statistics);
            if quality::interval(&left, &segment.right, 1)?.unsafe_blend(sampler.volume_limit)
                || segment.turn >= std::f64::consts::PI
            {
                unsafe_segments += 1;
            }
            if segment.turn > turn {
                turn = segment.turn;
                angle_split = segment.split;
            }
            if segment.peak > peak {
                peak = segment.peak;
                split = segment.split;
            }
        }
        let edge_split = if let Some(path) = tracks {
            path.split(a, b)?
        } else {
            None
        };
        if let Some(u) = edge_split {
            split = u;
        }
        if unsafe_segments > 0 {
            split = if turn >= std::f64::consts::PI {
                angle_split
            } else {
                0.5
            };
        }
        Ok(Self {
            a,
            b,
            limited: false,
            turn,
            unsafe_segments,
            score: if unsafe_segments > 0 || edge_split.is_some() {
                f64::INFINITY
            } else {
                limits.score(peaks.errors())
            },
            split,
            peaks,
            statistics,
        })
    }
}

pub(super) fn plan<'a>(
    binding: Option<&Binding>,
    doc: &Document,
    points: &[Point<'a>],
    sampler: &mut Sampler<'_>,
    mut tracks: Option<&mut super::edges::Tracks<'_>>,
) -> Result<Plan<'a>, String> {
    let (domain, cap, tolerance) = if let Some(b) = binding {
        let param = doc
            .params
            .get(&b.param)
            .ok_or("binding needs an existing scalar parameter")?;
        if param.kind != RigParamKind::Scalar
            || !b.end.is_finite()
            || !(param.min..=param.max).contains(&b.end)
            || b.end == param.default_value
        {
            return Err(
                "binding needs a scalar end inside its range, distinct from the default".into(),
            );
        }
        (
            Domain {
                start: param.default_value,
                end: b.end,
            },
            b.segments,
            b.tolerance.as_ref(),
        )
    } else {
        (Domain { start: 0., end: 1. }, 1, None)
    };
    let Some(limits) = tolerance else {
        let knots = (0..=cap)
            .map(|i| domain.knot(i as f64 / cap as f64))
            .collect::<Vec<_>>();
        for pair in knots.windows(2) {
            distinct(pair[0], pair[1])?;
        }
        return Ok(Plan {
            knots,
            adaptive: false,
            sampled_tolerance_met: None,
            parameter_limited_segments: Vec::new(),
            sampled_errors: None,
            peaks: Peaks::default(),
            statistics: Statistics::default(),
            support_probes: 0,
            max_sampled_turn_deg: None,
            unsafe_segments: 0,
        });
    };
    limits.validate()?;
    let mut measure = |a, b| Span::measure(a, b, points, limits, sampler, tracks.as_deref_mut());
    let mut spans = vec![measure(domain.knot(0.), domain.knot(1.))?];
    while spans.len() < cap {
        let Some(worst) = spans
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.limited)
            .max_by(|(ia, a), (ib, b)| a.score.total_cmp(&b.score).then(ib.cmp(ia)))
            .map(|(i, _)| i)
        else {
            break;
        };
        let span = &spans[worst];
        if span.score <= 1. {
            break;
        }
        let (a, b) = (span.a, span.b);
        let mut mid = domain.knot(a.t + (b.t - a.t) * span.split);
        if distinct(a, mid).is_err() || distinct(mid, b).is_err() {
            mid = domain.knot((a.t + b.t) * 0.5);
        }
        if distinct(a, mid).is_err() || distinct(mid, b).is_err() {
            spans[worst].limited = true;
            continue;
        }
        spans[worst] = measure(a, mid)?;
        spans.insert(worst + 1, measure(mid, b)?);
    }
    let mut knots = vec![domain.knot(0.)];
    let mut parameter_limited_segments = Vec::new();
    let mut peaks = Peaks::default();
    let mut statistics = Statistics::default();
    let mut met = true;
    let mut turn = 0.0_f64;
    let mut unsafe_segments = 0;
    for (index, span) in spans.into_iter().enumerate() {
        knots.push(span.b);
        if span.limited {
            parameter_limited_segments.push(index + 1);
        }
        met &= span.score <= 1.;
        turn = turn.max(span.turn);
        unsafe_segments += span.unsafe_segments;
        peaks.include(span.peaks.in_segment(index + 1));
        statistics.include(span.statistics);
    }
    Ok(Plan {
        knots,
        adaptive: true,
        sampled_tolerance_met: Some(met),
        parameter_limited_segments,
        sampled_errors: Some(peaks.errors()),
        peaks,
        statistics,
        support_probes: sampler.extra,
        max_sampled_turn_deg: Some(turn.to_degrees()),
        unsafe_segments,
    })
}
