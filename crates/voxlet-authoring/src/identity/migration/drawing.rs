use super::{Issue, Links, Origin, Table};
use crate::{guard::Mutation, shape_math::form::FormTrace};
use std::{collections::HashMap, mem::size_of};
use voxlet_compiler::{
    entity::{Change, Document, DrawingChange, DrawingEdit, Representation, REST},
    pipelines::sprite::parts::PngTile,
};
use voxlet_format::{LayerSampling, VoxletLimits};

pub(in crate::identity) fn same_beat(
    doc: &Document,
    table: &Table,
    action: &str,
    beat: usize,
) -> bool {
    table.action == action
        && (beat == table.beat
            || doc
                .actions
                .get(action)
                .is_some_and(|a| a.sampled_beat(beat) == a.sampled_beat(table.beat)))
}

fn live_tile<'a>(
    doc: &'a Document,
    t: &Table,
) -> Option<([u16; 2], LayerSampling, &'a str, &'a PngTile)> {
    let Representation::Pixels(art) = doc.representations.get(&t.pixels)? else {
        return None;
    };
    let live = art.live.as_ref()?;
    let layer = live.layers.iter().find(|l| l.part == t.part)?;
    let (id, _) = layer.editable_tile(&doc.actions, &t.action, t.beat).ok()?;
    Some((art.canvas, layer.sampling, id, live.tiles.get(id)?))
}

enum EditMatch<'a> {
    None,
    Replace(usize, &'a Mutation, &'a DrawingEdit, &'a PngTile),
    Unsupported,
}

fn classify_edits<'a>(doc: &Document, t: &Table, changes: &'a [Mutation]) -> EditMatch<'a> {
    let mut matched = EditMatch::None;
    for (ordinal, mutation) in changes.iter().enumerate() {
        if mutation.rep != t.pixels {
            continue;
        }
        for edit in mutation.ops.iter().filter(|e| e.part == t.part) {
            let affects = match &edit.change {
                Change::EditDrawing(d) => {
                    same_beat(doc, t, &d.action, d.beat)
                        && matches!(&d.change, DrawingChange::Replace { .. })
                }
                Change::Animate {
                    action,
                    keys: Some(_),
                    ..
                } => action == &t.action,
                // Legacy glyph edits can remove and recreate a cell in one batch; PaintCells keeps occupancy.
                Change::PaintPixel { action, beat, .. }
                | Change::RecolorVisible { action, beat, .. } => same_beat(doc, t, action, *beat),
                _ => false,
            };
            if !affects {
                continue;
            }
            matched = match (matched, &edit.change) {
                (
                    EditMatch::None,
                    Change::EditDrawing(
                        d @ DrawingEdit {
                            change: DrawingChange::Replace { drawing },
                            ..
                        },
                    ),
                ) if mutation.ops.len() == 1
                    && t.action == REST
                    && t.beat == 0
                    && d.action == REST
                    && d.beat == 0 =>
                {
                    EditMatch::Replace(ordinal, mutation, d, drawing)
                }
                _ => EditMatch::Unsupported,
            };
        }
    }
    matched
}

fn charge(remaining: &mut usize, bytes: usize) -> Result<(), String> {
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or("drawing remap exceeds workspace budget")?;
    Ok(())
}

