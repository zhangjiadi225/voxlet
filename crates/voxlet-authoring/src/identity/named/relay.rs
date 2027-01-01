//! Cross-action color relay across confirmed targets sharing one physical surface region.
use super::{format_aliases, resolve_target, NamedTarget};
use crate::{
    guard::Mutation,
    identity::{impact, migration, surface, Bindings, Selection, Table},
    playback::Particle,
    shape_math::charge_edit_bytes,
};
use serde_json::{json, Value};
use std::{collections::BTreeSet, mem::size_of};
use voxlet_compiler::{
    entity::{Change, Compilation, Document, Edit, Lock},
    pipelines::surface::Material,
};
use voxlet_format::VoxletLimits;

/// Plan a cross-action color relay across the primary target and distinct confirmed members
/// that share the exact same physical particle set on different effective drawing beats.
#[allow(clippy::too_many_arguments)]
pub(super) fn plan(
    doc: &Document,
    build: &Compilation,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
    members: &[NamedTarget],
    rgb: [u8; 3],
) -> Result<(Vec<Mutation>, usize, usize, Value), String> {
    if members.is_empty() {
        return Err("relay edit requires at least one additional member".into());
    }
    let part = doc.parts.get(&table.part).ok_or("unknown part")?;
    if part.locked.contains(&Lock::Color) {
        return Err(format!("{}: Color is locked", table.part));
    }
    if selected.group.cells.is_empty() || selected.group.particles.is_empty() {
        return Err("relay requires nonempty pixel and surface selections".into());
    }

    let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
    let mut participants = BTreeSet::from([(target.name.as_str(), target.group.as_str())]);
    let mut seen_beats = BTreeSet::from([effective_beat(doc, table)]);
    let mut resolved: Vec<(&Table, Selection)> =
        Vec::with_capacity(members.len().min(bindings.tables.len()));

    for member in members {
        if !participants.insert((member.name.as_str(), member.group.as_str())) {
            return Err(format!(
                "duplicate relay member {}/{}",
                member.name, member.group
            ));
        }
        let (member_table, member_selected) = resolve_target(doc, build, bindings, member)?;
        if member_table.part != table.part {
            return Err("relay members must belong to the same part".into());
        }
        if member_table.pixels != table.pixels || member_table.surface != table.surface {
            return Err(
                "relay members must share the same pixel and surface representations".into(),
            );
        }
        if member_selected.group.cells.is_empty() || member_selected.group.particles.is_empty() {
            return Err("relay requires nonempty pixel and surface selections".into());
        }

        if !seen_beats.insert(effective_beat(doc, member_table)) {
            return Err(format!(
                "relay members must target distinct effective drawing beats ({}/{} duplicates {} beat {})",
                member.name, member.group, member_table.action, member_table.beat
            ));
        }

        let selection_bytes =
            member_selected
                .group
                .cells
                .len()
                .saturating_mul(size_of::<[u16; 2]>())
                .saturating_add(
                    member_selected
                        .rgba
                        .len()
                        .saturating_mul(size_of::<[u8; 4]>()),
                )
                .saturating_add(
                    member_selected.group.particles.len().saturating_mul(
                        size_of::<Particle>().saturating_add(size_of::<Material>()),
                    ),
                );
        charge_edit_bytes(&mut remaining, selection_bytes)?;
        resolved.push((member_table, member_selected));
    }

    check_matching_particles(
        std::iter::once(selected).chain(resolved.iter().map(|(_, s)| s)),
        &mut remaining,
    )?;

    // Reject any drawing overlap or non-participant surface overlap (even partial).
    for (member_target, member_table, member_selected) in std::iter::once((target, table, selected))
        .chain(members.iter().zip(&resolved).map(|(m, (t, s))| (m, *t, s)))
    {
        check_aliases(
            doc,
            bindings,
            member_target,
            member_table,
            member_selected,
            &participants,
        )?;
    }

    let mut pixel_ops = Vec::new();
    let mut changed_cells = 0usize;
    let mut drawings_changed = 0usize;

    for (member_table, member_selected) in
        std::iter::once((table, selected)).chain(resolved.iter().map(|(t, s)| (*t, s)))
    {
        let drawing_changed = member_selected
            .rgba
            .iter()
            .filter(|rgba| rgba[..3] != rgb)
            .count();
        if drawing_changed == 0 {
            continue;
        }
        let op_bytes = size_of::<Edit>()
            .saturating_add(member_table.part.len())
            .saturating_add(member_table.action.len())
            .saturating_add(
                member_selected
                    .group
                    .cells
                    .len()
                    .saturating_mul(size_of::<[u16; 2]>()),
            );
        charge_edit_bytes(&mut remaining, op_bytes)?;
        changed_cells += drawing_changed;
        drawings_changed += 1;
        pixel_ops.push(Edit {
            part: member_table.part.clone(),
            change: Change::PaintCells {
                action: member_table.action.clone(),
                beat: member_table.beat,
                cells: member_selected.group.cells.clone(),
                rgb,
            },
        });
    }

    let surface_ops = surface::paint(table, &selected.group.particles, &selected.materials, rgb);
    let changed_particles = selected
        .materials
        .iter()
        .filter(|material| material.rgb != rgb)
        .count();

    let mut changes = Vec::new();
    if !pixel_ops.is_empty() {
        changes.push(Mutation {
            rep: table.pixels.clone(),
            ops: pixel_ops,
        });
    }
    if !surface_ops.is_empty() {
        let surface_bytes = surface_ops
            .len()
            .saturating_mul(size_of::<Edit>().saturating_add(table.part.len()))
            .saturating_add(
                selected
                    .group
                    .particles
                    .len()
                    .saturating_mul(size_of::<Particle>()),
            );
        charge_edit_bytes(&mut remaining, surface_bytes)?;
        changes.push(Mutation {
            rep: table.surface.clone(),
            ops: surface_ops,
        });
    }
    if changes.is_empty() {
        return Err("identity already has the requested color".into());
    }

    let summary = json!({
        "members": members,
        "drawings_changed": drawings_changed,
    });
    Ok((changes, changed_cells, changed_particles, summary))
}

