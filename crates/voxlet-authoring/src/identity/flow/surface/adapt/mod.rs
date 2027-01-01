//! Multi-pass adaptive topology refinement and optional local motion for named surface identities.
mod collapse;
mod gaps;
mod insert;
mod motion;
mod state;

use super::graph::Graph;
use state::Workspace;

use crate::guard::Mutation;
use crate::identity::{Group, SurfaceAdapt, Table};
use crate::shape_math::NEIGHBOR_CANDIDATES;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::Document;

/// Plan optional patch-local motion followed by bounded adaptive topology passes
/// (collapses, optional gap repairs, and edge splits) for one named surface group.
pub(in crate::identity::flow) fn plan(
    doc: &Document,
    table: &Table,
    group: &Group,
    control: &SurfaceAdapt,
    protected: &BTreeMap<String, BTreeSet<String>>,
) -> Result<(Mutation, usize, Value), String> {
    let mut work = Workspace::new(doc, table, group, protected)?;
    let points_before = work.points().len();
    let original_targets = group.particles.len();

    motion::apply(&mut work, control)?;

    let radius = f64::from(control.radius);
    let spacing = f64::from(control.spacing);
    let mut budget = NEIGHBOR_CANDIDATES;
    let mut passes = 0usize;
    let mut stable = false;

    for _ in 0..control.passes {
        passes += 1;
        let merged_before = work.merged;
        let split_before = work.split;
        let repaired_before = work.repaired;

        let mut graph: Graph = super::graph::build_with_budget(
            &work.patch,
            &work.seeds,
            &work.pinned,
            radius,
            &mut budget,
        )?;

        let collapses = collapse::plan(&work, &graph, spacing, &mut budget)?;
        for (keep, remove) in collapses {
            work.collapse(&keep, &remove)?;
        }

        if work.merged > merged_before {
            graph = super::graph::build_with_budget(
                &work.patch,
                &work.seeds,
                &work.pinned,
                radius,
                &mut budget,
            )?;
        }

        insert::apply(&mut work, &graph, spacing, control.repair_gaps, &mut budget)?;

        if work.merged == merged_before
            && work.split == split_before
            && work.repaired == repaired_before
        {
            stable = true;
            break;
        }
    }

    if work.ops.is_empty() {
        return Err("surface adapt produced no changes".into());
    }

    let moved_points = work.moved.len();
    let has_delta = control.delta.iter().any(|&v| v != 0.0);
    let followers = if has_delta {
        moved_points.saturating_sub(original_targets)
    } else {
        0
    };
    let changed_particles = moved_points
        .checked_add(work.removed_unmoved)
        .ok_or("surface adapt changed particle count overflow")?;
    let points_after = work.points().len();

    let stats = json!({
        "passes": passes,
        "moved_points": moved_points,
        "followers": followers,
        "split_points": work.split,
        "merged_points": work.merged,
        "repaired_gaps": work.repaired,
        "points_before": points_before,
        "points_after": points_after,
        "stable": stable,
    });

    Ok((
        Mutation {
            rep: table.surface.clone(),
            ops: work.ops,
        },
        changed_particles,
        stats,
    ))
}
