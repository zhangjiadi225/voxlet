//! Compact, inspectable source geometry. These are sample statistics, not a rendered silhouette.
mod slices;
use super::{
    shell::{self, sphere, Ellipsoid},
    source::{sample_ids, unit, vec, Point, Target},
};
use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use voxlet_compiler::entity::Document;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub target: Target,
    #[serde(default)]
    pub anchors: Vec<String>,
    #[serde(default)]
    pub fit_sphere: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sphere_refine: Option<sphere::Refinement>,
    #[serde(default)]
    pub fit_ellipsoid: bool,
    #[serde(default)]
    pub sections: Option<Sections>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sections {
    pub origin: [f64; 3],
    pub axis: [f64; 3],
    pub front: [f64; 3],
    pub stations: Vec<f64>,
    pub half_width: f64,
    pub yaw_deg: Vec<f64>,
    #[serde(default)]
    pub disc_support: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<Ellipsoid>,
}

pub(super) use super::linalg::outer;

impl Sections {
    pub(super) fn measure(&self, points: &[Point<'_>]) -> Result<Value, String> {
        let origin = vec(self.origin)?;
        let axis = unit(self.axis)?;
        let lateral = axis.cross(unit(self.front)?);
        if lateral.length_squared() < 1e-12 {
            return Err("front and axis must be independent".into());
        }
        let right = lateral.normalize();
        let front = right.cross(axis);
        let work = self
            .stations
            .len()
            .saturating_mul(self.yaw_deg.len())
            .saturating_mul(points.len());
        // Bound the projection loop separately from the number of serialized witnesses.
        if self.stations.is_empty()
            || self.yaw_deg.is_empty()
            || self.stations.len().saturating_mul(self.yaw_deg.len()) > 4096
            || work > 64_000_000
        {
            return Err("use 1..4096 station/angle pairs and at most 64000000 point projections per request".into());
        }
        if !self.half_width.is_finite()
            || self.half_width <= 0.
            || self
                .stations
                .iter()
                .chain(&self.yaw_deg)
                .any(|v| !v.is_finite())
        {
            return Err("sections require finite stations, angles and positive half_width".into());
        }
        let axes = self
            .yaw_deg
            .iter()
            .map(|deg| {
                // Exact quarter turns keep touching discs connected. For
                // instance cos(π/2) times a large X should contribute zero.
                let (s, c) = match deg.rem_euclid(360.) {
                    0. => (0., 1.),
                    90. => (1., 0.),
                    180. => (0., -1.),
                    270. => (-1., 0.),
                    _ => deg.to_radians().sin_cos(),
                };
                (right * c - front * s, front * c + right * s)
            })
            .collect::<Vec<_>>();
        let reference = self
            .reference
            .as_ref()
            .map(Ellipsoid::prepare)
            .transpose()?;
        let mut slices = Vec::new();
        for &station in &self.stations {
            // Add the large cancelling terms first when a remote origin is
            // paired with a station bringing the plane back near the part.
            let level = origin.dot(axis) + station;
            let offset = |p: DVec3| {
                let h = axis.dot(p);
                if h.abs() < station.abs() {
                    level - h
                } else {
                    station - axis.dot(p - origin)
                }
            };
            let band = points
                .iter()
                .filter(|pt| offset(pt.p).abs() <= self.half_width)
                .collect::<Vec<_>>();
            let (plane, slab) = if let Some(shell) = &reference {
                let offset = offset(shell.center);
                (
                    slices::Section::at(shell, origin, axis, offset, 0.)?,
                    slices::Section::at(shell, origin, axis, offset, self.half_width)?,
                )
            } else {
                (None, None)
            };
            let mut spans = Vec::new();
            let mut plane_spans = Vec::new();
            let mut band_spans = Vec::new();
            for (&yaw, &(h, d)) in self.yaw_deg.iter().zip(&axes) {
                if let Some(section) = &plane {
                    plane_spans.push(section.project(h, yaw)?);
                }
                let projected = slab.as_ref().map(|s| s.project(h, yaw)).transpose()?;
                if !band.is_empty() {
                    spans.push(slices::measure(
                        &band,
                        origin,
                        h,
                        d,
                        yaw,
                        self.disc_support,
                        projected.as_ref(),
                    )?);
                }
                band_spans.extend(projected);
            }
            let mut slice = json!({"station":station,"samples":band.len(),"spans":spans});
            if reference.is_some() {
                slice["reference"] = json!({
                    "intersects":plane.is_some(),"spans":plane_spans,
                    "band":{"intersects":slab.is_some(),"spans":band_spans}
                });
            }
            slices.push(slice);
        }
        let mut result = json!({"axis":axis,"right":right,"front":front,"origin":origin,
            "half_width":self.half_width,"slices":slices,"method":"sample_center_extrema_without_occlusion"});
        if let Some(shell) = reference {
            result["reference_residuals"] = shell.compare(points);
        }
        Ok(result)
    }
}

pub(super) fn solve(input: &Request, doc: &Document, revision: &str) -> Result<Value, String> {
    let cloud = input.target.cloud(doc, revision)?;
    let points = &cloud.points;
    let ids = sample_ids(points, &input.anchors)?;
    let mut lo = points[0].p;
    let mut hi = lo;
    let mut sum = DVec3::ZERO;
    let mut anchors = Vec::new();
    for pt in points {
        lo = lo.min(pt.p);
        hi = hi.max(pt.p);
        sum += pt.p;
        if ids.contains(pt.id) {
            anchors.push(json!({"id":pt.id,"position":pt.p,"normal":pt.n,"radius":pt.radius}));
        }
    }
    let mean = sum / points.len() as f64;
    let cov = points
        .iter()
        .fold(DMat3::ZERO, |c, p| c + outer(p.p - mean, p.p - mean))
        / points.len() as f64;
    let mut out = json!({"space":"part_local_rest","points":points.len(),"bounds":[lo,hi],
        "mean":mean,"covariance_columns":cov.to_cols_array_2d(),"anchors":anchors});
    if input.fit_sphere || input.sphere_refine.is_some() {
        out["sphere"] = sphere::fit(points, mean, cov, input.sphere_refine.as_ref())?;
    }
    if input.fit_ellipsoid {
        out["ellipsoid"] = shell::estimate(points, mean, cov);
    }
    if let Some(ref sections) = input.sections {
        out["sections"] = sections.measure(points)?;
    }
    Ok(out)
}
