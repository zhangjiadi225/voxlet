//! One registered, complete orthographic section. The two cardinal views fix
//! both axes and their center. Oblique observations can constrain roundness,
//! but cannot reveal concavities, hidden parts or correspondence between rings.
mod estimate;
#[cfg(test)]
mod tests;

use super::loft;
use estimate::{Axes, Projection};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: String,
    pub station: f64,
    /// The 0° profile span and its depth_range, in a common calibrated unit.
    /// Depth is positive towards the viewer. The +90° span is [-front, -back].
    pub x_range: [f64; 2],
    pub depth_range: [f64; 2],
    pub exponent_range: [f64; 2],
    /// Maximum absolute error of either endpoint, not a width tolerance.
    pub endpoint_tolerance: f64,
    #[serde(default)]
    pub fit: Vec<View>,
    #[serde(default)]
    pub holdout: Vec<View>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub yaw_deg: f64,
    pub range: [f64; 2],
}

#[derive(Debug, Serialize)]
pub struct Output {
    /// Describes the fit only. Held-out evidence never changes the candidate.
    pub status: &'static str,
    pub center_x_depth: [f64; 2],
    pub semi_axes: [f64; 2],
    /// A bounded minimax estimate, even on conflict, for diagnosis.
    pub exponent: Option<f64>,
    pub compatible_exponents: Option<[f64; 2]>,
    pub fit: Report,
    pub holdout: Report,
    /// All withheld analytic spans must pass at fit and exported control
    /// precision. No holdout or no exportable
    /// candidate leaves this undecided, regardless of diagnostic residuals.
    pub holdout_within_tolerance: Option<bool>,
    /// Canonical frame: stations in ascending Z, U = +X, V = +Y = -front.
    pub loft_station: Option<loft::Station>,
    /// Error after converting the controls to f32. Sampling the ring and
    /// projecting the resulting mesh is a separate check at the chosen density.
    pub loft_control_max_error: Option<f64>,
    /// Holdout errors never affect which controls are chosen or exported.
    pub loft_control_holdout_max_error: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub views: Vec<Check>,
    pub baseline_max_endpoint_error: Option<f64>,
    pub fitted_max_endpoint_error: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub yaw_deg: f64,
    pub observed: [f64; 2],
    pub width_range: [f64; 2],
    pub baseline: Residual,
    pub fitted: Option<Residual>,
}

#[derive(Debug, Serialize)]
pub struct Residual {
    pub range: [f64; 2],
    /// All errors are signed prediction minus observation.
    pub endpoint_error: [f64; 2],
    pub center_error: f64,
    pub width_error: f64,
    pub within_tolerance: bool,
}

impl Residual {
    fn worst(&self) -> f64 {
        self.center_error.abs() + 0.5 * self.width_error.abs()
    }
}

fn report(views: &[Projection], request: &Request, exponent: Option<f64>) -> Report {
    let tol = request.endpoint_tolerance;
    let views: Vec<_> = views
        .iter()
        .map(|v| Check {
            yaw_deg: v.input.yaw_deg,
            observed: v.input.range,
            width_range: request.exponent_range.map(|p| 2. * v.support(p)),
            baseline: v.compare(2., tol),
            fitted: exponent.map(|p| v.compare(p, tol)),
        })
        .collect();
    Report {
        baseline_max_endpoint_error: views.iter().map(|v| v.baseline.worst()).reduce(f64::max),
        fitted_max_endpoint_error: views
            .iter()
            .filter_map(|v| v.fitted.as_ref().map(Residual::worst))
            .reduce(f64::max),
        views,
    }
}

fn validate(input: &Request) -> Result<(), String> {
    if input.id.trim().is_empty()
        || matches!(input.id.as_str(), "." | "..")
        || input.id.contains(['/', '\\', ':', '\0'])
        || !input.station.is_finite()
    {
        return Err("section_fit needs a valid loft station id and a finite station".into());
    }
    let [low, high] = input.exponent_range;
    if !(low >= 1. && low < high && high <= f64::from(f32::MAX)) {
        return Err("section_fit needs an increasing exponent_range within 1..=f32::MAX".into());
    }
    if !input.endpoint_tolerance.is_finite() || input.endpoint_tolerance < 0. {
        return Err("section_fit needs a finite nonnegative endpoint_tolerance".into());
    }
    // Match profile's per-request angle budget. The search requires a bounded
    // number of scans of these observations and returns one record per view.
    if input.fit.len().saturating_add(input.holdout.len()) > 4096 {
        return Err("section_fit accepts at most 4096 additional views".into());
    }
    let mut angles = Vec::new();
    for view in input.fit.iter().chain(&input.holdout) {
        if !view.yaw_deg.is_finite() || view.yaw_deg % 90. == 0. {
            return Err("section_fit needs finite oblique angles; supply the axes via x_range and depth_range".into());
        }
        angles.push(view.yaw_deg.rem_euclid(180.));
    }
    // Opposite cameras observe the same support with the endpoint signs swapped.
    angles.sort_unstable_by(f64::total_cmp);
    if let Some(&first) = angles.first() {
        angles.push(first + 180.);
    }
    if angles
        .windows(2)
        .any(|p| p[1] - p[0] <= 360. * f64::EPSILON)
    {
        return Err(
            "section_fit requires distinct directions modulo 180° across fit and holdout".into(),
        );
    }
    Ok(())
}

pub fn solve(input: &Request) -> Result<Output, String> {
    validate(input)?;
    let axes = Axes::new(input.x_range, input.depth_range)?;
    let fit = axes.project(&input.fit)?;
    let estimate = estimate::solve(&fit, input.exponent_range, input.endpoint_tolerance);
    let mut status = estimate.status;
    let mut loft_station = None;
    let mut loft_control_max_error = None;
    if let ("fitted", Some(p)) = (status, estimate.exponent) {
        if let Some((station, error)) = axes.station(input, p)? {
            loft_control_max_error = Some(error);
            if error <= input.endpoint_tolerance {
                loft_station = Some(station);
            }
        }
        if loft_station.is_none() {
            status = "station_precision_limited";
        }
    }
    let holdout = report(&axes.project(&input.holdout)?, input, estimate.exponent);
    let loft_control_holdout_max_error = match &loft_station {
        Some(station) => estimate::control_error(station, &input.holdout)?,
        None => None,
    };
    let holdout_within_tolerance = holdout
        .fitted_max_endpoint_error
        .zip(loft_control_holdout_max_error)
        .map(|(fit, control)| fit.max(control) <= input.endpoint_tolerance);
    Ok(Output {
        status,
        center_x_depth: axes.center,
        semi_axes: axes.semi,
        exponent: estimate.exponent,
        compatible_exponents: estimate.compatible,
        fit: report(&fit, input, estimate.exponent),
        holdout,
        holdout_within_tolerance,
        loft_station,
        loft_control_max_error,
        loft_control_holdout_max_error,
    })
}

pub fn example() -> Request {
    Request {
        id: "band".into(),
        station: 0.,
        x_range: [-1., 3.],
        depth_range: [-0.5, 1.5],
        exponent_range: [1., 6.],
        endpoint_tolerance: 0.001,
        fit: vec![View {
            yaw_deg: 45.,
            range: [-1.46354, 2.17065],
        }],
        holdout: vec![View {
            yaw_deg: 30.,
            range: [-1.35838, 2.59043],
        }],
    }
}
