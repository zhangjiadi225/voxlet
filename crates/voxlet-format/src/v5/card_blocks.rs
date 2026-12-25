//! Independent groups of reconstructed palette planes. Motion vectors point into the
//! previous plane and are never allowed to wrap at a row or image boundary.
use super::{bad, charge, deserialize, serialize, Reader, Result};
use crate::{card_codec::apply_delta, PixelCardAsset};
use serde::{Deserialize, Serialize};

pub const CARD_GOP_SIZE: usize = 24;
const SIDE: usize = 8;
const STILL: u8 = 0x88;

#[derive(Serialize, Deserialize)]
struct WireGop<'a> {
    width: u16,
    height: u16,
    count: u8,
    key: &'a [u8],
    modes: &'a [u8],
    mvs: &'a [u8],
    residuals: &'a [u8],
    #[serde(borrow)]
    rgba: Vec<&'a [u8]>,
    #[serde(borrow)]
    material: Vec<&'a [u8]>,
}

#[derive(Clone, Copy)]
struct Block {
    stride: usize,
    rows: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

fn blocks(stride: usize, rows: usize) -> impl Iterator<Item = Block> {
    (0..rows).step_by(SIDE).flat_map(move |y| {
        (0..stride).step_by(SIDE).map(move |x| Block {
            stride,
            rows,
            x,
            y,
            w: (stride - x).min(SIDE),
            h: (rows - y).min(SIDE),
        })
    })
}

impl Block {
    fn start(self) -> usize {
        self.y * self.stride + self.x
    }

    fn source(self, mv: u8) -> Option<usize> {
        let x = (self.x + (mv & 15) as usize).checked_sub(8)?;
        let y = (self.y + (mv >> 4) as usize).checked_sub(8)?;
        (x + self.w <= self.stride && y + self.h <= self.rows).then(|| y * self.stride + x)
    }

    // Count differing bytes eight at a time. Masking off the high bits prevents
    // carries between lanes. A candidate cannot win once it reaches the best score.
    #[inline]
    fn score(self, cur: &[u8], prev: &[u8], src: usize, stop: u32) -> u32 {
        let mut cost = 0;
        for row in 0..self.h {
            let a = self.start() + row * self.stride;
            let b = src + row * self.stride;
            if self.w == SIDE {
                let diff = u64::from_ne_bytes(cur[a..a + 8].try_into().unwrap())
                    ^ u64::from_ne_bytes(prev[b..b + 8].try_into().unwrap());
                const LOW: u64 = 0x7f7f_7f7f_7f7f_7f7f;
                cost += ((((diff & LOW) + LOW) | diff) & !LOW).count_ones();
            } else {
                for i in 0..self.w {
                    cost += u32::from(cur[a + i] != prev[b + i]);
                }
            }
            if cost >= stop {
                break;
            }
        }
        cost
    }

    // Use a changed pixel as a probe. On transparent backgrounds the first
    // row alone would cause a full comparison at almost every search position.
    fn exact_copy(self, cur: &[u8], prev: &[u8]) -> Option<u8> {
        let probe = (0..self.h).find_map(|row| {
            let offset = row * self.stride;
            let i = self.start() + offset;
            (0..self.w)
                .find(|&x| cur[i + x] != prev[i + x])
                .map(|x| offset + x)
        })?;
        let pixel = cur[self.start() + probe];
        let x0 = self.x.saturating_sub(8);
        let x1 = (self.x + 7).min(self.stride - self.w);
        for y in self.y.saturating_sub(8)..=(self.y + 7).min(self.rows - self.h) {
            let row = y * self.stride + probe;
            let candidates = &prev[row + x0..=row + x1];
            if !candidates.contains(&pixel) {
                continue;
            }
            for (dx, &candidate) in candidates.iter().enumerate() {
                let x = x0 + dx;
                if candidate == pixel && self.score(cur, prev, y * self.stride + x, 1) == 0 {
                    return Some(((x + 8 - self.x) | ((y + 8 - self.y) << 4)) as u8);
                }
            }
        }
        None
    }

