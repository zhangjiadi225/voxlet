//! Optional trials at real driver transitions and response knots. These
//! complement multi-control samples. They do not certify the intervals.
mod routes;

use super::{Session, Status};
use routes::Route;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

// Reserved once by coverage::budget, separately from full observations.
const PLAN_WORK: u64 = 8_000_000;

#[derive(Default)]
struct Meter {
    used: u64,
    limited: bool,
}

impl Meter {
    fn charge(&mut self, work: u64) -> bool {
        if work > PLAN_WORK - self.used {
            self.limited = true;
            return false;
        }
        self.used += work;
        true
    }
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Driver,
    Curve,
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Narrow,
    Discrete,
    Key,
    Midpoint,
}

#[derive(Clone, Copy)]
struct Goal {
    control: usize,
    source: Source,
    kind: Kind,
    target: f64,
    // Interleave independent controls before spending the budget on
    // additional samples of the first one.
    order: (u8, usize),
}

impl Goal {
    fn value(self, run: &Session<'_, '_, '_>, q: &[f32], frame: usize) -> Option<f64> {
        if let Some(&x) = q.get(self.control) {
            return Some(f64::from(x));
        }
        let (x, y) = run.controls.prefix(q, frame, self.control)?;
        Some(match self.source {
            Source::Driver => f64::from(y),
            Source::Curve => x,
        })
    }

    fn transition(self) -> bool {
        matches!(self.kind, Kind::Narrow | Kind::Discrete)
    }
}

// Ordered finite f32 bits. Adjacent input indices straddling zero skip the
// duplicate -0. This lets decreasing maps and tiny subnormal ranges use the
// same bounded integer bisection as ordinary positive ranges.
fn index(x: f32) -> i64 {
    let magnitude = i64::from(x.abs().to_bits());
    if x.is_sign_negative() {
        -magnitude
    } else {
        magnitude
    }
}

fn scalar(bits: i64) -> f32 {
    let x = f32::from_bits(bits.unsigned_abs() as u32);
    if bits < 0 {
        -x
    } else {
        x
    }
}

fn collect(run: &Session<'_, '_, '_>, meter: &mut Meter) -> Vec<Goal> {
    let mut drivers = BTreeMap::new();
    // Many cameras and many markers can see the same physical transition.
    for (i, knot) in run.scene.parameter_knots().enumerate() {
        if i == 65536 {
            meter.limited = true;
            break;
        }
        meter.charge(24);
        let kind = if knot.narrow_right {
            Kind::Narrow
        } else if knot.discrete {
            Kind::Discrete
        } else {
            Kind::Key
        };
        let previous = drivers
            .entry((knot.axis, index(knot.input)))
            .or_insert(kind);
        *previous = kind.min(*previous);
    }
    let mut goals = Vec::new();
    let mut last = None;
    for ((control, bits), kind) in drivers {
        let key = Goal {
            control,
            kind,
            target: f64::from(scalar(bits)),
            source: Source::Driver,
            order: (0, 0),
        };
        if let Some((prev, x)) = last {
            if prev == control {
                goals.push(Goal {
                    kind: Kind::Midpoint,
                    target: (x + key.target) * 0.5,
                    ..key
                });
            }
        }
        last = Some((control, key.target));
        goals.push(key);
    }
    let n = run.controls.axes.len();
    for (i, c) in run.input.channels.iter().enumerate() {
        for (j, &[target, _]) in c.curve.iter().enumerate() {
            meter.charge(24);
            let key = Goal {
                control: n + i,
                source: Source::Curve,
                kind: Kind::Key,
                target,
                order: (0, 0),
            };
            if j > 0 {
                goals.push(Goal {
                    kind: Kind::Midpoint,
                    target: (c.curve[j - 1][0] + target) * 0.5,
                    ..key
                });
            }
            goals.push(key);
        }
    }
    // Prioritize both sides of small jumps. A first key that is also the
    // direct master's lower bound can have no lower neighbor in this box.
    let mut counts = vec![[0usize; 5]; run.controls.names.len()];
    for g in &mut goals {
        let boundary = run.controls.axes.get(g.control).is_some_and(|a| {
            g.target <= f64::from(a.lo) || g.target >= f64::from(a.hi) && !g.transition()
        });
        let priority = match g.kind {
            Kind::Midpoint => 4,
            _ if boundary => 3,
            Kind::Narrow => 0,
            Kind::Discrete => 1,
            Kind::Key => 2,
        };
        let slot = &mut counts[g.control][priority];
        g.order = (priority as u8, *slot);
        *slot += 1;
    }
    goals.sort_by_key(|g| g.order);
    goals
}

