use super::{loft, Request, Residual, View};

pub(super) struct Axes {
    pub center: [f64; 2],
    pub semi: [f64; 2],
}

pub(super) struct Projection {
    pub input: View,
    center: f64,
    center_error: f64,
    observed_half: f64,
    components: [f64; 2],
}

fn split([lo, hi]: [f64; 2], label: &str) -> Result<(f64, f64), String> {
    // Leave room for both diagonal projections and differences of full widths.
    let half = (hi - lo) * 0.5;
    if !(half > 0. && lo.abs().max(hi.abs()) <= f64::MAX / 8.) {
        return Err(format!(
            "section_fit needs a finite, increasing {label} in usable units"
        ));
    }
    Ok((lo + half, half))
}

impl Axes {
    pub fn new(x: [f64; 2], depth: [f64; 2]) -> Result<Self, String> {
        let (cx, a) = split(x, "x_range")?;
        let (cd, b) = split(depth, "depth_range")?;
        Ok(Self {
            center: [cx, cd],
            semi: [a, b],
        })
    }

    pub fn project(&self, views: &[View]) -> Result<Vec<Projection>, String> {
        views
            .iter()
            .map(|&input| {
                let (observed_center, observed_half) = split(input.range, "oblique range")?;
                // Rotate the remainder within ±45° to avoid a spurious tiny cos(π/2)
                // dominating the support of a very long, almost end-on section.
                let angle = input.yaw_deg % 360.;
                let q = (angle / 90.).round();
                let (s, c) = (angle - q * 90.).to_radians().sin_cos();
                let (x, depth) = match (q as i32).rem_euclid(4) {
                    0 => (c, -s),
                    1 => (-s, -c),
                    2 => (-c, s),
                    _ => (s, c),
                };
                let center = self.center[0] * x + self.center[1] * depth;
                Ok(Projection {
                    input,
                    center,
                    center_error: center - observed_center,
                    observed_half,
                    components: [self.semi[0] * x.abs(), self.semi[1] * depth.abs()],
                })
            })
            .collect()
    }

    pub fn station(&self, input: &Request, p: f64) -> Result<Option<(loft::Station, f64)>, String> {
        let z = input.station as f32;
        let [cx, cd] = self.center.map(|c| c as f32);
        let [a, b] = self.semi.map(|s| s as f32);
        let [low, high] = input.exponent_range;
        let mut exponent = p as f32;
        if f64::from(exponent) < low {
            exponent = exponent.next_up();
        } else if f64::from(exponent) > high {
            exponent = exponent.next_down();
        }
        if !z.is_finite() || !(low..=high).contains(&f64::from(exponent)) {
            return Ok(None);
        }
        let mut error = (f64::from(z) - input.station).abs();
        for (c, radius, range) in [(cx, a, input.x_range), (cd, b, input.depth_range)] {
            let ends = [c - radius, c + radius];
            if !ends.iter().all(|e| e.is_finite()) || ends[0] >= ends[1] {
                return Ok(None);
            }
            for (actual, expected) in ends.into_iter().zip(range) {
                error = error.max((f64::from(actual) - expected).abs());
            }
        }
        let station = loft::Station {
            id: input.id.clone(),
            center: [0., 0., z],
            profile: loft::Profile::Superellipse {
                radii: [a, b, a, b],
                exponent,
            },
            offset: [cx, -cd],
            twist_deg: 0.,
        };
        if let Some(err) = control_error(&station, &input.fit)? {
            error = error.max(err);
        }
        Ok(Some((station, error)))
    }
}

pub(super) fn control_error(
    station: &loft::Station,
    views: &[View],
) -> Result<Option<f64>, String> {
    let loft::Profile::Superellipse {
        radii: [a, b, _, _],
        exponent,
    } = &station.profile
    else {
        return Err("section_fit expects superellipse controls".into());
    };
    let [x, y] = station.offset;
    let native = Axes {
        center: [x, -y].map(f64::from),
        semi: [*a, *b].map(f64::from),
    };
    Ok(native
        .project(views)?
        .iter()
        .map(|v| v.compare(f64::from(*exponent), 0.).worst())
        .reduce(f64::max))
}

