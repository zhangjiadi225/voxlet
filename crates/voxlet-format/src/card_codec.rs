//! 256-color adaptive palette + XOR inter-frame delta codec for high-FPS pixel sprites.
//!
//! Pixel art sprites typically use <= 255 distinct colors per character and keep most pixels
//! stationary between consecutive frames. Quantizing into a per-card adaptive 255-color RGBA
//! palette (slot `0` reserved for transparent `[0, 0, 0, 0]`) shrinks raw frame memory by 4x,
//! and XOR-delta encoding frame `k` against `k - 1` turns stationary pixels into `0x00` runs
//! so LZ4 compresses 120–480 frame 12–24 FPS animations 5x–10x smaller than raw RGBA8.

use std::collections::HashMap;

use crate::PixelCardAsset;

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

pub(crate) fn apply_delta(indices: &mut [u8], delta: &[u8]) {
    for (index, &change) in indices.iter_mut().zip(delta) {
        *index ^= change;
    }
}

/// Per-card seek state. The bundle retains the original palette and XOR planes, so neither
/// the renderer nor the inspector needs to keep another copy of the encoded animation.
pub struct IndexedDeltaAccessor {
    checkpoints: Vec<Vec<u8>>,
    cur_frame: usize,
    cur_indices: Vec<u8>,
    // Most recently used frame last. Two slots also serve as rolling delta/morph buffers.
    rgba: Vec<(usize, Vec<u8>)>,
}

/// A short-lived view binding the seek state to its original, immutable card.
pub struct IndexedDeltaFrames<'a> {
    state: &'a mut IndexedDeltaAccessor,
    card: &'a PixelCardAsset,
}

impl IndexedDeltaAccessor {
    pub const CHECKPOINT_INTERVAL: usize = 24;

    pub fn new(card: &PixelCardAsset) -> Option<Self> {
        Self::with_frame_sink(card, |_| {})
    }

    /// Stream each reconstructed index plane while building checkpoints in the same pass.
    pub fn with_frame_sink(card: &PixelCardAsset, mut emit: impl FnMut(&[u8])) -> Option<Self> {
        let pixels = card.width as usize * card.height as usize;
        if !card.is_indexed_palette() || pixels == 0 {
            return None;
        }
        let count = card.indexed_delta_frames.len();
        let mut checkpoints = Vec::with_capacity(count.div_ceil(Self::CHECKPOINT_INTERVAL));
        let mut indices = vec![0; pixels];
        for (i, delta) in card.indexed_delta_frames.iter().enumerate() {
            apply_delta(&mut indices, delta);
            if i % Self::CHECKPOINT_INTERVAL == 0 {
                checkpoints.push(indices.clone());
            }
            emit(&indices);
        }
        Some(Self {
            checkpoints,
            cur_frame: count - 1,
            cur_indices: indices,
            rgba: Vec::with_capacity(2),
        })
    }

    /// Always pass the card used at construction. Rebuild the accessor on card replacement.
    pub fn frames<'a>(&'a mut self, card: &'a PixelCardAsset) -> IndexedDeltaFrames<'a> {
        IndexedDeltaFrames { state: self, card }
    }
}

