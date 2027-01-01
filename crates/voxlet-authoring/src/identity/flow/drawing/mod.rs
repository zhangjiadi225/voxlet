//! Guarded continuous local 2D rest-tile flow for a confirmed identity group.
mod raster;

use crate::{
    guard::Mutation,
    identity::{DrawingFlow, Group, Table},
    shape_math::form::{FormTrace, NearestRows},
};
use serde_json::{json, Value};
use std::{collections::BTreeSet, mem::size_of};
use voxlet_compiler::{
    entity::{Change, Document, DrawingChange, DrawingEdit, Edit, Representation, REST},
    pipelines::sprite::parts::PngTile,
};
use voxlet_format::{LayerSampling, VoxletLimits};

const CORE: u8 = 1 << 0;
const PROTECTED: u8 = 1 << 1;
const SEEN: u8 = 1 << 2;
const BUDGET_ERR: &str = "drawing flow workspace exceeds byte budget";

fn cell_index(cell: [u16; 2], size: [u32; 2], label: &str) -> Result<usize, String> {
    if u32::from(cell[0]) >= size[0] || u32::from(cell[1]) >= size[1] {
        return Err(format!("{label} outside source drawing"));
    }
    Ok(usize::from(cell[1]) * size[0] as usize + usize::from(cell[0]))
}

