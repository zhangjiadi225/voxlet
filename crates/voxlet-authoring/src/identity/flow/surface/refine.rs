//! One-pass boundary edge refinement for 3D surface flow.
//! Inserts children only on stretched, same-material, unprotected supported edges.
use super::graph::Graph;
use crate::shape_math::NEIGHBOR_CANDIDATES;
use glam::DVec3;
use std::collections::{BTreeMap, HashMap};
use voxlet_compiler::pipelines::surface::{OrientedPoint, Patch, Shape};
use voxlet_format::VoxletLimits;

const STRETCH_TOL_ABS: f64 = 1e-6;
const STRETCH_TOL_REL: f64 = 1e-5;
// Keep floored grid coordinates well inside i64 with exact f64 precision and +/-1 neighbor margin.
const MAX_GRID_COORD: f64 = 4_503_599_627_370_496.0;

#[derive(Debug, Clone)]
pub(super) struct Birth {
    pub id: String,
    pub parents: [String; 2],
    pub point: OrientedPoint,
}

pub(super) struct SpatialGrid {
    step: f64,
    cells: HashMap<[i64; 3], Vec<usize>>,
}

impl SpatialGrid {
    pub(super) fn new(step: f64) -> Result<Self, String> {
        if !step.is_finite() || step <= 0.0 {
            return Err("refinement spacing must be positive and finite".into());
        }
        Ok(Self {
            step,
            cells: HashMap::new(),
        })
    }

    fn cell(&self, pos: DVec3) -> Result<[i64; 3], String> {
        let coords = (pos / self.step).floor().to_array();
        if !coords
            .iter()
            .all(|v| v.is_finite() && v.abs() < MAX_GRID_COORD)
        {
            return Err("surface refinement coordinate overflow".into());
        }
        Ok(coords.map(|v| v as i64))
    }

    pub(super) fn insert(&mut self, pos: DVec3, index: usize) -> Result<(), String> {
        let key = self.cell(pos)?;
        self.cells.entry(key).or_default().push(index);
        Ok(())
    }

    pub(super) fn nearby(&self, pos: DVec3) -> Result<impl Iterator<Item = usize> + '_, String> {
        let [x, y, z] = self.cell(pos)?;
        Ok((-1..=1).flat_map(move |dx| {
            (-1..=1).flat_map(move |dy| {
                (-1..=1).flat_map(move |dz| {
                    self.cells
                        .get(&[x + dx, y + dy, z + dz])
                        .into_iter()
                        .flatten()
                        .copied()
                })
            })
        }))
    }
}