    fn search(self, cur: &[u8], prev: &[u8], predictor: u8) -> (u8, u8) {
        let mut best = self.score(cur, prev, self.start(), 65);
        if best == 0 {
            return (0, STILL);
        }
        let mut mv = STILL;
        let test = |candidate: u8, best: &mut u32, mv: &mut u8| {
            if candidate != STILL && candidate != *mv {
                if let Some(src) = self.source(candidate) {
                    let score = self.score(cur, prev, src, *best);
                    if score < *best {
                        *best = score;
                        *mv = candidate;
                    }
                }
            }
            *best == 0
        };
        if test(predictor, &mut best, &mut mv) {
            return (1, mv);
        }
        for candidate in [0x87, 0x89, 0x78, 0x98, 0x77, 0x79, 0x97, 0x99] {
            if test(candidate, &mut best, &mut mv) {
                return (1, mv);
            }
        }
        // A coarse diamond followed by two refinements, recentered on the best vector.
        for step in [4i16, 2, 1] {
            let x = (mv & 15) as i16;
            let y = (mv >> 4) as i16;
            for (dx, dy) in [(-step, 0), (step, 0), (0, -step), (0, step)] {
                let (u, v) = (x + dx, y + dy);
                if (0..16).contains(&u)
                    && (0..16).contains(&v)
                    && test((u + 16 * v) as u8, &mut best, &mut mv)
                {
                    return (1, mv);
                }
            }
        }
        if let Some(exact) = self.exact_copy(cur, prev) {
            return (1, exact);
        }
        (if mv == STILL { 3 } else { 2 }, mv)
    }
}

fn group(frames: &[Vec<u8>], idx: usize) -> &[Vec<u8>] {
    let start = (idx * CARD_GOP_SIZE).min(frames.len());
    &frames[start..(start + CARD_GOP_SIZE).min(frames.len())]
}

pub fn encode(card: &PixelCardAsset, idx: usize, prev: &mut Vec<u8>) -> Result<Vec<u8>> {
    let (width, height) = (card.width as usize, card.height as usize);
    let deltas = group(&card.indexed_delta_frames, idx);
    let mut modes = Vec::new();
    let mut mvs = Vec::new();
    let mut residuals = Vec::new();
    let mut key = Vec::new();
    if let Some(first) = deltas.first() {
        if width * height == 0 || deltas.iter().any(|d| d.len() != width * height) {
            return Err(bad("invalid card delta size"));
        }
        prev.resize(width * height, 0);
        apply_delta(prev, first);
        key.clone_from(prev);
        let mut cur = Vec::with_capacity(prev.len());
        for delta in &deltas[1..] {
            cur.clone_from(prev);
            apply_delta(&mut cur, delta);
            let mut predictor = STILL;
            for block in blocks(width, height) {
                let (mode, mv) = block.search(&cur, prev, predictor);
                modes.push(mode);
                if mode == 1 || mode == 2 {
                    mvs.push(mv);
                    predictor = mv;
                }
                if mode >= 2 {
                    let src = block.source(mv).unwrap();
                    for row in 0..block.h {
                        let a = block.start() + row * width;
                        let b = src + row * width;
                        for k in 0..block.w {
                            residuals.push(cur[a + k] ^ prev[b + k]);
                        }
                    }
                }
            }
            std::mem::swap(prev, &mut cur);
        }
    }
    serialize(&WireGop {
        width: card.width,
        height: card.height,
        count: deltas.len() as u8,
        key: &key,
        modes: &modes,
        mvs: &mvs,
        residuals: &residuals,
        rgba: group(&card.rgba_frames, idx)
            .iter()
            .map(Vec::as_slice)
            .collect(),
        material: group(&card.frames, idx).iter().map(Vec::as_slice).collect(),
    })
}

pub struct Group {
    width: u16,
    height: u16,
    indexed: Vec<Vec<u8>>,
    rgba: Vec<Vec<u8>>,
    material: Vec<Vec<u8>>,
}

impl Group {
    pub fn primary(self) -> Vec<Vec<u8>> {
        if !self.indexed.is_empty() {
            self.indexed
        } else if !self.rgba.is_empty() {
            self.rgba
        } else {
            self.material
        }
    }

