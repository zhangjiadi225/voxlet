//! Bounded local fitting. Only a complete, observed parameter vector can win.
//! A local model proposes candidates, never a certificate of feasibility.
mod model;
mod step;
#[cfg(test)]
mod tests;
mod worst;

use model::Model;
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};

// Cache hits consume no replay budget. Bound linearization rounds independently.
const MAX_ROUNDS: usize = 256;

#[derive(Debug, Clone, Copy)]
pub(super) struct Axis {
    pub lo: f32,
    pub hi: f32,
    /// Penalty on squared motion as a fraction of this axis's range.
    pub cost: f64,
}

impl Axis {
    fn span(self) -> f64 {
        f64::from(self.hi) - f64::from(self.lo)
    }

    pub(super) fn delta(self, from: f32, to: f32) -> f64 {
        (f64::from(to) - f64::from(from)) / self.span()
    }

    fn spacing(self, x: f32) -> f64 {
        self.delta(x.next_down().max(self.lo), x)
            .max(self.delta(x, x.next_up().min(self.hi)))
    }

    pub(super) fn shift(self, from: f32, step: f64) -> f32 {
        if step >= self.delta(from, self.hi) {
            self.hi
        } else if step <= self.delta(from, self.lo) {
            self.lo
        } else {
            ((f64::from(from) + step * self.span()) as f32).clamp(self.lo, self.hi)
        }
    }

