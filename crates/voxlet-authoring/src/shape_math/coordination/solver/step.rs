//! Independent rank-one blocks admit a bounded minimum-cost correction.
//! For the rest solve min ||r + Jd||² + λ sum(cost_i d_i²) in a trust box.
//! Put y_i = ||J_i|| d_i / R, A_i = J_i / ||J_i||, R the residual scale.
//! The transformed Hessian has diagonal 1 + λ cost_i / ||J_i||². Scaling a
//! column improves conditioning without changing the author's motion cost.
//! These local proposals must still pass piecewise prediction after rounding
//! and full replay. They do not certify global optimality.
use super::{
    model::{charge, Column, Model},
    Axis, Candidate, Score,
};

pub(super) struct Trial {
    pub values: Vec<f32>,
    pub predicted: Score,
    pub step: Vec<f64>,
}

struct Variable {
    scale: f64,
    lo: f64,
    hi: f64,
    penalty: f64,
    y: f64,
    gradient: f64,
    blocked: bool,
    direction: f64,
}

impl Variable {
    fn descent(&self) -> f64 {
        if self.blocked {
            0.
        } else {
            -self.gradient / (1. + self.penalty)
        }
    }

    fn room(&self) -> f64 {
        if self.direction == 0. {
            f64::INFINITY
        } else if self.direction > 0. {
            (self.hi - self.y) / self.direction
        } else {
            (self.lo - self.y) / self.direction
        }
    }
}

impl Model {
    /// A continuous model step is not necessarily a representable or improving
    /// observation. Recompute Jd at the rounded input before paying for a replay.
    pub(super) fn predict(
        &self,
        axes: &[Axis],
        base: &Candidate,
        step: Vec<f64>,
        work: &mut usize,
    ) -> Option<Trial> {
        if !charge(work, self.nonzeros() + base.eval.residuals.len()) {
            return None;
        }
        let values = axes
            .iter()
            .zip(&base.values)
            .zip(&step)
            .map(|((&a, &x), &d)| a.shift(x, d))
            .collect::<Vec<_>>();
        let mut residuals = base.eval.residuals.clone();
        let rounded = axes
            .iter()
            .zip(&base.values)
            .zip(&values)
            .map(|((&axis, &x), &y)| axis.delta(x, y))
            .collect::<Vec<_>>();
        self.accumulate(&mut residuals, &rounded);
        let predicted = Score::of(&residuals);
        (predicted < base.score).then_some(Trial {
            values,
            predicted,
            step,
        })
    }

    pub(super) fn propose(
        &self,
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        work: &mut usize,
    ) -> Option<Trial> {
        if let Some(step) = self.minimum_motion(axes, base, radius, work) {
            let trial = self.predict(axes, base, step, work);
            if trial
                .as_ref()
                .is_some_and(|q| q.predicted.worst <= 0.25 * base.score.worst)
            {
                return trial;
            }
        }
        let direction = self.step(axes, base, radius, work);
        let least = self.predict(axes, base, direction, work);
        // A strong simultaneous fit needs no further local optimization.
        if least
            .as_ref()
            .is_some_and(|q| q.predicted.worst <= 0.25 * base.score.worst)
        {
            return least;
        }
        let minimax = self.worst_step(axes, base, radius, work);
        match (least, minimax) {
            (Some(a), Some(b)) if a.predicted < b.predicted => Some(a),
            (a, b) => b.or(a),
        }
    }