#[derive(Clone, Copy)]
struct Point {
    x: f32,
    y: f64,
}

struct Pair {
    above: Point,
    below: Option<Point>,
}

/// Invert the *rounded* signal along a known monotone route. A mapped
/// threshold can sit inside a broad plateau. Perturbing its preimage by
/// one ULP without checking the driver would silently probe the same side.
fn bracket(
    lo: f32,
    hi: f32,
    direction: i8,
    target: f64,
    mut sample: impl FnMut(f32) -> Option<f64>,
) -> Option<Pair> {
    let (a, b) = if direction > 0 { (lo, hi) } else { (hi, lo) };
    let mut below = Point {
        x: a,
        y: sample(a)?,
    };
    let mut above = Point {
        x: b,
        y: sample(b)?,
    };
    if below.y > target || above.y < target || below.y == above.y {
        return None;
    }
    if below.y == target {
        return Some(Pair {
            above: below,
            below: None,
        });
    }
    loop {
        let (l, r) = (index(below.x), index(above.x));
        if (l - r).abs() <= 1 {
            break;
        }
        let x = scalar(l + (r - l) / 2);
        let y = sample(x)?;
        // A numerically reversed subsample invalidates this local model.
        if !(below.y..=above.y).contains(&y) {
            return None;
        }
        if y < target {
            below = Point { x, y };
        } else {
            above = Point { x, y };
        }
    }
    Some(Pair {
        above,
        below: Some(below),
    })
}

struct Candidate {
    goal: Goal,
    frame: usize,
    axis: usize,
    requested: f32,
    below: bool,
}

#[derive(Default)]
struct Plan {
    meter: Meter,
    unsupported: BTreeSet<usize>,
    unbracketed: usize,
    unique: BTreeSet<(usize, i64)>,
    samples: Vec<Candidate>,
}

impl Plan {
    fn add(&mut self, budget: usize, goal: Goal, frame: usize, axis: usize, pair: Pair) {
        let Pair { above, below } = pair;
        let mut push = |p: Point| {
            if self.unique.insert((axis, index(p.x))) && self.samples.len() < budget {
                self.samples.push(Candidate {
                    goal,
                    frame,
                    axis,
                    requested: p.x,
                    below: p.y < goal.target,
                });
            }
        };
        if goal.transition() {
            push(above);
            if let Some(p) = below {
                push(p);
            } else {
                self.unbracketed += 1;
            }
        } else {
            push(
                below
                    .filter(|p| goal.target - p.y < above.y - goal.target)
                    .unwrap_or(above),
            );
        }
    }

    fn build(run: &Session<'_, '_, '_>, budget: usize) -> Self {
        let mut plan = Self::default();
        let goals = collect(run, &mut plan.meter);
        if goals.is_empty() {
            return plan;
        }
        let n = run.controls.axes.len();
        let routes = if goals.iter().any(|g| g.control >= n) {
            routes::classify(run, &mut plan.meter)
        } else {
            Vec::new()
        };
        let mut q = run.controls.start.clone();
        'goals: for g in goals {
            if !plan.meter.charge(8) {
                break;
            }
            if let Some(a) = run.controls.axes.get(g.control) {
                let p = bracket(a.lo, a.hi, 1, g.target, |x| Some(f64::from(x)));
                if let Some(pair) = p {
                    plan.add(budget, g, 0, g.control, pair);
                } else {
                    plan.unbracketed += 1;
                }
                continue;
            }
            for (frame, mappings) in routes.iter().enumerate() {
                if !plan.meter.charge(8) {
                    break 'goals;
                }
                let mapping = &mappings[g.control - n];
                let route = match g.source {
                    Source::Driver => mapping.output,
                    Source::Curve => mapping.input,
                };
                let (axis, d) = match route {
                    Route::Other => {
                        plan.unsupported.insert(g.control);
                        continue;
                    }
                    Route::Constant(_) => {
                        plan.unbracketed += 1;
                        continue;
                    }
                    Route::Axis(i, sign) => (i, sign),
                };
                let bounds = run.controls.axes[axis];
                let pair = bracket(bounds.lo, bounds.hi, d, g.target, |x| {
                    if !plan.meter.charge(run.controls.work) {
                        return None;
                    }
                    q[axis] = x;
                    g.value(run, &q, frame)
                });
                q[axis] = run.controls.start[axis];
                if let Some(pair) = pair {
                    plan.add(budget, g, frame, axis, pair);
                } else if plan.meter.used + run.controls.work > PLAN_WORK {
                    plan.meter.limited = true;
                    break 'goals;
                } else {
                    plan.unbracketed += 1;
                }
            }
        }
        plan
    }
}

