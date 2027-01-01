//! A horizontal slice is the intersection of unions of strips. Retaining
//! separate components is essential when the image has multiple foreground runs.
mod clip;
mod ellipse;
mod precision;

use super::{next_yaw, valid_id, Projection};
use crate::shape_math::loft::{self, Station};
use glam::DVec2;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use ellipse::{Ellipse, EllipseMode};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub id: String,
    pub z: f64,
    pub rows: Vec<Row>,
    #[serde(default)]
    pub ellipse: Option<EllipseMode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowCoverage {
    /// The entire projected support is on the canvas.
    Full,
    /// Only known background inside the canvas is excluded.
    Crop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub view: String,
    pub v_px: f64,
    pub coverage: RowCoverage,
    pub foreground_px: Vec<[f64; 2]>,
    #[serde(default)]
    pub unknown_px: Vec<[f64; 2]>,
}

#[derive(Debug, Serialize)]
pub struct SectionEstimate {
    pub id: String,
    pub z: f64,
    pub status: &'static str,
    /// Reprojection of z after conversion to the station coordinate type.
    pub loft_row_error_px: f64,
    pub loft_row_valid: bool,
    pub patches: Vec<Patch>,
    pub next_yaw_deg: Option<f64>,
    pub widest_axis_separation_deg: f64,
    /// Total length of required foreground that the hull cannot explain, per row.
    pub unexplained_px: BTreeMap<String, f64>,
    pub partial_views: Vec<String>,
    pub ellipse: Option<Ellipse>,
}

#[derive(Debug, Serialize)]
pub struct Patch {
    pub area_xy: f64,
    /// Number of views with positive overlap with a foreground run.
    pub foreground_views: usize,
    /// Only the foreground witnesses of this patch, excluding unknown-only support.
    pub foreground_axis_separation_deg: f64,
    /// Candidate only. No station is exported from contradictory silhouettes.
    pub loft_station: Option<Station>,
    pub contour_xy: Vec<[f64; 2]>,
}

type Span = [f64; 2];

// Subpixel numerical tolerance for comparisons against registered silhouette
// intervals. Unknown pixels can enlarge an outer bound, never its evidence.
const SUPPORT_EPS_PX: f64 = 1e-4;

struct Strip<'a> {
    row: &'a Row,
    dir: DVec2,
    camera: &'a Projection,
    allowed: Vec<Span>,
}

impl<'a> Strip<'a> {
    fn new(row: &'a Row, camera: &'a Projection, z: f64) -> Result<Self, String> {
        let size = camera.size;
        let v = (z * camera.down.z - camera.origin.y) * camera.scale;
        if camera.axis_pitch != 0.
            || !(0.0..=size.y).contains(&row.v_px)
            || !(0.0..=size.y).contains(&v)
            || (row.v_px - v).abs() > precision::ROW_TOLERANCE_PX
        {
            return Err(format!(
                "{}: row must observe this z at zero pitch (expected v_px = {v})",
                row.view
            ));
        }
        if row.foreground_px.len() + row.unknown_px.len() > 64 {
            return Err(format!("{}: more than 64 row intervals", row.view));
        }
        let mut ranges = row.foreground_px.clone();
        ranges.extend_from_slice(&row.unknown_px);
        ranges.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut allowed = Vec::new();
        let mut edge = 0.;
        if row.coverage == RowCoverage::Crop {
            allowed.push([f64::NEG_INFINITY, 0.]);
        }
        for [lo, hi] in ranges {
            if !(lo >= edge && hi > lo && hi <= size.x) {
                return Err(format!(
                    "{}: intervals must be disjoint positive canvas spans",
                    row.view
                ));
            }
            edge = hi;
            merge(&mut allowed, [lo, hi]);
        }
        if row.coverage == RowCoverage::Crop {
            merge(&mut allowed, [size.x, f64::INFINITY]);
        }
        for range in &mut allowed {
            *range = range.map(|u| camera.origin.x + u / camera.scale);
        }
        Ok(Self {
            row,
            dir: camera.right.truncate(),
            camera,
            allowed,
        })
    }

    /// Return the amount of required foreground in this projection and
    /// whether the whole patch lies inside that foreground.
    fn support(&self, span: Span) -> (f64, bool) {
        let [lo, hi] = span.map(|v| (v - self.camera.origin.x) * self.camera.scale);
        let covered = self
            .row
            .foreground_px
            .iter()
            .map(|&[a, b]| (hi.min(b) - lo.max(a)).max(0.))
            .sum::<f64>();
        (covered, hi - lo - covered <= SUPPORT_EPS_PX)
    }

