//! Composes tile-deduplicated premultiplied RGBA overlays into an actor's local ink buffer.

use super::*;

const TILE_DIM: usize = 8;
const TILE_PIXELS: usize = TILE_DIM * TILE_DIM;
const TILE_ROW_BYTES: usize = TILE_DIM * 4;
const TILE_BYTES: usize = TILE_PIXELS * 4;

struct Target<'a> {
    ink: &'a mut [[f32; 4]],
    labels: &'a mut [u16],
    stride: usize,
}

#[derive(Clone, Copy)]
struct TileRect {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

/// Recomputes `actor.ink` and `actor.labels` from all overlays for the current controls.
pub(super) fn compose(actor: &mut Actor) {
    actor.ink.fill([0.0; 4]);
    actor.labels.fill(0);

    let [lx, ly, lw, _] = actor.rig.spec.local;
    let payload = actor.rig.payload.as_slice();
    let mut dst = Target {
        ink: &mut actor.ink,
        labels: &mut actor.labels,
        stride: lw as usize,
    };
    let mut sample_tables: Vec<(&[u8], f32)> = Vec::new();
    let mut active_tiles: Vec<(usize, f32)> = Vec::new();

    for (overlay_idx, overlay) in actor.rig.spec.overlays.iter().enumerate() {
        let [ox, oy, ow, oh] = overlay.rect;
        let (rx, ry, rw, rh) = (
            (ox - lx) as usize,
            (oy - ly) as usize,
            ow as usize,
            oh as usize,
        );
        let (tx_count, ty_count) = (rw.div_ceil(TILE_DIM), rh.div_ceil(TILE_DIM));
        let sample_bytes = tx_count * ty_count * 4;
        let tiles_slice = &payload[overlay.tiles..overlay.tiles + overlay.tile_count * TILE_BYTES];
        let label_id = (overlay_idx + 1) as u16;

        // Evaluate axis weights once per overlay instead of per tile or per pixel.
        let corners = weights::corners(&overlay.axes, &actor.controls);
        sample_tables.clear();
        for &(sample_idx, weight) in &corners {
            let start = overlay.offset + sample_idx * sample_bytes;
            sample_tables.push((&payload[start..start + sample_bytes], weight));
        }

        for ty in 0..ty_count {
            let tile_y0 = ty * TILE_DIM;
            let h = (rh - tile_y0).min(TILE_DIM);
            for tx in 0..tx_count {
                let tile_x0 = tx * TILE_DIM;
                let w = (rw - tile_x0).min(TILE_DIM);
                let grid_byte = (ty * tx_count + tx) * 4;

                active_tiles.clear();
                for &(table, weight) in &sample_tables {
                    let b = &table[grid_byte..grid_byte + 4];
                    let tile_id = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                    // Tile 0 is guaranteed fully zero; skip it and merge duplicate tile IDs.
                    if tile_id == 0 {
                        continue;
                    }
                    if let Some(existing) = active_tiles.iter_mut().find(|(id, _)| *id == tile_id) {
                        existing.1 += weight;
                    } else {
                        active_tiles.push((tile_id, weight));
                    }
                }
                if active_tiles.is_empty() {
                    continue;
                }

                let rect = TileRect {
                    x: rx + tile_x0,
                    y: ry + tile_y0,
                    w,
                    h,
                };
                if active_tiles.len() == 1 {
                    let (tile_id, weight) = active_tiles[0];
                    let tile = &tiles_slice[tile_id * TILE_BYTES..(tile_id + 1) * TILE_BYTES];
                    shade_single(&mut dst, rect, tile, weight, label_id);
                } else {
                    shade_blended(&mut dst, rect, tiles_slice, &active_tiles, label_id);
                }
            }
        }
    }
}

fn shade_single(dst: &mut Target<'_>, rect: TileRect, tile: &[u8], weight: f32, label_id: u16) {
    for py in 0..rect.h {
        let row = (rect.y + py) * dst.stride + rect.x;
        let tile_row = &tile[py * TILE_ROW_BYTES..py * TILE_ROW_BYTES + rect.w * 4];
        for ((dst_ink, dst_label), px) in dst.ink[row..row + rect.w]
            .iter_mut()
            .zip(&mut dst.labels[row..row + rect.w])
            .zip(tile_row.as_chunks::<4>().0.iter())
        {
            if (px[0] | px[1] | px[2] | px[3]) == 0 {
                continue;
            }
            let src = [
                px[0] as f32 * weight,
                px[1] as f32 * weight,
                px[2] as f32 * weight,
                (px[3] as f32 * weight / 255.0).clamp(0.0, 1.0),
            ];
            blend_over(dst_ink, dst_label, src, label_id);
        }
    }
}

fn shade_blended(
    dst: &mut Target<'_>,
    rect: TileRect,
    tiles: &[u8],
    active: &[(usize, f32)],
    label_id: u16,
) {
    let mut acc = [[0.0f32; 4]; TILE_PIXELS];
    for &(tile_id, weight) in active {
        let tile = &tiles[tile_id * TILE_BYTES..(tile_id + 1) * TILE_BYTES];
        for py in 0..rect.h {
            let acc_row = &mut acc[py * TILE_DIM..py * TILE_DIM + rect.w];
            let tile_row = &tile[py * TILE_ROW_BYTES..py * TILE_ROW_BYTES + rect.w * 4];
            for (sum, px) in acc_row.iter_mut().zip(tile_row.as_chunks::<4>().0.iter()) {
                if (px[0] | px[1] | px[2] | px[3]) != 0 {
                    for c in 0..4 {
                        sum[c] += px[c] as f32 * weight;
                    }
                }
            }
        }
    }

    for py in 0..rect.h {
        let row = (rect.y + py) * dst.stride + rect.x;
        let acc_row = &acc[py * TILE_DIM..py * TILE_DIM + rect.w];
        for ((dst_ink, dst_label), &src) in dst.ink[row..row + rect.w]
            .iter_mut()
            .zip(&mut dst.labels[row..row + rect.w])
            .zip(acc_row)
        {
            if src != [0.0; 4] {
                let src_a = (src[3] / 255.0).clamp(0.0, 1.0);
                blend_over(
                    dst_ink,
                    dst_label,
                    [src[0], src[1], src[2], src_a],
                    label_id,
                );
            }
        }
    }
}

#[inline]
fn blend_over(dst: &mut [f32; 4], label: &mut u16, src: [f32; 4], label_id: u16) {
    let inv_a = 1.0 - src[3];
    dst[0] = src[0] + dst[0] * inv_a;
    dst[1] = src[1] + dst[1] * inv_a;
    dst[2] = src[2] + dst[2] * inv_a;
    dst[3] = (src[3] + dst[3] * inv_a).clamp(0.0, 1.0);
    // Overwrite when the incoming layer is opaque enough, or attribute when
    // composited alpha first crosses 0.5 from an actually contributing layer.
    if src[3] >= 0.5 || (*label == 0 && src[3] > 0.0 && dst[3] >= 0.5) {
        *label = label_id;
    }
}

#[cfg(test)]
mod tests {
    use super::blend_over;

