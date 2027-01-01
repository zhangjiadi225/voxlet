//! A position-only algebraic initializer, with opt-in robust geometric refinement.
//! Oriented samples supply a second, independent initializer for shallow caps.
use super::{
    residuals::{self, Residual},
    Ellipsoid,
};
use crate::shape_math::{
    linalg::{outer, solve_positive},
    source::Point,
};
use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refinement {
    /// Relative weight on p - center - radius * outward_normal.
    #[serde(default)]
    pub normal_weight: f64,
    /// Huber transition in part-local distance units.
    #[serde(default)]
    pub huber: Option<f64>,
}

#[derive(Clone, Copy)]
struct Sphere {
    c: DVec3,
    r: f64,
}

impl Sphere {
    fn valid(self) -> bool {
        self.c.is_finite() && self.r > 0. && self.r.is_finite()
    }
    fn describe(self, points: &[Point<'_>], status: &str) -> Value {
        let shell = Ellipsoid {
            center: self.c.to_array(),
            radii: [self.r; 3],
            rotation_xyzw: super::identity(),
        };
        let report = json!({"status":status,"center":self.c,"radius":self.r,
            "shell":shell.prepare().is_ok().then_some(shell)});
        let mut oriented = 0.;
        let stats = residuals::report(points.iter(), report, |p| {
            let v = p.p - self.c;
            oriented += (v - self.r * p.n).length_squared();
            Ok(Residual {
                signed: v.length() - self.r,
                orientation: v.try_normalize().map(|u| (u, u)),
            })
        });
        match stats {
            Ok(mut report) if self.valid() && oriented.is_finite() => {
                report["oriented_rms"] = json!((oriented / points.len() as f64).sqrt());
                report
            }
            _ => json!({"status":"underdetermined","reason":"ill-conditioned sphere"}),
        }
    }
}

fn algebraic(points: &[Point<'_>], mean: DVec3, cov: DMat3) -> (Option<Sphere>, f64) {
    let trace = cov.x_axis.x + cov.y_axis.y + cov.z_axis.z;
    if points.len() < 4 || trace <= 0. {
        return (None, 0.);
    }
    // Centering eliminates the constant term in ||p-c||² = r².
    let b = points
        .iter()
        .map(|p| {
            let v = p.p - mean;
            v * (v.length_squared() - trace)
        })
        .sum::<DVec3>()
        / (2. * points.len() as f64);
    let (offset, relative) = solve_positive(cov, b);
    (
        offset
            .map(|v| Sphere {
                c: mean + v,
                r: (v.length_squared() + trace).sqrt(),
            })
            .filter(|s| s.valid()),
        relative,
    )
}

fn oriented(points: &[Point<'_>], mean: DVec3) -> Option<Sphere> {
    let avg = points.iter().map(|p| p.n).sum::<DVec3>() / points.len() as f64;
    let mut num = 0.;
    let mut den = 0.;
    for p in points {
        let dn = p.n - avg;
        num += dn.dot(p.p - mean);
        den += dn.length_squared();
    }
    if den <= 1e-10 * points.len() as f64 {
        return None;
    }
    let r = num / den;
    let s = Sphere {
        c: mean - r * avg,
        r,
    };
    s.valid().then_some(s)
}

struct Fit {
    loss: f64,
    reduced: DMat3,
    cross: DVec3,
    h: f64,
    rhs: DVec3,
    scalar: f64,
    downweighted: usize,
}

impl Refinement {
    fn accumulate(&self, points: &[Point<'_>], s: Sphere) -> Option<Fit> {
        if !s.valid() {
            return None;
        }
        let w = self.normal_weight;
        let mut f = Fit {
            loss: 0.,
            reduced: DMat3::ZERO,
            cross: DVec3::ZERO,
            h: 0.,
            rhs: DVec3::ZERO,
            scalar: 0.,
            downweighted: 0,
        };
        for pt in points {
            let d = pt.p - s.c;
            let u = d.try_normalize()?;
            let e = d.length() - s.r;
            let f_n = d - s.r * pt.n;
            let sq = e * e + w * f_n.length_squared();
            let weight = if let Some(k) = self.huber.filter(|k| sq.sqrt() > *k) {
                let norm = sq.sqrt();
                f.loss += k * (2. * norm - k);
                f.downweighted += 1;
                k / norm
            } else {
                f.loss += sq;
                1.
            };
            f.reduced += (outer(u, u) + DMat3::IDENTITY * w) * weight;
            f.cross += (u + w * pt.n) * weight;
            f.h += weight * (1. + w);
            f.rhs += (u * e + w * f_n) * weight;
            f.scalar += weight * (e + w * f_n.dot(pt.n));
        }
        if !f.loss.is_finite() || f.h <= 0. {
            return None;
        }
        // Eliminate radius, then solve the three center coordinates.
        f.reduced -= outer(f.cross, f.cross) / f.h;
        f.rhs -= f.cross * (f.scalar / f.h);
        Some(f)
    }

    fn refine(&self, points: &[Point<'_>], mean: DVec3, initial: Option<Sphere>) -> Value {
        let failure = |reason: &str| json!({"status":"underdetermined","reason":reason});
        if points.len() < 4 {
            return failure("need at least four samples");
        }
        let by_normal = if self.normal_weight > 0. {
            oriented(points, mean)
        } else {
            None
        };
        let Some((mut s, mut fit, source)) =
            [(initial, "algebraic"), (by_normal, "outward_normals")]
                .into_iter()
                .filter_map(|(candidate, source)| {
                    let s = candidate?;
                    self.accumulate(points, s).map(|f| (s, f, source))
                })
                .min_by(|(_, a, _), (_, b, _)| a.loss.total_cmp(&b.loss))
        else {
            if initial.is_some() || by_normal.is_some() {
                return failure("undefined initial radial derivative or loss; inspect samples at the fitted center");
            }
            return failure(
                "no identifiable positive sphere; inspect normals and angular coverage",
            );
        };
        let initial_loss = fit.loss;
        let mut status = "iteration_limit";
        let mut iterations = 0;
        let mut relative = 0.;
        for i in 0..=24 {
            let (delta, strength) = solve_positive(fit.reduced, fit.rhs);
            relative = strength;
            let Some(dc) = delta else {
                return failure("ill-conditioned geometric fit");
            };
            let dr = (fit.scalar - fit.cross.dot(dc)) / fit.h;
            if dc.length().max(dr.abs()) <= 1e-10 * s.r {
                status = "geometric_fit";
                break;
            }
            if i == 24 {
                break;
            }
            let next = (0..10).find_map(|exponent| {
                let step = 0.5_f64.powi(exponent);
                let candidate = Sphere {
                    c: s.c + dc * step,
                    r: s.r + dr * step,
                };
                let trial = self.accumulate(points, candidate)?;
                (trial.loss < fit.loss).then_some((candidate, trial))
            });
            let Some((candidate, trial)) = next else {
                status = "stalled";
                break;
            };
            s = candidate;
            fit = trial;
            iterations += 1;
        }
        let mut result = s.describe(points, status);
        if status != "geometric_fit" {
            result["shell"] = Value::Null;
        }
        result["iterations"] = json!(iterations);
        result["initialization"] = json!(source);
        result["initial_loss"] = json!(initial_loss);
        result["final_loss"] = json!(fit.loss);
        result["weak_relative_eigenvalue"] = json!(relative);
        result["downweighted"] = json!(fit.downweighted);
        result
    }
}

pub(in crate::shape_math) fn fit(
    points: &[Point<'_>],
    mean: DVec3,
    cov: DMat3,
    refinement: Option<&Refinement>,
) -> Result<Value, String> {
    let trace = cov.x_axis.x + cov.y_axis.y + cov.z_axis.z;
    let (estimate, relative) = algebraic(points, mean, cov);
    let mut report = match estimate {
        Some(s) => s.describe(points, "algebraic_fit"),
        None => json!({"status":"underdetermined","reason":"need noncoplanar coverage"}),
    };
    if trace > 0. {
        report["normalized_determinant"] = json!((cov / trace).determinant());
    }
    report["weak_relative_eigenvalue"] = json!(relative);
    if let Some(options) = refinement {
        if !(0.0..=1.).contains(&options.normal_weight)
            || options.huber.is_some_and(|k| !k.is_finite() || k <= 0.)
        {
            return Err(
                "sphere_refine normal_weight must be in 0..1 and huber must be a positive distance"
                    .into(),
            );
        }
        report["refined"] = options.refine(points, mean, estimate);
    }
    Ok(report)
}
