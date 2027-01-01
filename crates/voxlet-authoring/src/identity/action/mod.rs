//! Cross-action identity matching and atomic linking from one accepted binding.
mod aliases;
mod matching;

use super::{bindings, named, Bindings, Group, Links, NamedTarget, Selection, Table};
use crate::{playback::Particle, shape_math::charge_edit_bytes};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, mem::size_of};
use voxlet_compiler::entity::{Compilation, Document, Representation, SourceDrawing, REST};
use voxlet_format::VoxletLimits;

const MATCH_DIGEST_VERSION: u32 = 1;

/// Request to match one confirmed binding group across target animation action beats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionMatch {
    pub identity_id: String,
    pub target: NamedTarget,
    pub destinations: Vec<ActionDestination>,
}

/// One destination binding slot and animation beat to derive from the seed binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionDestination {
    pub name: String,
    pub action: String,
    pub beat: usize,
}

#[derive(Serialize)]
struct MatchOutcome<'a> {
    #[serde(flatten)]
    dest: &'a ActionDestination,
    group: &'a str,
    #[serde(flatten)]
    detail: MatchDetail,
}

#[derive(Serialize)]
#[serde(untagged)]
enum MatchDetail {
    Matched {
        method: &'static str,
        offset: [i32; 2],
    },
    Failed {
        reason: &'static str,
    },
}

struct Preflight<'a> {
    bindings: &'a Bindings,
    table: &'a Table,
    selected: Selection,
    existing: Vec<NamedTarget>,
}

struct MatchContext<'a> {
    doc: &'a Document,
    bindings: &'a Bindings,
    table: &'a Table,
    group: &'a Group,
    source: SourceDrawing,
    table_header_bytes: usize,
    particle_bytes: usize,
    overlap_scan_work: usize,
}

struct MatchPlan<'a> {
    ready: bool,
    match_id: String,
    outcomes: Vec<MatchOutcome<'a>>,
    members: Vec<NamedTarget>,
    additions: Vec<(String, Table)>,
}

impl ActionMatch {
    /// Inspect cross-action match readiness without modifying accepted bindings.
    pub(crate) fn inspect(
        &self,
        doc: &Document,
        build: &Compilation,
        bindings: Option<&Bindings>,
    ) -> Result<Value, String> {
        let plan = self.plan(doc, build, bindings)?;
        Ok(json!({
            "entity_id": doc.entity_id,
            "revision": build.revision(),
            "identity_id": self.identity_id,
            "target": self.target,
            "ready": plan.ready,
            "match_id": plan.match_id,
            "matches": plan.outcomes,
            "members": plan.members,
        }))
    }

    /// Recompute the exact match plan and atomically link all derived bindings.
    pub(crate) fn apply(
        &self,
        doc: &Document,
        build: &Compilation,
        bindings: &Bindings,
        match_id: &str,
    ) -> Result<Bindings, String> {
        let plan = self.plan(doc, build, Some(bindings))?;
        if !plan.ready {
            return Err("identity action match is not ready to link".into());
        }
        if match_id.trim().is_empty() || plan.match_id != match_id {
            return Err("stale or mismatched match_id".into());
        }
        bindings.linked(plan.additions, doc, build)
    }

