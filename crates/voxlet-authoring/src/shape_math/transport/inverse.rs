//! A new additive position offset sees fixed packed influences, not the
//! spatial derivative used to orient an extended splat.
use super::Sample;
use crate::shape_math::{linalg::diagonalize, Control};
use glam::{DMat3, DVec3, Vec3};
use serde::{Deserialize, Serialize};

/// The default limits excess amplification after removing global scene scale.
/// Approximation requires explicit permission via a residual bound.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectionLimits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_relative_gain: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_local_delta: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_residual_world: Option<f64>,
}

impl CorrectionLimits {
    pub(super) fn validate(&self) -> Result<(), String> {
        if [self.max_relative_gain, self.max_local_delta]
            .into_iter()
            .flatten()
            .any(|x| !x.is_finite() || x <= 0.)
            || self
                .max_residual_world
                .is_some_and(|x| !x.is_finite() || x < 0.)
        {
            return Err("correction gains and distances must be positive and finite; a residual limit may be zero".into());
        }
        Ok(())
    }
}

// Solve min ||Ax-d||² subject to ||x|| <= radius. For a positive multiplier
// the norm of (AᵀA + λI)⁻¹ Aᵀd decreases monotonically. Bisection on the
// feasible side avoids treating axial and compressed directions alike.
fn bounded(eigenvalues: DVec3, basis: DMat3, rhs: DVec3, radius: f64) -> Option<DVec3> {
    let coeff = basis.transpose() * rhs;
    let mut hi = coeff.length() / radius;
    if !hi.is_finite() || hi <= 0. {
        return None;
    }
    let mut lo = 0.;
    let solve = |lambda| basis * (coeff / (eigenvalues + DVec3::splat(lambda)));
    for _ in 0..80 {
        let mid = (hi + lo) * 0.5;
        if solve(mid).length() > radius {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(solve(hi))
}

#[derive(Debug, Serialize)]
pub struct Correction {
    pub status: &'static str,
    pub goal_world: [f64; 3],
    pub world_delta: [f64; 3],
    pub condition_number: Option<f64>,
    pub requested_gain: Option<f64>,
    pub requested_relative_gain: Option<f64>,
    pub local_limit: Option<f64>,
    pub local_delta: Option<[f64; 3]>,
    pub predicted_world: Option<[f64; 3]>,
    pub residual_world: Option<f64>,
    pub control: Option<Control>,
}

impl Correction {
    pub(super) fn solve(
        rest: DVec3,
        target: &Sample,
        goal_world: [f64; 3],
        limits: &CorrectionLimits,
    ) -> Self {
        let m = target.transform;
        let linear = DMat3::from_cols(
            m.x_axis.truncate().as_dvec3(),
            m.y_axis.truncate().as_dvec3(),
            m.z_axis.truncate().as_dvec3(),
        );
        let goal = DVec3::from(goal_world);
        let delta = goal - DVec3::from(target.world);
        let mut out = Self {
            status: "singular",
            goal_world,
            world_delta: delta.to_array(),
            condition_number: None,
            requested_gain: None,
            requested_relative_gain: None,
            local_limit: None,
            local_delta: None,
            predicted_world: None,
            residual_world: None,
            control: None,
        };
        // Assess conditioning and retain the Gram spectrum for bounded
        // approximations. Solve the unrestricted system directly in f64.
        let (eigenvalues, basis) = diagonalize(linear.transpose() * linear, 3);
        let low = eigenvalues.min_element();
        let high = eigenvalues.max_element();
        if !eigenvalues.is_finite() || low <= 0. || linear.determinant() == 0. {
            return out;
        }
        let relative = low / high;
        out.condition_number = Some(1. / relative.sqrt()).filter(|v| v.is_finite());
        if relative <= 1e-10 {
            out.status = "ill_conditioned";
            return out;
        }
        let mut adjustment = linear.inverse() * delta;
        let mut limited = false;
        if delta != DVec3::ZERO {
            let length = delta.length();
            let gain = adjustment.length() / length;
            let relative_gain = gain * high.sqrt();
            let gain_radius = limits.max_relative_gain.unwrap_or(4.) * length / high.sqrt();
            let radius = limits
                .max_local_delta
                .map_or(gain_radius, |r| r.min(gain_radius));
            if !gain.is_finite()
                || !relative_gain.is_finite()
                || !(radius.is_finite() && radius > 0.)
            {
                out.status = "out_of_range";
                return out;
            }
            out.requested_gain = Some(gain);
            out.requested_relative_gain = Some(relative_gain);
            out.local_limit = Some(radius);
            if adjustment.length() > radius {
                if limits.max_residual_world.is_none() {
                    out.status = if radius < gain_radius {
                        "local_limit_exceeded"
                    } else {
                        "gain_exceeded"
                    };
                    return out;
                }
                let Some(step) = bounded(eigenvalues, basis, linear.transpose() * delta, radius)
                else {
                    out.status = "out_of_range";
                    return out;
                };
                limited = true;
                adjustment = step;
            }
        }
        // Keep an exactly representable boundary solution. If conversion
        // alone overshoots a hard radius, find the largest feasible scale
        // along this direction only when approximation was requested.
        if let (Some(limit), Some(_)) = (out.local_limit, limits.max_residual_world) {
            let norm = |scale: f64| {
                ((rest + scale * adjustment) - rest)
                    .as_vec3()
                    .as_dvec3()
                    .length()
            };
            if norm(1.) > limit {
                let (mut lo, mut hi) = (0., 1.);
                for _ in 0..54 {
                    let mid = (lo + hi) * 0.5;
                    if norm(mid) <= limit {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                adjustment *= lo;
                limited = true;
            }
        }
        let to = rest + adjustment;
        let packed = (to - rest).as_vec3();
        if !to.as_vec3().is_finite() || !packed.length_squared().is_finite() {
            out.status = "out_of_range";
            return out;
        }
        if out
            .local_limit
            .is_some_and(|r| packed.as_dvec3().length() > r)
        {
            out.status = "local_limit_exceeded";
            return out;
        }
        out.local_delta = Some(adjustment.to_array());
        // Estimate the center with one full-weight offset applied last. The
        // compiler may order the eventual named target differently.
        let predicted = m
            .transform_point3(Vec3::from(target.deformed_local) + packed)
            .as_dvec3();
        if !predicted.is_finite() {
            out.status = "out_of_range";
            return out;
        }
        let residual = predicted.distance(goal);
        out.predicted_world = Some(predicted.to_array());
        out.residual_world = Some(residual);
        if delta != DVec3::ZERO && residual >= delta.length() {
            out.status = "precision_limited";
            return out;
        }
        if limits.max_residual_world.is_some_and(|r| residual > r) {
            out.status = "residual_exceeded";
            return out;
        }
        out.status = if delta == DVec3::ZERO {
            "at_goal"
        } else if limited {
            "bounded"
        } else {
            "solved"
        };
        out.control = Some(Control {
            from: rest.to_array(),
            to: to.to_array(),
        });
        out
    }
}