    /// In a compatible underdetermined system, the least-cost displacement
    /// z_i = sqrt(cost_i) d_i lies in the row space of J / sqrt(cost).
    /// Reorthogonalize each new row twice. Every added component preserves
    /// earlier equations. Incompatible or out-of-box solutions fall back to
    /// the bounded iterative fit. A single row has its own bounded solution.
    fn minimum_motion(
        &self,
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        work: &mut usize,
    ) -> Option<Vec<f64>> {
        let m = base.eval.residuals.len();
        let n = self.columns.len();
        if m < 2 || n < 2 || !self.hinges.is_empty() {
            return None;
        }
        // A stack of views can repeat equations or contain many already
        // satisfied constant rows. Charge by actual rank, leaving at least
        // half of the remaining work available for the iterative fallback.
        let floor = *work / 2;
        let visits = m + self.nonzeros();
        if visits > *work - floor {
            return None;
        }
        *work -= visits;
        let mut rows = vec![Vec::new(); m];
        for (k, c) in self.columns.iter().enumerate() {
            let scale = c.norm / axes[c.axis].cost.sqrt();
            for &(j, a) in &c.entries {
                if rows[j].is_empty() {
                    if n > *work - floor {
                        return None;
                    }
                    *work -= n;
                    rows[j].resize(n, 0.);
                }
                rows[j][k] = a * scale;
            }
        }
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        let mut z = vec![0.; n];
        let mut basis: Vec<Vec<f64>> = Vec::new();
        for (mut row, &r) in rows.into_iter().zip(&base.eval.residuals) {
            let cost = row.len() * (4 * basis.len() + 12);
            if cost > *work - floor {
                return None;
            }
            *work -= cost;
            let peak = row.iter().map(|v| v.abs()).fold(0., f64::max);
            if peak == 0. {
                if r != 0. {
                    return None;
                }
                continue;
            }
            for a in &mut row {
                *a /= peak;
            }
            let target = -r / peak;
            let current = dot(&row, &z);
            let extent = row.iter().zip(&z).map(|(a, b)| (a * b).abs()).sum::<f64>();
            if !target.is_finite() || !extent.is_finite() {
                return None;
            }
            let initial = dot(&row, &row);
            for _ in 0..2 {
                for q in &basis {
                    let projection = dot(q, &row);
                    for (a, b) in row.iter_mut().zip(q) {
                        *a -= projection * b;
                    }
                }
            }
            let squared = dot(&row, &row);
            if squared <= 1e-20 * initial {
                if (target - current).abs() > 1e-10 * target.abs().max(extent) {
                    return None;
                }
                continue;
            }
            let gain = (target - current) / squared;
            if !gain.is_finite() {
                return None;
            }
            let length = squared.sqrt();
            for (x, a) in z.iter_mut().zip(&mut row) {
                *x += gain * *a;
                *a /= length;
            }
            basis.push(row);
            if basis.len() == n {
                // No freedom to redistribute motion cost.
                return None;
            }
        }
        let mut d = vec![0.; axes.len()];
        for (c, x) in self.columns.iter().zip(z) {
            let [lo, hi] = c.bounds(axes, base, radius);
            d[c.axis] = x / axes[c.axis].cost.sqrt();
            if !(lo..=hi).contains(&d[c.axis]) {
                return None;
            }
        }
        Some(d)
    }

