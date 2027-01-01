//! Signed residuals vanish inside a valid interval. Their local slope then
//! cannot tell how much room a previously satisfied measurement still has.
//! Sample the quantities *before* clipping and project onto their linearized
//! intervals. Only a complete replay can accept a movement.
use super::{sampling::consistent, solver::Axis, Scan, Session, Status};
use serde::Serialize;

pub(super) const MAX_VISITS: usize = 4_000_000;

#[derive(Default, Serialize)]
pub(super) struct Report {
    pub observations: usize,
    models: usize,
    incompatible: usize,
    trials: Vec<usize>,
    work_limited: bool,
}

struct Row {
    index: usize,
    component: Option<(usize, f64)>,
    delta: [f64; 2],
    terms: Vec<(usize, f64)>,
}

impl Row {
    fn project(&self, step: &mut [f64], bounds: &[[f64; 2]]) {
        let mut value = 0.;
        let mut norm = 0.;
        for &(j, g) in &self.terms {
            value += g * step[j];
            norm += g * g;
        }
        let [lo, hi] = self.delta;
        let difference = value.clamp(lo, hi) - value;
        if difference == 0. || norm <= 0. {
            return;
        }
        let alpha = difference / norm;
        if !alpha.is_finite() {
            return;
        }
        for &(j, g) in &self.terms {
            step[j] = (step[j] + g * alpha).clamp(bounds[j][0], bounds[j][1]);
        }
    }
}

fn rows(run: &Session<'_, '_, '_>, base: &Scan) -> Option<Vec<Row>> {
    let mut rows = Vec::new();
    for (index, (row, r)) in run.metrics.rows.iter().zip(&base.readings).enumerate() {
        let c = row.constraint;
        let [lo, hi] = c.range;
        let value = r.value?;
        // Aim modestly inside only on an active row. A shared boundary may
        // be the only feasible point, so the real interval always wins.
        let margin = if r.residual? != 0. {
            ((hi - lo) * 0.2).min(c.scale * 0.4)
        } else {
            0.
        };
        if let Some((v, dim)) = row.target_delta(&base.frames) {
            // Inscribe a box in the permitted disk or ball. The final score
            // always uses the full Euclidean distance and original radius.
            let radius = (hi - margin).max(0.) / (dim as f64).sqrt();
            for axis in 0..dim {
                rows.push(Row {
                    index,
                    component: Some((axis, v[axis])),
                    delta: [-radius - v[axis], radius - v[axis]],
                    terms: Vec::new(),
                });
            }
        } else {
            let delta = [lo + margin - value, hi - margin - value];
            if !delta.iter().all(|d| d.is_finite()) || delta[0] > delta[1] {
                return None;
            }
            rows.push(Row {
                index,
                component: None,
                delta,
                terms: Vec::new(),
            });
        }
    }
    Some(rows)
}

fn bounds(axes: &[Axis], x: &[f32], radius: f64) -> Vec<[f64; 2]> {
    axes.iter()
        .zip(x)
        .map(|(&a, &v)| {
            let s = a.cost.sqrt();
            [
                a.delta(v, a.lo).max(-radius) * s,
                a.delta(v, a.hi).min(radius) * s,
            ]
        })
        .collect()
}

fn solve(rows: &[Row], limits: &[[f64; 2]], visits: &mut usize) -> Option<Vec<f64>> {
    // One-coordinate rows can often delimit a region exactly within the
    // local model. Constrain the projected updates throughout a sweep. A
    // conflicting set of tangents is no reason to declare the pose invalid.
    let mut local = limits.to_vec();
    for row in rows {
        if let &[(j, g)] = row.terms.as_slice() {
            let [a, b] = row.delta.map(|r| r / g);
            local[j][0] = local[j][0].max(a.min(b));
            local[j][1] = local[j][1].min(a.max(b));
        }
    }
    for (box_, outer) in local.iter_mut().zip(limits) {
        if box_[0] > box_[1] {
            *box_ = *outer;
        }
    }
    let mut step = local
        .iter()
        .map(|&[lo, hi]| 0_f64.clamp(lo, hi))
        .collect::<Vec<_>>();
    let sweep = rows.iter().map(|r| r.terms.len() * 2 + 1).sum::<usize>();
    let rounds = (*visits / sweep).min(32);
    if rounds == 0 {
        return None;
    }
    for _ in 0..rounds {
        for row in rows {
            row.project(&mut step, &local);
        }
        *visits -= sweep;
    }
    step.iter().all(|d| d.is_finite()).then_some(step)
}