    pub fn append(
        self,
        card: &mut PixelCardAsset,
        prev: &mut Vec<u8>,
        counts: &[u32; 3],
        idx: usize,
    ) -> Result<()> {
        if (self.width, self.height) != (card.width, card.height)
            || [self.indexed.len(), self.rgba.len(), self.material.len()]
                != counts.map(|n| {
                    (n as usize)
                        .saturating_sub(idx * CARD_GOP_SIZE)
                        .min(CARD_GOP_SIZE)
                })
        {
            return Err(bad("GOP manifest mismatch"));
        }
        for mut indices in self.indexed {
            // Swap first so the previous plane becomes the destination for this XOR.
            prev.resize(indices.len(), 0);
            std::mem::swap(prev, &mut indices);
            apply_delta(&mut indices, prev);
            card.indexed_delta_frames.push(indices);
        }
        card.rgba_frames.extend(self.rgba);
        card.frames.extend(self.material);
        Ok(())
    }
}

pub fn decode(data: &[u8], budget: &mut usize) -> Result<Group> {
    let g: WireGop<'_> = deserialize(data)?;
    let (width, height, n) = (g.width as usize, g.height as usize, g.count as usize);
    let pixels = width * height;
    if n > CARD_GOP_SIZE
        || g.rgba.len() > CARD_GOP_SIZE
        || g.material.len() > CARD_GOP_SIZE
        || (n > 0 && (g.key.len() != pixels || pixels == 0))
        || (n == 0 && !g.key.is_empty())
    {
        return Err(bad("invalid card GOP sizes"));
    }
    let raw_bytes: usize = g
        .rgba
        .iter()
        .chain(&g.material)
        .try_fold(0usize, |acc, f| acc.checked_add(f.len()))
        .ok_or_else(|| bad("card GOP byte length overflow"))?;
    charge(budget, n, pixels)?;
    charge(budget, raw_bytes, 1)?;
    let mut indexed = Vec::with_capacity(n);
    if n > 0 {
        indexed.push(g.key.to_vec());
    }
    let (mut modes, mut mvs, mut residuals) = (Reader(g.modes), Reader(g.mvs), Reader(g.residuals));
    for frame in 1..n {
        let prev = &indexed[frame - 1];
        let mut cur = prev.clone();
        for block in blocks(width, height) {
            let mode = modes.byte()?;
            let mv = match mode {
                0 => continue,
                1 | 2 => mvs.byte()?,
                3 => STILL,
                _ => return Err(bad("invalid motion mode")),
            };
            let src = block
                .source(mv)
                .ok_or_else(|| bad("motion vector outside plane"))?;
            for row in 0..block.h {
                let a = block.start() + row * width;
                let b = src + row * width;
                let dest = &mut cur[a..a + block.w];
                dest.copy_from_slice(&prev[b..b + block.w]);
                if mode >= 2 {
                    apply_delta(dest, residuals.take(block.w)?);
                }
            }
        }
        indexed.push(cur);
    }
    modes.finish()?;
    mvs.finish()?;
    residuals.finish()?;
    Ok(Group {
        width: g.width,
        height: g.height,
        indexed,
        rgba: g.rgba.into_iter().map(<[u8]>::to_vec).collect(),
        material: g.material.into_iter().map(<[u8]>::to_vec).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_modes_match_full_signed_window_and_exact_residual_costs() {
        let block = blocks(32, 32).find(|b| b.x == 8 && b.y == 8).unwrap();
        let prev: Vec<_> = (0..1024).map(|v| ((v * 33 + v / 29) % 251) as u8).collect();
        let mut cur = prev.clone();
        assert_eq!(block.search(&cur, &prev, 0), (0, STILL));
        cur[block.start()] ^= 1;
        assert_eq!(block.search(&cur, &prev, 0), (3, STILL));
        for mv in [0x00, 0x0f, 0xf0, 0xff, 0x89] {
            let src = block.source(mv).unwrap();
            for row in 0..8 {
                let a = block.start() + 32 * row;
                let b = src + 32 * row;
                cur[a..a + 8].copy_from_slice(&prev[b..b + 8]);
            }
            assert_eq!(block.search(&cur, &prev, STILL), (1, mv));
            cur[block.start()] ^= 1;
            assert_eq!(block.search(&cur, &prev, mv), (2, mv));
        }
    }
}
