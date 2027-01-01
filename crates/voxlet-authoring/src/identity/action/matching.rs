//! Exact local-motif matching between two tile-local drawings of the same part.

use std::collections::{btree_map::Entry, BTreeMap, HashMap};
use std::mem::size_of;
use voxlet_compiler::entity::SourceDrawing;

pub(super) type MatchOutcome = Result<(&'static str, [i32; 2]), &'static str>;

struct Stencil {
    visible: Vec<([i32; 2], [u8; 4])>,
    transparent: Vec<[i32; 2]>,
    colors: Vec<([u8; 4], usize)>,
    must_fit_min: [i32; 2],
    must_fit_max: [i32; 2],
}

enum SearchResult {
    None,
    Unique([i32; 2]),
    Ambiguous,
}

/// Locate the selected `cells` from `source` on `dest` using shared drawing identity
/// or a bidirectionally unique exact 1-cell Chebyshev-halo RGBA motif under translation.
pub(super) fn locate(
    source: &SourceDrawing,
    dest: &SourceDrawing,
    cells: &[[u16; 2]],
    remaining: &mut usize,
) -> Result<MatchOutcome, String> {
    let source_dims = drawing_dims(source)?;
    let dest_dims = drawing_dims(dest)?;
    if cells.is_empty() {
        return Err("source cell selection must not be empty".into());
    }
    debit(remaining, cells.len())?;
    for &[x, y] in cells {
        if usize::from(x) >= source.width || usize::from(y) >= source.height {
            return Err("source cell coordinate is out of bounds".into());
        }
    }

    if source.frame == dest.frame {
        return Ok(Ok(("shared_frame", [0, 0])));
    }
    if source.tile.is_some() && source.tile == dest.tile {
        return Ok(Ok(("shared_tile", [0, 0])));
    }

    let Some(stencil) = build_stencil(source, cells, remaining)? else {
        return Ok(Err("insufficient_context"));
    };
    let offset = match search_target(dest, dest_dims, &stencil, false, remaining)? {
        SearchResult::None => return Ok(Err("no_match")),
        SearchResult::Ambiguous => return Ok(Err("ambiguous")),
        SearchResult::Unique(offset) => offset,
    };
    match search_target(source, source_dims, &stencil, true, remaining)? {
        SearchResult::None => Ok(Ok(("unique_patch", offset))),
        SearchResult::Unique(_) | SearchResult::Ambiguous => Ok(Err("ambiguous")),
    }
}

#[inline]
fn debit(remaining: &mut usize, work: usize) -> Result<(), String> {
    *remaining = remaining.checked_sub(work).ok_or_else(|| {
        "identity action matching exceeded the comparison work budget".to_string()
    })?;
    Ok(())
}

fn drawing_dims(drawing: &SourceDrawing) -> Result<(i32, i32), String> {
    let expected = drawing
        .width
        .checked_mul(drawing.height)
        .ok_or("source drawing dimensions overflow")?;
    if drawing.pixels.len() != expected {
        return Err("source drawing pixel buffer does not match dimensions".into());
    }
    let width = i32::try_from(drawing.width)
        .map_err(|_| "source drawing width exceeds supported bounds".to_string())?;
    let height = i32::try_from(drawing.height)
        .map_err(|_| "source drawing height exceeds supported bounds".to_string())?;
    Ok((width, height))
}

#[inline]
fn sample(drawing: &SourceDrawing, x: i32, y: i32) -> Option<[u8; 4]> {
    if x < 0 || y < 0 {
        return None;
    }
    let (ux, uy) = (x as usize, y as usize);
    if ux >= drawing.width || uy >= drawing.height {
        return None;
    }
    let px = drawing.pixels[uy * drawing.width + ux];
    (px[3] != 0).then_some(px)
}

fn build_stencil(
    source: &SourceDrawing,
    cells: &[[u16; 2]],
    remaining: &mut usize,
) -> Result<Option<Stencil>, String> {
    let halo_work = cells
        .len()
        .checked_mul(9)
        .ok_or("source cell selection is too large")?;
    debit(remaining, halo_work.saturating_mul(size_of::<[i32; 2]>()))?;

    let mut must_fit_min = [i32::MAX, i32::MAX];
    let mut must_fit_max = [i32::MIN, i32::MIN];
    let mut coords = Vec::with_capacity(halo_work);
    for &[cx, cy] in cells {
        let (x, y) = (i32::from(cx), i32::from(cy));
        must_fit_min[0] = must_fit_min[0].min(x);
        must_fit_min[1] = must_fit_min[1].min(y);
        must_fit_max[0] = must_fit_max[0].max(x);
        must_fit_max[1] = must_fit_max[1].max(y);
        for dy in -1..=1 {
            for dx in -1..=1 {
                coords.push([x + dx, y + dy]);
            }
        }
    }
    coords.sort_unstable();
    coords.dedup();

    let mut visible = Vec::new();
    let mut transparent = Vec::new();
    let mut color_counts: BTreeMap<[u8; 4], usize> = BTreeMap::new();
    for [x, y] in coords {
        if let Some(rgba) = sample(source, x, y) {
            must_fit_min[0] = must_fit_min[0].min(x);
            must_fit_min[1] = must_fit_min[1].min(y);
            must_fit_max[0] = must_fit_max[0].max(x);
            must_fit_max[1] = must_fit_max[1].max(y);
            debit(remaining, size_of::<([i32; 2], [u8; 4])>())?;
            visible.push(([x, y], rgba));
            match color_counts.entry(rgba) {
                Entry::Occupied(mut entry) => *entry.get_mut() += 1,
                Entry::Vacant(entry) => {
                    debit(remaining, size_of::<([u8; 4], usize)>())?;
                    entry.insert(1);
                }
            }
        } else {
            debit(remaining, size_of::<[i32; 2]>())?;
            transparent.push([x, y]);
        }
    }

    if visible.len() < 2 || color_counts.len() < 2 {
        return Ok(None);
    }
    debit(
        remaining,
        color_counts
            .len()
            .saturating_mul(size_of::<([u8; 4], usize)>()),
    )?;

    Ok(Some(Stencil {
        visible,
        transparent,
        colors: color_counts.into_iter().collect(),
        must_fit_min,
        must_fit_max,
    }))
}

fn search_target(
    target: &SourceDrawing,
    target_dims: (i32, i32),
    stencil: &Stencil,
    exclude_zero: bool,
    remaining: &mut usize,
) -> Result<SearchResult, String> {
    let span_x = stencil.must_fit_max[0] - stencil.must_fit_min[0] + 1;
    let span_y = stencil.must_fit_max[1] - stencil.must_fit_min[1] + 1;
    if span_x > target_dims.0 || span_y > target_dims.1 {
        return Ok(SearchResult::None);
    }

    // Count occurrences of motif colors in target to pick the rarest anchor color.
    let count_work = target.pixels.len().saturating_add(
        stencil
            .colors
            .len()
            .saturating_mul(size_of::<([u8; 4], usize)>()),
    );
    debit(remaining, count_work)?;
    let mut counts: HashMap<[u8; 4], usize> = HashMap::with_capacity(stencil.colors.len());
    for &(rgba, _) in &stencil.colors {
        counts.insert(rgba, 0);
    }
    for &px in &target.pixels {
        if px[3] == 0 {
            continue;
        }
        if let Some(count) = counts.get_mut(&px) {
            *count += 1;
        }
    }

    let mut best_color = stencil.colors[0].0;
    let mut best_count = usize::MAX;
    for &(rgba, motif_count) in &stencil.colors {
        let target_count = counts[&rgba];
        if target_count < motif_count {
            return Ok(SearchResult::None);
        }
        // On source, a non-zero translation of any non-empty finite color set requires strictly more pixels.
        if exclude_zero && target_count == motif_count {
            return Ok(SearchResult::None);
        }
        if target_count < best_count {
            best_count = target_count;
            best_color = rgba;
        }
    }

    let anchor_idx = stencil
        .visible
        .iter()
        .position(|&(_, rgba)| rgba == best_color)
        .ok_or("missing anchor pixel in stencil")?;
    let witness_idx = stencil
        .visible
        .iter()
        .position(|&(_, rgba)| rgba != best_color)
        .ok_or("missing secondary color pixel in stencil")?;
    let (anchor_pos, anchor_rgba) = stencil.visible[anchor_idx];

    let tx_min = anchor_pos[0] - stencil.must_fit_min[0];
    let tx_max = target_dims.0 - 1 - (stencil.must_fit_max[0] - anchor_pos[0]);
    let ty_min = anchor_pos[1] - stencil.must_fit_min[1];
    let ty_max = target_dims.1 - 1 - (stencil.must_fit_max[1] - anchor_pos[1]);
    if tx_min > tx_max || ty_min > ty_max {
        return Ok(SearchResult::None);
    }

    let scan_w = usize::try_from(tx_max - tx_min + 1)
        .map_err(|_| "invalid anchor scan width".to_string())?;
    let scan_h = usize::try_from(ty_max - ty_min + 1)
        .map_err(|_| "invalid anchor scan height".to_string())?;
    let scan_work = scan_w
        .checked_mul(scan_h)
        .ok_or("anchor scan area overflow")?;
    debit(remaining, scan_work)?;

    let mut found = None;
    for ty in ty_min..=ty_max {
        let row = (ty as usize) * target.width;
        for tx in tx_min..=tx_max {
            if target.pixels[row + (tx as usize)] != anchor_rgba {
                continue;
            }
            let offset = [tx - anchor_pos[0], ty - anchor_pos[1]];
            if exclude_zero && offset == [0, 0] {
                continue;
            }
            if !matches_at(target, stencil, anchor_idx, witness_idx, offset, remaining)? {
                continue;
            }
            if exclude_zero || found.is_some() {
                return Ok(SearchResult::Ambiguous);
            }
            found = Some(offset);
        }
    }

    Ok(found.map_or(SearchResult::None, SearchResult::Unique))
}

fn matches_at(
    target: &SourceDrawing,
    stencil: &Stencil,
    anchor_idx: usize,
    witness_idx: usize,
    offset: [i32; 2],
    remaining: &mut usize,
) -> Result<bool, String> {
    let (wpos, wrgba) = stencil.visible[witness_idx];
    debit(remaining, 1)?;
    let wx = (wpos[0] + offset[0]) as usize;
    let wy = (wpos[1] + offset[1]) as usize;
    if target.pixels[wy * target.width + wx] != wrgba {
        return Ok(false);
    }

    for (idx, &(pos, rgba)) in stencil.visible.iter().enumerate() {
        if idx == anchor_idx || idx == witness_idx {
            continue;
        }
        debit(remaining, 1)?;
        let x = (pos[0] + offset[0]) as usize;
        let y = (pos[1] + offset[1]) as usize;
        if target.pixels[y * target.width + x] != rgba {
            return Ok(false);
        }
    }

    for &pos in &stencil.transparent {
        debit(remaining, 1)?;
        let Some(x) = pos[0].checked_add(offset[0]) else {
            continue;
        };
        let Some(y) = pos[1].checked_add(offset[1]) else {
            continue;
        };
        if sample(target, x, y).is_some() {
            return Ok(false);
        }
    }

    Ok(true)
}

#[cfg(test)]
mod tests;
