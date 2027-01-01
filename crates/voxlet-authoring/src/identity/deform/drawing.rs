//! Exact nearest-neighbor 2D rest-tile deformation for a confirmed identity group.
use crate::{
    guard::Mutation,
    identity::{DrawingDeform, Group, Table},
    shape_math::form::{FormTrace, NearestRows},
};
use voxlet_compiler::{
    entity::{Change, Document, DrawingChange, DrawingEdit, Edit, Representation, REST},
    pipelines::sprite::parts::PngTile,
};
use voxlet_format::{LayerSampling, VoxletLimits};

fn shear_shift(shear_x: i32, offset: u16, span: u16) -> i64 {
    if shear_x == 0 || span == 0 {
        return 0;
    }
    let num = i64::from(shear_x) * i64::from(offset);
    let den = i64::from(span);
    // Exact integer rounding with ties away from zero.
    if num >= 0 {
        (num * 2 + den) / (den * 2)
    } else {
        -(((-num) * 2 + den) / (den * 2))
    }
}

fn row_span(
    cells: &[[u16; 2]],
    old_w: u32,
    old_h: u32,
    old_pixels: &[[u8; 4]],
) -> Result<(u16, u16), String> {
    let mut min_y = u16::MAX;
    let mut max_y = 0u16;
    for &[lx, ly] in cells {
        if u32::from(lx) >= old_w || u32::from(ly) >= old_h {
            return Err("selected cell outside source drawing".into());
        }
        let px = old_pixels[usize::from(ly) * old_w as usize + usize::from(lx)];
        if px[3] == 0 {
            return Err("selected cell is transparent in source drawing".into());
        }
        min_y = min_y.min(ly);
        max_y = max_y.max(ly);
    }
    Ok((min_y, max_y - min_y))
}

fn checked_destination(
    origin: [u16; 2],
    local: [u16; 2],
    control: &DrawingDeform,
    min_y: u16,
    span_y: u16,
    canvas: [u16; 2],
) -> Result<([u16; 2], bool), String> {
    let src_x = i64::from(origin[0]) + i64::from(local[0]);
    let src_y = i64::from(origin[1]) + i64::from(local[1]);
    // Per-row x translation is injective and y delta is constant across the group.
    let dx = i64::from(control.delta[0]) + shear_shift(control.shear_x, local[1] - min_y, span_y);
    let dy = i64::from(control.delta[1]);
    let dst_x = src_x + dx;
    let dst_y = src_y + dy;
    if dst_x < 0 || dst_y < 0 || dst_x >= i64::from(canvas[0]) || dst_y >= i64::from(canvas[1]) {
        return Err("drawing deform would clip selected pixels outside canvas".into());
    }
    Ok((
        [dst_x as u16, dst_y as u16],
        dst_x != src_x || dst_y != src_y,
    ))
}

fn copy_tile(out: &mut [u8], new_w: usize, old: &[u8], old_size: [usize; 2], shift: [usize; 2]) {
    let old_row_bytes = old_size[0] * 4;
    let new_row_bytes = new_w * 4;
    for y in 0..old_size[1] {
        let src_start = y * old_row_bytes;
        let dst_start = (y + shift[1]) * new_row_bytes + shift[0] * 4;
        out[dst_start..dst_start + old_row_bytes]
            .copy_from_slice(&old[src_start..src_start + old_row_bytes]);
    }
}

