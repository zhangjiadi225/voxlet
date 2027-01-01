//! Named identity planning and source verification for world asset batches.
use super::super::WorldIdentity;
use crate::{guard::Mutation, identity::Bindings, shape_math::form::FormTrace};
use serde_json::Value;
use voxlet_compiler::entity::{Compilation, Document};

pub(super) fn check_source_rep(
    bindings: Option<&Bindings>,
    generation: usize,
    source_alias: &str,
    rep: &str,
    spec: &WorldIdentity,
) -> Result<(), String> {
    if spec.base_generation != generation {
        return Err("stale base_generation".into());
    }
    if let Some(table) = bindings.and_then(|bindings| bindings.tables.get(&spec.target.name)) {
        if table.pixels != rep && table.surface != rep {
            return Err(format!(
                "{source_alias}: identity binding {} does not match pinned representation {rep}",
                spec.target.name
            ));
        }
    }
    Ok(())
}

pub(super) fn plan_for_source(
    doc: &Document,
    base: &Compilation,
    bindings: Option<&Bindings>,
    spec: &WorldIdentity,
) -> Result<(Vec<Mutation>, Value, Vec<FormTrace>), String> {
    crate::identity::plan_edit(
        doc,
        base,
        bindings,
        &spec.identity_id,
        &spec.target,
        &spec.edit,
    )
}

pub(super) fn plan_checked(
    doc: &Document,
    base: &Compilation,
    bindings: Option<&Bindings>,
    spec: &WorldIdentity,
    expected: &[Mutation],
) -> Result<Vec<FormTrace>, String> {
    let (planned, _, traces) = plan_for_source(doc, base, bindings, spec)?;
    if crate::digest(&planned)? != crate::digest(&expected)? {
        return Err("stored batch operations differ from planned identity edit".into());
    }
    Ok(traces)
}