fn remap_groups(
    t: &mut Table,
    sampling: LayerSampling,
    old: ([u16; 2], &PngTile),
    new: ([u16; 2], &PngTile),
    mutation: &Mutation,
    trace: &FormTrace,
    issues: &mut Vec<Issue>,
) -> Result<(), String> {
    let Links::Groups { groups } = &mut t.links else {
        unreachable!("remap_groups requires explicit groups");
    };
    let mut remaining = VoxletLimits::default().max_uncompressed_bytes;
    let (old_w, old_h, old_bytes) = old.1.rgba(old.0)?;
    let cell_count: usize = groups.iter().map(|g| g.cells.len()).sum();
    charge(
        &mut remaining,
        cell_count.saturating_mul(size_of::<([u16; 2], ([u8; 4], usize, bool))>()),
    )?;
    let mut selected = HashMap::with_capacity(cell_count);
    let old_pixels = old_bytes.as_chunks::<4>().0;
    for (group_idx, group) in groups.iter().enumerate() {
        for &cell in &group.cells {
            if u32::from(cell[0]) >= old_w || u32::from(cell[1]) >= old_h {
                return Err("identity pixel outside source drawing".into());
            }
            let px = old_pixels[usize::from(cell[1]) * old_w as usize + usize::from(cell[0])];
            if px[3] == 0 {
                return Err("identity pixel is transparent in source drawing".into());
            }
            if selected.insert(cell, (px, group_idx, false)).is_some() {
                return Err("duplicate identity or cell binding".into());
            }
        }
    }
    drop(old_bytes);

    let rows = trace.verified_rows(&t.revision, old.1, mutation)?;
    let coverage = sampling == LayerSampling::Linear;
    if rows.is_coverage() != coverage {
        return Err("form trace sampling mismatch".into());
    }
    let (new_w, new_h, new_bytes) = new.1.rgba(new.0)?;
    if !rows.matches(old.1.origin, [old_w, old_h], new.1.origin, [new_w, new_h]) {
        return Err("form trace dimensions mismatch".into());
    }
    charge(
        &mut remaining,
        groups.len().saturating_mul(size_of::<Vec<[u16; 2]>>()),
    )?;
    let mut remapped: Vec<Vec<[u16; 2]>> = vec![Vec::new(); groups.len()];
    for (y, row) in new_bytes
        .as_chunks::<4>()
        .0
        .chunks_exact(new_w as usize)
        .enumerate()
    {
        for (x, &new_px) in row.iter().enumerate() {
            if new_px[3] == 0 {
                continue;
            }
            let dst = [x as u16, y as u16];
            if coverage {
                let mut owner: Option<usize> = None;
                let mut saw_unbound = false;
                let mut any = false;
                for src in rows.contributors(dst) {
                    any = true;
                    match selected.get_mut(&src) {
                        Some((_, group_idx, seen)) => {
                            if saw_unbound || owner.is_some_and(|prev| prev != *group_idx) {
                                issues.push(Issue::scope("drawing_mixed_ownership"));
                                return Ok(());
                            }
                            owner = Some(*group_idx);
                            *seen = true;
                        }
                        None => {
                            if owner.is_some() {
                                issues.push(Issue::scope("drawing_mixed_ownership"));
                                return Ok(());
                            }
                            saw_unbound = true;
                        }
                    }
                }
                if !any {
                    return Err("form trace pixel mismatch".into());
                }
                if let Some(group_idx) = owner {
                    charge(&mut remaining, size_of::<[u16; 2]>())?;
                    remapped[group_idx].push(dst);
                }
            } else {
                let Some(src) = rows.source(dst) else {
                    continue;
                };
                let Some((old_px, group_idx, seen)) = selected.get_mut(&src) else {
                    continue;
                };
                if new_px != *old_px {
                    return Err("form trace pixel mismatch".into());
                }
                *seen = true;
                charge(&mut remaining, size_of::<[u16; 2]>())?;
                remapped[*group_idx].push(dst);
            }
        }
    }
    if selected.values().any(|&(_, _, seen)| !seen) {
        issues.push(Issue::scope("drawing_address_lost"));
        return Ok(());
    }
    for (group, cells) in groups.iter_mut().zip(remapped) {
        group.cells = cells;
    }
    Ok(())
}

pub(super) fn check(
    t: &mut Table,
    doc: &Document,
    candidate: &Document,
    origin: &Origin<'_>,
    issues: &mut Vec<Issue>,
    form_traces: &[FormTrace],
) -> Result<(), String> {
    let changed = match origin {
        Origin::Import { .. } => None,
        Origin::Edits(changes) => match classify_edits(doc, t, changes) {
            EditMatch::None => Some(false),
            EditMatch::Unsupported => Some(true),
            EditMatch::Replace(ordinal, mutation, edit, drawing) => {
                let mut traces = form_traces.iter().filter(|tr| tr.mutation() == ordinal);
                let old = live_tile(doc, t).filter(|l| l.2 == edit.expected_tile);
                let new = old.and_then(|old| {
                    live_tile(candidate, t).filter(|l| {
                        l.1 == old.1
                            && l.2 == edit.tile
                            && l.3.origin == drawing.origin
                            && l.3.png == drawing.png
                    })
                });
                if let (true, Some(trace), None, Some(old), Some(new)) = (
                    matches!(t.links, Links::Groups { .. }),
                    traces.next(),
                    traces.next(),
                    old,
                    new,
                ) {
                    return remap_groups(
                        t,
                        old.1,
                        (old.0, old.3),
                        (new.0, new.3),
                        mutation,
                        trace,
                        issues,
                    );
                }
                Some(true)
            }
        },
    };
    let cells: Vec<_> = match &t.links {
        Links::Grid { .. } => Vec::new(),
        Links::Groups { groups } => groups
            .iter()
            .flat_map(|g| g.cells.iter().copied())
            .collect(),
    };
    let validate = |s: &Document| s.source_cells(&t.pixels, &t.part, &t.action, t.beat, &cells);
    validate(doc)?;
    if validate(candidate).is_err() {
        issues.push(Issue::scope("drawing_address_lost"));
        return Ok(());
    }
    let changed = match changed {
        Some(changed) => changed,
        None => {
            crate::digest(&doc.representations[&t.pixels])?
                != crate::digest(&candidate.representations[&t.pixels])?
        }
    };
    if changed {
        issues.push(Issue::scope("drawing_correspondence_required"));
    }
    Ok(())
}
