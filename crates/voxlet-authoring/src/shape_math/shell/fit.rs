//! Fit xᵀQx + 2bᵀx = 1 in centered, isotropically scaled coordinates.
//! Streaming QR avoids squaring the condition number of the nine-column design.
use super::{residuals, Ellipsoid};
use crate::shape_math::{linalg::diagonalize, source::Point};
use glam::{DMat3, DQuat, DVec3};
use serde_json::{json, Value};

const N: usize = 9;
struct Triangular([[f64; N + 1]; N]);

impl Triangular {
    fn add(&mut self, p: DVec3) {
        let (x, y, z) = (p.x, p.y, p.z);
        let mut row = [
            x * x,
            y * y,
            z * z,
            2. * x * y,
            2. * x * z,
            2. * y * z,
            2. * x,
            2. * y,
            2. * z,
            1.,
        ];
        for (i, r) in self.0.iter_mut().enumerate() {
            if row[i] == 0. {
                continue;
            }
            let length = r[i].hypot(row[i]);
            let (c, s) = (r[i] / length, row[i] / length);
            for (a, b) in r[i..].iter_mut().zip(&mut row[i..]) {
                (*a, *b) = (c * *a + s * *b, c * *b - s * *a);
            }
        }
    }
    fn back_substitute(&self, mut rhs: [f64; N]) -> Option<[f64; N]> {
        for (i, r) in self.0.iter().enumerate().rev() {
            if r[i] == 0. {
                return None;
            }
            let tail = r[i + 1..N]
                .iter()
                .zip(&rhs[i + 1..])
                .map(|(a, b)| a * b)
                .sum::<f64>();
            rhs[i] = (rhs[i] - tail) / r[i];
            if !rhs[i].is_finite() {
                return None;
            }
        }
        Some(rhs)
    }

    fn condition(&self) -> Option<f64> {
        // Use ||R||∞ ||R^-1||∞. Form only row sums of the inverse.
        let norm = self
            .0
            .iter()
            .map(|r| r[..N].iter().map(|v| v.abs()).sum::<f64>())
            .fold(0., f64::max);
        let mut rows = [0.; N];
        for k in 0..N {
            let mut column = [0.; N];
            column[k] = 1.;
            let x = self.back_substitute(column)?;
            for (sum, v) in rows.iter_mut().zip(x) {
                *sum += v.abs();
            }
        }
        let bound = norm * rows.into_iter().fold(0., f64::max);
        bound.is_finite().then_some(bound)
    }
}

fn estimate_inner(points: &[Point<'_>], mean: DVec3, scale: f64) -> Result<Value, &'static str> {
    if points.len() < N || !scale.is_finite() || scale <= 0. {
        return Err("need at least nine spatially independent points");
    }
    let mut r = Triangular([[0.; N + 1]; N]);
    for p in points {
        r.add((p.p - mean) / scale);
    }
    let condition = r.condition().ok_or("rank deficient quadric")?;
    if condition > 1e8 {
        return Err("ill-conditioned quadric; add independent views");
    }
    let a = r
        .back_substitute(std::array::from_fn(|i| r.0[i][N]))
        .ok_or("singular quadric")?;
    let q = DMat3::from_cols(
        DVec3::new(a[0], a[3], a[4]),
        DVec3::new(a[3], a[1], a[5]),
        DVec3::new(a[4], a[5], a[2]),
    );
    let b = DVec3::new(a[6], a[7], a[8]);
    let (e, basis) = diagonalize(q, 3);
    if !e.is_finite() || e.min_element() <= 0. || e.min_element() <= e.max_element() * 1e-10 {
        return Err("quadric is not a stable bounded ellipsoid");
    }
    let offset = -(basis * ((basis.transpose() * b) / e));
    let level = 1. - offset.dot(b);
    let center = mean + scale * offset;
    let mut order = [0, 1, 2];
    order.sort_by(|&i, &j| e[i].total_cmp(&e[j]));
    let radii = order.map(|i| scale * (level / e[i]).sqrt());
    let x = basis.col(order[0]);
    let y = basis.col(order[1]);
    let axes = DMat3::from_cols(x, y, x.cross(y));
    let shell = Ellipsoid {
        center: center.to_array(),
        radii,
        rotation_xyzw: DQuat::from_mat3(&axes).normalize().to_array(),
    };
    let model = shell
        .prepare()
        .map_err(|_| "fitted ellipsoid is outside the representable range")?;
    let report = json!({"status":"algebraic_fit","shell":shell,"qr_condition_inf":condition,
        "relative_axis_gaps":[(radii[0]-radii[1])/radii[0],(radii[1]-radii[2])/radii[1]]});
    residuals::report(points.iter(), report, |sample| model.residual(sample))
}

pub(in crate::shape_math) fn estimate(points: &[Point<'_>], mean: DVec3, cov: DMat3) -> Value {
    let scale = (cov.x_axis.x + cov.y_axis.y + cov.z_axis.z).sqrt();
    estimate_inner(points, mean, scale)
        .unwrap_or_else(|reason| json!({"status":"underdetermined","reason":reason}))
}
