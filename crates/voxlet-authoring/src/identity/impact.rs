use super::{migration, Bindings, Group, Links, NamedTarget, Selection, Table};
use crate::playback::Particle;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use voxlet_compiler::entity::Document;

struct Scope<'a> {
    doc: &'a Document,
    bindings: &'a Bindings,
    target: &'a NamedTarget,
    table: &'a Table,
}

impl<'a> Scope<'a> {
    fn visit_overlaps(
        &self,
        cells: impl IntoIterator<Item = [u16; 2]>,
        particles: impl IntoIterator<Item = &'a Particle>,
        mut on_hit: impl FnMut(&str, &str, bool, bool),
    ) {
        let tables = &self.bindings.tables;
        // Return before allocating sets when no other confirmed slot exists; a proposed slot
        // name is not in `tables`, so a single existing table is still checked against it.
        if tables.is_empty() || (tables.len() == 1 && tables.contains_key(&self.target.name)) {
            return;
        }
        let cells: BTreeSet<[u16; 2]> = cells.into_iter().collect();
        let particles: BTreeSet<_> = particles
            .into_iter()
            .map(migration::particle_address)
            .collect();
        if cells.is_empty() && particles.is_empty() {
            return;
        }

        for (name, other) in &self.bindings.tables {
            // Groups within the same confirmed binding slot are disjoint by validation.
            if *name == self.target.name || other.part != self.table.part {
                continue;
            }
            let check_cells = !cells.is_empty()
                && other.pixels == self.table.pixels
                && migration::same_beat(self.doc, self.table, &other.action, other.beat);
            let check_particles = !particles.is_empty() && other.surface == self.table.surface;
            if !check_cells && !check_particles {
                continue;
            }
            let Links::Groups { groups } = &other.links else {
                continue;
            };
            for group in groups {
                let hits_cells = check_cells && group.cells.iter().any(|cell| cells.contains(cell));
                let hits_particles = check_particles
                    && group
                        .particles
                        .iter()
                        .any(|particle| particles.contains(&migration::particle_address(particle)));
                if hits_cells || hits_particles {
                    on_hit(name, &group.id, hits_cells, hits_particles);
                }
            }
        }
    }
}

/// Other confirmed groups whose bound 2D or 3D addresses actually change under this paint.
pub(super) fn also_affected(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
    rgb: [u8; 3],
) -> Vec<NamedTarget> {
    let mut affected = Vec::new();
    let scope = Scope {
        doc,
        bindings,
        target,
        table,
    };
    scope.visit_overlaps(
        selected
            .group
            .cells
            .iter()
            .zip(&selected.rgba)
            .filter(|(_, rgba)| rgba[..3] != rgb)
            .map(|(&cell, _)| cell),
        selected
            .group
            .particles
            .iter()
            .zip(&selected.materials)
            .filter(|(_, material)| material.rgb != rgb)
            .map(|(particle, _)| particle),
        |name, group, _, _| {
            affected.push(NamedTarget {
                name: name.to_owned(),
                group: group.to_owned(),
            });
        },
    );
    affected
}

/// Other confirmed groups sharing any bound 2D cell or 3D particle address,
/// reported separately for drawing and surface domains.
pub(super) fn aliases(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    group: &Group,
) -> (Vec<NamedTarget>, Vec<NamedTarget>) {
    let mut drawing = Vec::new();
    let mut surface = Vec::new();
    let scope = Scope {
        doc,
        bindings,
        target,
        table,
    };
    scope.visit_overlaps(
        group.cells.iter().copied(),
        group.particles.iter(),
        |name, group_id, hits_cells, hits_particles| {
            if hits_cells {
                drawing.push(NamedTarget {
                    name: name.to_owned(),
                    group: group_id.to_owned(),
                });
            }
            if hits_particles {
                surface.push(NamedTarget {
                    name: name.to_owned(),
                    group: group_id.to_owned(),
                });
            }
        },
    );
    (drawing, surface)
}

/// Whether any other confirmed group shares a bound 2D cell on the same effective drawing beat.
pub(super) fn has_drawing_overlap(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    group: &Group,
) -> bool {
    let mut found = false;
    let scope = Scope {
        doc,
        bindings,
        target,
        table,
    };
    scope.visit_overlaps(
        group.cells.iter().copied(),
        std::iter::empty(),
        |_, _, hits_cells, _| {
            if hits_cells {
                found = true;
            }
        },
    );
    found
}

/// Partition metadata for focused catalog inspection: tile-local cell bounds and domain aliases.
pub(super) fn partition_info(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    group: &Group,
) -> Value {
    let (drawing_aliases, surface_aliases) = aliases(doc, bindings, target, table, group);
    json!({
        "cell_bounds": cell_bounds(&group.cells),
        "drawing_aliases": drawing_aliases,
        "surface_aliases": surface_aliases,
    })
}

fn cell_bounds(cells: &[[u16; 2]]) -> [u32; 4] {
    let Some(&[first_x, first_y]) = cells.first() else {
        return [0, 0, 0, 0];
    };
    let (mut min_x, mut max_x) = (first_x, first_x);
    let (mut min_y, mut max_y) = (first_y, first_y);
    for &[x, y] in &cells[1..] {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }
    [
        u32::from(min_x),
        u32::from(min_y),
        u32::from(max_x) - u32::from(min_x) + 1,
        u32::from(max_y) - u32::from(min_y) + 1,
    ]
}
