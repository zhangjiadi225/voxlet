//! Enclosed 4-cycle gap candidate enumeration for adaptive surface refinement.
use super::Graph;
use glam::DVec3;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use voxlet_compiler::pipelines::surface::{OrientedPoint, Patch, Shape};

const MIN_PARENT_SPACING_FACTOR: f64 = 1.5;

/// Visit enclosed 4-cycle gap candidates `(parents, witnesses, midpoint)` on one patch.
/// Each qualifying unordered parent pair is emitted at most once in deterministic index order.
pub(super) fn visit(
    patch: &Patch,
    graph: &Graph,
    spacing: f64,
    budget: &mut usize,
    mut emit: impl FnMut([String; 2], [String; 2], OrientedPoint) -> Result<(), String>,
) -> Result<(), String> {
    if !spacing.is_finite() || spacing <= 0.0 {
        return Err("surface adapt spacing must be finite and positive".into());
    }
    let Shape::Points { points } = &patch.shape else {
        return Err("requires an explicit point patch".into());
    };
    let count = graph.ids.len();
    if graph.neighbors.len() != count || graph.weights.len() != count || graph.pinned.len() != count
    {
        return Err("inconsistent surface adapt graph".into());
    }
    if count < 4 {
        return Ok(());
    }

    let min_parent_dist = spacing * MIN_PARENT_SPACING_FACTOR;
    let mut first_seen = vec![0usize; count];
    let mut multi_seen = vec![0usize; count];
    let mut candidates = Vec::new();
    let mut shared = Vec::new();

    for a in 0..count {
        if !is_active(graph, a)? {
            continue;
        }
        let adj_a = &graph.neighbors[a];
        if adj_a.len() < 2 {
            continue;
        }

        // Bounded two-hop walk from `a` to collect unique `b > a` with >= 2 active witnesses.
        let mark = a + 1;
        candidates.clear();
        for &c in adj_a {
            charge(budget)?;
            if c == a || !is_active(graph, c)? {
                continue;
            }
            let adj_c = &graph.neighbors[c];
            let start = adj_c.partition_point(|&b| b <= a);
            for &b in &adj_c[start..] {
                charge(budget)?;
                if b == c || !is_active(graph, b)? {
                    continue;
                }
                if first_seen[b] != mark {
                    first_seen[b] = mark;
                } else if multi_seen[b] != mark {
                    multi_seen[b] = mark;
                    candidates.push(b);
                }
            }
        }
        if candidates.is_empty() {
            continue;
        }

        candidates.sort_unstable();
        let id_a = graph.ids[a].as_str();
        let pos_a = point_pos(points, id_a)?;

        for &b in &candidates {
            if adj_a.binary_search(&b).is_ok() {
                continue;
            }
            let id_b = graph.ids[b].as_str();
            let pos_b = point_pos(points, id_b)?;
            let dist = pos_a.distance(pos_b);
            if !dist.is_finite() {
                return Err("non-finite parent distance in gap search".into());
            }
            if dist <= min_parent_dist {
                continue;
            }

            collect_shared_witnesses(graph, a, b, adj_a, &graph.neighbors[b], budget, &mut shared)?;
            if shared.len() < 2 {
                continue;
            }

            'witnesses: for (p, &c) in shared.iter().enumerate() {
                let id_c = graph.ids[c].as_str();
                for &d in &shared[(p + 1)..] {
                    charge(budget)?;
                    let id_d = graph.ids[d].as_str();
                    if let Some(point) = patch.gap_midpoint([id_a, id_b], [id_c, id_d])? {
                        emit(
                            [id_a.to_owned(), id_b.to_owned()],
                            [id_c.to_owned(), id_d.to_owned()],
                            point,
                        )?;
                        break 'witnesses;
                    }
                }
            }
        }
    }

    Ok(())
}

fn collect_shared_witnesses(
    graph: &Graph,
    a: usize,
    b: usize,
    adj_a: &[usize],
    adj_b: &[usize],
    budget: &mut usize,
    shared: &mut Vec<usize>,
) -> Result<(), String> {
    shared.clear();
    let (mut i, mut j) = (0usize, 0usize);
    while i < adj_a.len() && j < adj_b.len() {
        charge(budget)?;
        match adj_a[i].cmp(&adj_b[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => {
                let w = adj_a[i];
                if w != a && w != b && is_active(graph, w)? {
                    shared.push(w);
                }
                i += 1;
                j += 1;
            }
        }
    }
    Ok(())
}

fn is_active(graph: &Graph, idx: usize) -> Result<bool, String> {
    let &pinned = graph
        .pinned
        .get(idx)
        .ok_or("surface adapt graph neighbor out of bounds")?;
    let weight = graph.weights[idx];
    if !weight.is_finite() {
        return Err("non-finite surface adapt weight".into());
    }
    Ok(!pinned && weight > 0.0)
}

fn point_pos(points: &BTreeMap<String, OrientedPoint>, id: &str) -> Result<DVec3, String> {
    let point = points.get(id).ok_or("unknown source point")?;
    if !point.pos.iter().all(|c| c.is_finite()) {
        return Err("expected finite surface point vector".into());
    }
    Ok(DVec3::from(point.pos.map(f64::from)))
}

fn charge(budget: &mut usize) -> Result<(), String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("surface adapt gap search budget exceeded")?;
    Ok(())
}
