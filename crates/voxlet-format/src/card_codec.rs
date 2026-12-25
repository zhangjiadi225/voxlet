//! 256-color adaptive palette + XOR inter-frame delta codec for high-FPS pixel sprites.
//!
//! Pixel art sprites typically use <= 255 distinct colors per character and keep most pixels
//! stationary between consecutive frames. Quantizing into a per-card adaptive 255-color RGBA
//! palette (slot `0` reserved for transparent `[0, 0, 0, 0]`) shrinks raw frame memory by 4x,
//! and XOR-delta encoding frame `k` against `k - 1` turns stationary pixels into `0x00` runs
//! so LZ4 compresses 120–480 frame 12–24 FPS animations 5x–10x smaller than raw RGBA8.

use std::collections::HashMap;

/// Median-cut RGB bucket weighted by pixel frequency.
struct ColorBox {
    entries: Vec<([u8; 3], u64)>,
}

impl ColorBox {
    fn channel_ranges(&self) -> ([u8; 3], [u8; 3]) {
        let mut lo = [255u8; 3];
        let mut hi = [0u8; 3];
        for &(rgb, _) in &self.entries {
            for c in 0..3 {
                lo[c] = lo[c].min(rgb[c]);
                hi[c] = hi[c].max(rgb[c]);
            }
        }
        (lo, hi)
    }

    fn longest_axis(&self) -> (usize, u8) {
        let (lo, hi) = self.channel_ranges();
        let mut best_axis = 0;
        let mut best_span = 0u8;
        for c in 0..3 {
            let span = hi[c].saturating_sub(lo[c]);
            if span > best_span {
                best_span = span;
                best_axis = c;
            }
        }
        (best_axis, best_span)
    }

    fn total_weight(&self) -> u64 {
        self.entries.iter().map(|&(_, w)| w).sum()
    }

    fn split_priority(&self) -> u64 {
        if self.entries.len() <= 1 {
            return 0;
        }
        let (_, span) = self.longest_axis();
        if span == 0 {
            return 0;
        }
        // Balance perceptual span with pixel count (preserves outlines & highlights).
        (span as u64) * ((self.total_weight() as f64).sqrt().ceil() as u64).max(1)
    }

    fn mean_rgba(&self) -> [u8; 4] {
        let mut sr = 0u64;
        let mut sg = 0u64;
        let mut sb = 0u64;
        let mut sw = 0u64;
        for &(rgb, w) in &self.entries {
            sr += rgb[0] as u64 * w;
            sg += rgb[1] as u64 * w;
            sb += rgb[2] as u64 * w;
            sw += w;
        }
        if sw == 0 {
            return [0, 0, 0, 255];
        }
        [
            ((sr + sw / 2) / sw).min(255) as u8,
            ((sg + sw / 2) / sw).min(255) as u8,
            ((sb + sw / 2) / sw).min(255) as u8,
            255,
        ]
    }
}

#[inline]
fn perceptual_rgb_dist2(a: [u8; 3], b: [u8; 3]) -> i32 {
    // Redmean perceptual weighted squared distance (fast, zero-float, preserves dark outlines).
    let rmean = (a[0] as i32 + b[0] as i32) / 2;
    let dr = a[0] as i32 - b[0] as i32;
    let dg = a[1] as i32 - b[1] as i32;
    let db = a[2] as i32 - b[2] as i32;
    (((512 + rmean) * dr * dr) >> 8) + 4 * dg * dg + (((767 - rmean) * db * db) >> 8)
}

