use super::{migration, named, Bindings, Group, Links, NamedTarget};
use std::collections::BTreeSet;
use voxlet_compiler::entity::{Compilation, Document};

impl Bindings {
    /// Replace one confirmed target group in place with an explicit disjoint cover.
    pub(crate) fn partition(
        &mut self,
        identity_id: &str,
        target: &NamedTarget,
        groups: &[Group],
        doc: &Document,
        build: &Compilation,
    ) -> Result<(), String> {
        named::check_pin(doc, build, Some(self), identity_id)?;
        let (table, index) = named::lookup_group(self, target)?;
        if groups.len() < 2 {
            return Err("identity partition requires at least two groups".into());
        }
        Links::validate_groups(groups)?;

        let mut next_table = table.clone();
        let Links::Groups { groups: existing } = &mut next_table.links else {
            return Err("persisted identity tables must use explicit groups".into());
        };

        check_cover(&existing[index], groups)?;

        existing.splice(index..=index, groups.iter().cloned());
        self.save(target.name.clone(), next_table, doc, build)
    }
}

fn check_cover(old: &Group, groups: &[Group]) -> Result<(), String> {
    let old_cells: BTreeSet<[u16; 2]> = old.cells.iter().copied().collect();
    let new_cells: BTreeSet<[u16; 2]> = groups
        .iter()
        .flat_map(|group| group.cells.iter().copied())
        .collect();
    if new_cells != old_cells {
        return Err("identity partition groups must form an exact cover of target cells".into());
    }

    let old_particles: BTreeSet<_> = old
        .particles
        .iter()
        .map(migration::particle_address)
        .collect();
    let new_particles: BTreeSet<_> = groups
        .iter()
        .flat_map(|group| group.particles.iter().map(migration::particle_address))
        .collect();
    if new_particles != old_particles {
        return Err(
            "identity partition groups must form an exact cover of target particles".into(),
        );
    }

    Ok(())
}