impl<'a> IndexedDeltaFrames<'a> {
    /// Hand the cursor's plane to a borrowed particle frame.
    pub(crate) fn into_indices(mut self, frame_idx: usize) -> Option<&'a [u8]> {
        self.decode_indices(frame_idx)?;
        Some(&self.state.cur_indices)
    }

    /// Adjacent reads require at most one XOR. Seeks start at the nearest preceding
    /// checkpoint unless the cursor is already closer.
    pub fn decode_indices(&mut self, frame_idx: usize) -> Option<&[u8]> {
        let deltas = &self.card.indexed_delta_frames;
        if frame_idx >= deltas.len() {
            return None;
        }
        let state = &mut self.state;
        let checkpoint = frame_idx / IndexedDeltaAccessor::CHECKPOINT_INTERVAL;
        let start = checkpoint * IndexedDeltaAccessor::CHECKPOINT_INTERVAL;
        if state.cur_frame > frame_idx || state.cur_frame < start {
            state
                .cur_indices
                .copy_from_slice(state.checkpoints.get(checkpoint)?);
            state.cur_frame = start;
        }
        for delta in &deltas[state.cur_frame + 1..frame_idx + 1] {
            apply_delta(&mut state.cur_indices, delta);
        }
        state.cur_frame = frame_idx;
        Some(&state.cur_indices)
    }

    pub fn decode_rgba(&mut self, frame_idx: usize) -> Option<&[u8]> {
        if frame_idx >= self.card.indexed_delta_frames.len() {
            return None;
        }
        let cache = &mut self.state.rgba;
        if let Some(hit) = cache.iter().position(|(idx, _)| *idx == frame_idx) {
            let last = cache.len() - 1;
            cache.swap(hit, last);
        } else {
            let mut rgba = if cache.len() == 2 {
                cache.remove(0).1
            } else {
                Vec::new()
            };
            let palette = &self.card.card_palette;
            let indices = self.decode_indices(frame_idx)?;
            rgba.clear();
            rgba.reserve(indices.len() * 4);
            for &index in indices {
                rgba.extend_from_slice(palette.get(index as usize).unwrap_or(&[0; 4]));
            }
            self.state.rgba.push((frame_idx, rgba));
        }
        Some(&self.state.rgba.last()?.1)
    }

    /// Borrow both endpoints without cloning either plane, including repeated keyframes.
    pub fn decode_rgba_pair(&mut self, a: usize, b: usize) -> Option<(&[u8], &[u8])> {
        self.decode_rgba(a)?;
        self.decode_rgba(b)?;
        let last = &self.state.rgba.last()?.1;
        let first = if a == b { last } else { &self.state.rgba[0].1 };
        Some((first, last))
    }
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
    for delta in indexed_delta_frames {
        apply_delta(&mut running, delta);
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
    for delta in &indexed_delta_frames[..=target] {
        apply_delta(&mut running, delta);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CardFacing;

    #[test]
    fn legacy_indexed_encoder_retains_its_binary_coverage_threshold() {
        let source = [0, 1, 127, 128, 254, 255]
            .into_iter()
            .flat_map(|a| [47, 83, 209, a])
            .collect();
        let (palette, deltas) = encode_rgba_frames_indexed_delta(&[source], 6, 1, 255);
        assert_eq!(palette, [[0; 4], [47, 83, 209, 255]]);
        assert_eq!(deltas, [[0, 0, 0, 1, 1, 1]]);
    }

    #[test]
    fn indexed_delta_sequential_random_and_paired_decodes_match_full_decode() {
        let card = PixelCardAsset {
            id: "seek".into(),
            width: 7,
            height: 3,
            facing: CardFacing::FixedPlane,
            pivot_uv: [0.5; 2],
            frames: vec![],
            rgba_frames: vec![],
            card_palette: vec![[0; 4], [1, 2, 3, 127], [5, 6, 7, 255]],
            // Include short/long planes and out-of-palette indices.
            indexed_delta_frames: (0..480)
                .map(|i| (0..(19 + i % 5)).map(|j| ((i * 7 + j) % 4) as u8).collect())
                .collect(),
        };
        let indices = decode_indexed_delta_frames(&card.indexed_delta_frames, 21);
        let rgba =
            decode_all_indexed_frames_rgba(&card.card_palette, &card.indexed_delta_frames, 21);
        let mut emitted = 0;
        let mut state = IndexedDeltaAccessor::with_frame_sink(&card, |plane| {
            assert_eq!(plane, indices[emitted]);
            emitted += 1;
        })
        .unwrap();
        assert_eq!(emitted, 480);
        assert_eq!(state.checkpoints.len(), 20);
        assert_eq!(
            state.checkpoints.iter().map(Vec::len).sum::<usize>(),
            20 * 21
        );
        assert!(state.rgba.is_empty());
        let mut frames = state.frames(&card);
        for i in 0..480 {
            assert_eq!(frames.decode_rgba(i).unwrap(), rgba[i]);
            assert_eq!(frames.decode_indices(i).unwrap(), indices[i]);
        }
        for i in (0..480).map(|i| (i * 193 + 47) % 480) {
            assert_eq!(frames.decode_indices(i).unwrap(), indices[i]);
            assert_eq!(frames.decode_rgba(i).unwrap(), rgba[i]);
        }
        for (a, b) in [(23, 24), (24, 23), (47, 47), (479, 0), (0, 1)] {
            assert_eq!(
                frames.decode_rgba_pair(a, b).unwrap(),
                (&rgba[a][..], &rgba[b][..])
            );
        }
        assert!(frames.decode_indices(480).is_none());
        assert!(frames.decode_rgba(usize::MAX).is_none());
        assert_eq!(state.rgba.len(), 2);
    }
}
