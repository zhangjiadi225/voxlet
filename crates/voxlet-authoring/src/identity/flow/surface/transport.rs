//! Continuous patch-local point transport and tangent-disc update for surface flow.
use super::graph::Graph;
use crate::shape_math::map_disc;
use glam::{DMat3, DVec3};
use std::collections::{BTreeMap, HashMap};
use voxlet_compiler::pipelines::surface::OrientedPoint;

const GRADIENT_REG: f64 = 1e-4;

/// Displace supported points by `delta * weight`, validate collisions and incident edges,
/// and update normals and equal-area radii via the local tangent weight gradient.
/// Returns only points that actually changed.
pub(super) fn warp(
    points: &BTreeMap<String, OrientedPoint>,
    graph: &Graph,
    delta: [f32; 3],
) -> Result<BTreeMap<String, OrientedPoint>, String> {
    if !delta.iter().all(|v| v.is_finite()) {
        return Err("surface flow requires a finite delta".into());
    }

    let delta64 = DVec3::from(delta.map(f64::from));
    let count = graph.ids.len();
    let mut old_pos = Vec::with_capacity(count);
    let mut new_pos = Vec::with_capacity(count);
    let mut changed = BTreeMap::new();
    let mut occupied = HashMap::new();
    let mut any_core = false;

    for (i, id) in graph.ids.iter().enumerate() {
        let point = points
            .get(id)
            .ok_or_else(|| format!("missing surface point {id}"))?;
        if !point.pos.iter().all(|v| v.is_finite()) {
            return Err(format!("{id}: expected finite source point position"));
        }
        let w = graph.weights[i];
        if !w.is_finite() || w < 0.0 {
            return Err(format!("{id}: invalid surface flow weight"));
        }
        if graph.pinned[i] && w != 0.0 {
            return Err(format!("{id}: pinned surface point cannot move"));
        }
        any_core |= graph.core[i];

        let p0 = DVec3::from(point.pos.map(f64::from));
        old_pos.push(p0);
        let Some(next_pos) = displace_pos(id, point.pos, p0, delta64, w)? else {
            if graph.core[i] {
                return Err(format!("{id}: surface flow failed to move core point"));
            }
            new_pos.push(p0);
            continue;
        };

        let old_key = pos_key(point.pos);
        let next_key = next_pos.map(f32::to_bits);
        if *occupied.entry(next_key).or_insert(old_key) != old_key {
            return Err("surface flow would overlap distinct points".into());
        }

        let mut updated = point.clone();
        updated.pos = next_pos;
        changed.insert(id.clone(), updated);
        new_pos.push(DVec3::from(next_pos.map(f64::from)));
    }

    if !any_core || changed.is_empty() {
        return Err("surface flow moved no points".into());
    }

    check_stationary_collisions(points, &changed, &occupied)?;
    check_edges(graph, &old_pos, &new_pos)?;

    for (i, id) in graph.ids.iter().enumerate() {
        if let Some(updated) = changed.get_mut(id) {
            update_disc(i, id, updated, delta64, &old_pos, graph)?;
        }
    }

    Ok(changed)
}

/// Return the canonical f32 destination when `weight * delta` changes `pos` after rounding.
fn displace_pos(
    id: &str,
    pos: [f32; 3],
    p0: DVec3,
    delta: DVec3,
    weight: f64,
) -> Result<Option<[f32; 3]>, String> {
    if weight == 0.0 {
        return Ok(None);
    }
    let next = canonical_pos((p0 + delta * weight).as_vec3().to_array());
    if !next.iter().all(|v| v.is_finite()) {
        return Err(format!("{id}: surface flow produced a non-finite position"));
    }
    Ok((next.map(f32::to_bits) != pos_key(pos)).then_some(next))
}

fn check_stationary_collisions(
    points: &BTreeMap<String, OrientedPoint>,
    changed: &BTreeMap<String, OrientedPoint>,
    occupied: &HashMap<[u32; 3], [u32; 3]>,
) -> Result<(), String> {
    for (id, point) in points {
        if !changed.contains_key(id) && occupied.contains_key(&pos_key(point.pos)) {
            return Err("surface flow collides with an unselected point".into());
        }
    }
    Ok(())
}