fn effective_beat<'a>(doc: &Document, table: &'a Table) -> (&'a str, usize) {
    let beat = doc
        .actions
        .get(&table.action)
        .map_or(table.beat, |action| action.sampled_beat(table.beat));
    (table.action.as_str(), beat)
}

fn check_matching_particles<'a>(
    mut selections: impl Iterator<Item = &'a Selection>,
    remaining: &mut usize,
) -> Result<(), String> {
    let Some(primary) = selections.next() else {
        return Err("relay requires a nonempty particle set".into());
    };
    let primary = &primary.group.particles;
    // Charge for the primary address set plus one comparison set in flight.
    charge_edit_bytes(
        remaining,
        primary
            .len()
            .saturating_mul(2)
            .saturating_mul(size_of::<Particle>()),
    )?;
    let expected: BTreeSet<_> = primary.iter().map(migration::particle_address).collect();
    if expected.is_empty() {
        return Err("relay requires a nonempty particle set".into());
    }
    for other in selections {
        if other.group.particles.len() != expected.len() {
            return Err("relay members must bind the exact same physical particle set".into());
        }
        let actual: BTreeSet<_> = other
            .group
            .particles
            .iter()
            .map(migration::particle_address)
            .collect();
        if actual != expected {
            return Err("relay members must bind the exact same physical particle set".into());
        }
    }
    Ok(())
}

fn check_aliases(
    doc: &Document,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
    participants: &BTreeSet<(&str, &str)>,
) -> Result<(), String> {
    let (drawing_aliases, mut surface_aliases) =
        impact::aliases(doc, bindings, target, table, &selected.group);
    if !drawing_aliases.is_empty() {
        return Err(format!(
            "cannot relay drawing for {}/{}: target aliases another confirmed binding ({})",
            target.name,
            target.group,
            format_aliases(&drawing_aliases)
        ));
    }
    surface_aliases
        .retain(|alias| !participants.contains(&(alias.name.as_str(), alias.group.as_str())));
    if !surface_aliases.is_empty() {
        return Err(format!(
            "cannot relay surface for {}/{}: target aliases a non-participant binding ({})",
            target.name,
            target.group,
            format_aliases(&surface_aliases)
        ));
    }
    Ok(())
}
