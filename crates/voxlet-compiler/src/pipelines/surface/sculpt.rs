//! Local, synchronous edits on named raw points. All displacements and normal
//! estimates use the same pre-edit neighborhood, independent of mutation order.
use super::neighborhood::{Grid, Neighborhood};
use super::{finite, positive, OrientedPoint, Patch, Shape};
use crate::media::storage::check_id;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Tool {
    /// Signed distance along each local normal. Negative values push inward.
    Pull { distance: f32 },
    /// A patch-local vector projected onto the local tangent plane.
    Slide { delta: [f32; 3] },
    /// Relax height only, without shrinking the silhouette in the tangent plane.
    Smooth { strength: f32 },
    /// One refinement pass over supported edges longer than spacing.
    Refine { spacing: f32, prefix: String },
}

/// An accepted midpoint of one refinement pass. Both endpoints belong to
/// the pre-edit patch. Each contributes half of the position.
#[derive(Debug, Clone, Copy)]
pub struct Midpoint<'a> {
    pub child: &'a str,
    pub parents: [&'a str; 2],
}

impl Patch {
    pub(crate) fn sculpt(
        &mut self,
        seed: &str,
        radius: f32,
        tool: &Tool,
        observe: &mut dyn FnMut(Midpoint<'_>) -> Result<(), String>,
    ) -> Result<(), String> {
        let n = Neighborhood::new(self, seed, radius)?;
        let changes = match tool {
            Tool::Refine { spacing, prefix } => n.refine(self, *spacing, prefix, observe)?,
            _ => n.deform(tool)?,
        };
        let Shape::Points { points } = &mut self.shape else {
            unreachable!()
        };
        points.extend(changes);
        Ok(())
    }
}

impl Neighborhood<'_> {
    fn deform(&self, tool: &Tool) -> Result<BTreeMap<String, OrientedPoint>, String> {
        let mut shifts = vec![Vec3::ZERO; self.samples.len()];
        for (i, weight) in self.affected() {
            let p = &self.samples[i];
            let normal = p.normal;
            let delta = match *tool {
                Tool::Pull { distance } if distance.is_finite() => normal * distance,
                Tool::Slide { delta } => {
                    let v = finite(delta)?;
                    v - normal * normal.dot(v)
                }
                Tool::Smooth { strength } if (0.0..=1.0).contains(&strength) => {
                    let mut sum = 0.;
                    let mut count = 0;
                    for (j, _) in self.neighbors(i) {
                        sum += normal.dot(self.samples[j].pos - p.pos);
                        count += 1;
                    }
                    if count < 2 {
                        continue;
                    }
                    normal * (strength * sum / count as f32)
                }
                _ => {
                    return Err(
                        "expected finite displacement or smoothing strength in [0,1]".into(),
                    )
                }
            };
            shifts[i] = delta * weight;
        }
        let mut changes = BTreeMap::new();
        for (i, _) in self.affected() {
            let p = &self.samples[i];
            let pos = p.pos + shifts[i];
            if pos == p.pos {
                continue;
            }
            let mut changed = p.point.clone();
            changed.pos = finite(pos.to_array())?.to_array();
            changed.normal = self.deformed_normal(i, &shifts).to_array();
            changes.insert(p.id.to_owned(), changed);
        }
        if changes.is_empty() {
            return Err("brush has no supported displacement".into());
        }
        Ok(changes)
    }

    // Least-squares gradient of normal displacement in the *new* tangent
    // coordinates. A lone sample or a line does not determine a unique plane.
    fn deformed_normal(&self, i: usize, shifts: &[Vec3]) -> Vec3 {
        let p = &self.samples[i];
        let n = p.normal;
        let u = n.any_orthonormal_vector();
        let v = n.cross(u);
        let (mut xx, mut xy, mut yy, mut xh, mut yh) = (0., 0., 0., 0., 0.);
        for (j, d) in self.neighbors(i) {
            let delta = shifts[j] - shifts[i];
            let edge = (self.samples[j].pos - p.pos + delta) / d;
            let (x, y, h) = (edge.dot(u), edge.dot(v), delta.dot(n) / d);
            xx += x * x;
            xy += x * y;
            yy += y * y;
            xh += x * h;
            yh += y * h;
        }
        let det = xx * yy - xy * xy;
        if det <= f32::EPSILON * (xx + yy).powi(2) {
            return n;
        }
        let slope = (u * (yy * xh - xy * yh) + v * (xx * yh - xy * xh)) / det;
        (n - slope).try_normalize().unwrap_or(n)
    }

    fn refine(
        &self,
        patch: &Patch,
        spacing: f32,
        prefix: &str,
        observe: &mut dyn FnMut(Midpoint<'_>) -> Result<(), String>,
    ) -> Result<BTreeMap<String, OrientedPoint>, String> {
        let Shape::Points { points } = &patch.shape else {
            unreachable!()
        };
        check_id(prefix).map_err(|e| e.to_string())?;
        let clearance = positive(spacing)? * 0.5;
        let mut grid = Grid::new(clearance)?;
        // Retain holes made by explicit erases. Erased samples also exclude
        // coincident insertions, even though they do not connect neighbors.
        let mut occupied = Vec::new();
        for p in points.values() {
            let pos = Vec3::from(p.pos);
            grid.insert(pos, occupied.len());
            occupied.push(pos);
        }
        let limit = VoxletLimits::default().max_surfel_points_per_asset;
        let mut added = BTreeMap::new();
        for (i, _) in self.affected() {
            let a = &self.samples[i];
            for (j, length) in self.neighbors(i) {
                let b = &self.samples[j];
                if i >= j
                    || !self.distances[j].is_finite()
                    || length <= spacing
                    || a.material != b.material
                {
                    continue;
                }
                let mid = a.pos + (b.pos - a.pos) * 0.5;
                if grid
                    .nearby(mid)
                    .any(|k| occupied[k].distance(mid) < clearance)
                {
                    continue;
                }
                if occupied.len() >= limit {
                    return Err("refinement exceeds particle budget".into());
                }
                let id = format!("{prefix}.{}", added.len());
                if points.contains_key(&id) {
                    return Err(format!("point already exists: {id}"));
                }
                observe(Midpoint {
                    child: &id,
                    parents: [a.id, b.id],
                })?;
                grid.insert(mid, occupied.len());
                occupied.push(mid);
                added.insert(
                    id,
                    OrientedPoint {
                        pos: mid.to_array(),
                        normal: (a.normal + b.normal).normalize().to_array(),
                        radius: a.point.radius.min(b.point.radius) * 0.5,
                        material: Some(a.material),
                    },
                );
            }
        }
        if added.is_empty() {
            return Err("no supported edge to refine within this material".into());
        }
        Ok(added)
    }
}
