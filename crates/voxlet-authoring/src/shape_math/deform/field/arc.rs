//! Extra samples for compact supports reached by a known circular arc.
//! Angles are relative to the interval midpoint. Half-angle substitution
//! maps the whole interval to [-1,1] or less, with no pole at a half turn.
use glam::DVec3;
use std::f64::consts::PI;

pub(super) struct Arc {
    middle: DVec3,
    tangent: DVec3,
    inward: DVec3,
    span: f64,
    limit: f64,
}

fn charge(left: &mut usize, n: usize) -> Result<(), String> {
    *left = left
        .checked_sub(n)
        .ok_or("arc support budget exceeded; narrow the selection or reduce compact controls")?;
    Ok(())
}

/// At most two roots, without per-control heap allocation or a scale-sensitive
/// subtraction of nearly equal terms. A missing quadratic term is common.
fn quadratic([c, b, a]: [f64; 3], limit: f64) -> Result<impl Iterator<Item = f64>, String> {
    if !a.is_finite() || !b.is_finite() || !c.is_finite() {
        return Err("non-finite support on circular trajectory".into());
    }
    let scale = a.abs().max(b.abs()).max(c.abs());
    let mut values = [f64::INFINITY; 2];
    if a == 0. {
        if b != 0. {
            values[0] = -c / b;
        }
    } else {
        let (a, b, c) = (a / scale, b / scale, c / scale);
        let disc = b.mul_add(b, -4. * a * c);
        if disc == 0. {
            values[0] = -0.5 * b / a;
        } else if disc > 0. {
            let q = -0.5 * (b + disc.sqrt().copysign(b));
            values = [q / a, c / q];
            if values[0] > values[1] {
                values.swap(0, 1);
            }
        }
    }
    Ok(values.into_iter().filter(move |x| x.abs() < limit))
}

