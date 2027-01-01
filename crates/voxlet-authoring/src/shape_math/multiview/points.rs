use super::{
    fit::{Conditioning, System},
    next_yaw, Landmark, Projection,
};
use glam::{DVec2, DVec3};
use serde::Serialize;

pub(super) struct Sample<'a> {
    pub view: &'a str,
    pub projection: &'a Projection,
    pub mark: &'a Landmark,
}

#[derive(Debug, Serialize)]
pub struct PointEstimate {
    pub status: &'static str,
    pub position: Option<[f64; 3]>,
    pub conditioning: Conditioning,
    pub residuals: Vec<Residual>,
    pub unobserved_views: Vec<String>,
    pub next_yaw_deg: Option<f64>,
    /// Line of weakest constraint in world coordinates, if unique up to sign.
    pub weak_axis: Option<[f64; 3]>,
    pub suggested_view: Option<ViewPose>,
    pub iterations: usize,
}

#[derive(Debug, Serialize)]
pub struct ViewPose {
    pub yaw_deg: f64,
    pub pitch_deg: f64,
}

// An orthographic view along d adds w(I - d dᵀ) to the normal system.
// Looking along the strongest eigenvector gives both weaker axes the full
// information increment. If the two strongest axes tie, any direction
// perpendicular to the weak axis suffices, so prefer a horizontal camera.
fn suggest(strongest: Option<DVec3>, weakest: Option<DVec3>, fallback_yaw: f64) -> ViewPose {
    let horizontal = |yaw_deg: f64| ViewPose {
        yaw_deg: yaw_deg.rem_euclid(180.),
        pitch_deg: 0.,
    };
    let Some(mut d) = strongest else {
        let yaw = weakest
            .filter(|w| w.truncate().length() > f64::from(f32::EPSILON))
            .map_or(fallback_yaw, |w| w.y.atan2(w.x).to_degrees());
        return horizontal(yaw);
    };
    // Opposite directions are equivalent for geometry. Prefer looking down.
    if d.z > 0. {
        d = -d;
    }
    let xy = d.truncate().length();
    let yaw = (-d.x).atan2(d.y).to_degrees();
    if d.z.abs() <= f64::from(f32::EPSILON) {
        return horizontal(yaw);
    }
    ViewPose {
        yaw_deg: if xy <= f64::from(f32::EPSILON) {
            fallback_yaw
        } else {
            yaw.rem_euclid(360.)
        },
        pitch_deg: (-d.z).atan2(xy).to_degrees(),
    }
}

#[derive(Debug, Serialize)]
pub struct Residual {
    pub view: String,
    pub projected_px: [f64; 2],
    pub delta_px: [f64; 2],
    pub error_px: f64,
    pub weight_multiplier: f64,
}

const HUBER_SIGMA: f64 = 2.5;

impl Sample<'_> {
    fn multiplier(&self, delta: DVec2) -> f64 {
        let r = delta.length() / self.mark.sigma_px;
        HUBER_SIGMA / r.max(HUBER_SIGMA)
    }

    fn pixel_weight(&self, px: DVec2, previous: Option<DVec3>) -> f64 {
        let robust = previous.map_or(1., |p| self.multiplier(self.projection.project(p) - px));
        robust / self.mark.sigma_px.powi(2)
    }

    fn residual(
        &self,
        px: DVec2,
        point: DVec3,
        depth: Option<(DVec3, f64)>,
    ) -> Result<Residual, String> {
        let mut projected = self.projection.project(point);
        if let Some((axis, t)) = depth {
            // Project before scaling: the missing depth can be arbitrarily large.
            projected += self.projection.project_vector(axis) * t;
        }
        let delta = projected - px;
        if !delta.is_finite() || !projected.is_finite() {
            return Err(format!("{}: non-finite reprojection", self.view));
        }
        Ok(Residual {
            view: self.view.to_owned(),
            projected_px: projected.to_array(),
            delta_px: delta.to_array(),
            error_px: delta.length(),
            weight_multiplier: self.multiplier(delta),
        })
    }
}