    fn preflight<'a>(
        &self,
        doc: &Document,
        build: &Compilation,
        bindings: Option<&'a Bindings>,
        remaining: &mut usize,
    ) -> Result<Preflight<'a>, String> {
        let (bindings, _) = named::check_pin(doc, build, bindings, &self.identity_id)?;
        let (table, selected) = named::resolve_target(doc, build, bindings, &self.target)?;
        if self.destinations.is_empty() {
            return Err("identity action match requires at least one destination".into());
        }

        let existing = aliases::existing(doc, build, bindings, &self.target, table, &selected)?;
        let mut seen_beats = BTreeSet::from([effective_beat(doc, &table.action, table.beat)?]);
        for member in &existing {
            let member_table = bindings
                .tables
                .get(&member.name)
                .ok_or_else(|| format!("unknown identity binding {}", member.name))?;
            if !seen_beats.insert(effective_beat(
                doc,
                &member_table.action,
                member_table.beat,
            )?) {
                return Err(format!(
                    "existing alias {}/{} duplicates effective drawing beat {} beat {}",
                    member.name, member.group, member_table.action, member_table.beat
                ));
            }
            charge_edit_bytes(
                remaining,
                saturating_sum([
                    size_of::<NamedTarget>(),
                    member.name.len(),
                    member.group.len(),
                ]),
            )?;
        }

        let mut seen_names = BTreeSet::new();
        for dest in &self.destinations {
            bindings::check_name(&dest.name)?;
            if !seen_names.insert(dest.name.as_str()) {
                return Err(format!("duplicate destination binding name {}", dest.name));
            }
            if bindings.tables.contains_key(&dest.name) {
                return Err(format!("identity binding {} already exists", dest.name));
            }
            if bindings.pending.contains_key(&dest.name) {
                return Err(format!(
                    "identity binding {} is pending confirmation",
                    dest.name
                ));
            }
            if !seen_beats.insert(effective_beat(doc, &dest.action, dest.beat)?) {
                return Err(format!(
                    "destination {} duplicates effective drawing beat {} beat {}",
                    dest.name, dest.action, dest.beat
                ));
            }
            // Charge result payload bytes for every destination, including missing/ambiguous ones.
            charge_edit_bytes(
                remaining,
                saturating_sum([
                    size_of::<MatchOutcome<'_>>(),
                    size_of::<NamedTarget>(),
                    dest.name.len().saturating_mul(2),
                    dest.action.len(),
                    self.target.group.len().saturating_mul(2),
                ]),
            )?;
        }

        Ok(Preflight {
            bindings,
            table,
            selected,
            existing,
        })
    }

    fn plan<'a>(
        &'a self,
        doc: &Document,
        build: &Compilation,
        bindings: Option<&Bindings>,
    ) -> Result<MatchPlan<'a>, String> {
        let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
        let preflight = self.preflight(doc, build, bindings, &mut remaining)?;
        let (table, group) = (preflight.table, &preflight.selected.group);

        let source = doc.source_drawing(&table.pixels, &table.part, &table.action, table.beat)?;
        charge_edit_bytes(
            &mut remaining,
            source.pixels.len().saturating_mul(size_of::<[u8; 4]>()),
        )?;

        let ctx = MatchContext {
            doc,
            bindings: preflight.bindings,
            table,
            group,
            source,
            table_header_bytes: saturating_sum([
                size_of::<Table>(),
                size_of::<Group>(),
                table.entity_id.len(),
                table.revision.len(),
                table.part.len(),
                table.pixels.len(),
                table.surface.len(),
                group.id.len(),
            ]),
            particle_bytes: saturating_sum(group.particles.iter().map(particle_size_bytes)),
            overlap_scan_work: overlap_scan_work(preflight.bindings, table),
        };

        let mut ready = true;
        let mut outcomes = Vec::with_capacity(self.destinations.len());
        let mut additions = Vec::new();
        for dest in &self.destinations {
            let (detail, dest_table) = match_destination(&ctx, dest, ready, &mut remaining)?;
            if matches!(detail, MatchDetail::Failed { .. }) {
                ready = false;
                additions.clear();
            } else if let Some(dest_table) = dest_table {
                additions.push((dest.name.clone(), dest_table));
            }
            outcomes.push(MatchOutcome {
                dest,
                group: &self.target.group,
                detail,
            });
        }

        let members = if ready {
            let mut members = preflight.existing;
            members.reserve(self.destinations.len());
            members.extend(self.destinations.iter().map(|dest| NamedTarget {
                name: dest.name.clone(),
                group: self.target.group.clone(),
            }));
            members
        } else {
            Vec::new()
        };

        // Prior binding id, revision, request, outcomes (group + offset), and members pin additions.
        let match_id = crate::digest(&(
            MATCH_DIGEST_VERSION,
            &doc.entity_id,
            build.revision(),
            &self.identity_id,
            self,
            ready,
            &outcomes,
            &members,
        ))?;

        Ok(MatchPlan {
            ready,
            match_id,
            outcomes,
            members,
            additions,
        })
    }
}