/// Plan one deterministic refinement pass over stretched, unprotected, same-material source edges.
/// Returns `(accepted_births, skipped_material_edges)`.
/// Allocates and collision-checks `Birth.id` only when `revision` is `Some`.
pub(super) fn plan(
    patch: &Patch,
    graph: &Graph,
    updates: &BTreeMap<String, OrientedPoint>,
    spacing: f64,
    revision: Option<&str>,
) -> Result<(Vec<Birth>, usize), String> {
    if !spacing.is_finite() || spacing <= 0.0 {
        return Err("surface flow spacing must be positive and finite".into());
    }
    let Shape::Points { points } = &patch.shape else {
        return Err("requires an explicit point patch".into());
    };
    let count = graph.ids.len();
    if graph.neighbors.len() != count || graph.weights.len() != count || graph.pinned.len() != count
    {
        return Err("inconsistent surface flow graph".into());
    }

    let clearance = spacing * 0.5;
    let clearance_sq = clearance * clearance;
    let mut grid = SpatialGrid::new(clearance)?;
    // Index all deformed source points, including erased ones, so refinement
    // never fills explicit erase holes or crowds existing samples.
    let mut occupied: Vec<(DVec3, Option<&str>)> = Vec::with_capacity(points.len());
    for (id, rest_point) in points {
        let current = updates.get(id).unwrap_or(rest_point);
        let pos = dvec3(current.pos)?;
        grid.insert(pos, occupied.len())?;
        occupied.push((pos, Some(id.as_str())));
    }

    let limit = VoxletLimits::default().max_surfel_points_per_asset;
    let rev = revision.map(sanitize_revision);
    let mut births = Vec::new();
    let mut skipped_material_edges = 0usize;
    let mut candidates_left = NEIGHBOR_CANDIDATES;

    for i in 0..count {
        if graph.pinned[i] {
            continue;
        }
        let wi = graph.weights[i];
        if !wi.is_finite() {
            return Err("non-finite surface flow weight".into());
        }

        let id_a = &graph.ids[i];
        let rest_a = points.get(id_a).ok_or("unknown source point")?;
        let cur_a = updates.get(id_a).unwrap_or(rest_a);
        let rest_pos_a = dvec3(rest_a.pos)?;
        let cur_pos_a = dvec3(cur_a.pos)?;
        let mut resolved_mat_a = None;

        for &j in &graph.neighbors[i] {
            if j >= count {
                return Err("surface flow graph neighbor out of bounds".into());
            }
            if j <= i || graph.pinned[j] {
                continue;
            }
            let wj = graph.weights[j];
            if !wj.is_finite() {
                return Err("non-finite surface flow weight".into());
            }
            if wi == wj {
                continue;
            }

            let id_b = &graph.ids[j];
            let rest_b = points.get(id_b).ok_or("unknown source point")?;
            let cur_b = updates.get(id_b).unwrap_or(rest_b);
            let rest_pos_b = dvec3(rest_b.pos)?;
            let cur_pos_b = dvec3(cur_b.pos)?;

            let rest_len = rest_pos_a.distance(rest_pos_b);
            let final_len = cur_pos_a.distance(cur_pos_b);
            let tol = STRETCH_TOL_ABS.max(STRETCH_TOL_REL * rest_len);
            if final_len <= spacing || final_len <= rest_len + tol {
                continue;
            }

            // Resolve stroke visibility and materials only for stretched candidate edges.
            let mat_a = match resolved_mat_a {
                Some(mat) => mat,
                None => {
                    let (_, vis_a, mat) = patch.point(id_a)?;
                    if !vis_a {
                        return Err("erased point in surface flow graph".into());
                    }
                    resolved_mat_a = Some(mat);
                    mat
                }
            };
            let (_, vis_b, mat_b) = patch.point(id_b)?;
            if !vis_b {
                return Err("erased point in surface flow graph".into());
            }
            if mat_a != mat_b {
                skipped_material_edges += 1;
                continue;
            }

            let final_pos =
                canonical_pos(((cur_pos_a + cur_pos_b) * 0.5).to_array().map(|v| v as f32));
            if final_pos == cur_a.pos || final_pos == cur_b.pos {
                return Err("surface refinement midpoint coincides with parent".into());
            }
            let mid_pos = DVec3::from(final_pos.map(f64::from));
            // Allow both edge endpoints at half distance, but enforce clearance against
            // every other existing (including erased) and newly inserted sample.
            let mut crowded = false;
            for k in grid.nearby(mid_pos)? {
                candidates_left = candidates_left
                    .checked_sub(1)
                    .ok_or("surface refinement clearance budget exceeded")?;
                let (pos, owner) = occupied[k];
                if owner != Some(id_a.as_str())
                    && owner != Some(id_b.as_str())
                    && pos.distance_squared(mid_pos) < clearance_sq
                {
                    crowded = true;
                    break;
                }
            }
            if crowded {
                continue;
            }
            if occupied.len() >= limit {
                return Err("refinement exceeds particle budget".into());
            }

            let id = match rev.as_deref() {
                Some(rev) => {
                    let id = format!("flow_{rev}.{}", births.len());
                    if points.contains_key(&id) {
                        return Err(format!("refinement point already exists: {id}"));
                    }
                    id
                }
                // Callers like adapt/motion allocate their own birth IDs and discard Birth.id.
                None => String::new(),
            };

            let mut point = patch.edge_midpoint(id_a, id_b)?;
            let normal_a = unit_dvec3(cur_a.normal, id_a)?;
            let normal_b = unit_dvec3(cur_b.normal, id_b)?;
            let final_normal = (normal_a + normal_b)
                .try_normalize()
                .ok_or_else(|| format!("degenerate mean normal on refined edge {id_a}-{id_b}"))?
                .as_vec3()
                .to_array();
            let final_radius = cur_a.radius.min(cur_b.radius);
            if !final_radius.is_finite() || final_radius <= 0.0 {
                return Err(
                    "surface refinement produced a non-positive or non-finite radius".into(),
                );
            }

            point.pos = final_pos;
            point.normal = final_normal;
            point.radius = final_radius;
            point.material = Some(mat_a);

            grid.insert(mid_pos, occupied.len())?;
            occupied.push((mid_pos, None));
            births.push(Birth {
                id,
                parents: [id_a.clone(), id_b.clone()],
                point,
            });
        }
    }

    Ok((births, skipped_material_edges))
}

fn dvec3(v: [f32; 3]) -> Result<DVec3, String> {
    if !v.iter().all(|c| c.is_finite()) {
        return Err("expected finite surface point vector".into());
    }
    Ok(DVec3::from(v.map(f64::from)))
}

fn unit_dvec3(v: [f32; 3], id: &str) -> Result<DVec3, String> {
    dvec3(v)?
        .try_normalize()
        .ok_or_else(|| format!("{id}: invalid surface normal"))
}

fn canonical_pos(pos: [f32; 3]) -> [f32; 3] {
    pos.map(|v| if v == 0.0 { 0.0 } else { v })
}

fn sanitize_revision(revision: &str) -> String {
    let sanitized: String = revision
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "rev".to_owned()
    } else {
        sanitized
    }
}