    fn permits(&self, [lo, hi]: Span) -> bool {
        self.allowed
            .iter()
            .any(|&[left, right]| (left - lo).max(hi - right) * self.camera.scale <= SUPPORT_EPS_PX)
    }

    // Even when there is no bounded 2D hull, two opposing observations
    // constrain the same 1D support and can directly contradict each other.
    fn parallel_gap(&self, strips: &[Strip<'_>], remaining: &mut usize) -> Result<f64, String> {
        let mut required = self.row.foreground_px.clone();
        required.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let length = |spans: &[Span]| spans.iter().map(|[a, b]| b - a).sum::<f64>();
        let total = length(&required);
        for other in strips {
            if self.row.view == other.row.view || self.camera.yaw != other.camera.yaw {
                continue;
            }
            let cost = required.len() + other.allowed.len();
            *remaining = remaining
                .checked_sub(cost)
                .ok_or("multiview interval budget exceeded; split or simplify the rows")?;
            let sign = self.dir.dot(other.dir).signum();
            let mut spans = Vec::new();
            for band in &other.allowed {
                let [a, b] = band.map(|v| (sign * v - self.camera.origin.x) * self.camera.scale);
                spans.push([a.min(b), a.max(b)]);
            }
            if sign < 0. {
                spans.reverse();
            }
            // Different rows may exclude disjoint pieces of one run. A maximum
            // of pairwise gaps would undercount their combined contradiction.
            let mut kept = Vec::new();
            let (mut i, mut j) = (0, 0);
            while i < required.len() && j < spans.len() {
                let [a, b] = required[i];
                let [c, d] = spans[j];
                if a.max(c) < b.min(d) {
                    kept.push([a.max(c), b.min(d)]);
                }
                if b <= d {
                    i += 1;
                } else {
                    j += 1;
                }
            }
            required = kept;
            if required.is_empty() {
                break;
            }
        }
        Ok((total - length(&required)).max(0.))
    }

    fn unexplained(&self, patches: &[Vec<DVec2>]) -> f64 {
        let mut spans = patches
            .iter()
            .map(|p| {
                let [u, v] = clip::bounds(p, self.dir);
                [u, v].map(|coord| (coord - self.camera.origin.x) * self.camera.scale)
            })
            .collect::<Vec<_>>();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut projected = Vec::new();
        for band in spans {
            merge(&mut projected, band);
        }
        self.uncovered(&projected)
    }

    fn uncovered(&self, projected: &[Span]) -> f64 {
        self.row
            .foreground_px
            .iter()
            .map(|&[a, b]| {
                let covered = projected
                    .iter()
                    .map(|&[c, d]| (b.min(d) - a.max(c)).max(0.))
                    .sum::<f64>();
                (b - a - covered).max(0.)
            })
            .sum()
    }
}

fn merge(spans: &mut Vec<Span>, span: Span) {
    if let Some(last) = spans.last_mut() {
        if span[0] <= last[1] {
            last[1] = last[1].max(span[1]);
            return;
        }
    }
    spans.push(span);
}

pub(super) fn estimate(
    inputs: &[Section],
    cameras: &BTreeMap<String, Projection>,
) -> Result<Vec<SectionEstimate>, String> {
    let mut ids = BTreeSet::new();
    let mut remaining = 4_000_000usize;
    let mut vertices = 0;
    let mut spans = 0usize;
    let mut results = Vec::new();
    for section in inputs {
        let id = &section.id;
        if !valid_id(id)
            || id.contains(['/', '\\', ':'])
            || matches!(id.as_str(), "." | "..")
            || !ids.insert(id)
            || !section.z.is_finite()
            || section.z.abs() > f32::MAX as f64
            || section.rows.is_empty()
            || section.rows.len() > cameras.len()
        {
            return Err(format!(
                "invalid multiview section '{id}', height or row count"
            ));
        }
        let mut seen = BTreeSet::new();
        for row in &section.rows {
            spans = spans
                .saturating_add(row.foreground_px.len())
                .saturating_add(row.unknown_px.len());
        }
        if spans > 131072 {
            return Err(
                "more than 131072 intervals across sections; split the section list".into(),
            );
        }
        let strips = section
            .rows
            .iter()
            .map(|r| {
                if !seen.insert(&r.view) {
                    return Err(format!("{id}: duplicate scanline for {}", r.view));
                }
                let camera = cameras
                    .get(&r.view)
                    .ok_or_else(|| format!("{id}: unknown fit view {}", r.view))?;
                Strip::new(r, camera, section.z)
            })
            .collect::<Result<Vec<_>, String>>()?;
        let (polygons, separation) = clip::intersect(&strips, &mut remaining)?;
        let mut unexplained_px = BTreeMap::new();
        let has_foreground = strips.iter().any(|s| !s.row.foreground_px.is_empty());
        let status = match &polygons {
            None => {
                for strip in &strips {
                    let gap = clip::unbounded_gap(strip, &strips, &mut remaining)?;
                    unexplained_px.insert(strip.row.view.clone(), gap);
                }
                if unexplained_px.values().any(|u| *u > SUPPORT_EPS_PX) {
                    "conflict"
                } else {
                    "underconstrained"
                }
            }
            Some(regions) => {
                vertices += regions.iter().map(Vec::len).sum::<usize>();
                if vertices > 100_000 {
                    return Err(
                        "multiview exceeds 100000 output vertices; split the section list".into(),
                    );
                }
                for strip in &strips {
                    unexplained_px.insert(strip.row.view.clone(), strip.unexplained(regions));
                }
                if unexplained_px.values().any(|u| *u > SUPPORT_EPS_PX)
                    || (regions.is_empty() && has_foreground)
                {
                    "conflict"
                } else if regions.is_empty() {
                    "empty"
                } else if !has_foreground {
                    "unobserved"
                } else {
                    "outer_bound"
                }
            }
        };
        let (loft_row_error_px, loft_row_valid) = precision::row_check(&strips, section.z);
        let patches = polygons
            .unwrap_or_default()
            .into_iter()
            .map(|poly| {
                let area_xy = clip::area(&poly);
                let mut witnesses = Vec::new();
                let mut confirmed = Vec::new();
                // Rounding a valid outer contour far from the origin can
                // move its edge into known background without collapsing it.
                let rounded = poly
                    .iter()
                    .map(|p| p.as_vec2().as_dvec2())
                    .collect::<Vec<_>>();
                // The resampler can place a point anywhere on an edge.
                // Account for its final conversion back to source precision.
                let [x0, x1] = clip::bounds(&rounded, DVec2::X);
                let [y0, y1] = clip::bounds(&rounded, DVec2::Y);
                let mut bounds = precision::Bounds::new(DVec2::new(x0, y0), DVec2::new(x1, y1))
                    .filter(|_| status == "outer_bound" && loft_row_valid);
                for strip in &strips {
                    let (overlap, whole) = strip.support(clip::bounds(&poly, strip.dir));
                    if overlap > 1e-5 {
                        witnesses.push(strip);
                    }
                    if let Some(rounding) = &bounds {
                        let span = rounding.span(strip.dir, clip::bounds(&rounded, strip.dir));
                        if !strip.permits(span) {
                            bounds = None;
                        } else if overlap > 1e-5 && whole && strip.support(span).1 {
                            confirmed.push(strip);
                        }
                    }
                }
                let (pair, foreground_axis_separation_deg) = clip::widest_pair(&witnesses);
                let supported = pair.is_some()
                    && (confirmed.len() == witnesses.len()
                        || clip::widest_pair(&confirmed).0.is_some());
                let candidate = if bounds.is_some() && supported {
                    loft::contour_candidate(&poly)
                } else {
                    None
                };
                let loft_station = candidate.map(|profile| Station {
                    id: id.clone(),
                    center: [0., 0., section.z as f32],
                    profile,
                    offset: [0.; 2],
                    twist_deg: 0.,
                });
                Patch {
                    area_xy,
                    loft_station,
                    foreground_views: witnesses.len(),
                    foreground_axis_separation_deg,
                    contour_xy: poly.iter().map(|p| p.to_array()).collect(),
                }
            })
            .collect();
        let partial = strips
            .iter()
            .filter(|s| s.row.coverage == RowCoverage::Crop || !s.row.unknown_px.is_empty());
        results.push(SectionEstimate {
            id: id.clone(),
            z: section.z,
            status,
            loft_row_error_px,
            loft_row_valid,
            patches,
            unexplained_px,
            widest_axis_separation_deg: separation,
            partial_views: partial.map(|s| s.row.view.clone()).collect(),
            next_yaw_deg: next_yaw(strips.iter().map(|s| s.camera.yaw)),
            ellipse: section.ellipse.map(|mode| {
                ellipse::fit(
                    mode,
                    &strips,
                    section,
                    status == "outer_bound",
                    loft_row_valid,
                )
            }),
        });
    }
    Ok(results)
}
