//! Sparse derivatives in fractions of each allowed range. The denominator
//! uses the actual f32 inputs seen by the observer, including adjacent floats.
use super::{Axis, Candidate, Evaluation, Linearization, Score, Search};

pub(super) fn charge(work: &mut usize, visits: usize) -> bool {
    let enough = visits <= *work;
    *work = work.saturating_sub(visits);
    enough
}

pub(super) struct Column {
    pub axis: usize,
    /// J_i = norm * entries. Keep the normalized sparse column so the
    /// preconditioner and redundancy diagnostics see the same coordinates.
    pub norm: f64,
    pub entries: Vec<(usize, f64)>,
    side: f64,
}

impl Column {
    pub fn bounds(&self, axes: &[Axis], base: &Candidate, radius: f64) -> [f64; 2] {
        let a = axes[self.axis];
        let x = base.values[self.axis];
        [
            if self.side > 0. {
                0.
            } else {
                a.delta(x, a.lo).max(-radius)
            },
            if self.side < 0. {
                0.
            } else {
                a.delta(x, a.hi).min(radius)
            },
        ]
    }

    pub fn dot(&self, vector: &[f64]) -> f64 {
        self.entries.iter().map(|&(i, v)| v * vector[i]).sum()
    }

    pub fn add_to(&self, vector: &mut [f64], amount: f64) {
        for &(i, v) in &self.entries {
            vector[i] += amount * v;
        }
    }
}

/// Retain both sides even if an axis has no differentiable rows at all.
pub(super) struct Hinge {
    pub axis: usize,
    pub row: usize,
    pub slopes: [f64; 2],
}

pub(super) struct Model {
    pub columns: Vec<Column>,
    pub hinges: Vec<Hinge>,
    info: Linearization,
    rows: usize,
}

struct Probe {
    distance: f64,
    residuals: Vec<f64>,
}

impl Model {
    pub(super) fn nonzeros(&self) -> usize {
        self.columns.iter().map(|c| c.entries.len()).sum::<usize>() + self.hinges.len()
    }

    pub(super) fn accumulate(&self, residuals: &mut [f64], step: &[f64]) {
        for c in &self.columns {
            c.add_to(residuals, c.norm * step[c.axis]);
        }
        for h in &self.hinges {
            let d = step[h.axis];
            residuals[h.row] += d * h.slopes[usize::from(d > 0.)];
        }
    }

    pub(super) fn sample<F: FnMut(&[f32]) -> Result<Option<Evaluation>, String>>(
        axes: &[Axis],
        base: &Candidate,
        h: f64,
        search: &mut Search<F>,
    ) -> Result<Self, String> {
        let mut model = Self {
            columns: Vec::new(),
            hinges: Vec::new(),
            info: Linearization {
                values: base.values.clone(),
                ..Linearization::default()
            },
            rows: base.eval.residuals.len(),
        };
        let mut successful_sign = None;
        for (i, (&axis, &x)) in axes.iter().zip(&base.values).enumerate() {
            if !search.comparable(base) || (successful_sign.is_none() && search.remaining <= 1) {
                model.info.unprobed.extend(i..axes.len());
                break;
            }
            let hi = axis.perturb(x, h);
            let lo = axis.perturb(x, -h);
            let up = successful_sign.unwrap_or_else(|| axis.delta(x, axis.hi) >= 0.5);
            let order = if (up && hi != x) || lo == x {
                [hi, lo]
            } else {
                [lo, hi]
            };
            let mut samples = Vec::new();
            let mut attempted = 0;
            for (side, to) in order.into_iter().enumerate() {
                // Reserve a joint observation until a probe succeeds. Then
                // give each remaining control one try in that same direction
                // so input order does not hide a much cheaper feasible motion.
                if !search.comparable(base)
                    || (successful_sign.is_none() && search.remaining <= 1)
                    || (side == 1
                        && (successful_sign.is_some() || search.remaining <= axes.len() - i))
                {
                    break;
                }
                if to == x {
                    continue;
                }
                let mut values = base.values.clone();
                values[i] = to;
                attempted += 1;
                if let Some(residuals) = search.probe(base, values)? {
                    if search.best.score.worst == 0. && successful_sign.is_none() {
                        successful_sign = Some(to > x);
                    }
                    samples.push(Probe {
                        distance: axis.delta(x, to),
                        residuals,
                    });
                }
            }
            model.column(i, base, &samples, attempted);
        }
        Ok(model)
    }

