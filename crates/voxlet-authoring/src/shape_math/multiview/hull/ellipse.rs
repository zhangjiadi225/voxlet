use super::{precision::Bounds, RowCoverage, Section, Station, Strip};
use crate::shape_math::loft::Profile;
use crate::shape_math::multiview::fit::{Conditioning, System};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EllipseMode {
    AxisAligned,
    Rotated,
}

#[derive(Debug, Serialize)]
pub struct Ellipse {
    pub mode: EllipseMode,
    pub status: &'static str,
    pub center_fit: Option<Conditioning>,
    pub shape_fit: Option<Conditioning>,
    pub center_xy: Option<[f64; 2]>,
    pub semi_axes: Option<[f64; 2]>,
    pub major_yaw_deg: Option<f64>,
    pub max_endpoint_error_px: Option<f64>,
    /// The smooth prior stays distinct from the measured outer contour.
    pub loft_station: Option<Station>,
}

fn quadratic(direction: DVec2, mode: EllipseMode) -> DVec3 {
    let DVec2 { x, y } = direction;
    let mixed = if mode == EllipseMode::Rotated {
        2. * x * y
    } else {
        0.
    };
    DVec3::new(x * x, y * y, mixed)
}

/// A bounded visual hull only proves that *some* shape fits all silhouettes.
/// Check the actual single-precision station before offering its smooth prior.
fn check_support(
    strips: &[Strip<'_>],
    center: DVec2,
    axes: [f32; 2],
    yaw_deg: f32,
) -> Result<(), &'static str> {
    let (s, c) = f64::from(yaw_deg).rem_euclid(180.).to_radians().sin_cos();
    let axis = DVec2::new(c, s);
    let [a, b] = axes.map(f64::from);
    let width = |dir: DVec2| (a * dir.dot(axis)).hypot(b * dir.perp_dot(axis));
    let extent = DVec2::new(width(DVec2::X), width(DVec2::Y));
    let bounds = Bounds::new(center - extent, center + extent);
    let mut safe = true;
    for strip in strips {
        let midpoint = strip.dir.dot(center);
        let half = width(strip.dir);
        let span = [midpoint - half, midpoint + half];
        if !strip.permits(span) {
            return Err("outside_support");
        }
        safe &= bounds
            .as_ref()
            .is_some_and(|b| strip.permits(b.span(strip.dir, span)));
    }
    if safe {
        Ok(())
    } else {
        Err("station_precision_limited")
    }
}

pub(super) fn fit(
    mode: EllipseMode,
    strips: &[Strip<'_>],
    section: &Section,
    bounded: bool,
    loft_row_valid: bool,
) -> Ellipse {
    let mut result = Ellipse {
        mode,
        status: "requires_complete_single_bands",
        center_fit: None,
        shape_fit: None,
        center_xy: None,
        semi_axes: None,
        major_yaw_deg: None,
        max_endpoint_error_px: None,
        loft_station: None,
    };
    let mut center = System::default();
    let mut shape = System::default();
    for s in strips {
        if s.row.coverage != RowCoverage::Full
            || !s.row.unknown_px.is_empty()
            || s.allowed.len() != 1
        {
            return result;
        }
        let [lo, hi] = s.allowed[0];
        let width = (hi - lo) * 0.5;
        // Unit pixel noise at independent endpoints. Width² has a different
        // scale and noise than a midpoint; preserve that distinction.
        let variance = 0.5 / s.camera.scale.powi(2);
        center.add(s.dir.extend(0.), (lo + hi) * 0.5, variance.recip());
        let square_var = 4. * width * width * variance + 2. * variance * variance;
        shape.add(quadratic(s.dir, mode), width * width, square_var.recip());
    }
    let c = center.solve(2);
    let q = shape.solve(if mode == EllipseMode::Rotated { 3 } else { 2 });
    result.center_fit = Some(c.info);
    result.shape_fit = Some(q.info);
    let (Some(center), Some(q)) = (c.value, q.value) else {
        result.status = "underconstrained";
        return result;
    };
    let midpoint = (q.x + q.y) * 0.5;
    let gap = ((q.x - q.y) * 0.5).hypot(q.z);
    if midpoint <= gap {
        result.status = "not_positive_definite";
        return result;
    }
    let mut worst = 0.0_f64;
    for s in strips {
        let projected = s.dir.dot(center.truncate());
        let width = quadratic(s.dir, mode).dot(q).max(0.).sqrt();
        let [lo, hi] = s.allowed[0];
        worst = worst.max(
            s.camera.scale
                * (projected - width - lo)
                    .abs()
                    .max((projected + width - hi).abs()),
        );
    }
    result.status = "approximation";
    result.center_xy = Some(center.truncate().to_array());
    let axes = [(midpoint + gap).sqrt(), (midpoint - gap).sqrt()];
    result.semi_axes = Some(axes);
    if gap > 1e-6 * midpoint {
        result.major_yaw_deg =
            Some((0.5 * (2. * q.z).atan2(q.x - q.y).to_degrees()).rem_euclid(180.));
    }
    result.max_endpoint_error_px = Some(worst);
    if bounded {
        // Keep the spine on Z and offsets in a fixed XY frame. Treating the
        // independent eigenvector of each fit as roll swaps columns at 45°
        // and rotates translated centers away from their interpolated path.
        let offset = center.truncate().as_vec2();
        let semi_axes = axes.map(|v| v as f32);
        if loft_row_valid
            && offset.is_finite()
            && semi_axes.iter().all(|v| *v > 0. && v.is_finite())
        {
            let (profile, radii, yaw) = match mode {
                EllipseMode::AxisAligned => {
                    let (u, v) = (q.x.sqrt() as f32, q.y.sqrt() as f32);
                    (
                        Profile::Superellipse {
                            radii: [u, v, u, v],
                            exponent: 2.,
                        },
                        [u, v],
                        0.,
                    )
                }
                EllipseMode::Rotated => {
                    let major_yaw_deg = result.major_yaw_deg.unwrap_or(0.) as f32;
                    (
                        Profile::Ellipse {
                            semi_axes,
                            major_yaw_deg,
                        },
                        semi_axes,
                        major_yaw_deg,
                    )
                }
            };
            if let Err(status) = check_support(strips, offset.as_dvec2(), radii, yaw) {
                result.status = status;
                return result;
            }
            result.loft_station = Some(Station {
                id: section.id.clone(),
                center: [0., 0., section.z as f32],
                profile,
                offset: offset.to_array(),
                twist_deg: 0.,
            });
        } else {
            result.status = "station_precision_limited";
        }
    }
    result
}
