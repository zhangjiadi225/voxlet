//! Relate exact authoring fields to the linear morph actually stored in the asset.
//! All statements are local to one rest sample, before packing, skinning or other channels.
use super::{Point, Sample};
use glam::{DMat3, DVec3, Vec3};
use serde::Serialize;
use voxlet_format::decode_octahedral_normal;

fn mixed(a: DVec3, b: DVec3, c: DVec3) -> f64 {
    a.dot(b.cross(c))
}

// det(A + uD) is cubic. Find stationary points of the cubic and evaluate the
// matrix itself there, so nearly cancelling power coefficients do not decide the sign.
pub(super) fn minimum(a: DMat3, b: DMat3) -> Result<(f64, f64), String> {
    let d = b - a;
    let (x, y, z) = (a.x_axis, a.y_axis, a.z_axis);
    let (dx, dy, dz) = (d.x_axis, d.y_axis, d.z_axis);
    let qa = 3. * d.determinant();
    let qb = 2. * (mixed(dx, dy, z) + mixed(dx, y, dz) + mixed(x, dy, dz));
    let qc = mixed(dx, y, z) + mixed(x, dy, z) + mixed(x, y, dz);
    if !qa.is_finite() || !qb.is_finite() || !qc.is_finite() {
        return Err("non-finite interpolation derivative".into());
    }
    let mut best = (a.determinant(), 0.);
    let mut consider = |u: f64| -> Result<(), String> {
        if (0.0..=1.0).contains(&u) {
            let v = (a * (1. - u) + b * u).determinant();
            if !v.is_finite() {
                return Err("non-finite interpolated volume".into());
            }
            if v < best.0 {
                best = (v, u);
            }
        }
        Ok(())
    };
    consider(1.)?;
    let scale = qa.abs().max(qb.abs()).max(qc.abs());
    if scale > 0. {
        let (qa, qb, qc) = (qa / scale, qb / scale, qc / scale);
        if qa == 0. {
            if qb != 0. {
                consider(-qc / qb)?;
            }
        } else {
            let disc = qb.mul_add(qb, -4. * qa * qc);
            if disc >= 0. {
                let q = -0.5 * (qb + disc.sqrt().copysign(qb));
                consider(q / qa)?;
                if q != 0. {
                    consider(qc / q)?;
                }
            }
        }
    }
    Ok(best)
}

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct Error {
    pub position: f64,
    pub normal_deg: f64,
    pub radius: f64,
}

pub(super) fn weights(u: f64, a: f32, b: f32) -> [f32; 2] {
    // A probe describes a continuous requested pose. Quantize its scalar
    // first, then reproduce the actual ascending driver interpolation.
    let input = ((1. - u) * f64::from(a) + u * f64::from(b)) as f32;
    weights_at(input, a, b)
}

fn weights_at(input: f32, a: f32, b: f32) -> [f32; 2] {
    let t = ((input - a.min(b)) / (b - a).abs().max(1e-6)).clamp(0., 1.);
    if a > b {
        [t, 1. - t]
    } else {
        [1. - t, t]
    }
}
/// On a monotone span, locate adjacent scalar values straddling the
/// runtime weight cutoff. Ordered finite f32 bits need at most 32 steps.
pub(super) fn cutoff(a: f32, b: f32, weight: impl Fn(f32) -> f32) -> Option<[f32; 2]> {
    transition(a, b, |x| weight(x) > 1e-6)
}

/// Given endpoints on opposite sides of a predicate, retain one adjacent
/// pair across a boundary. A non-monotone input can have other transitions.
pub(super) fn transition(a: f32, b: f32, test: impl Fn(f32) -> bool) -> Option<[f32; 2]> {
    if a >= b {
        return None;
    }
    let initial = test(a);
    if initial == test(b) {
        return None;
    }
    const SIGN: u32 = 1 << 31;
    let rank = |x: f32| {
        if x.is_sign_negative() {
            !x.to_bits()
        } else {
            x.to_bits() ^ SIGN
        }
    };
    let from_rank = |i: u32| f32::from_bits(if i & SIGN == 0 { !i } else { i ^ SIGN });
    let (mut left, mut right) = (rank(a), rank(b));
    while right - left > 1 {
        let mid = left + (right - left) / 2;
        if initial == test(from_rank(mid)) {
            left = mid;
        } else {
            right = mid;
        }
    }
    Some([from_rank(left), from_rank(right)])
}

pub(super) fn cutoff_probes(a: f32, b: f32) -> [f64; 4] {
    let mut out = [0.; 4];
    let span = f64::from(b) - f64::from(a);
    for (i, tuple) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        if let Some(inputs) = cutoff(a.min(b), a.max(b), |x| weights_at(x, a, b)[i]) {
            tuple.copy_from_slice(&inputs.map(|p| (f64::from(p) - f64::from(a)) / span));
        }
    }
    out
}