/// Builds an adaptive per-card palette (slot `0` = transparent, slots `1..=max_colors` = opaque)
/// and encodes all RGBA8 frames into XOR inter-frame delta `u8` planes.
pub fn encode_rgba_frames_indexed_delta(
    rgba_frames: &[Vec<u8>],
    width: u16,
    height: u16,
    max_colors: usize,
) -> (Vec<[u8; 4]>, Vec<Vec<u8>>) {
    let pixel_count = (width as usize).saturating_mul(height as usize);
    if rgba_frames.is_empty() || pixel_count == 0 {
        return (vec![[0, 0, 0, 0]], Vec::new());
    }
    let max_opaque = max_colors.clamp(2, 255);

    // 1. Collect exact RGB histogram across all opaque pixels (alpha >= 128).
    let mut hist: HashMap<[u8; 3], u64> = HashMap::with_capacity(4096);
    for frame in rgba_frames {
        let limit = (pixel_count * 4).min(frame.len());
        for px in frame[..limit].as_chunks::<4>().0 {
            if px[3] >= 128 {
                *hist.entry([px[0], px[1], px[2]]).or_insert(0) += 1;
            }
        }
    }

    let mut palette: Vec<[u8; 4]> = Vec::with_capacity(max_opaque + 1);
    palette.push([0, 0, 0, 0]); // Slot 0 = transparent

    if hist.len() <= max_opaque {
        // Exact lossless palette! Sort deterministically for stable binary hashes.
        let mut exact: Vec<([u8; 3], u64)> = hist.into_iter().collect();
        exact.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (rgb, _) in exact {
            palette.push([rgb[0], rgb[1], rgb[2], 255]);
        }
    } else {
        // Weighted median-cut down to `max_opaque` colors.
        let mut entries: Vec<([u8; 3], u64)> = hist.into_iter().collect();
        entries.sort_by_key(|e| e.0);
        let mut boxes = vec![ColorBox { entries }];
        while boxes.len() < max_opaque {
            let mut best_i = None;
            let mut best_prio = 0u64;
            for (i, b) in boxes.iter().enumerate() {
                let p = b.split_priority();
                if p > best_prio {
                    best_prio = p;
                    best_i = Some(i);
                }
            }
            let Some(bi) = best_i else {
                break;
            };
            let mut bx = boxes.swap_remove(bi);
            let (axis, _) = bx.longest_axis();
            bx.entries
                .sort_by(|a, b| a.0[axis].cmp(&b.0[axis]).then_with(|| a.0.cmp(&b.0)));
            let half = bx.total_weight() / 2;
            let mut acc = 0u64;
            let mut split_at = 1usize;
            for (k, &(_, w)) in bx.entries.iter().enumerate() {
                acc += w;
                if acc >= half && k > 0 {
                    split_at = k;
                    break;
                }
            }
            split_at = split_at.clamp(1, bx.entries.len() - 1);
            let right = bx.entries.split_off(split_at);
            boxes.push(ColorBox {
                entries: bx.entries,
            });
            boxes.push(ColorBox { entries: right });
        }
        // Sort palette colors deterministically by weighted popularity for clean ordering.
        boxes.sort_by_key(|a| std::cmp::Reverse(a.total_weight()));
        for bx in &boxes {
            palette.push(bx.mean_rgba());
        }
    }

    // 2. Map every RGBA pixel to its nearest palette index using an exact cache.
    let opaque_pal: Vec<[u8; 3]> = palette[1..].iter().map(|c| [c[0], c[1], c[2]]).collect();
    let mut color_cache: HashMap<[u8; 3], u8> = HashMap::with_capacity(8192);
    for (idx, &rgb) in opaque_pal.iter().enumerate() {
        color_cache.insert(rgb, (idx + 1) as u8);
    }

    let mut delta_frames: Vec<Vec<u8>> = Vec::with_capacity(rgba_frames.len());
    let mut prev_indices: Vec<u8> = vec![0u8; pixel_count];

    for (fi, frame) in rgba_frames.iter().enumerate() {
        let mut cur_indices = vec![0u8; pixel_count];
        let limit = (pixel_count * 4).min(frame.len());
        for (pi, px) in frame[..limit].as_chunks::<4>().0.iter().enumerate() {
            if px[3] < 128 {
                cur_indices[pi] = 0;
                continue;
            }
            let rgb = [px[0], px[1], px[2]];
            let slot = *color_cache.entry(rgb).or_insert_with(|| {
                let mut best_idx = 1u8;
                let mut best_d = i32::MAX;
                for (i, &p) in opaque_pal.iter().enumerate() {
                    let d = perceptual_rgb_dist2(rgb, p);
                    if d < best_d {
                        best_d = d;
                        best_idx = (i + 1) as u8;
                        if d == 0 {
                            break;
                        }
                    }
                }
                best_idx
            });
            cur_indices[pi] = slot;
        }

        if fi == 0 {
            delta_frames.push(cur_indices.clone());
        } else {
            let mut xor_plane = vec![0u8; pixel_count];
            for i in 0..pixel_count {
                xor_plane[i] = cur_indices[i] ^ prev_indices[i];
            }
            delta_frames.push(xor_plane);
        }
        prev_indices = cur_indices;
    }

    (palette, delta_frames)
}

/// Decodes all XOR inter-frame delta planes into raw `u8` palette-index planes (`pixel_count` bytes each).
pub fn decode_indexed_delta_frames(
    indexed_delta_frames: &[Vec<u8>],
    pixel_count: usize,
) -> Vec<Vec<u8>> {
    if indexed_delta_frames.is_empty() || pixel_count == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(indexed_delta_frames.len());
    let mut running = vec![0u8; pixel_count];
    for (fi, delta) in indexed_delta_frames.iter().enumerate() {
        let len = delta.len().min(pixel_count);
        if fi == 0 {
            running.fill(0);
            running[..len].copy_from_slice(&delta[..len]);
        } else {
            for i in 0..len {
                running[i] ^= delta[i];
            }
        }
        out.push(running.clone());
    }
    out
}

/// Decodes a single frame from XOR delta planes into flat RGBA8 (`pixel_count * 4` bytes).
pub fn decode_indexed_frame_rgba(
    palette: &[[u8; 4]],
    indexed_delta_frames: &[Vec<u8>],
    pixel_count: usize,
    frame_idx: usize,
) -> Option<Vec<u8>> {
    if indexed_delta_frames.is_empty() || palette.is_empty() || pixel_count == 0 {
        return None;
    }
    let target = frame_idx.min(indexed_delta_frames.len() - 1);
    let mut running = vec![0u8; pixel_count];
    for (fi, delta) in indexed_delta_frames.iter().take(target + 1).enumerate() {
        let len = delta.len().min(pixel_count);
        if fi == 0 {
            running[..len].copy_from_slice(&delta[..len]);
        } else {
            for i in 0..len {
                running[i] ^= delta[i];
            }
        }
    }
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    for idx in running {
        let c = palette.get(idx as usize).copied().unwrap_or([0, 0, 0, 0]);
        rgba.extend_from_slice(&c);
    }
    Some(rgba)
}

/// Decodes all frames from XOR delta planes into flat RGBA8 (`pixel_count * 4` bytes per frame).
pub fn decode_all_indexed_frames_rgba(
    palette: &[[u8; 4]],
    indexed_delta_frames: &[Vec<u8>],
    pixel_count: usize,
) -> Vec<Vec<u8>> {
    let idx_frames = decode_indexed_delta_frames(indexed_delta_frames, pixel_count);
    idx_frames
        .into_iter()
        .map(|plane| {
            let mut rgba = Vec::with_capacity(pixel_count * 4);
            for idx in plane {
                let c = palette.get(idx as usize).copied().unwrap_or([0, 0, 0, 0]);
                rgba.extend_from_slice(&c);
            }
            rgba
        })
        .collect()
}
