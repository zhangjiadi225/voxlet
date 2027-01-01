//! Continuous patch-local flow and boundary edge refinement for named surface identities.
pub(super) mod adapt;
mod graph;
mod refine;
mod structure;
mod transport;

use crate::guard::Mutation;
use crate::identity::{CoordinateSurface, Group, SurfaceFlow, Table};
use crate::playback::Particle;
use crate::shape_math::charge_edit_bytes;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::{Change, Document, Edit, Representation};
use voxlet_compiler::pipelines::surface::{Patch, Shape};
use voxlet_format::VoxletLimits;

/// Resolve and validate a single explicit point patch and its visible named seed selection.
fn scope<'a>(
    doc: &'a Document,
    table: &Table,
    group: &'a Group,
) -> Result<(&'a Patch, &'a str, BTreeSet<String>), String> {
    let Some(Representation::Surface(model)) = doc.representations.get(&table.surface) else {
        return Err("expected a particle representation".into());
    };
    let node = model.nodes.get(&table.part).ok_or("missing surface part")?;
    let patch_name = match group.particles.first() {
        Some(Particle::Point { patch, .. }) => patch.as_str(),
        Some(_) => return Err("surface flow only supports named points".into()),
        None => return Err("surface flow requires at least one named point".into()),
    };
    let patch = node.patches.get(patch_name).ok_or("missing point patch")?;
    if !matches!(patch.shape, Shape::Points { .. }) {
        return Err("requires an explicit point patch".into());
    }

    let mut seeds = BTreeSet::new();
    for particle in &group.particles {
        let Particle::Point {
            patch: member_patch,
            point_id,
        } = particle
        else {
            return Err("surface flow only supports named points".into());
        };
        if member_patch != patch_name {
            return Err("surface flow requires all selected points on one patch".into());
        }
        if !seeds.insert(point_id.clone()) {
            return Err("duplicate point in surface flow group".into());
        }
        let (point, visible, _) = patch.point(point_id)?;
        if !visible {
            return Err("erased seed point".into());
        }
        if !point.radius.is_finite() {
            return Err("expected finite source point radius".into());
        }
    }

    Ok((patch, patch_name, seeds))
}

/// Plan patch-local flow updates and optional boundary edge refinement for one named surface group.
pub(super) fn plan(
    doc: &Document,
    table: &Table,
    group: &Group,
    control: &SurfaceFlow,
    protected: &BTreeMap<String, BTreeSet<String>>,
) -> Result<(Mutation, usize, Value), String> {
    plan_with(doc, table, group, control, protected, None)
}

/// Plan coordinated patch-local flow updates with post-warp structural strain validation
/// and optional boundary edge refinement.
pub(super) fn coordinate(
    doc: &Document,
    table: &Table,
    group: &Group,
    control: &CoordinateSurface,
    protected: &BTreeMap<String, BTreeSet<String>>,
) -> Result<(Mutation, usize, Value), String> {
    let flow = SurfaceFlow {
        delta: control.delta,
        radius: control.radius,
        spacing: control.spacing,
    };
    plan_with(
        doc,
        table,
        group,
        &flow,
        protected,
        Some(f64::from(control.max_strain)),
    )
}

fn plan_with(
    doc: &Document,
    table: &Table,
    group: &Group,
    control: &SurfaceFlow,
    protected: &BTreeMap<String, BTreeSet<String>>,
    max_strain: Option<f64>,
) -> Result<(Mutation, usize, Value), String> {
    let (patch, patch_name, seeds) = scope(doc, table, group)?;
    let Shape::Points { points } = &patch.shape else {
        return Err("requires an explicit point patch".into());
    };

    let empty = BTreeSet::new();
    let patch_protected = protected.get(patch_name).unwrap_or(&empty);
    let graph = graph::build(patch, &seeds, patch_protected, f64::from(control.radius))?;
    let updates = transport::warp(points, &graph, control.delta)?;
    if seeds.iter().any(|id| !updates.contains_key(id)) {
        return Err("surface flow did not move all selected points".into());
    }
    if updates.keys().any(|id| patch_protected.contains(id)) {
        return Err("surface flow modified a protected point".into());
    }

    let structural = match max_strain {
        Some(limit) => Some(structure::check(patch, &graph, &updates, limit)?),
        None => None,
    };

    let (births, skipped_material_edges) = refine::plan(
        patch,
        &graph,
        &updates,
        f64::from(control.spacing),
        Some(&table.revision),
    )?;

    let limits = VoxletLimits::default();
    if points.len().saturating_add(births.len()) > limits.max_surfel_points_per_asset {
        return Err("surface flow refinement exceeds particle budget".into());
    }

    let changed_particles = updates.len();
    let followers = changed_particles - seeds.len();
    let added_points = births.len();

    let op_count = added_points
        .checked_mul(2)
        .and_then(|n| n.checked_add(changed_particles))
        .ok_or("combined edit payloads exceed the workspace budget")?;
    let fixed_op_bytes = std::mem::size_of::<Edit>()
        .saturating_add(table.part.len())
        .saturating_add(patch_name.len());
    let mut remaining = limits.max_uncompressed_bytes;
    charge_edit_bytes(&mut remaining, op_count.saturating_mul(fixed_op_bytes))?;
    let mut ops = Vec::with_capacity(op_count);

    // Emit RefineEdge ops first so the compiler computes rest midpoints from unmodified
    // source geometry and records parent lineage before any point coordinates move.
    for birth in &births {
        let var_bytes = birth
            .id
            .len()
            .saturating_add(birth.parents[0].len())
            .saturating_add(birth.parents[1].len());
        charge_edit_bytes(&mut remaining, var_bytes)?;
        ops.push(Edit {
            part: table.part.clone(),
            change: Change::RefineEdge {
                patch: patch_name.to_owned(),
                point_id: birth.id.clone(),
                parents: birth.parents.clone(),
            },
        });
    }

    let point_updates = updates
        .into_iter()
        .chain(births.into_iter().map(|birth| (birth.id, birth.point)));
    for (point_id, point) in point_updates {
        charge_edit_bytes(&mut remaining, point_id.len())?;
        ops.push(Edit {
            part: table.part.clone(),
            change: Change::UpdatePoint {
                patch: patch_name.to_owned(),
                point_id,
                point,
            },
        });
    }

    let mut stats = json!({
        "followers": followers,
        "added_points": added_points,
        "skipped_material_edges": skipped_material_edges,
    });
    if let Some(report) = structural {
        stats["checked_links"] = json!(report.checked_links);
        stats["max_observed_strain"] = json!(report.max_observed_strain);
    }
    Ok((
        Mutation {
            rep: table.surface.clone(),
            ops,
        },
        changed_particles,
        stats,
    ))
}