impl Projection {
    /// Support of a scaled Lp ball is the dual Lq norm. At p = 1 the
    /// diamond's support is the larger component. Scale before exponentiation.
    pub fn support(&self, p: f64) -> f64 {
        let [a, b] = self.components;
        let max = a.max(b);
        if p == 1. || max == 0. {
            return max;
        }
        let q = p / (p - 1.);
        max * ((a.min(b) / max).powf(q).ln_1p() / q).exp()
    }

    pub fn compare(&self, p: f64, tolerance: f64) -> Residual {
        let h = self.support(p);
        let d = h - self.observed_half;
        let c = self.center_error;
        Residual {
            range: [self.center - h, self.center + h],
            endpoint_error: [c - d, c + d],
            center_error: c,
            width_error: 2. * d,
            within_tolerance: c.abs() + d.abs() <= tolerance,
        }
    }
}

/// Bracket the false → true transition on positive finite f64 values. Their
/// bit order is numeric, so even a huge exponent bound costs at most 63 steps.
fn transition([lo, hi]: [f64; 2], reached: impl Fn(f64) -> bool) -> [f64; 2] {
    if reached(lo) {
        return [lo; 2];
    }
    if !reached(hi) {
        return [hi; 2];
    }
    let (mut a, mut b) = (lo.to_bits(), hi.to_bits());
    while b - a > 1 {
        let mid = a + (b - a) / 2;
        if reached(f64::from_bits(mid)) {
            b = mid;
        } else {
            a = mid;
        }
    }
    [f64::from_bits(a), f64::from_bits(b)]
}

pub(super) struct Estimate {
    pub status: &'static str,
    pub exponent: Option<f64>,
    pub compatible: Option<[f64; 2]>,
}

pub(super) fn solve(views: &[Projection], bounds: [f64; 2], tol: f64) -> Estimate {
    // For center error c and half-width error d, max(|c-d|,|c+d|) = |c|+|d|.
    // As p increases d increases. The worst under- and over-fill envelopes
    // therefore cross at the global minimax, or pick a bound if they do not.
    let envelope = |p| {
        let mut under = f64::NEG_INFINITY;
        let mut over = f64::NEG_INFINITY;
        for v in views {
            let c = v.center_error.abs();
            let d = v.support(p) - v.observed_half;
            under = under.max(c - d);
            over = over.max(c + d);
        }
        (under, over)
    };
    let worst = |p| {
        let (under, over) = envelope(p);
        under.max(over)
    };
    if views.is_empty() || bounds.iter().all(|&p| worst(p) <= tol) {
        return Estimate {
            status: "underconstrained",
            exponent: None,
            compatible: Some(bounds),
        };
    }
    let [a, b] = transition(bounds, |p| {
        let (under, over) = envelope(p);
        under <= over
    });
    let best = if worst(a) <= worst(b) { a } else { b };
    let compatible = (worst(best) <= tol).then(|| {
        // Restrict each search to the side containing its boundary, keeping
        // the known feasible minimax in the interval even at zero tolerance.
        let lo = transition([bounds[0], best], |p| envelope(p).0 <= tol)[1];
        let hi = transition([best, bounds[1]], |p| envelope(p).1 > tol)[0];
        [lo, hi]
    });
    let status = if compatible.is_some() {
        "fitted"
    } else if views.iter().any(|v| v.center_error.abs() > tol) {
        "center_mismatch"
    } else if views.iter().any(|v| {
        // A given view may already be impossible in isolation. Only blame a
        // conflict between views when every one could pass on its own.
        let excess =
            (v.support(bounds[0]) - v.observed_half).max(v.observed_half - v.support(bounds[1]));
        v.center_error.abs() + excess > tol
    }) {
        "outside_width_range"
    } else {
        "conflicting_views"
    };
    let has_signal = views
        .iter()
        .any(|v| v.support(bounds[0]) < v.support(bounds[1]));
    Estimate {
        status,
        exponent: has_signal.then_some(best),
        compatible,
    }
}
