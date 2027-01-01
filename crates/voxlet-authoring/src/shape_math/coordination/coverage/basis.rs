//! Explore zero-width control bands along joint directions. A raw partial
//! derivative of x under x = 8y is meaningless. Use x as one coordinate,
//! move y by dx/8, then apply the original band tests to the actual f32 pair.
use super::{solver::Axis, Controls};

pub(super) struct Basis {
    free: Vec<usize>,
    // Dependent control and its sparse response to each free input.
    pub(super) responses: Vec<(usize, Vec<(usize, f64)>)>,
}

impl Basis {
    pub fn new(controls: &Controls) -> Self {
        // One coordinate unit represents equal author-declared motion cost.
        // Prefer to absorb a coupled displacement with inexpensive axes.
        let spans = controls
            .axes
            .iter()
            .map(|a| (f64::from(a.hi) - f64::from(a.lo)) / a.cost.sqrt())
            .collect::<Vec<_>>();
        let n = spans.len();
        let mut rows = Vec::new();
        for terms in controls.equalities() {
            let mut row = vec![0.; n];
            let scale = terms.iter().map(|(_, w)| w.abs()).fold(0., f64::max);
            for &(i, coefficient) in terms {
                row[i] = (coefficient / scale) * spans[i];
            }
            let magnitude = row.iter().map(|v| v.abs()).fold(0., f64::max);
            for v in &mut row {
                *v /= magnitude;
            }
            rows.push(row);
        }
        // Full pivoting in the scaled coordinates above.
        // Never use numerical rank to waive an original equality.
        let mut pivots = Vec::new();
        let mut used = vec![false; n];
        for k in 0..rows.len().min(n) {
            let (mut best, mut row, mut col) = (0., k, 0);
            for (i, equation) in rows.iter().enumerate().skip(k) {
                for (j, x) in equation.iter().enumerate() {
                    if !used[j] && x.abs() > best {
                        (best, row, col) = (x.abs(), i, j);
                    }
                }
            }
            if best <= 64. * f64::EPSILON * n as f64 {
                break;
            }
            rows.swap(k, row);
            let divisor = rows[k][col];
            for v in &mut rows[k] {
                *v /= divisor;
            }
            let pivot = rows[k].clone();
            for (i, equation) in rows.iter_mut().enumerate() {
                if i == k || equation[col] == 0. {
                    continue;
                }
                let scale = equation[col];
                for (a, &b) in equation.iter_mut().zip(&pivot) {
                    *a -= scale * b;
                }
                equation[col] = 0.;
            }
            pivots.push(col);
            used[col] = true;
        }
        let free = (0..n).filter(|&i| !used[i]).collect::<Vec<_>>();
        let responses = pivots
            .into_iter()
            .zip(rows)
            .map(|(i, row)| {
                let terms = free
                    .iter()
                    .copied()
                    .filter(|&j| row[j] != 0.)
                    .map(|j| (j, -row[j] * spans[i] / spans[j]))
                    .collect();
                (i, terms)
            })
            .collect();
        Self { free, responses }
    }

    pub fn order(&self) -> &[usize] {
        &self.free
    }

    pub fn reduce<T: Copy>(&self, q: &[T]) -> Vec<T> {
        self.free.iter().map(|&j| q[j]).collect()
    }

    /// The local solver accepts diagonal costs. Include the cost of dependent
    /// motion along each basis vector. Archive compares full motion including
    /// cross terms, never this diagonal approximation.
    pub fn axes(&self, axes: &[Axis]) -> Vec<Axis> {
        let mut local = axes.to_vec();
        let span = |i: usize| f64::from(axes[i].hi) - f64::from(axes[i].lo);
        for (i, terms) in &self.responses {
            for &(j, weight) in terms {
                let response = weight * span(j) / span(*i);
                local[j].cost = (local[j].cost + response * response * axes[*i].cost).min(1e6);
            }
        }
        self.reduce(&local)
    }

    /// Aim at a window or restore one high-cost axis. A requested component
    /// may itself be dependent. Sweep its equation over the remaining free
    /// inputs in cost-scaled coordinates, respecting all fixed targets.
    /// The caller must still measure the rounded result.
    pub fn aim(&self, controls: &Controls, target: &[f32], fixed: &[bool]) -> Option<Vec<f32>> {
        let base = &controls.start;
        let mut q = target.to_vec();
        let scale = |j: usize| {
            let a = controls.axes[j];
            (f64::from(a.hi) - f64::from(a.lo)) / a.cost.sqrt()
        };
        for _ in 0..4 {
            let mut changed = false;
            for (i, terms) in &self.responses {
                if !fixed[*i] {
                    continue;
                }
                let mut diff = f64::from(target[*i]) - f64::from(base[*i]);
                let mut norm = 0.;
                for &(j, w) in terms {
                    diff -= w * (f64::from(q[j]) - f64::from(base[j]));
                    if !fixed[j] {
                        norm += (w * scale(j)).powi(2);
                    }
                }
                if norm <= 0. || diff == 0. {
                    continue;
                }
                for &(j, w) in terms {
                    if !fixed[j] {
                        let a = controls.axes[j];
                        let next = ((f64::from(q[j]) + diff * (w * scale(j)) / norm * scale(j))
                            as f32)
                            .clamp(a.lo, a.hi);
                        changed |= next != q[j];
                        q[j] = next;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        self.restore(base, &mut q).then_some(q)
    }

    pub fn lift(&self, base: &[f32], free: &[f32]) -> Option<Vec<f32>> {
        let mut q = base.to_vec();
        for (&i, &x) in self.free.iter().zip(free) {
            q[i] = x;
        }
        self.restore(base, &mut q).then_some(q)
    }

    pub fn restore(&self, base: &[f32], q: &mut [f32]) -> bool {
        for (i, terms) in &self.responses {
            let mut value = f64::from(base[*i]);
            for &(j, weight) in terms {
                value += (f64::from(q[j]) - f64::from(base[j])) * weight;
            }
            q[*i] = value as f32;
            if !q[*i].is_finite() {
                return false;
            }
        }
        true
    }
}