fn pending(run: &Session<'_, '_, '_>) -> Option<usize> {
    let i = run.archive.best?;
    (run.archive.trials[i].status == Status::Violated).then_some(i)
}

pub(super) fn refine(run: &mut Session<'_, '_, '_>, budget: usize) -> Result<Report, String> {
    let mut report = Report::default();
    let axes = run.basis.axes(&run.controls.axes);
    if axes.len() < 2
        || run.metrics.rows.len() < 2
        || !run
            .metrics
            .rows
            .iter()
            .any(|r| r.constraint.range[0] < r.constraint.range[1])
    {
        return Ok(report);
    }
    let mut visits = MAX_VISITS;
    let mut radius = 0.5;
    while budget - report.observations >= axes.len() + 2 {
        let Some(seed) = pending(run) else {
            break;
        };
        let q = run.archive.trials[seed].values.clone();
        let base = run.observe(Some(&q), false)?;
        report.observations += 1;
        let Some(mut linear) = rows(run, &base) else {
            break;
        };
        let x = run.basis.reduce(&q);
        let limits = bounds(&axes, &x, radius);
        let size = linear.len() * axes.len();
        if visits < size {
            report.work_limited = true;
            break;
        }
        visits -= size;
        // One-sided differences leave room for several relinearizations.
        // The regular fit can still probe the opposite side of a kink.
        for (j, &a) in axes.iter().enumerate() {
            let mut local = x.clone();
            let h = (radius / 64.).min(1. / 256.);
            local[j] = a.perturb(x[j], if limits[j][1] >= -limits[j][0] { h } else { -h });
            let delta = a.delta(x[j], local[j]) * a.cost.sqrt();
            if delta == 0. {
                continue;
            }
            let Some(actual) = run.basis.lift(&q, &local) else {
                continue;
            };
            let sample = run.observe(Some(&actual), false)?;
            report.observations += 1;
            run.archive
                .add("quantity_slope", &actual, &sample, run.controls);
            if sample.status() == Status::Satisfied {
                return Ok(report);
            }
            if sample.status() != Status::Violated || consistent(&base, &sample) != Some(true) {
                report.incompatible += 1;
                continue;
            }
            for r in &mut linear {
                let i = r.index;
                let change = if let Some((k, old)) = r.component {
                    run.metrics.rows[i]
                        .target_delta(&sample.frames)
                        .map(|(v, _)| v[k] - old)
                } else {
                    sample.readings[i]
                        .value
                        .zip(base.readings[i].value)
                        .map(|(s, b)| s - b)
                };
                if let Some(diff) = change {
                    let derivative = diff / delta;
                    if derivative != 0. && derivative.is_finite() {
                        r.terms.push((j, derivative));
                    }
                }
            }
        }
        let Some(step) = solve(&linear, &limits, &mut visits) else {
            report.work_limited = true;
            break;
        };
        report.models += 1;
        for factor in [1., 0.5, 0.25] {
            if report.observations == budget {
                break;
            }
            let desired = x
                .iter()
                .zip(&axes)
                .zip(&step)
                .map(|((&v, &a), &dx)| a.shift(v, factor * dx / a.cost.sqrt()))
                .collect::<Vec<_>>();
            let Some(actual) = run.basis.lift(&q, &desired) else {
                continue;
            };
            if run.archive.previous(&actual).is_some() {
                continue;
            }
            let id = run.try_vector("interval_step", &actual)?;
            run.archive.keep(id);
            report.trials.push(id);
            report.observations += 1;
            if run.archive.best == Some(id) {
                break;
            }
        }
        if run.archive.best == Some(seed) {
            radius *= 0.25;
            if radius < 0.02 {
                break;
            }
        }
    }
    Ok(report)
}
