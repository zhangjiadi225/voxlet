//! A common descent direction for competing maximum absolute residuals.
//! In z_i = sqrt(cost_i) d_i coordinates, let G be the convex hull of the
//! signed active rows and T the feasible tangent cone of the box. Minimize
//! 1/2 ||project_T(-g)||² over g in G using bounded Frank-Wolfe steps. An
//! incomplete solve is useful only if every active row predicts descent.
use super::{
    model::{charge, Model},
    step::Trial,
    Axis, Candidate,
};

const LINE_STEPS: usize = 28;

struct Row {
    entries: Vec<(usize, [f64; 2])>,
}

impl Row {
    // The support of all side combinations separates by axis. For a convex
    // hinge this is its exact directional slope. For a nonconvex one the
    // upper envelope is conservative. No Cartesian product is needed.
    fn support([left, right]: [f64; 2], d: f64) -> f64 {
        if d < 0. {
            left.min(right)
        } else {
            left.max(right)
        }
    }

    fn slope(&self, direction: &[f64]) -> f64 {
        self.entries
            .iter()
            .map(|&(i, sides)| Self::support(sides, direction[i]) * direction[i])
            .sum()
    }
}

impl Model {
    fn direction(
        &self,
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        include: &[bool],
        work: &mut usize,
    ) -> Option<Vec<f64>> {
        let residuals = &base.eval.residuals;
        if !charge(work, self.nonzeros() + residuals.len()) {
            return None;
        }
        let mut rows: Vec<_> = residuals
            .iter()
            .map(|_| Row {
                entries: Vec::new(),
            })
            .collect();
        let mut bounds = vec![[0.; 2]; axes.len()];
        let mut peak = 0_f64;
        let mut nonzeros = 0;
        for c in &self.columns {
            let i = c.axis;
            bounds[i] = c.bounds(axes, base, radius);
            let scale = c.norm / axes[i].cost.sqrt();
            for &(row, x) in &c.entries {
                let r = residuals[row];
                if include[row] {
                    let a = r.signum() * scale * x;
                    peak = peak.max(a.abs());
                    rows[row].entries.push((i, [a, a]));
                    nonzeros += 1;
                }
            }
        }
        for h in &self.hinges {
            if !include[h.row] {
                continue;
            }
            let i = h.axis;
            let a = axes[i];
            let x = base.values[i];
            bounds[i] = [a.delta(x, a.lo).max(-radius), a.delta(x, a.hi).min(radius)];
            let scale = residuals[h.row].signum() / a.cost.sqrt();
            let sides = h.slopes.map(|v| v * scale);
            peak = peak.max(sides[0].abs()).max(sides[1].abs());
            rows[h.row].entries.push((i, sides));
            nonzeros += 1;
        }
        let mut active = rows
            .into_iter()
            .zip(include)
            .filter_map(|(row, &included)| included.then_some(row))
            .collect::<Vec<_>>();
        if peak == 0. || active.iter().any(|row| row.entries.is_empty()) {
            return None;
        }
        let count = active.len() as f64;
        let mut mean = vec![0.; axes.len()];
        for row in &mut active {
            for (i, sides) in &mut row.entries {
                *sides = (*sides).map(|v| v / peak);
                let [a, b] = *sides;
                mean[*i] += (if a.abs() > b.abs() { a } else { b }) / count;
            }
        }
        let mut direction = vec![0.; axes.len()];
        let mut delta = vec![0.; axes.len()];
        let visits = nonzeros + active.len() + 2 * axes.len();
        let finish = 2 * self.nonzeros() + (LINE_STEPS + 2) * residuals.len();
        for round in 0..64 {
            if !charge(work, visits) {
                return None;
            }
            let mut squared = 0.;
            for (i, d) in direction.iter_mut().enumerate() {
                let [lo, hi] = bounds[i];
                *d = if (lo == 0. && mean[i] > 0.) || (hi == 0. && mean[i] < 0.) {
                    0.
                } else {
                    -mean[i]
                };
                squared += *d * *d;
            }
            if squared == 0. {
                return None;
            }
            let mut winner = &active[0];
            let mut slope = f64::NEG_INFINITY;
            for row in &active {
                let value = row.slope(&direction);
                if value > slope {
                    slope = value;
                    winner = row;
                }
            }
            // The objective gradient is -direction. The linear oracle thus
            // selects the row with the largest directional derivative.
            let gap = squared + slope;
            if slope < 0. && (gap <= 1e-6 * squared || round >= 12 || *work < visits + finish) {
                let mut factor = f64::INFINITY;
                for (i, d) in direction.iter_mut().enumerate() {
                    *d /= axes[i].cost.sqrt();
                    if *d != 0. {
                        let bound = bounds[i][usize::from(*d > 0.)];
                        factor = factor.min(bound / *d);
                    }
                }
                // Scale the whole ray. Clipping individual components can
                // destroy the simultaneous descent property.
                if !factor.is_finite() || factor <= 0. {
                    return None;
                }
                for d in &mut direction {
                    *d *= factor;
                }
                return Some(direction);
            }
            delta.copy_from_slice(&mean);
            for &(i, sides) in &winner.entries {
                delta[i] -= Row::support(sides, direction[i]);
            }
            let length = delta.iter().map(|x| x * x).sum::<f64>();
            if length == 0. || gap <= 0. {
                return None;
            }
            let fraction = (gap / length).min(1.);
            for (g, change) in mean.iter_mut().zip(&delta) {
                *g -= fraction * change;
            }
        }
        None
    }