    /// A requested exploratory displacement may round straight back to the
    /// anchor. Try its adjacent representable input unless already at the bound.
    pub(super) fn perturb(self, from: f32, step: f64) -> f32 {
        let x = self.shift(from, step);
        if step > 0. {
            x.max(from.next_up()).min(self.hi)
        } else {
            x.min(from.next_down()).max(self.lo)
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct Evaluation {
    pub residuals: Vec<f64>,
    pub branch: Vec<String>,
}

#[derive(Debug)]
pub(super) struct Fit {
    pub values: Vec<f32>,
    pub report: Report,
}

#[derive(Debug, Default, Serialize)]
pub struct Report {
    /// Excludes the supplied initial observation.
    pub observations: usize,
    pub missing: usize,
    /// Counts comparisons to the current local anchor, including rejected probes.
    pub branch_changes: usize,
    pub iterations: usize,
    pub accepted_steps: usize,
    pub stop: &'static str,
    pub initial_worst: f64,
    pub final_worst: f64,
    pub at_lower: Vec<usize>,
    pub at_upper: Vec<usize>,
    pub last_linearization: Option<Linearization>,
}

#[derive(Debug, Default, Serialize)]
pub struct Linearization {
    /// Diagnostics refer to this anchor, which may precede the winning step.
    pub values: Vec<f32>,
    pub usable: Vec<usize>,
    pub one_sided: Vec<usize>,
    pub insensitive: Vec<usize>,
    pub unprobed: Vec<usize>,
    pub inconclusive: Vec<usize>,
    pub inconsistent_slopes: Vec<usize>,
    pub rank_upper_bound: usize,
    pub compared_pairs: usize,
    pub strongest_pair: Option<[usize; 2]>,
    pub abs_cosine: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
struct Score {
    worst: f64,
    squared: f64,
}

impl Score {
    fn of(residuals: &[f64]) -> Self {
        Self {
            worst: residuals.iter().map(|x| x.abs()).fold(0., f64::max),
            squared: residuals.iter().map(|x| x * x).sum(),
        }
    }
}

#[derive(Clone)]
struct Candidate {
    values: Vec<f32>,
    eval: Evaluation,
    score: Score,
}

impl Candidate {
    fn new(values: Vec<f32>, eval: Evaluation, rows: usize) -> Result<Self, String> {
        if eval.residuals.len() != rows
            || eval
                .residuals
                .iter()
                .any(|x| !x.is_finite() || x.abs() > 1e100)
        {
            return Err("invalid coordination residuals or changed residual count".into());
        }
        let score = Score::of(&eval.residuals);
        Ok(Self {
            values,
            eval,
            score,
        })
    }
}

struct Search<F> {
    observe: F,
    remaining: usize,
    best: Candidate,
    report: Report,
    // An evicted observation may be needed again for a finite difference.
    // Keep only the keys for which this branch still has evidence.
    recent: BTreeMap<Vec<u32>, Option<Vec<f64>>>,
    order: VecDeque<Vec<u32>>,
    capacity: usize,
    origin: Vec<(Axis, f32)>,
}

fn key(values: &[f32]) -> Vec<u32> {
    values
        .iter()
        .map(|&x| if x == 0. { 0 } else { x.to_bits() })
        .collect()
}

impl<F: FnMut(&[f32]) -> Result<Option<Evaluation>, String>> Search<F> {
    fn new(axes: &[Axis], best: Candidate, budget: usize, observe: F) -> Self {
        let seed = key(&best.values);
        Self {
            observe,
            remaining: budget.min(4096),
            report: Report {
                initial_worst: best.score.worst,
                ..Report::default()
            },
            recent: BTreeMap::from([(seed.clone(), Some(best.eval.residuals.clone()))]),
            order: VecDeque::from([seed]),
            capacity: (524_288 / best.eval.residuals.len()).min(4097),
            origin: axes
                .iter()
                .copied()
                .zip(best.values.iter().copied())
                .collect(),
            best,
        }
    }

    fn motion(&self, values: &[f32]) -> f64 {
        self.origin
            .iter()
            .zip(values)
            .map(|(&(a, x), &y)| a.cost * a.delta(x, y).powi(2))
            .sum()
    }

    fn active(&self) -> bool {
        self.remaining > 0 && self.best.score.worst > 0.
    }

    fn comparable(&self, base: &Candidate) -> bool {
        self.remaining > 0 && self.best.eval.branch == base.eval.branch
    }

    fn remember(&mut self, id: Vec<u32>, value: Option<Vec<f64>>) {
        if self.recent.len() == self.capacity {
            if let Some(old) = self.order.pop_front() {
                self.recent.remove(&old);
            }
        }
        self.order.push_back(id.clone());
        self.recent.insert(id, value);
    }

    /// Different branches are comparable as complete measurements, but cannot
    /// be used to take differences. An absent measurement never improves a fit.
    fn probe(&mut self, base: &Candidate, values: Vec<f32>) -> Result<Option<Vec<f64>>, String> {
        if !self.comparable(base) {
            return Ok(None);
        }
        let id = key(&values);
        if let Some(cached) = self.recent.get(&id) {
            return Ok(cached.clone());
        }
        self.remaining -= 1;
        self.report.observations += 1;
        let Some(eval) = (self.observe)(&values)? else {
            self.report.missing += 1;
            self.remember(id, None);
            return Ok(None);
        };
        let item = Candidate::new(values, eval, base.eval.residuals.len())?;
        let same = item.eval.branch == base.eval.branch;
        self.report.branch_changes += usize::from(!same);
        if item.score < self.best.score
            || (item.score.worst == 0.
                && self.best.score.worst == 0.
                && self.motion(&item.values) < self.motion(&self.best.values))
        {
            if !same {
                self.recent.clear();
                self.order.clear();
            }
            self.best = item;
            self.remember(id, Some(self.best.eval.residuals.clone()));
            Ok(same.then(|| self.best.eval.residuals.clone()))
        } else {
            self.remember(id, same.then(|| item.eval.residuals.clone()));
            Ok(same.then_some(item.eval.residuals))
        }
    }

    /// Coordinate probes can all be flat for a product or a discrete condition.
    /// Poll whole vectors, including mixed signs, without enumerating corners.
    fn poll(&mut self, axes: &[Axis], base: &Candidate, radius: f64) -> Result<(), String> {
        let phase = self.report.iterations as u32;
        for pattern in 0..5 {
            if !self.active() || !self.comparable(base) {
                break;
            }
            let values = axes
                .iter()
                .zip(&base.values)
                .enumerate()
                .map(|(i, (&axis, &x))| {
                    let scale = match pattern {
                        0 if axis.delta(x, axis.hi) >= 0.5 => 1.,
                        0 | 2 => -1.,
                        1 => 1.,
                        _ => {
                            // A staggered direction and its opposite also
                            // reach off-diagonal interactions between axes.
                            let bits = (i as u32 + 1).wrapping_mul(0x9e37_79b9).rotate_left(phase);
                            let amplitude = 0.25 + 0.75 * f64::from(bits & 255) / 255.;
                            if (bits >> 31) == pattern - 3 {
                                amplitude
                            } else {
                                -amplitude
                            }
                        }
                    };
                    axis.perturb(x, radius * scale)
                })
                .collect::<Vec<_>>();
            self.probe(base, values)?;
        }
        Ok(())
    }

    /// Grow the radius only on a confirmed, well-predicted joint step. An
    /// improved finite-difference probe alone says nothing about model quality.
    fn refine(
        &mut self,
        model: &Model,
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        work: &mut usize,
    ) -> Result<f64, String> {
        let sampled = self.best.score;
        let mut trial = model.propose(axes, base, radius, work);
        for attempt in 0..4 {
            let Some(q) = trial else {
                break;
            };
            self.probe(base, q.values)?;
            if self.best.eval.branch != base.eval.branch {
                break;
            }
            if self.best.score < sampled {
                let actual = base.score.worst - self.best.score.worst;
                let predicted = base.score.worst - q.predicted.worst;
                let large = q.step.iter().any(|d| d.abs() >= 0.75 * radius);
                return Ok(if actual < 0.25 * predicted {
                    0.5
                } else if large && attempt == 0 && predicted > 0. && actual >= 0.75 * predicted {
                    1.5
                } else {
                    1.
                });
            }
            if !self.active() || attempt == 3 {
                break;
            }
            trial = model.predict(
                axes,
                base,
                q.step.into_iter().map(|x| x * 0.5).collect(),
                work,
            );
        }
        Ok(0.5)
    }
}

pub(super) fn solve(
    axes: &[Axis],
    start: &[f32],
    initial: Evaluation,
    budget: usize,
    observe: impl FnMut(&[f32]) -> Result<Option<Evaluation>, String>,
) -> Result<Fit, String> {
    let rows = initial.residuals.len();
    if !(1..=128).contains(&axes.len())
        || !(1..=8192).contains(&rows)
        || axes.len() != start.len()
        || axes.iter().zip(start).any(|(a, x)| {
            !a.lo.is_finite()
                || !a.hi.is_finite()
                || a.lo >= a.hi
                || !(a.lo..=a.hi).contains(x)
                || !(1e-6..=1e6).contains(&a.cost)
        })
    {
        return Err("invalid coordination solver dimensions, bounds, cost or start".into());
    }
    let best = Candidate::new(start.to_vec(), initial, rows)?;
    let mut search = Search::new(axes, best, budget, observe);
    let mut last = None;
    let mut radius = 0.5_f64;
    let mut work = 32_000_000;
    while search.active() && work > 0 && radius >= 1e-7 && search.report.iterations < MAX_ROUNDS {
        search.report.iterations += 1;
        let base = search.best.clone();
        let mut adjustment = 1.;
        // If even one secant per axis is unaffordable, still offer the whole
        // rig a chance to move before allocating any probes to a prefix.
        let polled = search.remaining <= axes.len();
        if polled {
            search.poll(axes, &base, radius)?;
        }
        if search.active() && search.comparable(&base) && search.remaining > 1 {
            let h = (base.score.worst / search.report.initial_worst).clamp(1e-4, 1.) * radius / 32.;
            let before = search.report.observations;
            let sampled = Model::sample(axes, &base, h, &mut search)?;
            // Repeated adjacent f32 inputs must not erase the last evidence.
            if search.report.observations > before || sampled.nonzeros() > 0 {
                let model = last.insert(sampled);
                if search.active() && search.comparable(&base) && model.nonzeros() > 0 {
                    adjustment = search.refine(model, axes, &base, radius, &mut work)?;
                }
            }
        }
        if !polled
            && search.comparable(&base)
            && (search.best.score == base.score || search.remaining == 1)
        {
            search.poll(axes, &base, radius)?;
        }
        if search.best.score < base.score {
            search.report.accepted_steps += 1;
            radius = if search.best.eval.branch == base.eval.branch {
                (radius * adjustment).min(1.)
            } else {
                0.25
            };
        } else {
            radius *= 0.5;
        }
    }
    let mut report = search.report;
    report.stop = if search.best.score.worst == 0. {
        "satisfied"
    } else if search.remaining == 0 {
        "observation_budget"
    } else if work == 0 || report.iterations == MAX_ROUNDS {
        "work_budget"
    } else {
        "stalled"
    };
    report.final_worst = search.best.score.worst;
    report.last_linearization = last.map(Model::diagnostics);
    let values = search.best.values;
    for (i, (&x, axis)) in values.iter().zip(axes).enumerate() {
        if x == axis.lo {
            report.at_lower.push(i);
        } else if x == axis.hi {
            report.at_upper.push(i);
        }
    }
    Ok(Fit { values, report })
}
