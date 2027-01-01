//! Optional continuous transport pass before adaptive surface topology edits.
use super::super::{graph, refine, transport};
use super::Workspace;
use crate::identity::SurfaceAdapt;

/// Apply the optional continuous warp and rest-edge midpoint preservation before topology passes.
pub(super) fn apply(work: &mut Workspace, control: &SurfaceAdapt) -> Result<(), String> {
    if !control.delta.iter().all(|v| v.is_finite()) {
        return Err("surface adapt requires a finite delta".into());
    }
    if control.delta.iter().all(|&v| v == 0.0) {
        return Ok(());
    }

    let graph = graph::build(
        &work.patch,
        &work.seeds,
        &work.pinned,
        f64::from(control.radius),
    )?;
    let updates = transport::warp(work.points(), &graph, control.delta)?;
    if work.seeds.iter().any(|id| !updates.contains_key(id)) {
        return Err("surface adapt did not move all selected points".into());
    }
    if updates.keys().any(|id| work.pinned.contains(id)) {
        return Err("surface adapt modified a protected point".into());
    }

    let (births, _) = refine::plan(
        &work.patch,
        &graph,
        &updates,
        1.5 * f64::from(control.spacing),
        None,
    )?;

    // Insert source midpoints before moving endpoints so rest geometry and parent lineage
    // match the unmodified patch.
    let mut born = Vec::with_capacity(births.len());
    for birth in births {
        let rest = work
            .patch
            .edge_midpoint(&birth.parents[0], &birth.parents[1])?;
        let id = work.birth(birth.parents, None, rest)?;
        born.push((id, birth.point));
    }

    for (id, point) in updates {
        work.update(id, point)?;
    }

    for (id, point) in born {
        work.position_birth(id, point)?;
    }

    Ok(())
}