// Minimize the joint reprojection error on P₀ + t·axis. Independent depths
// per image would let a third, nearly parallel camera erase a contradiction
// between two identical views. The nuisance parameter never becomes a 3D fix.
fn shared_depth(
    visible: &[(&Sample<'_>, DVec2)],
    point: DVec3,
    axis: DVec3,
    previous: Option<DVec3>,
) -> Option<(DVec3, f64)> {
    if visible
        .windows(2)
        .all(|pair| pair[0].0.projection.same_view_axis(pair[1].0.projection))
    {
        return None;
    }
    let (mut numerator, mut denominator) = (0., 0.);
    let mut observable = false;
    for &(s, px) in visible {
        let direction = s.projection.project_vector(axis);
        observable |= direction.length() > 64. * f64::EPSILON * s.projection.scale;
        let weight = s.pixel_weight(px, previous);
        numerator += weight * direction.dot(px - s.projection.project(point));
        denominator += weight * direction.length_squared();
    }
    if observable && denominator > 0. {
        Some((axis, numerator / denominator))
    } else {
        None
    }
}

pub(super) fn estimate(samples: &[Sample<'_>]) -> Result<PointEstimate, String> {
    let visible = samples
        .iter()
        .filter_map(|s| s.mark.px.map(|px| (s, DVec2::from_array(px))))
        .collect::<Vec<_>>();
    let mut previous = None;
    let mut iterations = 0;
    let mut converged = false;
    let solution = loop {
        let mut system = System::default();
        for &(s, px) in &visible {
            let p = s.projection;
            let observation = p.origin + px / p.scale;
            // One joint weight for u and v so a bad correspondence is not
            // trusted along its accidentally well-aligned axis.
            let weight = s.pixel_weight(px, previous) * p.scale.powi(2);
            system.add(p.right, observation.x, weight);
            system.add(p.down, observation.y, weight);
        }
        iterations += usize::from(!visible.is_empty());
        let next = system.solve(3);
        let Some(point) = next.value else {
            break next;
        };
        if previous.is_some_and(|last| point.distance(last) <= 1e-10 * (1. + point.length())) {
            converged = true;
            break next;
        }
        if iterations == 32 {
            break next;
        }
        previous = Some(point);
    };
    let mut residuals = Vec::with_capacity(visible.len());
    let fit = solution.value.map(|point| (point, None)).or_else(|| {
        let (point, axis) = solution.line?;
        Some((point, shared_depth(&visible, point, axis, previous)))
    });
    if let Some((point, depth)) = fit {
        for &(s, px) in &visible {
            residuals.push(s.residual(px, point, depth)?);
        }
    }
    let suspect = residuals.iter().any(|r| r.weight_multiplier < 1.);
    let status = if visible.is_empty() {
        "unobserved"
    } else if solution.value.is_none() && suspect {
        "conflict"
    } else if solution.value.is_none() {
        "underconstrained"
    } else if !converged {
        "iteration_limit"
    } else if suspect {
        "downweighted"
    } else {
        "estimated"
    };
    let next_yaw_deg = next_yaw(visible.iter().map(|(s, _)| s.projection.yaw));
    let suggested_view =
        next_yaw_deg.map(|yaw| suggest(solution.strong_axis, solution.weak_axis, yaw));
    Ok(PointEstimate {
        status,
        position: solution.value.map(|p| p.to_array()),
        conditioning: solution.info,
        residuals,
        unobserved_views: samples
            .iter()
            .filter(|s| s.mark.px.is_none())
            .map(|s| s.view.to_owned())
            .collect(),
        next_yaw_deg,
        weak_axis: solution.weak_axis.map(|axis| axis.to_array()),
        suggested_view,
        iterations,
    })
}