impl Error {
    /// Match the local CPU accumulation order for this corrective only. The
    /// rest position and radius still come from the source, before part packing.
    pub fn between(
        source: &Point<'_>,
        left: &Sample<'_>,
        right: &Sample<'_>,
        exact: &Sample<'_>,
        [l, r]: [f32; 2],
    ) -> Self {
        let mut p = source.p.as_vec3();
        let mut n = Vec3::from(decode_octahedral_normal(source.source_oct));
        let mut radius = source.radius as f32;
        for (knot, weight) in [(&left.point, l), (&right.point, r)] {
            if weight > 1e-6 {
                p += (knot.p - source.p).as_vec3() * weight;
                n += (knot.n - source.n).as_vec3() * weight;
                radius += (knot.radius - source.radius) as f32 * weight;
            }
        }
        let e = &exact.point;
        let normal_deg = if n.length() > 1e-5 {
            let n = n.as_dvec3();
            n.cross(e.n).length().atan2(n.dot(e.n)).to_degrees()
        } else {
            180.
        };
        Self {
            position: p.as_dvec3().distance(e.p),
            normal_deg,
            radius: (f64::from(radius.max(1e-4)) - e.radius).abs(),
        }
    }

    pub fn include(&mut self, value: Self) {
        self.position = self.position.max(value.position);
        self.normal_deg = self.normal_deg.max(value.normal_deg);
        self.radius = self.radius.max(value.radius);
    }
}

#[derive(Serialize)]
pub(super) struct Interval<'a> {
    pub patch: &'a str,
    pub point: &'a str,
    pub segment: usize,
    pub fraction: f64,
    pub determinant: f64,
    pub relative_volume: f64,
    pub relative_fraction: f64,
    pub minimum_normal_length: f64,
    pub minimum_normal_alignment: f64,
}

pub(super) fn interval<'a>(
    left: &Sample<'a>,
    right: &Sample<'a>,
    segment: usize,
) -> Result<Interval<'a>, String> {
    let (determinant, fraction) = minimum(left.jac, right.jac)?;
    // Divide each endpoint by its equivalent uniform scale. Interpolating
    // these unit-volume matrices gives the exact determinant relative to
    // linear interpolation of the two scalar scales, with a change of time.
    let (x, y) = (left.determinant.cbrt(), right.determinant.cbrt());
    let (relative_volume, relative_fraction) = if x == y {
        (determinant / left.determinant, fraction)
    } else {
        let (r, v) = minimum(left.jac / x, right.jac / y)?;
        (r, (v * x) / ((1. - v) * y + v * x))
    };
    // Authoring deltas are added to an octahedrally encoded rest normal.
    // The pre-normalization endpoints need not be unit length. Detect a
    // collapse or a sign reversal anywhere on their segment, not just at 1/2.
    let n = left.blend_n;
    let dn = right.blend_n - n;
    let closest = if dn.length_squared() > 0. {
        (-n.dot(dn) / dn.length_squared()).clamp(0., 1.)
    } else {
        0.
    };
    let minimum_normal_length = (n + dn * closest).length();
    let ideal = left.point.n;
    let d_ideal = right.point.n - ideal;
    let quadratic = dn.dot(d_ideal);
    let u = if quadratic > 0. {
        (-(n.dot(d_ideal) + dn.dot(ideal)) / (2. * quadratic)).clamp(0., 1.)
    } else {
        0.
    };
    let minimum_normal_alignment = (n + u * dn)
        .dot(ideal + u * d_ideal)
        .min(n.dot(ideal))
        .min(right.blend_n.dot(right.point.n));
    Ok(Interval {
        minimum_normal_length,
        minimum_normal_alignment,
        patch: left.point.patch,
        point: left.point.id,
        segment,
        fraction,
        determinant,
        relative_volume,
        relative_fraction,
    })
}

impl Interval<'_> {
    pub fn unsafe_blend(&self, minimum: f64) -> bool {
        self.determinant <= 1e-9
            || self.relative_volume + 1e-12 < minimum
            || self.minimum_normal_length <= 1e-5
            || self.minimum_normal_alignment <= 0.
    }
}

#[derive(Serialize)]
pub(super) struct Stretch<'a> {
    pub patch: &'a str,
    pub point: &'a str,
    pub t: f64,
    pub semi_axes: [f64; 2],
    pub circular_radius: f64,
    pub aspect: f64,
    pub major_shortfall: f64,
}

impl<'a> Stretch<'a> {
    /// Singular values of J restricted to the source tangent plane. Their
    /// product equals the cofactor area, even when transverse strain is extreme.
    pub fn observe(source: &Point<'a>, sample: &Sample<'a>, t: f64) -> Result<Self, String> {
        let [minor, major] = source.tangent_axes(sample.jac, sample.point.radius)?;
        let aspect = major / minor;
        Ok(Self {
            patch: source.patch,
            point: source.id,
            t,
            semi_axes: [minor, major],
            circular_radius: sample.point.radius,
            aspect: aspect.max(1.),
            major_shortfall: (major - sample.point.radius).max(0.),
        })
    }
}