    #[test]
    fn blend_over_attributes_first_crossing_and_preserves_color() {
        let mut dst = [0.0f32; 4];
        let mut label = 0u16;

        blend_over(&mut dst, &mut label, [40.0, 20.0, 10.0, 0.4], 1);
        assert_eq!(label, 0);
        assert!((dst[3] - 0.4).abs() < 1e-6);

        blend_over(&mut dst, &mut label, [60.0, 30.0, 15.0, 0.4], 2);
        assert_eq!(label, 2);
        assert!((dst[0] - 84.0).abs() < 1e-5);
        assert!((dst[1] - 42.0).abs() < 1e-5);
        assert!((dst[2] - 21.0).abs() < 1e-5);
        assert!((dst[3] - 0.64).abs() < 1e-6);

        // A subsequent weak layer must not overwrite an already-assigned label.
        blend_over(&mut dst, &mut label, [10.0, 5.0, 2.0, 0.2], 3);
        assert_eq!(label, 2);
        assert!((dst[0] - (10.0 + 84.0 * 0.8)).abs() < 1e-5);
        assert!((dst[3] - (0.2 + 0.64 * 0.8)).abs() < 1e-6);
    }

    #[test]
    fn blend_over_strong_layer_overwrites_and_weak_does_not() {
        let mut dst = [0.0f32; 4];
        let mut label = 0u16;

        blend_over(&mut dst, &mut label, [100.0, 0.0, 0.0, 0.8], 1);
        assert_eq!(label, 1);

        blend_over(&mut dst, &mut label, [0.0, 50.0, 0.0, 0.3], 2);
        assert_eq!(label, 1);

        blend_over(&mut dst, &mut label, [0.0, 0.0, 80.0, 0.5], 3);
        assert_eq!(label, 3);
    }

    #[test]
    fn blend_over_zero_alpha_does_not_claim_label() {
        let mut dst = [0.0, 0.0, 0.0, 0.6];
        let mut label = 0u16;

        blend_over(&mut dst, &mut label, [10.0, 20.0, 30.0, 0.0], 4);
        assert_eq!(label, 0);
        assert!((dst[0] - 10.0).abs() < 1e-6);
        assert!((dst[3] - 0.6).abs() < 1e-6);
    }
}