fn match_destination(
    ctx: &MatchContext<'_>,
    dest: &ActionDestination,
    keep_table: bool,
    remaining: &mut usize,
) -> Result<(MatchDetail, Option<Table>), String> {
    let fail = |reason| Ok((MatchDetail::Failed { reason }, None));
    let t = ctx.table;
    let dest_drawing = match ctx
        .doc
        .source_drawing(&t.pixels, &t.part, &dest.action, dest.beat)
    {
        Ok(drawing) => drawing,
        Err(_) if is_hidden(ctx.doc, &t.pixels, &t.part, &dest.action, dest.beat) => {
            return fail("hidden");
        }
        Err(err) => return Err(err),
    };
    charge_edit_bytes(
        remaining,
        dest_drawing
            .pixels
            .len()
            .saturating_mul(size_of::<[u8; 4]>()),
    )?;

    let (method, offset) =
        match matching::locate(&ctx.source, &dest_drawing, &ctx.group.cells, remaining)? {
            Ok(found) => found,
            Err(reason) => return fail(reason),
        };
    let translated = match translate_cells(&ctx.group.cells, offset, &dest_drawing) {
        Ok(cells) => cells,
        Err(reason) => return fail(reason),
    };

    charge_edit_bytes(
        remaining,
        saturating_sum([
            ctx.table_header_bytes,
            dest.name.len(),
            dest.action.len(),
            translated.len().saturating_mul(size_of::<[u16; 2]>()),
            ctx.overlap_scan_work,
            translated.len(),
        ]),
    )?;

    let mut dest_group = Group {
        id: ctx.group.id.clone(),
        cells: translated,
        particles: Vec::new(),
    };
    let mut dest_table = Table {
        entity_id: t.entity_id.clone(),
        revision: t.revision.clone(),
        part: t.part.clone(),
        pixels: t.pixels.clone(),
        surface: t.surface.clone(),
        action: dest.action.clone(),
        beat: dest.beat,
        links: Links::Groups { groups: Vec::new() },
    };
    let dest_target = NamedTarget {
        name: dest.name.clone(),
        group: ctx.group.id.clone(),
    };
    if aliases::overlaps(
        ctx.doc,
        ctx.bindings,
        &dest_target,
        &dest_table,
        &dest_group,
    ) {
        return fail("conflict");
    }

    let table = if keep_table {
        charge_edit_bytes(remaining, ctx.particle_bytes)?;
        dest_group.particles = ctx.group.particles.clone();
        dest_table.links = Links::Groups {
            groups: vec![dest_group],
        };
        Some(dest_table)
    } else {
        None
    };
    Ok((MatchDetail::Matched { method, offset }, table))
}

fn overlap_scan_work(bindings: &Bindings, table: &Table) -> usize {
    bindings
        .tables
        .values()
        .fold(bindings.tables.len(), |acc, other| {
            if other.part != table.part || other.pixels != table.pixels {
                return acc;
            }
            let Links::Groups { groups } = &other.links else {
                return acc;
            };
            groups.iter().fold(acc, |acc, g| {
                acc.saturating_add(1).saturating_add(g.cells.len())
            })
        })
}

fn saturating_sum(values: impl IntoIterator<Item = usize>) -> usize {
    values.into_iter().fold(0usize, usize::saturating_add)
}

fn effective_beat<'a>(
    doc: &Document,
    action: &'a str,
    beat: usize,
) -> Result<(&'a str, usize), String> {
    if action == REST {
        if beat != 0 {
            return Err(format!("{REST} only has beat 0"));
        }
        return Ok((REST, 0));
    }
    let clip = doc
        .actions
        .get(action)
        .ok_or_else(|| format!("unknown action {action}"))?;
    if beat >= clip.beats_ms.len() {
        return Err(format!("invalid beat {beat} for action {action}"));
    }
    Ok((action, clip.sampled_beat(beat)))
}

fn is_hidden(doc: &Document, rep: &str, part: &str, action: &str, beat: usize) -> bool {
    let Some(Representation::Pixels(art)) = doc.representations.get(rep) else {
        return false;
    };
    if let Some(live) = &art.live {
        return live
            .layers
            .iter()
            .find(|layer| layer.part == part)
            .and_then(|layer| layer.keys.get(action))
            .and_then(|keys| keys.get(beat))
            .is_some_and(|key| key.hidden);
    }
    let mut layers = art.layers.iter().filter(|layer| layer.part == part);
    let Some(layer) = layers.next() else {
        return false;
    };
    if layers.next().is_some() {
        return false;
    }
    layer
        .keys
        .get(action)
        .and_then(|keys| keys.get(beat))
        .is_some_and(|key| key.hidden)
}

fn translate_cells(
    cells: &[[u16; 2]],
    offset: [i32; 2],
    dest: &SourceDrawing,
) -> Result<Vec<[u16; 2]>, &'static str> {
    cells
        .iter()
        .map(|&[x, y]| {
            let ux = i32::from(x)
                .checked_add(offset[0])
                .and_then(|v| usize::try_from(v).ok())
                .ok_or("no_match")?;
            let uy = i32::from(y)
                .checked_add(offset[1])
                .and_then(|v| usize::try_from(v).ok())
                .ok_or("no_match")?;
            if ux >= dest.width || uy >= dest.height {
                return Err("no_match");
            }
            let idx = uy
                .checked_mul(dest.width)
                .and_then(|r| r.checked_add(ux))
                .ok_or("no_match")?;
            if dest.pixels.get(idx).copied().ok_or("no_match")?[3] == 0 {
                return Err("no_match");
            }
            Ok([
                u16::try_from(ux).map_err(|_| "no_match")?,
                u16::try_from(uy).map_err(|_| "no_match")?,
            ])
        })
        .collect()
}

fn particle_size_bytes(particle: &Particle) -> usize {
    let extra = match particle {
        Particle::Point { patch, point_id } => patch.len().saturating_add(point_id.len()),
        Particle::Sample { patch, .. } => patch.len(),
    };
    size_of::<Particle>().saturating_add(extra)
}
