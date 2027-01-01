//! Compare the fitted envelope with the original points, including any samples
//! downweighted by the solver. Disc area is a diagnostic, not a fitting weight.
use super::Shell;
use crate::shape_math::{
    linalg::{diagonalize, outer},
    source::Point,
};
use glam::{DMat3, DVec3};
use serde::Serialize;
use serde_json::{json, Value};

pub(super) struct Residual {
    /// Positive outside, negative inside. Measured along the center ray.
    pub signed: f64,
    /// Unit-sphere direction and expected part-space normal. Undefined at the center.
    pub orientation: Option<(DVec3, DVec3)>,
}

#[derive(Clone, Copy, Serialize)]
struct Witness<'a> {
    patch: &'a str,
    id: &'a str,
    signed_error: f64,
}

impl Shell {
    pub(super) fn residual(&self, sample: &Point<'_>) -> Result<Residual, &'static str> {
        let v = sample.p - self.center;
        let ray = v
            .try_normalize()
            .ok_or("undefined ray at the reference center")?;
        // Normalize the ray before applying either inverse. The normal and
        // angular coverage are independent of the distance to the sample.
        let u = self.inverse * ray;
        let radius = u.length().recip();
        let normal = (self.inverse.transpose() * u).normalize();
        Ok(Residual {
            signed: v.length() - radius,
            orientation: Some((u * radius, normal)),
        })
    }

    /// Use all selected points once, irrespective of overlapping or empty bands.
    pub(in crate::shape_math) fn compare(&self, points: &[Point<'_>]) -> Value {
        let centers = points.iter().filter(|p| p.p == self.center).count();
        let samples = points.iter().filter(|p| p.p != self.center);
        let mut result = match report(samples, json!({}), |p| self.residual(p)) {
            Ok(mut stats) => {
                stats["status"] = json!(if centers == 0 { "measured" } else { "partial" });
                stats
            }
            Err(reason) => json!({"status":"underdetermined","reason":reason}),
        };
        if centers == points.len() {
            result["radial_samples"] = json!(0);
            result["direction_samples"] = json!(0);
        }
        result["center_samples"] = json!(centers);
        result
    }
}

pub(super) fn report<'p, 'src: 'p>(
    points: impl Iterator<Item = &'p Point<'src>>,
    mut result: Value,
    mut measure: impl FnMut(&Point<'_>) -> Result<Residual, &'static str>,
) -> Result<Value, &'static str> {
    let mut sum = 0.;
    let mut area = 0.;
    let mut weighted = 0.;
    let mut lowest: Option<Witness<'_>> = None;
    let mut highest: Option<Witness<'_>> = None;
    let mut count = 0usize;
    let mut direction = DVec3::ZERO;
    let mut moment = DMat3::ZERO;
    let mut cosine = 0.;
    let mut reversed = 0;
    let mut oriented = 0usize;
    for p in points {
        let Residual {
            signed,
            orientation,
        } = measure(p)?;
        let weight = p.radius * p.radius;
        sum += signed * signed;
        area += weight;
        weighted += weight * signed * signed;
        count += 1;
        let witness = Witness {
            patch: p.patch,
            id: p.id,
            signed_error: signed,
        };
        if lowest.is_none_or(|w| signed < w.signed_error) {
            lowest = Some(witness);
        }
        if highest.is_none_or(|w| signed > w.signed_error) {
            highest = Some(witness);
        }
        if let Some((u, normal)) = orientation {
            direction += u;
            moment += outer(u, u);
            let dot = p.n.dot(normal);
            cosine += dot;
            if dot < 0. {
                reversed += 1;
            }
            oriented += 1;
        }
    }
    let (lo, hi) = lowest
        .zip(highest)
        .ok_or("no samples away from the reference center")?;
    let worst = if lo.signed_error.abs() >= hi.signed_error.abs() {
        lo
    } else {
        hi
    };
    if !sum.is_finite()
        || !(weighted / area).is_finite()
        || !cosine.is_finite()
        || !moment.is_finite()
        || oriented == 0
    {
        return Err("undefined reference statistics");
    }
    // Balanced antipodal caps have near-zero mean direction, just like a full sphere.
    // Their second moment still exposes the missing transverse directions.
    let n = oriented as f64;
    let mut spectrum = diagonalize(moment / n, 3).0.to_array();
    spectrum.sort_by(f64::total_cmp);
    result["radial_samples"] = json!(count);
    result["radial_rms"] = json!((sum / count as f64).sqrt());
    result["area_weighted_radial_rms"] = json!((weighted / area).sqrt());
    result["max_radial_error"] = json!(worst.signed_error.abs());
    result["worst_radial"] = json!(worst);
    result["radial_limits"] = json!([lo, hi]);
    result["direction_samples"] = json!(oriented);
    result["direction_concentration"] = json!((direction.length() / n).min(1.));
    result["direction_moment_eigenvalues"] = json!(spectrum.map(|v| v.clamp(0., 1.)));
    result["mean_normal_dot"] = json!((cosine / n).clamp(-1., 1.));
    result["opposing_normals"] = json!(reversed);
    Ok(result)
}