/// Find sign-changing roots on a bounded interval by splitting at the roots
/// of the derivative. Even-multiplicity stationary points need not divide a
/// monotone interval. Degree is at most four.
fn roots(coeff: &[f64], limit: f64, budget: &mut usize) -> Result<Vec<f64>, String> {
    let Some(degree) = coeff.iter().rposition(|&x| x != 0.) else {
        return Ok(Vec::new());
    };
    if degree == 0 {
        return Ok(Vec::new());
    }
    if !coeff.iter().all(|x| x.is_finite()) {
        return Err("non-finite support on circular trajectory".into());
    }
    if degree <= 2 {
        return Ok(quadratic(
            [coeff[0], coeff[1], coeff.get(2).copied().unwrap_or(0.)],
            limit,
        )?
        .collect());
    }
    let mut out = Vec::with_capacity(degree);
    let mut derivative = [0.; 4];
    for i in 1..=degree {
        derivative[i - 1] = i as f64 * coeff[i];
    }
    let mut cuts = roots(&derivative[..degree], limit, budget)?;
    cuts.push(limit);
    let value = |x: f64| coeff.iter().rev().fold(0.0_f64, |p, &q| p.mul_add(x, q));
    let mut a = -limit;
    let mut fa = value(a);
    for b in cuts {
        let fb = value(b);
        if fb == 0. && b < limit {
            out.push(b);
        } else if fa != 0. && fb != 0. && fa.is_sign_positive() != fb.is_sign_positive() {
            let (mut lo, mut hi) = (a, b);
            charge(budget, 56)?;
            for _ in 0..56 {
                let mid = 0.5 * (lo + hi);
                let f = value(mid);
                if f == 0. {
                    lo = mid;
                    hi = mid;
                    break;
                }
                if f.is_sign_positive() == fa.is_sign_positive() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            out.push((lo + hi) * 0.5);
        }
        a = b;
        fa = fb;
    }
    Ok(out)
}

impl Arc {
    pub(super) fn new(
        source: DVec3,
        pivot: DVec3,
        axis: DVec3,
        speed: f64,
        [a, b]: [f64; 2],
    ) -> Option<Self> {
        let span = (b - a) * speed;
        // Larger turns already require subdivision by the unwrapped clock.
        if span == 0. || span.abs() > PI {
            return None;
        }
        let q = source - pivot;
        let delta = super::analytic::rotation_delta(q, axis, (a + 0.5 * (b - a)) * speed);
        let tangent = axis.cross(q + delta);
        if tangent == DVec3::ZERO {
            return None;
        }
        Some(Self {
            middle: source + delta,
            tangent,
            inward: axis.cross(tangent),
            span,
            limit: (0.25 * span.abs()).tan(),
        })
    }

    fn push(&self, z: f64, out: &mut Vec<f64>) {
        let u = 0.5 + 2. * z.atan() / self.span;
        if u > 0. && u < 1. {
            out.push(u);
        }
    }

    pub(super) fn ramp(
        &self,
        origin: DVec3,
        axis: DVec3,
        out: &mut Vec<f64>,
        budget: &mut usize,
    ) -> Result<(), String> {
        let a = (self.middle - origin).dot(axis);
        let b = 2. * self.tangent.dot(axis);
        let d = 2. * self.inward.dot(axis);
        charge(budget, 4)?;
        // x(z) = [a + b z + (a+d) z²] / (1 + z²).
        for level in [0., 0.5, 1.] {
            for z in quadratic([a - level, b, a + d - level], self.limit)? {
                self.push(z, out);
            }
        }
        for z in quadratic([b, 2. * d, -b], self.limit)? {
            self.push(z, out);
        }
        Ok(())
    }

    pub(super) fn support(
        &self,
        center: DVec3,
        inv: DVec3,
        out: &mut Vec<f64>,
        budget: &mut usize,
    ) -> Result<(), String> {
        charge(budget, 1)?;
        let relative = self.middle - center;
        let reach = 2. * (0.25 * self.span.abs()).sin() * self.tangent.length();
        if relative.length() > reach + inv.min_element().recip() {
            return Ok(());
        }
        let a = relative * inv;
        let b = self.tangent * inv * 2.;
        let d = self.inward * inv * 2.;
        let c = a + d;
        // For z=tan(theta/2), the unit-ball coordinate is
        // X=(a+bz+cz²)/(1+z²). Its squared distance is stationary where
        // (a+bz+cz²) · (b+2dz-bz²) vanishes. Evaluate distance at the
        // extrema directly: subtracting expanded squared terms can hide a
        // very small support near the middle of a large circle.
        let poly = [
            a.dot(b),
            b.length_squared() + 2. * a.dot(d),
            3. * b.dot(d),
            2. * c.dot(d) - b.length_squared(),
            -b.dot(c),
        ];
        // A sphere preserves the two equal orthogonal axes of the circle.
        // The polynomial then has a factor 1+z² with no real roots.
        let sphere = inv.x == inv.y && inv.y == inv.z;
        let sphere_cuts = if sphere {
            Some(quadratic([poly[0], poly[1], -poly[0]], self.limit)?)
        } else {
            None
        };
        let ellipse_cuts = if sphere {
            Vec::new()
        } else {
            roots(&poly, self.limit, budget)?
        };
        let cuts = sphere_cuts
            .into_iter()
            .flatten()
            .chain(ellipse_cuts)
            .chain(std::iter::once(self.limit));
        let inside = |z: f64| (a + (b + d * z) * (z / (1. + z * z))).length_squared() < 1.;
        let mut lo = -self.limit;
        let mut entry = inside(lo).then_some(lo);
        for hi in cuts {
            let was_in = entry.is_some();
            let is_in = inside(hi);
            if is_in && hi < self.limit {
                self.push(hi, out);
            }
            if was_in != is_in {
                let (mut l, mut r) = (lo, hi);
                charge(budget, 56)?;
                for _ in 0..56 {
                    let m = (l + r) * 0.5;
                    if inside(m) == was_in {
                        l = m;
                    } else {
                        r = m;
                    }
                }
                let crossing = (l + r) * 0.5;
                self.push(crossing, out);
                if let Some(start) = entry.take() {
                    self.push((0.5 * (start.atan() + crossing.atan())).tan(), out);
                } else {
                    entry = Some(crossing);
                }
            }
            lo = hi;
        }
        if let Some(start) = entry {
            self.push((0.5 * (start.atan() + self.limit.atan())).tan(), out);
        }
        Ok(())
    }
}