fn update_disc(
    i: usize,
    id: &str,
    point: &mut OrientedPoint,
    delta: DVec3,
    old_pos: &[DVec3],
    graph: &Graph,
) -> Result<(), String> {
    if !graph.neighbors[i]
        .iter()
        .any(|&j| graph.weights[j] != graph.weights[i])
    {
        return Ok(());
    }
    if !point.radius.is_finite() || point.radius <= 0.0 {
        return Err(format!(
            "{id}: expected positive finite source point radius"
        ));
    }
    let unit_normal = DVec3::from(point.normal.map(f64::from))
        .try_normalize()
        .ok_or_else(|| format!("{id}: invalid source normal"))?;
    let grad = tangent_gradient(i, unit_normal, old_pos, graph)?;
    if grad.length_squared() <= 0.0 {
        return Ok(());
    }
    let jac = DMat3::IDENTITY + DMat3::from_cols(delta * grad.x, delta * grad.y, delta * grad.z);
    let det = jac.determinant();
    if !det.is_finite() || det <= 0.0 {
        return Err(format!("{id}: surface flow caused a local fold"));
    }
    let (mapped_normal, mapped_radius) = map_disc(id, unit_normal, f64::from(point.radius), jac)?;
    if mapped_normal.dot(unit_normal) <= 0.0 {
        return Err(format!("{id}: surface flow caused a local fold"));
    }
    point.normal = mapped_normal.as_vec3().to_array();
    point.radius = mapped_radius as f32;
    Ok(())
}

fn check_edges(graph: &Graph, old_pos: &[DVec3], new_pos: &[DVec3]) -> Result<(), String> {
    for (i, neighbors) in graph.neighbors.iter().enumerate() {
        if new_pos[i] == old_pos[i] {
            continue;
        }
        for &j in neighbors {
            if j == i || (j < i && new_pos[j] != old_pos[j]) {
                continue;
            }
            let old_edge = old_pos[j] - old_pos[i];
            let new_edge = new_pos[j] - new_pos[i];
            let old_len_sq = old_edge.length_squared();
            let new_len_sq = new_edge.length_squared();
            if !old_len_sq.is_finite() || old_len_sq <= 0.0 {
                return Err("degenerate source surface edge".into());
            }
            if !new_len_sq.is_finite() || new_len_sq <= 0.0 {
                return Err("surface flow collapsed an edge".into());
            }
            let dot = new_edge.dot(old_edge);
            if !dot.is_finite() || dot <= 0.0 {
                return Err("surface flow folded or reversed an edge".into());
            }
            if new_len_sq > 4.0 * old_len_sq {
                return Err("surface flow overstretched an edge".into());
            }
        }
    }
    Ok(())
}

/// Estimate the local tangent gradient of `graph.weights` at vertex `i` via
/// scale-invariant regularized 2x2 least squares in the original tangent basis.
fn tangent_gradient(
    i: usize,
    normal: DVec3,
    old_pos: &[DVec3],
    graph: &Graph,
) -> Result<DVec3, String> {
    let t1 = normal.any_orthonormal_vector();
    let t2 = normal.cross(t1);
    let p_i = old_pos[i];
    let w_i = graph.weights[i];

    let (mut a11, mut a12, mut a22) = (0.0_f64, 0.0_f64, 0.0_f64);
    let (mut b1, mut b2) = (0.0_f64, 0.0_f64);
    for &j in &graph.neighbors[i] {
        if j == i {
            continue;
        }
        let dp = old_pos[j] - p_i;
        let u = dp.dot(t1);
        let v = dp.dot(t2);
        let dw = graph.weights[j] - w_i;
        a11 += u * u;
        a12 += u * v;
        a22 += v * v;
        b1 += u * dw;
        b2 += v * dw;
    }

    if ![a11, a12, a22, b1, b2].into_iter().all(f64::is_finite) {
        return Err(format!(
            "{}: non-finite tangent gradient system",
            graph.ids[i]
        ));
    }
    let trace = a11 + a22;
    if trace <= 0.0 || (b1 == 0.0 && b2 == 0.0) {
        return Ok(DVec3::ZERO);
    }

    let reg = GRADIENT_REG * trace;
    let r11 = a11 + reg;
    let r22 = a22 + reg;
    let det = r11 * r22 - a12 * a12;
    if !det.is_finite() || det <= 0.0 {
        return Err(format!(
            "{}: degenerate tangent gradient system",
            graph.ids[i]
        ));
    }

    let g1 = (r22 * b1 - a12 * b2) / det;
    let g2 = (r11 * b2 - a12 * b1) / det;
    let grad = t1 * g1 + t2 * g2;
    if !grad.is_finite() {
        return Err(format!("{}: non-finite tangent gradient", graph.ids[i]));
    }
    Ok(grad)
}

fn canonical_pos(pos: [f32; 3]) -> [f32; 3] {
    pos.map(|v| if v == 0.0 { 0.0 } else { v })
}

fn pos_key(pos: [f32; 3]) -> [u32; 3] {
    canonical_pos(pos).map(f32::to_bits)
}
