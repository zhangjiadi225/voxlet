//! Guarded multi-member rest-pose coordinated flow across 2D drawing and 3D surface domains.
use crate::{
    identity::{
        named, Bindings, CoordinateSurface, DrawingFlow, Group, Links, NamedTarget, Selection,
        Table,
    },
    playback::Particle,
    shape_math::charge_edit_bytes,
};
use serde_json::{json, Map, Value};
use std::{collections::BTreeSet, mem::size_of};
use voxlet_compiler::entity::{Compilation, Document, Lock, REST};
use voxlet_format::VoxletLimits;

/// Plan a coordinated static rest-pose flow edit across one primary target and
/// one or more distinct confirmed member targets without merging identities.
#[allow(clippy::too_many_arguments)]
pub(in crate::identity) fn plan(
    doc: &Document,
    build: &Compilation,
    bindings: &Bindings,
    target: &NamedTarget,
    table: &Table,
    selected: &Selection,
    members: &[NamedTarget],
    drawing: Option<&DrawingFlow>,
    surface: Option<&CoordinateSurface>,
) -> Result<super::Plan, String> {
    let domains = (drawing.is_some(), surface.is_some());
    if !domains.0 && !domains.1 {
        return Err("coordinate edit requires at least one of drawing or surface".into());
    }
    if members.is_empty() {
        return Err("coordinate edit requires at least one additional member".into());
    }

    if table.action != REST || table.beat != 0 {
        return Err(format!("identity coordinate requires static {REST} beat 0"));
    }
    let part = doc.parts.get(&table.part).ok_or("unknown part")?;
    for field in [Lock::Shape, Lock::Color] {
        if part.locked.contains(&field) {
            return Err(format!("{}: locked {field:?}", table.part));
        }
    }

    if let Some(control) = drawing {
        super::validate_drawing(control)?;
    }
    if let Some(control) = surface {
        super::validate_surface_controls(
            "coordinate",
            control.delta,
            control.radius,
            control.spacing,
            true,
        )?;
        if !control.max_strain.is_finite() || !(0.0..=1.0).contains(&control.max_strain) {
            return Err("surface coordinate max_strain must be finite and in 0..=1".into());
        }
    }

    let total_groups: usize = bindings
        .tables
        .values()
        .map(|slot| match &slot.links {
            Links::Groups { groups } => groups.len(),
            Links::Grid { .. } => 0,
        })
        .sum();
    if members.len() > total_groups {
        return Err("coordinate edit exceeds available confirmed targets".into());
    }

    let mut excluded = BTreeSet::new();
    excluded.insert((target.name.as_str(), target.group.as_str()));
    for member in members {
        if !excluded.insert((member.name.as_str(), member.group.as_str())) {
            return Err(format!(
                "duplicate coordinate target {}/{}",
                member.name, member.group
            ));
        }
    }

    named::check_domain_edit(
        "coordinate",
        domains,
        doc,
        bindings,
        target,
        table,
        &selected.group,
    )?;

    let mut union = UnionBuilder::new();
    union.add(&selected.group, domains)?;

    for member in members {
        let (member_table, member_selected) = named::resolve_target(doc, build, bindings, member)?;
        if member_table.action != REST || member_table.beat != 0 {
            return Err(format!("identity coordinate requires static {REST} beat 0"));
        }
        if member_table.part != table.part {
            return Err("coordinate members must belong to the same part".into());
        }
        if member_table.pixels != table.pixels || member_table.surface != table.surface {
            return Err(
                "coordinate members must use the same pixel and surface representations".into(),
            );
        }
        named::check_domain_edit(
            "coordinate",
            domains,
            doc,
            bindings,
            member,
            member_table,
            &member_selected.group,
        )?;
        union.add(&member_selected.group, domains)?;
    }

    let scratch = union.finish(selected.group.id.clone());
    let protected = super::protect::collect_many(doc, bindings, &excluded, table, domains)?;

    let mut changes = Vec::new();
    let mut traces = Vec::new();
    let mut changed_cells = 0;
    let mut changed_particles = 0;
    let mut stats = Map::new();
    stats.insert("members".into(), json!(members));

    // Drawing mutation must sit at ordinal 0 to match its FormTrace provenance.
    if let Some(control) = drawing {
        let (mutation, trace, changed, drawing_stats) =
            super::drawing::plan(doc, table, &scratch, control, &protected.cells)?;
        changes.push(mutation);
        traces.push(trace);
        changed_cells = changed;
        stats.insert("drawing".into(), drawing_stats);
    }

    if let Some(control) = surface {
        let (mutation, changed, surface_stats) =
            super::surface::coordinate(doc, table, &scratch, control, &protected.particles)?;
        changes.push(mutation);
        changed_particles = changed;
        stats.insert("surface".into(), surface_stats);
    }

    Ok((
        changes,
        traces,
        changed_cells,
        changed_particles,
        Value::Object(stats),
    ))
}

struct UnionBuilder {
    remaining: usize,
    seen_cells: BTreeSet<[u16; 2]>,
    cells: Vec<[u16; 2]>,
    patch: Option<String>,
    seen_points: BTreeSet<String>,
    particles: Vec<Particle>,
}

impl UnionBuilder {
    fn new() -> Self {
        Self {
            remaining: VoxletLimits::default().max_uncompressed_bytes,
            seen_cells: BTreeSet::new(),
            cells: Vec::new(),
            patch: None,
            seen_points: BTreeSet::new(),
            particles: Vec::new(),
        }
    }

    fn add(&mut self, group: &Group, domains: (bool, bool)) -> Result<(), String> {
        let (want_drawing, want_surface) = domains;
        if want_drawing {
            for &cell in &group.cells {
                if !self.seen_cells.insert(cell) {
                    return Err("coordinate drawing targets must have disjoint cells".into());
                }
                charge_edit_bytes(&mut self.remaining, size_of::<[u16; 2]>().saturating_mul(2))?;
                self.cells.push(cell);
            }
        }
        if want_surface {
            for particle in &group.particles {
                let Particle::Point { patch, point_id } = particle else {
                    return Err("surface coordinate only supports named points".into());
                };
                match &self.patch {
                    Some(expected) if expected != patch => {
                        return Err(
                            "surface coordinate requires all selected points on one patch".into(),
                        );
                    }
                    None => {
                        charge_edit_bytes(&mut self.remaining, patch.len())?;
                        self.patch = Some(patch.clone());
                    }
                    Some(_) => {}
                }
                if !self.seen_points.insert(point_id.clone()) {
                    return Err("coordinate surface targets must have disjoint points".into());
                }
                charge_edit_bytes(
                    &mut self.remaining,
                    size_of::<Particle>()
                        .saturating_add(size_of::<String>())
                        .saturating_add(patch.len())
                        .saturating_add(point_id.len().saturating_mul(2)),
                )?;
                self.particles.push(particle.clone());
            }
        }
        Ok(())
    }

    fn finish(self, id: String) -> Group {
        Group {
            id,
            cells: self.cells,
            particles: self.particles,
        }
    }
}