impl Candidate {
    fn observe(&self, run: &mut Session<'_, '_, '_>) -> Result<Value, String> {
        let controls = run.controls;
        let mut q = controls.start.clone();
        let mut fixed = vec![false; q.len()];
        q[self.axis] = self.requested;
        fixed[self.axis] = true;
        let (trial, solved, actual, status) = if let Some(v) = run.basis.aim(controls, &q, &fixed) {
            let trial = match run.archive.previous(&v) {
                Some(id) => id,
                None => run.try_vector("knot", &v)?,
            };
            run.archive.keep(trial);
            (
                Some(trial),
                Some(v[self.axis]),
                self.goal.value(run, &v, self.frame),
                Some(run.archive.trials[trial].status),
            )
        } else {
            (None, None, None, None)
        };
        let on_side = status.is_some_and(|s| s != Status::Excluded)
            && actual.is_some_and(|x| (x < self.goal.target) == self.below);
        Ok(json!({
            "control":controls.names[self.goal.control],"source":self.goal.source,
            "target":self.goal.target,"kind":self.goal.kind,
            "time_ms":run.input.times_ms[self.frame],"axis":controls.names[self.axis],
            "requested":self.requested,"solved":solved,"side":if self.below{"below"}else{"at_or_above"},
            "actual":actual,"trial":trial,"status":status,"on_side":on_side
        }))
    }
}

pub(super) fn probe(run: &mut Session<'_, '_, '_>, budget: usize) -> Result<Value, String> {
    let plan = Plan::build(run, budget);
    let mut samples = Vec::new();
    for candidate in &plan.samples {
        samples.push(candidate.observe(run)?);
    }
    let unsupported = plan
        .unsupported
        .iter()
        .map(|&i| &run.controls.names[i])
        .collect::<Vec<_>>();
    let truncated = plan.meter.limited || plan.unique.len() > budget;
    Ok(
        json!({"budget":budget,"planned":plan.unique.len(),"work_used":plan.meter.used,
        "planning_limited":plan.meter.limited,"truncated":truncated,
        "unsupported":unsupported,"unbracketed":plan.unbracketed,"samples":samples}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_neighbors_are_adjacent_across_signed_zero_and_tiny_knots() {
        for target in [0., 5e-7_f32, -5e-7_f32, f32::from_bits(1)] {
            let pair = bracket(-1., 1., 1, f64::from(target), |x| Some(f64::from(x))).unwrap();
            assert_eq!(pair.above.x, target);
            assert_eq!(pair.below.unwrap().x, target.next_down());
        }
        assert_eq!(index(-0.), index(0.));
    }

    #[test]
    fn descending_plateau_needs_a_predecessor_in_driver_space() {
        let sample = |x: f32| Some(f64::from((1. - f64::from(x) * 1e-6) as f32));
        let pair = bracket(-1., 1., -1, 1., sample).unwrap();
        let left = pair.below.unwrap();
        assert!(pair.above.x > 0.);
        assert_eq!(pair.above.y, 1.);
        assert!(left.y < 1.);
        assert_eq!(pair.above.x.next_up(), left.x);
        assert!(bracket(-1., 1., 1, 1., sample).is_none());
    }
}
