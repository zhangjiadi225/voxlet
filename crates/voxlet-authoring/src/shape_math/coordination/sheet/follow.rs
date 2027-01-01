//! Transport a hand-drawn offset in the local frame of one, two or three
//! registered material points. Missing projections never imply identity.
use super::{warp, Projection};
use glam::{DMat2, DVec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    pub vertices: Vec<usize>,
    /// Origin, optional direction, optional second material direction.
    pub points: Vec<String>,
    /// Time of the unforced source action used to register the original drawing.
    pub from_ms: u32,
    #[serde(default = "default_gain")]
    pub max_gain: f64,
    /// Source distance to the first projected point, in original canvas pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_residual_px: Option<f64>,
}

fn default_gain() -> f64 {
    4.
}

#[derive(Debug, Serialize)]
pub struct FollowReport {
    pub mode: &'static str,
    pub points: Vec<String>,
    pub from_ms: u32,
    pub vertices: usize,
    pub source_px: Vec<[f64; 2]>,
    pub target_px: Vec<[f64; 2]>,
    /// Largest and smallest singular values of the transfer matrix.
    pub gain: f64,
    pub min_gain: f64,
    pub max_residual_px: f64,
    pub max_transported_residual_px: f64,
}

// Camera and pose coordinates have f32 precision. The absolute tolerance
// accounts for projection into a large canvas near the viewport boundary.
const RELATIVE: f64 = 8. * f32::EPSILON as f64;

fn frame(points: &[[f64; 2]], floor_px: f64) -> Option<DMat2> {
    let origin = DVec2::from(points[0]);
    let u = DVec2::from(points[1]) - origin;
    if points.len() == 2 {
        // A similarity uses the positively oriented perpendicular direction.
        return (u.length() > floor_px).then(|| DMat2::from_cols(u, u.perp()));
    }
    let v = DVec2::from(points[2]) - origin;
    let energy = u.length_squared() + v.length_squared();
    let threshold = (RELATIVE * energy).max(floor_px * energy.sqrt());
    (u.perp_dot(v).abs() > threshold).then(|| DMat2::from_cols(u, v))
}

fn transfer(source: &[[f64; 2]], target: &[[f64; 2]], size: [u32; 2]) -> Result<DMat2, String> {
    if source.len() == 1 {
        return Ok(DMat2::IDENTITY);
    }
    let floor_px = RELATIVE * f64::from(size[0].max(size[1]));
    let a = frame(source, floor_px).ok_or("degenerate source projection")?;
    let b = frame(target, floor_px).ok_or("degenerate target projection")?;
    if a.determinant().is_sign_negative() != b.determinant().is_sign_negative() {
        return Err("projected material frame reverses orientation".into());
    }
    Ok(if a == b {
        DMat2::IDENTITY
    } else {
        b * a.inverse()
    })
}

impl Follow {
    pub(super) fn bind(&self, n: usize, vertices: &mut BTreeSet<usize>) -> Result<(), String> {
        if self.vertices.is_empty()
            || !(1..=3).contains(&self.points.len())
            || !self.max_gain.is_finite()
            || self.max_gain <= 0.
            || self
                .max_residual_px
                .is_some_and(|r| !r.is_finite() || r < 0.)
        {
            return Err("expected vertices, 1..3 points, positive finite max_gain and nonnegative finite residual limit".into());
        }
        for (i, id) in self.points.iter().enumerate() {
            super::super::name(id)?;
            if self.points[..i].contains(id) {
                return Err(format!("repeated projection point {id}"));
            }
        }
        for &v in &self.vertices {
            if v >= n || !vertices.insert(v) {
                return Err(format!("invalid or multiply followed vertex {v}"));
            }
        }
        Ok(())
    }

    pub(super) fn apply(
        &self,
        positions: &mut [DVec2],
        size: [u32; 2],
        projection: &Projection<'_>,
    ) -> Result<FollowReport, String> {
        let n = self.points.len();
        let mut source_px = Vec::with_capacity(n);
        let mut target_px = Vec::with_capacity(n);
        for id in &self.points {
            let (a, b) = projection(id, self.from_ms)
                .map_err(|e| format!("{id} from {} ms: {e}", self.from_ms))?;
            if !warp::inside(DVec2::from(a), size) || !warp::inside(DVec2::from(b), size) {
                return Err(format!("{id}: projection outside the registered canvas"));
            }
            source_px.push(a);
            target_px.push(b);
        }
        let matrix = transfer(&source_px, &target_px, size)?;
        let (x, y) = (matrix.x_axis, matrix.y_axis);
        let gain = 0.5 * ((x.x + y.y).hypot(x.y - y.x) + (x.x - y.y).hypot(x.y + y.x));
        let min_gain = matrix.determinant() / gain;
        if !gain.is_finite() || !min_gain.is_finite() || min_gain <= RELATIVE * gain {
            return Err("ill-conditioned projection transfer".into());
        }
        if gain > self.max_gain {
            return Err(format!("projection gain {gain} exceeds {}", self.max_gain));
        }
        let from = DVec2::from(source_px[0]);
        let to = DVec2::from(target_px[0]);
        let mut max_residual_px = 0.0_f64;
        let mut max_transported_residual_px = 0.0_f64;
        for &v in &self.vertices {
            let offset = positions[v] - from;
            let residual = offset.length();
            if self.max_residual_px.is_some_and(|limit| residual > limit) {
                return Err(format!(
                    "vertex {v}: source residual {residual} px exceeds limit"
                ));
            }
            let carried = matrix * offset;
            let result = if matrix == DMat2::IDENTITY {
                positions[v] + (to - from)
            } else {
                to + carried
            };
            if !result.is_finite() {
                return Err(format!("nonfinite transported vertex {v}"));
            }
            positions[v] = result;
            max_residual_px = max_residual_px.max(residual);
            max_transported_residual_px = max_transported_residual_px.max(carried.length());
        }
        Ok(FollowReport {
            mode: match n {
                1 => "translation",
                2 => "similarity",
                _ => "affine",
            },
            points: self.points.clone(),
            from_ms: self.from_ms,
            vertices: self.vertices.len(),
            source_px,
            target_px,
            gain,
            min_gain,
            max_residual_px,
            max_transported_residual_px,
        })
    }
}
