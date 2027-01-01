//! Compatibility and overlap checks for cross-action identity matching.
use crate::identity::{impact, named, Bindings, Group, Links, NamedTarget, Selection, Table};
use voxlet_compiler::entity::{Compilation, Document};

/// Return all confirmed peers that share the exact same physical surface region as `target`,
/// rejecting any drawing alias or partial/incompatible surface overlap.
pub(super) fn existing(
    doc: &Document,
    build: &Compilation,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
) -> Result<Vec<NamedTarget>, String> {
    let (drawing_aliases, surface_aliases) =
        impact::aliases(doc, bindings, target, table, &selected.group);
    if !drawing_aliases.is_empty() {
        return Err(format!(
            "cannot match identity for {}/{}: target has drawing aliases ({})",
            target.name,
            target.group,
            named::format_aliases(&drawing_aliases)
        ));
    }
    if surface_aliases.is_empty() {
        return Ok(Vec::new());
    }
    if selected.group.particles.is_empty() {
        return Err("seed target has no surface particles".into());
    }

    let matches_seed = named::same_particle_set(&selected.group.particles);
    for alias in &surface_aliases {
        let (alias_table, _) = named::resolve_target(doc, build, bindings, alias)?;
        if alias_table.part != table.part
            || alias_table.pixels != table.pixels
            || alias_table.surface != table.surface
        {
            return Err(format!(
                "surface alias {}/{} is incompatible with {}/{}",
                alias.name, alias.group, target.name, target.group
            ));
        }
        let (_, index) = named::lookup_group(bindings, alias)?;
        let Links::Groups { groups } = &alias_table.links else {
            return Err("persisted identity tables must use explicit groups".into());
        };
        let alias_group = &groups[index];
        if !matches_seed(&alias_group.particles) {
            return Err(format!(
                "surface alias {}/{} does not match the exact particle set of {}/{}",
                alias.name, alias.group, target.name, target.group
            ));
        }
        if impact::has_drawing_overlap(doc, bindings, alias, alias_table, alias_group) {
            return Err(format!(
                "surface alias {}/{} has drawing aliases",
                alias.name, alias.group
            ));
        }
    }

    Ok(surface_aliases)
}

/// Whether a proposed new target overlaps any confirmed drawing binding on the same effective beat.
pub(super) fn overlaps(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    group: &Group,
) -> bool {
    impact::has_drawing_overlap(doc, bindings, target, table, group)
}
