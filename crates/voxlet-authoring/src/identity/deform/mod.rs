//! Coordination for guarded static rest-pose identity deformation across 2D drawing and 3D surface domains.
mod drawing;
mod surface;

use super::{DrawingDeform, Selection, SurfaceDeform, Table};
use crate::{guard::Mutation, shape_math::form::FormTrace};
use voxlet_compiler::entity::{Document, Lock, REST};

pub(super) type Plan = (Vec<Mutation>, Vec<FormTrace>, usize, usize);

/// Plan a static rest-pose deformation for one confirmed identity group.
/// Callers validate binding pins, non-empty controls, and cross-slot aliases before invoking this coordinator.
pub(super) fn plan(
    doc: &Document,
    table: &Table,
    selected: &Selection,
    drawing: Option<&DrawingDeform>,
    surface: Option<&SurfaceDeform>,
) -> Result<Plan, String> {
    if table.action != REST || table.beat != 0 {
        return Err(format!("identity deform requires static {REST} beat 0"));
    }
    let part = doc.parts.get(&table.part).ok_or("unknown part")?;
    for field in [Lock::Shape, Lock::Color] {
        if part.locked.contains(&field) {
            return Err(format!("{}: locked {field:?}", table.part));
        }
    }

    let mut changes = Vec::new();
    let mut traces = Vec::new();
    let mut changed_cells = 0;
    let mut changed_particles = 0;

    // Drawing mutation must sit at ordinal 0 to match its FormTrace provenance.
    if let Some(control) = drawing {
        let (mutation, trace, changed) = drawing::plan(doc, table, &selected.group, control)?;
        changes.push(mutation);
        traces.push(trace);
        changed_cells = changed;
    }

    if let Some(control) = surface {
        let (mutation, changed) = surface::plan(doc, table, &selected.group, control)?;
        changes.push(mutation);
        changed_particles = changed;
    }

    Ok((changes, traces, changed_cells, changed_particles))
}