pub(super) fn plan(
    doc: &Document,
    table: &Table,
    group: &Group,
    control: &DrawingFlow,
    protected: &BTreeSet<[u16; 2]>,
) -> Result<(Mutation, FormTrace, usize, Value), String> {
    let Some(Representation::Pixels(art)) = doc.representations.get(&table.pixels) else {
        return Err("drawing flow requires a pixel representation".into());
    };
    let live = art
        .live
        .as_ref()
        .ok_or("drawing flow requires live layers")?;
    let layer = live
        .layers
        .iter()
        .find(|l| l.part == table.part)
        .ok_or("missing live layer")?;
    if layer.sampling != LayerSampling::Nearest {
        return Err("drawing flow requires nearest layer sampling".into());
    }
    if layer.mask_only {
        return Err("drawing flow cannot edit a mask_only layer".into());
    }
    if live
        .layers
        .iter()
        .any(|l| l.mask.as_deref() == Some(table.part.as_str()))
    {
        return Err("drawing flow cannot edit a layer used as a mask".into());
    }
    let (expected_tile, _) = layer.editable_tile(&doc.actions, REST, 0)?;
    let old = live.tiles.get(expected_tile).ok_or("missing rest tile")?;
    let (old_w, old_h, old_bytes) = old.rgba(art.canvas)?;
    let old_pixels = old_bytes.as_chunks::<4>().0;
    let pixel_count = old_pixels.len();
    if group.cells.is_empty() {
        return Err("drawing flow requires at least one selected cell".into());
    }
    if group.cells.len() > pixel_count {
        return Err("selected cells exceed source drawing size".into());
    }

    let size = [old_w, old_h];
    let limit = VoxletLimits::default().max_uncompressed_bytes;
    // Peak during raster::warp: previous RGBA, flags, and raster workspace.
    let warp_peak = old_bytes
        .len()
        .saturating_add(pixel_count)
        .saturating_add(raster::workspace_bytes(size, group.cells.len()));
    // Fixed remap work: previous RGBA, flags, returned index map, and output RGBA.
    let remap_fixed = old_bytes
        .len()
        .saturating_add(pixel_count.saturating_mul(1 + size_of::<usize>() + 4));
    // Fixed encode/trace work: output RGBA (4) + PNG/inline (8+8) + NearestRows.
    let encode_fixed = pixel_count
        .saturating_mul(4 + 8 + 8)
        .saturating_add(NearestRows::rows_byte_cost(old_h as usize));
    if warp_peak.max(remap_fixed).max(encode_fixed) > limit {
        return Err(BUDGET_ERR.into());
    }

    let mut flags = vec![0u8; pixel_count];
    for &cell in protected {
        let idx = cell_index(cell, size, "protected cell")?;
        flags[idx] |= PROTECTED;
    }
    let mut core_cells = 0usize;
    for &cell in &group.cells {
        let idx = cell_index(cell, size, "selected cell")?;
        if old_pixels[idx][3] == 0 {
            return Err("selected cell is transparent in source drawing".into());
        }
        if flags[idx] & PROTECTED != 0 {
            return Err("selected cell overlaps a protected binding".into());
        }
        if flags[idx] & CORE == 0 {
            flags[idx] |= CORE;
            core_cells += 1;
        }
    }

    let map = raster::warp(size, old_pixels, &group.cells, protected, control)?;
    if map.len() != pixel_count {
        return Err("drawing flow warp returned mismatched pixel map".into());
    }

    let mut changed_cells = 0usize;
    for (dst_idx, &src_idx) in map.iter().enumerate() {
        if src_idx >= pixel_count {
            return Err("drawing flow warp source index out of bounds".into());
        }
        if dst_idx != src_idx {
            changed_cells += 1;
        }
    }
    if changed_cells == 0 {
        return Err("drawing flow moves no pixels".into());
    }

    let overrides_bytes = changed_cells.saturating_mul(size_of::<([u16; 2], [u16; 2])>());
    if remap_fixed
        .max(encode_fixed)
        .saturating_add(overrides_bytes)
        > limit
    {
        return Err(BUDGET_ERR.into());
    }

    let width = old_w as usize;
    let mut out_bytes = Vec::with_capacity(old_bytes.len());
    let mut overrides = Vec::with_capacity(changed_cells);
    let mut followers = 0usize;
    let mut resampled_cells = 0usize;
    let mut target_cells_after = 0usize;
    let mut seen_core = 0usize;
    let mut core_moved = false;
    let mut visual_change = false;

    for (dst_idx, &src_idx) in map.iter().enumerate() {
        let dst_flags = flags[dst_idx];
        let src_flags = flags[src_idx];
        let src_pixel = old_pixels[src_idx];
        if dst_idx != src_idx {
            if dst_flags & PROTECTED != 0 {
                return Err("drawing flow moved or overwrote a protected cell".into());
            }
            if src_flags & PROTECTED != 0 {
                return Err("drawing flow copied a protected cell".into());
            }
            let dst_pixel = old_pixels[dst_idx];
            if dst_pixel[3] == 0 || src_pixel[3] == 0 {
                return Err("drawing flow must stay within the existing opaque silhouette".into());
            }
            overrides.push((
                [(dst_idx % width) as u16, (dst_idx / width) as u16],
                [(src_idx % width) as u16, (src_idx / width) as u16],
            ));
            if src_flags & CORE != 0 {
                core_moved = true;
            } else {
                followers += 1;
            }
            if dst_pixel != src_pixel {
                visual_change = true;
            }
        }
        if src_flags & CORE != 0 {
            target_cells_after += 1;
        }
        if src_flags & SEEN != 0 {
            resampled_cells += 1;
        } else {
            flags[src_idx] |= SEEN;
            if src_flags & CORE != 0 {
                seen_core += 1;
            }
        }
        out_bytes.extend_from_slice(&src_pixel);
    }

    if !core_moved {
        return Err("drawing flow moves no selected pixels".into());
    }
    if seen_core != core_cells {
        return Err("drawing flow lost a selected cell".into());
    }
    if !visual_change {
        return Err("drawing flow produced an identical drawing".into());
    }

    drop(flags);
    drop(map);
    drop(old_bytes);

    let drawing = PngTile::from_rgba(old_w, old_h, &out_bytes, old.origin)?;
    drop(out_bytes);
    let tile = format!("flow_{}", crate::digest(&drawing)?);
    if tile == expected_tile
        || live.tiles.get(&tile).is_some_and(|existing| {
            existing.png != drawing.png || existing.origin != drawing.origin
        })
    {
        return Err("drawing flow cannot redefine an existing tile".into());
    }

    let mutation = Mutation {
        rep: table.pixels.clone(),
        ops: vec![Edit {
            part: table.part.clone(),
            change: Change::EditDrawing(DrawingEdit {
                action: REST.into(),
                beat: 0,
                expected_tile: expected_tile.into(),
                tile,
                change: DrawingChange::Replace { drawing },
            }),
        }],
    };
    let rows = NearestRows::resampled(old.origin, size, overrides)?;
    let trace = FormTrace::new(0, &table.revision, old, &mutation, rows)?;
    let stats = json!({
        "followers": followers,
        "resampled_cells": resampled_cells,
        "target_cells_after": target_cells_after,
    });
    Ok((mutation, trace, changed_cells, stats))
}
