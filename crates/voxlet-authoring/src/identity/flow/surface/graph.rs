//! Rest-pose surface adjacency graph and bounded multi-source falloff weights.
use crate::shape_math::{charge_edit_bytes, NEIGHBOR_CANDIDATES};
use glam::DVec3;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use voxlet_compiler::pipelines::surface::{Patch, Shape};
use voxlet_format::VoxletLimits;

/// Undirected adjacency graph of visible patch points with bounded rest-chord falloff weights.
pub(super) struct Graph {
    pub ids: Vec<String>,
    pub neighbors: Vec<Vec<usize>>,
    pub weights: Vec<f64>,
    pub pinned: Vec<bool>,
    pub core: Vec<bool>,
}

/// Build the visible-point graph and multi-source geodesic falloff weights for one patch.
/// Pinned points remain in the adjacency lists for deformation guards but block propagation.
pub(super) fn build(
    patch: &Patch,
    seeds: &BTreeSet<String>,
    protected: &BTreeSet<String>,
    radius: f64,
) -> Result<Graph, String> {
    let mut remaining = NEIGHBOR_CANDIDATES;
    build_with_budget(patch, seeds, protected, radius, &mut remaining)
}

/// Build the visible-point graph and multi-source geodesic falloff weights for one patch
/// using a caller-supplied neighbor candidate budget.
/// Pinned points remain in the adjacency lists for deformation guards but block propagation.
pub(super) fn build_with_budget(
    patch: &Patch,
    seeds: &BTreeSet<String>,
    protected: &BTreeSet<String>,
    radius: f64,
    remaining: &mut usize,
) -> Result<Graph, String> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err("surface flow radius must be finite and positive".into());
    }
    if seeds.is_empty() {
        return Err("surface flow requires at least one seed point".into());
    }
    if seeds.iter().any(|id| protected.contains(id)) {
        return Err("surface flow seeds overlap pinned points".into());
    }
    let Shape::Points { points } = &patch.shape else {
        return Err("surface flow requires named source points".into());
    };

    let limits = VoxletLimits::default();
    let mut memory_left = limits.max_uncompressed_bytes;
    let mut ids = Vec::new();
    let mut positions = Vec::new();
    let mut pinned = Vec::new();
    let mut index: BTreeMap<&str, usize> = BTreeMap::new();

    for (id, point) in points {
        let (_, visible, _) = patch.point(id)?;
        if !visible {
            continue;
        }
        if ids.len() >= limits.max_surfel_points_per_asset {
            return Err("surface flow exceeds particle budget".into());
        }
        charge_edit_bytes(&mut memory_left, node_bytes(id.len()))?;
        let pos = DVec3::from(point.pos.map(f64::from));
        if !pos.is_finite() {
            return Err("expected finite source point position".into());
        }
        let idx = ids.len();
        index.insert(id.as_str(), idx);
        ids.push(id.clone());
        positions.push(pos);
        pinned.push(protected.contains(id));
    }

    for seed in seeds {
        if !index.contains_key(seed.as_str()) {
            let (_, visible, _) = patch.point(seed)?;
            if !visible {
                return Err("erased seed point".into());
            }
            return Err("unknown source point".into());
        }
    }

    let mut neighbors = vec![Vec::new(); ids.len()];
    let edge_bytes = 2 * std::mem::size_of::<usize>();
    patch.visit_surface_links(remaining, |a, b| {
        let Some(&ia) = index.get(a) else {
            return Err(format!("unknown visible source point {a}"));
        };
        let Some(&ib) = index.get(b) else {
            return Err(format!("unknown visible source point {b}"));
        };
        if ia == ib {
            return Ok(());
        }
        charge_edit_bytes(&mut memory_left, edge_bytes)?;
        neighbors[ia].push(ib);
        neighbors[ib].push(ia);
        Ok(())
    })?;

    for adj in &mut neighbors {
        adj.sort_unstable();
        adj.dedup();
    }

    let mut core = vec![false; ids.len()];
    let mut dist = vec![f64::INFINITY; ids.len()];
    // Non-negative finite f64 values share the exact ordering of their IEEE-754 bits.
    let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
    for seed in seeds {
        let idx = index[seed.as_str()];
        core[idx] = true;
        dist[idx] = 0.0;
        heap.push(Reverse((0.0_f64.to_bits(), idx)));
    }

    while let Some(Reverse((bits, u))) = heap.pop() {
        let d = f64::from_bits(bits);
        if d > dist[u] || pinned[u] {
            continue;
        }
        for &v in &neighbors[u] {
            if pinned[v] {
                continue;
            }
            let len = positions[u].distance(positions[v]);
            if !len.is_finite() || len < 0.0 {
                return Err("non-finite rest chord length in surface graph".into());
            }
            let next = d + len;
            if next.is_finite() && next < radius && next < dist[v] {
                dist[v] = next;
                heap.push(Reverse((next.to_bits(), v)));
            }
        }
    }

    let weights = dist
        .into_iter()
        .map(|d| super::super::weight(d, radius))
        .collect();

    Ok(Graph {
        ids,
        neighbors,
        weights,
        pinned,
        core,
    })
}

fn node_bytes(id_len: usize) -> usize {
    std::mem::size_of::<String>()
        + id_len
        + std::mem::size_of::<Vec<usize>>()
        + std::mem::size_of::<f64>()
        + 2 * std::mem::size_of::<bool>()
        + std::mem::size_of::<DVec3>()
}