    fn column(&mut self, i: usize, base: &Candidate, samples: &[Probe], attempted: usize) {
        let Some(first) = samples.first() else {
            self.info.inconclusive.push(i);
            return;
        };
        let center = &base.eval.residuals;
        let mut entries = Vec::new();
        let mut hinges = Vec::new();
        let mut unilateral = None;
        if let Some(second) = samples.get(1) {
            let (left, right) = if first.distance < 0. {
                (first, second)
            } else {
                (second, first)
            };
            for (row, &x) in center.iter().enumerate() {
                let a = left.residuals[row];
                let b = right.residuals[row];
                let u = (a - x) / left.distance;
                let v = (b - x) / right.distance;
                if (u - v).abs() > 0.5 * u.abs().max(v.abs()) {
                    hinges.push((row, [u, v]));
                } else if a != b {
                    entries.push((row, (b - a) / (right.distance - left.distance)));
                }
            }
            if !hinges.is_empty() {
                self.info.inconsistent_slopes.push(i);
                // A single control can use its observed improving side. With
                // coupled controls preserve both sides in the joint model.
                if self.info.values.len() == 1 {
                    let preferred = if Score::of(&first.residuals) <= Score::of(&second.residuals) {
                        first
                    } else {
                        second
                    };
                    if Score::of(&preferred.residuals) < base.score {
                        unilateral = Some(preferred);
                    }
                }
            }
        } else {
            unilateral = Some(first);
        }
        let mut side = 0.;
        if let Some(probe) = unilateral {
            self.info.one_sided.push(i);
            if attempted == 2 {
                side = probe.distance.signum();
            }
            entries.clear();
            hinges.clear();
            for (row, (&a, &b)) in probe.residuals.iter().zip(center).enumerate() {
                if a != b {
                    entries.push((row, (a - b) / probe.distance));
                }
            }
        }
        let smooth = hinges.is_empty();
        self.hinges
            .extend(hinges.into_iter().map(|(row, slopes)| Hinge {
                axis: i,
                row,
                slopes,
            }));
        if entries.is_empty() {
            if smooth {
                self.info.insensitive.push(i);
            } else {
                self.info.inconclusive.push(i);
            }
            return;
        }
        let peak = entries.iter().map(|(_, x)| x.abs()).fold(0., f64::max);
        // Normalize the shape separately from its magnitude. Repeated rows
        // then give identical unit columns even at very different scales.
        let length = entries
            .iter()
            .map(|(_, x)| (x / peak).powi(2))
            .sum::<f64>()
            .sqrt();
        for (_, x) in &mut entries {
            *x = (*x / peak) / length;
        }
        self.info.usable.push(i);
        self.columns.push(Column {
            axis: i,
            norm: peak * length,
            entries,
            side,
        });
    }

    /// This is a local redundancy hint. Parallel columns do not prove global
    /// ambiguity, and orthogonal pairs do not rule out higher-order dependence.
    pub(super) fn diagnostics(mut self) -> Linearization {
        let mut touched = vec![false; self.rows];
        for c in &self.columns {
            for &(i, _) in &c.entries {
                touched[i] = true;
            }
        }
        self.info.rank_upper_bound = self
            .columns
            .len()
            .min(touched.into_iter().filter(|v| *v).count());
        // Bound this optional diagnostic separately from the fitting work.
        let mut remaining = 4_000_000;
        let mut unit = vec![0.; self.rows];
        for (k, a) in self.columns.iter().enumerate() {
            a.add_to(&mut unit, 1.);
            for b in &self.columns[k + 1..] {
                if b.entries.len() > remaining {
                    return self.info;
                }
                remaining -= b.entries.len();
                self.info.compared_pairs += 1;
                let similarity = b.dot(&unit).abs().min(1.);
                if self.info.abs_cosine.is_none_or(|x| similarity > x) {
                    self.info.strongest_pair = Some([a.axis, b.axis]);
                    self.info.abs_cosine = Some(similarity);
                }
            }
            a.add_to(&mut unit, -1.);
        }
        self.info
    }
}