    /// A shared smooth row connects two columns. A bridge or a nonparallel
    /// column sends the affected groups to the joint solver. Exact parallel
    /// columns include the case of one equation repeated in several views.
    fn independent_motion(
        &self,
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        work: &mut usize,
        step: &mut [f64],
    ) -> Vec<&Column> {
        let n = self.columns.len();
        let rows = base.eval.residuals.len();
        let nonzeros = self.nonzeros();
        // Reserve the worst case of one additional saturation per pass, plus
        // a complete rounded prediction. No dense row-by-column matrix.
        let visits = rows + 4 * nonzeros + 3 * n * (n + 1) / 2;
        if n == 0 || *work < visits + nonzeros + rows {
            return self.columns.iter().collect();
        }
        *work -= visits;
        let mut owner = vec![None; rows];
        let mut groups: Vec<Vec<&Column>> = Vec::new();
        let mut coupled = vec![false; n];
        for c in &self.columns {
            let index = owner[c.entries[0].0].unwrap_or_else(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            if let Some(first) = groups[index].first() {
                let sign = c.entries[0].1.signum() * first.entries[0].1.signum();
                coupled[index] |= c.entries.len() != first.entries.len()
                    || c.entries
                        .iter()
                        .zip(&first.entries)
                        .any(|(&(i, x), &(j, y))| i != j || x != sign * y);
            }
            for &(row, _) in &c.entries {
                if let Some(previous) = owner[row] {
                    if previous != index {
                        coupled[previous] = true;
                        coupled[index] = true;
                    }
                } else {
                    owner[row] = Some(index);
                }
            }
            groups[index].push(c);
        }
        let mut fixed = vec![false; axes.len()];
        for (i, group) in groups.into_iter().enumerate() {
            if !coupled[i] && Self::bounded_line(&group, axes, base, radius, step) {
                for c in group {
                    fixed[c.axis] = true;
                }
            }
        }
        self.columns.iter().filter(|c| !fixed[c.axis]).collect()
    }

    /// Each column in this block is a signed multiple of the same unit vector.
    /// Project the residual onto it. The cheapest correction has the form
    /// d_i = clamp(t J_i/c_i). Saturation is monotone in t, so fix those axes
    /// and redistribute the remaining correction until no more bounds bind.
    fn bounded_line(
        group: &[&Column],
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        step: &mut [f64],
    ) -> bool {
        let first = group[0];
        let mut free = group.to_vec();
        let mut error = first.dot(&base.eval.residuals) * first.entries[0].1.signum();
        while !free.is_empty() {
            let peak = free.iter().map(|c| c.norm).fold(0., f64::max);
            let energy = free
                .iter()
                .map(|c| (c.norm / peak).powi(2) / axes[c.axis].cost)
                .sum::<f64>();
            let multiplier = -(error / peak) / energy;
            if !multiplier.is_finite() {
                for c in group {
                    step[c.axis] = 0.;
                }
                return false;
            }
            let before = free.len();
            free.retain(|c| {
                let i = c.axis;
                let slope = c.entries[0].1.signum();
                let unconstrained = multiplier * slope * (c.norm / peak) / axes[i].cost;
                let [lo, hi] = c.bounds(axes, base, radius);
                step[i] = unconstrained.clamp(lo, hi);
                if step[i] == unconstrained {
                    true
                } else {
                    error += slope * c.norm * step[i];
                    false
                }
            });
            if free.len() == before {
                break;
            }
        }
        true
    }

    fn step(&self, axes: &[Axis], base: &Candidate, radius: f64, work: &mut usize) -> Vec<f64> {
        let mut step = vec![0.; axes.len()];
        let columns = self.independent_motion(axes, base, radius, work, &mut step);
        if columns.is_empty() {
            return step;
        }
        let scale = base.score.worst.max(1e-100);
        // λ = 1e-6 * min_i ||J_i||² / cost_i. Compute the dimensionless
        // ratios directly to avoid squaring very large or small derivatives.
        let weakest = columns
            .iter()
            .map(|c| c.norm / axes[c.axis].cost.sqrt())
            .fold(f64::INFINITY, f64::min);
        let mut variables = columns
            .iter()
            .map(|c| {
                let [lo, hi] = c.bounds(axes, base, radius);
                let factor = c.norm / scale;
                Variable {
                    scale: factor,
                    lo: lo * factor,
                    hi: hi * factor,
                    penalty: 1e-6 * axes[c.axis].cost * (weakest / c.norm).powi(2),
                    y: 0.,
                    gradient: 0.,
                    blocked: false,
                    direction: 0.,
                }
            })
            .collect::<Vec<_>>();
        let mut residual: Vec<_> = base.eval.residuals.iter().map(|r| r / scale).collect();
        let mut image = vec![0.; residual.len()];
        let mut previous = 0.;
        let mut tolerance = 0.;
        let nonzeros = columns.iter().map(|c| c.entries.len()).sum::<usize>();
        let visits = 2 * nonzeros + residual.len() + variables.len();
        // Even a truncated solve can propose a useful step. Preserve the work
        // needed to check its predicted score on the actual f32 inputs.
        let prediction = self.nonzeros() + residual.len();
        for _ in 0..(2 * variables.len() + 2).min(128) {
            if *work < visits + prediction {
                break;
            }
            *work -= visits;
            let mut energy = 0_f64;
            let mut changed = false;
            for (c, v) in columns.iter().zip(&mut variables) {
                v.gradient = c.dot(&residual) + v.penalty * v.y;
                let blocked =
                    (v.y <= v.lo && v.gradient >= 0.) || (v.y >= v.hi && v.gradient <= 0.);
                changed |= v.blocked != blocked;
                v.blocked = blocked;
                energy -= v.gradient * v.descent();
            }
            if !energy.is_finite() || energy <= tolerance {
                break;
            }
            if tolerance == 0. {
                tolerance = energy * 1e-26;
            }
            // Entering OR leaving a bound changes the free linear system.
            let beta = if previous > 0. && !changed {
                energy / previous
            } else {
                0.
            };
            let mut slope = 0_f64;
            let mut room = f64::INFINITY;
            for v in &mut variables {
                v.direction = v.descent() + beta * v.direction;
                slope -= v.gradient * v.direction;
                room = room.min(v.room());
            }
            if slope <= 0. || room <= 0. || !slope.is_finite() {
                slope = energy;
                room = f64::INFINITY;
                for v in &mut variables {
                    v.direction = v.descent();
                    room = room.min(v.room());
                }
            }
            image.fill(0.);
            let mut curvature = 0_f64;
            for (c, v) in columns.iter().zip(&variables) {
                c.add_to(&mut image, v.direction);
                curvature += v.penalty * v.direction * v.direction;
            }
            curvature += image.iter().map(|x| x * x).sum::<f64>();
            if !curvature.is_finite() || curvature <= 0. {
                break;
            }
            let length = (slope / curvature).min(room);
            if !length.is_finite() || length <= 0. {
                break;
            }
            for v in &mut variables {
                v.y = if length >= v.room() {
                    if v.direction > 0. {
                        v.hi
                    } else {
                        v.lo
                    }
                } else {
                    (v.y + length * v.direction).clamp(v.lo, v.hi)
                };
            }
            for (r, y) in residual.iter_mut().zip(&image) {
                *r += length * y;
            }
            previous = if length >= room { 0. } else { energy };
        }
        for (c, v) in columns.iter().zip(&variables) {
            if v.scale > 0. && v.y != 0. {
                let [lo, hi] = c.bounds(axes, base, radius);
                step[c.axis] = if v.y <= v.lo {
                    lo
                } else if v.y >= v.hi {
                    hi
                } else {
                    v.y / v.scale
                };
            }
        }
        step
    }
}
