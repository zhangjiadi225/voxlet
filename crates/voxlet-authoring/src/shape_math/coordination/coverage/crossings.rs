//! Endpoint readings can bracket a much smaller repair than a new starting
//! pose. Use the actual signed quantities where their intervals are crossed,
//! even when a dominant unsigned distance is worse at both ends. A proposal
//! always pays for a complete replay. No monotonicity is assumed.
use super::{sampling::consistent, Metrics, Scan, Session, Status};

#[derive(Clone, Copy)]
struct Sample {
    control: f32,
    error: f64,
}

#[derive(Clone, Copy)]
pub(super) struct Crossing {
    axis: usize,
    row: usize,
    support: usize,
    disturbed: usize,
    center: f64,
    a: Sample,
    b: Sample,
}

impl Crossing {
    fn fraction(&self) -> f64 {
        self.a.error.abs() / (self.a.error.abs() + self.b.error.abs())
    }

    pub(super) fn find(
        axis: usize,
        ends: [f32; 2],
        origin: &Scan,
        other: &Scan,
        metrics: &Metrics,
    ) -> Option<Self> {
        if ends[0] == ends[1]
            || origin.status() != Status::Violated
            || !matches!(other.status(), Status::Violated | Status::Satisfied)
        {
            return None;
        }
        let mut hits = Vec::new();
        let mut disturbed = 0;
        for (row, (left, right)) in origin.readings.iter().zip(&other.readings).enumerate() {
            let (l, r) = (left.residual?, right.residual?);
            if l == 0. {
                disturbed += usize::from(r != 0.);
                continue;
            }
            if r != 0. && l.is_sign_positive() == r.is_sign_positive() {
                continue;
            }
            let [lo, hi] = metrics.rows[row].constraint.range;
            let center = 0.5 * lo + 0.5 * hi;
            // If the endpoint already satisfies the row, only interpolate
            // when it reaches past the middle of the desired interval.
            if (left.value? - center).is_sign_positive()
                == (right.value? - center).is_sign_positive()
            {
                continue;
            }
            let item = Crossing {
                axis,
                row,
                support: 0,
                disturbed: 0,
                center,
                a: Sample {
                    control: ends[0],
                    error: left.value? - center,
                },
                b: Sample {
                    control: ends[1],
                    error: right.value? - center,
                },
            };
            if item.fraction().is_finite() {
                hits.push(item);
            }
        }
        let support = hits.len();
        if support == 0 {
            return None;
        }
        // The median is insensitive to a few very nonlinear readings.
        let (_, middle, _) = hits.select_nth_unstable_by(support / 2, |x, y| {
            x.fraction()
                .total_cmp(&y.fraction())
                .then(x.row.cmp(&y.row))
        });
        Some(Self {
            disturbed,
            support,
            ..*middle
        })
    }

    fn next(&self) -> Option<f32> {
        let t = self.fraction();
        if !(0.0..=1.0).contains(&t) {
            return None;
        }
        let value = ((1. - t) * f64::from(self.a.control) + t * f64::from(self.b.control)) as f32;
        (value != self.a.control && value != self.b.control).then_some(value)
    }
}

pub(super) fn try_repairs(
    run: &mut Session<'_, '_, '_>,
    start: &Scan,
    mut candidates: Vec<Crossing>,
    budget: usize,
) -> Result<Vec<usize>, String> {
    let mut trials = Vec::new();
    if budget == 0
        || candidates.is_empty()
        || run
            .archive
            .best
            .is_some_and(|i| run.archive.trials[i].status == Status::Satisfied)
    {
        return Ok(trials);
    }
    candidates.sort_by_key(|x| (std::cmp::Reverse(x.support), x.disturbed, x.axis));
    // Try at most three secants per bracket. Leave the rest for the full
    // multivariate algorithm even if this single-axis guess was very close.
    let mut joint = run.controls.start.clone();
    let mut assigned = vec![false; joint.len()];
    let mut changed = 0;
    let many = candidates.iter().any(|c| c.axis != candidates[0].axis);
    let individual = budget - usize::from(many && budget >= 3);
    for mut c in candidates {
        if assigned[c.axis] {
            continue;
        }
        if trials.len() >= individual {
            break;
        }
        let initial = c.a.error.abs();
        let mut best = initial;
        for _ in 0..3 {
            if trials.len() >= individual {
                break;
            }
            let Some(x) = c.next() else {
                break;
            };
            let mut q = run.controls.start.clone();
            q[c.axis] = x;
            if run.archive.previous(&q).is_some() {
                break;
            }
            let scan = run.observe(Some(&q), false)?;
            let id = run.archive.add("crossing", &q, &scan, run.controls);
            run.archive.keep(id);
            trials.push(id);
            if scan.status() == Status::Satisfied {
                return Ok(trials);
            }
            if scan.status() != Status::Violated || consistent(start, &scan) != Some(true) {
                break;
            }
            let Some(value) = scan.readings[c.row].value else {
                break;
            };
            let mid = Sample {
                control: x,
                error: value - c.center,
            };
            if mid.error.abs() < best {
                best = mid.error.abs();
                joint[c.axis] = x;
            }
            if scan.readings[c.row].residual == Some(0.) {
                break;
            }
            if mid.error.is_sign_positive() == c.a.error.is_sign_positive() {
                c.a = mid;
            } else {
                c.b = mid;
            }
        }
        if best < initial {
            assigned[c.axis] = true;
            changed += 1;
        }
    }
    if changed >= 2 && trials.len() < budget && run.basis.restore(&run.controls.start, &mut joint) {
        if let Some(point) = super::sampling::approach(run.controls, &joint) {
            joint = point;
        }
        if run.archive.previous(&joint).is_none() {
            let id = run.try_vector("joint_crossing", &joint)?;
            run.archive.keep(id);
            trials.push(id);
        }
    }
    Ok(trials)
}
