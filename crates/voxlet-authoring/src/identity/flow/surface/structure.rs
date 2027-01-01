//! Post-warp structural link support and relative strain guard for coordinated surface flow.
use super::graph::Graph;
use crate::shape_math::charge_edit_bytes;
use glam::DVec3;
use std::collections::BTreeMap;
use voxlet_compiler::pipelines::surface::{OrientedPoint, Patch, Shape};
use voxlet_format::VoxletLimits;

const STRAIN_TOLERANCE: f64 = 1e-6;

pub(super) struct Report {
    pub checked_links: usize,
    pub max_observed_strain: f64,
}

/// Validate that every original visible undirected surface link touching a moved vertex
/// remains geometrically supported after the warp (before refinement) and within `max_strain`.
pub(super) fn check(
    patch: &Patch,
    graph: &Graph,
    updates: &BTreeMap<String, OrientedPoint>,
    max_strain: f64,
) -> Result<Report, String> {
    if !max_strain.is_finite() || !(0.0..=1.0).contains(&max_strain) {
        return Err("surface coordinate max_strain must be finite and in 0..=1".into());
    }
    let Shape::Points { points } = &patch.shape else {
        return Err("requires an explicit point patch".into());
    };
    let count = graph.ids.len();
    if graph.neighbors.len() != count {
        return Err("inconsistent surface flow graph".into());
    }

    let limits = VoxletLimits::default();
    if points.len() > limits.max_surfel_points_per_asset {
        return Err("surface coordinate exceeds particle budget".into());
    }
    for id in updates.keys() {
        if !points.contains_key(id) {
            return Err(format!("unknown updated surface point {id}"));
        }
    }

    let mut memory_left = limits.max_uncompressed_bytes;
    let pair_bytes = std::mem::size_of::<(&OrientedPoint, Option<&OrientedPoint>)>();
    charge_edit_bytes(&mut memory_left, count.saturating_mul(pair_bytes))?;
    let mut resolved = Vec::with_capacity(count);
    for id in &graph.ids {
        let rest = points.get(id).ok_or("unknown source point")?;
        let updated = updates.get(id);
        let cur = updated.unwrap_or(rest);
        dvec3(rest.pos)?;
        dvec3(cur.pos)?;
        resolved.push((rest, updated));
    }

    // Original adjacency is already confirmed by `Patch::visit_surface_links` on visible
    // named points; re-evaluate only the link geometry predicate on edges touching updates.
    let mut checked_links = 0usize;
    let mut max_observed_strain = 0.0_f64;
    for (i, neighbors) in graph.neighbors.iter().enumerate() {
        let (rest_i, updated_i) = resolved[i];
        let cur_i = updated_i.unwrap_or(rest_i);
        for &j in neighbors {
            if j >= count {
                return Err("surface flow graph neighbor out of bounds".into());
            }
            let (rest_j, updated_j) = resolved[j];
            if j <= i || (updated_i.is_none() && updated_j.is_none()) {
                continue;
            }
            checked_links += 1;
            let cur_j = updated_j.unwrap_or(rest_j);
            if !cur_i.supports_surface_link(cur_j)? {
                return Err(format!(
                    "surface coordinate broke supported link {}-{}",
                    graph.ids[i], graph.ids[j]
                ));
            }
            let old_len = dvec3(rest_i.pos)?.distance(dvec3(rest_j.pos)?);
            let new_len = dvec3(cur_i.pos)?.distance(dvec3(cur_j.pos)?);
            if !old_len.is_finite() || old_len <= 0.0 {
                return Err(format!(
                    "degenerate source surface link {}-{}",
                    graph.ids[i], graph.ids[j]
                ));
            }
            if !new_len.is_finite() || new_len <= 0.0 {
                return Err(format!(
                    "surface coordinate collapsed link {}-{}",
                    graph.ids[i], graph.ids[j]
                ));
            }
            let strain = (new_len / old_len - 1.0).abs();
            if !strain.is_finite() {
                return Err(format!(
                    "non-finite surface strain on link {}-{}",
                    graph.ids[i], graph.ids[j]
                ));
            }
            if strain > max_strain + STRAIN_TOLERANCE {
                return Err(format!(
                    "surface coordinate exceeded max_strain on link {}-{}: {strain:.6} > {max_strain:.6}",
                    graph.ids[i], graph.ids[j]
                ));
            }
            max_observed_strain = max_observed_strain.max(strain);
        }
    }

    Ok(Report {
        checked_links,
        max_observed_strain,
    })
}

fn dvec3(v: [f32; 3]) -> Result<DVec3, String> {
    if !v.iter().all(|c| c.is_finite()) {
        return Err("expected finite surface point vector".into());
    }
    Ok(DVec3::from(v.map(f64::from)))
}
