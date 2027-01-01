//! Collect confirmed addresses pinned against local flow edits.
use crate::{
    identity::{migration, Bindings, Links, NamedTarget, Table},
    playback::Particle,
    shape_math::charge_edit_bytes,
};
use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    mem::size_of,
};
use voxlet_compiler::entity::Document;
use voxlet_format::VoxletLimits;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Protection {
    pub(super) cells: BTreeSet<[u16; 2]>,
    pub(super) particles: BTreeMap<String, BTreeSet<String>>,
}

/// Collect all confirmed sibling and cross-slot addresses on the same part that
/// must remain pinned while flowing `target` in the requested `(drawing, surface)` domains.
pub(super) fn collect(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    domains: (bool, bool),
) -> Result<Protection, String> {
    let excluded = BTreeSet::from([(target.name.as_str(), target.group.as_str())]);
    collect_many(doc, bindings, &excluded, table, domains)
}

/// Collect all confirmed sibling and cross-slot addresses on the same part that
/// must remain pinned while flowing `excluded` `(table_name, group_id)` targets
/// in the requested `(drawing, surface)` domains.
pub(super) fn collect_many(
    doc: &Document,
    bindings: &Bindings,
    excluded: &BTreeSet<(&str, &str)>,
    table: &Table,
    domains: (bool, bool),
) -> Result<Protection, String> {
    let (want_drawing, want_surface) = domains;
    let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
    let mut protection = Protection::default();

    for (name, other) in &bindings.tables {
        if other.part != table.part {
            continue;
        }
        let pin_cells = want_drawing
            && other.pixels == table.pixels
            && migration::same_beat(doc, table, &other.action, other.beat);
        let pin_particles = want_surface && other.surface == table.surface;
        if !pin_cells && !pin_particles {
            continue;
        }
        let Links::Groups { groups } = &other.links else {
            return Err("persisted identity tables must use explicit groups".into());
        };
        for group in groups {
            if excluded.contains(&(name.as_str(), group.id.as_str())) {
                continue;
            }
            if pin_cells {
                for &cell in &group.cells {
                    if protection.cells.insert(cell) {
                        charge_edit_bytes(&mut remaining, size_of::<[u16; 2]>())?;
                    }
                }
            }
            if pin_particles {
                for particle in &group.particles {
                    // Procedural samples cannot coexist with named points on a patch.
                    let Particle::Point { patch, point_id } = particle else {
                        continue;
                    };
                    insert_particle(&mut protection.particles, patch, point_id, &mut remaining)?;
                }
            }
        }
    }

    Ok(protection)
}

fn insert_particle(
    particles: &mut BTreeMap<String, BTreeSet<String>>,
    patch: &str,
    point_id: &str,
    remaining: &mut usize,
) -> Result<(), String> {
    let points = match particles.entry(patch.to_owned()) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            let entry_bytes = size_of::<String>()
                .saturating_add(size_of::<BTreeSet<String>>())
                .saturating_add(patch.len());
            charge_edit_bytes(remaining, entry_bytes)?;
            entry.insert(BTreeSet::new())
        }
    };
    if points.insert(point_id.to_owned()) {
        charge_edit_bytes(
            remaining,
            size_of::<String>().saturating_add(point_id.len()),
        )?;
    }
    Ok(())
}
