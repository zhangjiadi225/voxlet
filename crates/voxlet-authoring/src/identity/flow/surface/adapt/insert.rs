//! Gap repair and long-edge split insertion for one surface adapt pass.
use super::super::refine::SpatialGrid;
use super::{gaps, Graph, Workspace};
use crate::shape_math::charge_edit_bytes;
use glam::DVec3;
use voxlet_compiler::pipelines::surface::OrientedPoint;
use voxlet_format::VoxletLimits;

const CLEARANCE_FACTOR: f64 = 0.75;
const SPLIT_FACTOR: f64 = 1.5;
const OCCUPIED_ENTRY_BYTES: usize = std::mem::size_of::<DVec3>() + std::mem::size_of::<usize>();

struct Proposal {
    parents: [String; 2],
    witnesses: Option<[String; 2]>,
    point: OrientedPoint,
}

struct SplitCandidate {
    len_bits: u64,
    i: usize,
    j: usize,
}

/// Apply one pass of optional gap repair followed by shortest-first long-edge splitting.
pub(super) fn apply(
    work: &mut Workspace,
    graph: &Graph,
    spacing: f64,
    repair_gaps: bool,
    budget: &mut usize,
) -> Result<(), String> {
    if !spacing.is_finite() || spacing <= 0.0 {
        return Err("surface adapt spacing must be positive and finite".into());
    }
    let clearance = CLEARANCE_FACTOR * spacing;
    let split_threshold = SPLIT_FACTOR * spacing;
    if !clearance.is_finite() || clearance <= 0.0 || !split_threshold.is_finite() {
        return Err("surface adapt spacing is out of range".into());
    }

    let count = graph.ids.len();
    if graph.neighbors.len() != count || graph.weights.len() != count || graph.pinned.len() != count
    {
        return Err("inconsistent surface adapt graph".into());
    }

    let limits = VoxletLimits::default();
    let limit = limits.max_surfel_points_per_asset;
    let mut memory_left = limits.max_uncompressed_bytes;

    let mut grid = SpatialGrid::new(clearance)?;
    let points = work.points();
    charge_edit_bytes(
        &mut memory_left,
        points.len().saturating_mul(OCCUPIED_ENTRY_BYTES),
    )?;
    // Index every scratch point, including erased and pinned samples, to preserve holes and clearance.
    let mut occupied = Vec::with_capacity(points.len());
    for point in points.values() {
        let pos = dvec3(point.pos)?;
        grid.insert(pos, occupied.len())?;
        occupied.push(pos);
    }

    let mut proposals = Vec::new();

    if repair_gaps {
        let mut gap_candidates = Vec::new();
        gaps::visit(
            &work.patch,
            graph,
            spacing,
            budget,
            |parents, witnesses, point| {
                charge_edit_bytes(&mut memory_left, proposal_bytes(&parents, Some(&witnesses)))?;
                gap_candidates.push(Proposal {
                    parents,
                    witnesses: Some(witnesses),
                    point,
                });
                Ok(())
            },
        )?;
        for proposal in gap_candidates {
            let pos = dvec3(proposal.point.pos)?;
            if !has_clearance(&grid, &occupied, pos, clearance, budget)? {
                continue;
            }
            if occupied.len() >= limit {
                return Err("surface adapt exceeds particle budget".into());
            }
            charge_edit_bytes(&mut memory_left, OCCUPIED_ENTRY_BYTES)?;
            grid.insert(pos, occupied.len())?;
            occupied.push(pos);
            proposals.push(proposal);
        }
    }

    let mut candidates = Vec::new();
    for i in 0..count {
        let wi = graph.weights[i];
        if !wi.is_finite() || wi < 0.0 {
            return Err("invalid surface adapt weight".into());
        }
        if graph.pinned[i] || wi <= 0.0 {
            continue;
        }

        let id_a = &graph.ids[i];
        let point_a = points.get(id_a).ok_or("unknown source point")?;
        let pos_a = dvec3(point_a.pos)?;
        let mut resolved_mat_a = None;

        for &j in &graph.neighbors[i] {
            if j >= count {
                return Err("surface adapt graph neighbor out of bounds".into());
            }
            if j <= i {
                continue;
            }
            *budget = budget
                .checked_sub(1)
                .ok_or("surface adapt candidate budget exceeded")?;
            let wj = graph.weights[j];
            if !wj.is_finite() || wj < 0.0 {
                return Err("invalid surface adapt weight".into());
            }
            if graph.pinned[j] || wj <= 0.0 {
                continue;
            }

            let id_b = &graph.ids[j];
            let point_b = points.get(id_b).ok_or("unknown source point")?;
            let pos_b = dvec3(point_b.pos)?;
            let len = pos_a.distance(pos_b);
            if !len.is_finite() {
                return Err("non-finite surface adapt edge length".into());
            }
            if len <= split_threshold {
                continue;
            }

            let mat_a = match resolved_mat_a {
                Some(mat) => mat,
                None => {
                    let (_, vis_a, mat) = work.patch.point(id_a)?;
                    if !vis_a {
                        return Err("erased point in surface adapt graph".into());
                    }
                    resolved_mat_a = Some(mat);
                    mat
                }
            };
            let (_, vis_b, mat_b) = work.patch.point(id_b)?;
            if !vis_b {
                return Err("erased point in surface adapt graph".into());
            }
            if mat_a != mat_b {
                continue;
            }

            charge_edit_bytes(&mut memory_left, std::mem::size_of::<SplitCandidate>())?;
            candidates.push(SplitCandidate {
                len_bits: len.to_bits(),
                i,
                j,
            });
        }
    }

    // Positive finite f64 values share the exact ordering of their IEEE-754 bits.
    candidates.sort_unstable_by(|a, b| {
        a.len_bits
            .cmp(&b.len_bits)
            .then_with(|| graph.ids[a.i].cmp(&graph.ids[b.i]))
            .then_with(|| graph.ids[a.j].cmp(&graph.ids[b.j]))
    });

    for candidate in candidates {
        let id_a = &graph.ids[candidate.i];
        let id_b = &graph.ids[candidate.j];
        let child = work.patch.edge_midpoint(id_a, id_b)?;
        let pos = dvec3(child.pos)?;
        if !has_clearance(&grid, &occupied, pos, clearance, budget)? {
            continue;
        }
        if occupied.len() >= limit {
            return Err("surface adapt exceeds particle budget".into());
        }
        let parents = [id_a.clone(), id_b.clone()];
        charge_edit_bytes(
            &mut memory_left,
            OCCUPIED_ENTRY_BYTES.saturating_add(proposal_bytes(&parents, None)),
        )?;
        grid.insert(pos, occupied.len())?;
        occupied.push(pos);
        proposals.push(Proposal {
            parents,
            witnesses: None,
            point: child,
        });
    }

    for proposal in proposals {
        work.birth(proposal.parents, proposal.witnesses, proposal.point)?;
    }
    Ok(())
}

fn has_clearance(
    grid: &SpatialGrid,
    occupied: &[DVec3],
    pos: DVec3,
    clearance: f64,
    budget: &mut usize,
) -> Result<bool, String> {
    for k in grid.nearby(pos)? {
        *budget = budget
            .checked_sub(1)
            .ok_or("surface adapt clearance budget exceeded")?;
        let dist = occupied[k].distance(pos);
        if !dist.is_finite() {
            return Err("non-finite surface adapt clearance distance".into());
        }
        if dist < clearance {
            return Ok(false);
        }
    }
    Ok(true)
}

fn dvec3(v: [f32; 3]) -> Result<DVec3, String> {
    if !v.iter().all(|c| c.is_finite()) {
        return Err("expected finite surface point vector".into());
    }
    Ok(DVec3::from(v.map(f64::from)))
}

fn proposal_bytes(parents: &[String; 2], witnesses: Option<&[String; 2]>) -> usize {
    let witness_bytes = witnesses.map_or(0, |w| w[0].len().saturating_add(w[1].len()));
    std::mem::size_of::<Proposal>()
        .saturating_add(parents[0].len())
        .saturating_add(parents[1].len())
        .saturating_add(witness_bytes)
}