pub(super) fn plan(
    doc: &Document,
    table: &Table,
    group: &Group,
    control: &DrawingDeform,
) -> Result<(Mutation, FormTrace, usize), String> {
    let Some(Representation::Pixels(art)) = doc.representations.get(&table.pixels) else {
        return Err("drawing deform requires a pixel representation".into());
    };
    let live = art
        .live
        .as_ref()
        .ok_or("drawing deform requires live layers")?;
    let layer = live
        .layers
        .iter()
        .find(|l| l.part == table.part)
        .ok_or("missing live layer")?;
    if layer.sampling != LayerSampling::Nearest {
        return Err("drawing deform requires nearest layer sampling".into());
    }
    if layer.mask_only {
        return Err("drawing deform cannot edit a mask_only layer".into());
    }
    if live
        .layers
        .iter()
        .any(|l| l.mask.as_deref() == Some(table.part.as_str()))
    {
        return Err("drawing deform cannot edit a layer used as a mask".into());
    }
    let (expected_tile, _) = layer.editable_tile(&doc.actions, REST, 0)?;
    let old = live.tiles.get(expected_tile).ok_or("missing rest tile")?;
    let (old_w, old_h, old_bytes) = old.rgba(art.canvas)?;
    let old_pixels = old_bytes.as_chunks::<4>().0;
    if group.cells.is_empty() {
        return Err("drawing deform requires at least one selected cell".into());
    }
    if group.cells.len() > old_pixels.len() {
        return Err("selected cells exceed source drawing size".into());
    }

    let (min_y, span_y) = row_span(&group.cells, old_w, old_h, old_pixels)?;
    if span_y == 0 && control.shear_x != 0 {
        return Err("nonzero shear_x requires selected cells spanning multiple rows".into());
    }

    let budget_after_old = VoxletLimits::default()
        .max_uncompressed_bytes
        .checked_sub(old_bytes.len())
        .ok_or("drawing deform workspace exceeds byte budget")?;
    let max_pairs_bytes = group
        .cells
        .len()
        .checked_mul(std::mem::size_of::<([u16; 2], [u16; 2])>())
        .ok_or("drawing deform workspace exceeds byte budget")?;
    if max_pairs_bytes > budget_after_old {
        return Err("drawing deform workspace exceeds byte budget".into());
    }

    let old_min_x = u32::from(old.origin[0]);
    let old_min_y = u32::from(old.origin[1]);
    let mut new_min_x = old_min_x;
    let mut new_min_y = old_min_y;
    let mut new_max_x = old_min_x + old_w;
    let mut new_max_y = old_min_y + old_h;

    let mut moves = Vec::with_capacity(group.cells.len());
    for &src in &group.cells {
        let (dst, moved) =
            checked_destination(old.origin, src, control, min_y, span_y, art.canvas)?;
        if moved {
            let dst_x = u32::from(dst[0]);
            let dst_y = u32::from(dst[1]);
            new_min_x = new_min_x.min(dst_x);
            new_min_y = new_min_y.min(dst_y);
            new_max_x = new_max_x.max(dst_x + 1);
            new_max_y = new_max_y.max(dst_y + 1);
            moves.push((dst, src));
        }
    }
    if moves.is_empty() {
        return Err("drawing deform moves no selected pixels".into());
    }
    if moves.len() < moves.capacity() {
        moves.shrink_to_fit();
    }

    let new_origin = [new_min_x as u16, new_min_y as u16];
    let new_w = new_max_x - new_min_x;
    let new_h = new_max_y - new_min_y;
    let new_size = [new_w, new_h];

    let pixels = usize::try_from(new_w)
        .ok()
        .and_then(|w| usize::try_from(new_h).ok().and_then(|h| w.checked_mul(h)))
        .ok_or("drawing deform output exceeds addressable size")?;
    let pairs_bytes = moves
        .capacity()
        .checked_mul(std::mem::size_of::<([u16; 2], [u16; 2])>())
        .ok_or("drawing deform workspace exceeds byte budget")?;
    let remaining = budget_after_old
        .checked_sub(pairs_bytes)
        .ok_or("drawing deform workspace exceeds byte budget")?;
    // Reserve 4 bytes of output RGBA plus 8 each for PNG encoding and inline storage.
    if pixels > remaining / (4 + 8 + 8) {
        return Err("drawing deform workspace exceeds byte budget".into());
    }
    let out_len = pixels
        .checked_mul(4)
        .ok_or("drawing deform output exceeds addressable size")?;
    let mut out_bytes = vec![0u8; out_len];

    // Copy the entire old tile first so unselected, stationary, and transparent RGB bytes stay intact.
    let shift_x = usize::from(old.origin[0] - new_origin[0]);
    let shift_y = usize::from(old.origin[1] - new_origin[1]);
    copy_tile(
        &mut out_bytes,
        new_w as usize,
        &old_bytes,
        [old_w as usize, old_h as usize],
        [shift_x, shift_y],
    );
    // Clear only moved sources simultaneously to allow self-overlap while keeping stationary pixels intact.
    for &(_, src) in &moves {
        let offset =
            ((shift_y + usize::from(src[1])) * new_w as usize + shift_x + usize::from(src[0])) * 4;
        out_bytes[offset..offset + 4].fill(0);
    }
    // Rebase destinations to new tile coordinates and reject any nontransparent hit (including stationary selected).
    for (dst, src) in &mut moves {
        dst[0] -= new_origin[0];
        dst[1] -= new_origin[1];
        let offset = (usize::from(dst[1]) * new_w as usize + usize::from(dst[0])) * 4;
        if out_bytes[offset + 3] != 0 {
            return Err("drawing deform collides with a nontransparent pixel".into());
        }
        let rgba = old_pixels[usize::from(src[1]) * old_w as usize + usize::from(src[0])];
        out_bytes[offset..offset + 4].copy_from_slice(&rgba);
    }

    if new_origin == old.origin && new_size == [old_w, old_h] && out_bytes == old_bytes {
        return Err("drawing deform produced an identical drawing".into());
    }
    drop(old_bytes);

    let drawing = PngTile::from_rgba(new_w, new_h, &out_bytes, new_origin)?;
    let tile = format!("deform_{}", crate::digest(&drawing)?);
    if tile == expected_tile
        || live.tiles.get(&tile).is_some_and(|existing| {
            existing.png != drawing.png || existing.origin != drawing.origin
        })
    {
        return Err("drawing deform cannot redefine an existing tile".into());
    }
    let moved_count = moves.len();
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
    let rows = NearestRows::local_moves(old.origin, [old_w, old_h], new_origin, new_size, moves)?;
    let trace = FormTrace::new(0, &table.revision, old, &mutation, rows)?;
    Ok((mutation, trace, moved_count))
}

#[cfg(test)]
mod tests {
    use super::shear_shift;

    #[test]
    fn shear_shift_rounds_halves_away_from_zero_and_handles_i32_min() {
        assert_eq!(shear_shift(0, 1, 2), 0);
        assert_eq!(shear_shift(5, 0, 0), 0);
        assert_eq!(shear_shift(1, 1, 2), 1);
        assert_eq!(shear_shift(-1, 1, 2), -1);
        assert_eq!(shear_shift(3, 1, 2), 2);
        assert_eq!(shear_shift(-3, 1, 2), -2);
        assert_eq!(shear_shift(1, 1, 3), 0);
        assert_eq!(shear_shift(-1, 1, 3), 0);
        assert_eq!(shear_shift(2, 1, 3), 1);
        assert_eq!(shear_shift(-2, 1, 3), -1);
        assert_eq!(
            shear_shift(i32::MIN, u16::MAX, u16::MAX),
            i64::from(i32::MIN)
        );
        assert_eq!(shear_shift(i32::MIN, 1, 2), i64::from(i32::MIN) / 2);
    }
}