    pub(super) fn worst_step(
        &self,
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        work: &mut usize,
    ) -> Option<Trial> {
        let r = &base.eval.residuals;
        let worst = base.score.worst;
        if !charge(work, self.nonzeros() + r.len()) {
            return None;
        }
        // A steep ridge may straddle two adjacent parameter vectors. Compare
        // the signed rows' residual uncertainty intervals using local input
        // spacing, not just relative roundoff in the residual itself.
        let mut uncertainty = vec![0.; r.len()];
        for c in &self.columns {
            let spacing = axes[c.axis].spacing(base.values[c.axis]);
            for &(row, v) in &c.entries {
                uncertainty[row] += v.abs() * c.norm * spacing;
            }
        }
        for h in &self.hinges {
            let [a, b] = h.slopes;
            uncertainty[h.row] += a.abs().max(b.abs()) * axes[h.axis].spacing(base.values[h.axis]);
        }
        let exact: Vec<_> = r.iter().map(|x| x.abs() == worst).collect();
        let margin = uncertainty
            .iter()
            .zip(&exact)
            .filter_map(|(&u, &tied)| tied.then_some(u))
            .fold(0., f64::max)
            + worst * (8. * f64::from(f32::EPSILON));
        let near: Vec<_> = r
            .iter()
            .zip(&uncertainty)
            .map(|(&x, &u)| x != 0. && worst - x.abs() <= u + margin)
            .collect();
        if near != exact {
            if let Some(trial) = self.minimax(axes, base, radius, &near, work) {
                return Some(trial);
            }
        }
        // A near tie can be incompatible with descent or round away entirely.
        self.minimax(axes, base, radius, &exact, work)
    }

    fn minimax(
        &self,
        axes: &[Axis],
        base: &Candidate,
        radius: f64,
        include: &[bool],
        work: &mut usize,
    ) -> Option<Trial> {
        let r = &base.eval.residuals;
        let worst = base.score.worst;
        let mut step = self.direction(axes, base, radius, include, work)?;
        if !charge(work, self.nonzeros() + (LINE_STEPS + 1) * r.len()) {
            return None;
        }
        let mut image = vec![0.; r.len()];
        self.accumulate(&mut image, &step);
        // Intersect the ray with every |r_i + t v_i| <= current worst slab
        // before bisection. This also handles a tiny feasible step far below 1.
        let (mut lo, mut hi) = (0., 1_f64);
        for (&x, &v) in r.iter().zip(&image) {
            if v != 0. {
                hi = hi.min((worst - x * v.signum()) / v.abs());
            } else if x.abs() == worst {
                return None;
            }
        }
        if hi <= 0. {
            return None;
        }
        for _ in 0..LINE_STEPS {
            let t = (lo + hi) * 0.5;
            let mut largest = -1.;
            let mut right = f64::NEG_INFINITY;
            for (&x, &v) in r.iter().zip(&image) {
                let y = x + t * v;
                let derivative = if y == 0. { v.abs() } else { y.signum() * v };
                if y.abs() > largest {
                    largest = y.abs();
                    right = derivative;
                } else if y.abs() == largest {
                    right = right.max(derivative);
                }
            }
            if right < 0. {
                lo = t;
            } else {
                hi = t;
            }
        }
        for x in &mut step {
            *x *= hi;
        }
        self.predict(axes, base, step, work)
            .filter(|q| q.predicted.worst < worst)
    }
}
