//! Reversible planes for Morton-ordered points. No coordinate, colour or
//! weight is requantized. A rank table makes repeated grid steps small even
//! on axes where adjacent samples are hundreds of quantization units apart.
use super::super::surfel_codec::{pack_block, Positions, BLOCK};
use super::{bad, Reader, Result};
use crate::surfel::{unzigzag_u8, zigzag_u8};

// A grid axis stores a delta table and uses ranks. A continuously sampled
// axis can instead have a handful of common steps interspersed with outliers.
// Reserve 0xffff for a byte dictionary with a verbatim 16-bit escape.
const STEPS: u16 = u16::MAX;

#[cfg(feature = "compact")]
fn lanes(out: &mut Vec<u8>, words: &[u16]) {
    out.extend(words.iter().map(|&v| v as u8));
    out.extend(words.iter().map(|&v| (v >> 8) as u8));
}

#[cfg(feature = "compact")]
fn steps(out: &mut Vec<u8>, deltas: &[u16]) -> bool {
    let mut freq = vec![0u32; 65536];
    let mut codes = Vec::new();
    for &v in deltas {
        if freq[v as usize] == 0 {
            codes.push(v);
        }
        freq[v as usize] += 1;
    }
    codes.sort_unstable_by_key(|&v| (std::cmp::Reverse(freq[v as usize]), v));
    codes.truncate(255.min(deltas.len() / 32));
    let hits = codes
        .iter()
        .map(|&v| freq[v as usize] as usize)
        .sum::<usize>();
    if 2 * hits <= deltas.len() + 2 * codes.len() + 1 {
        return false;
    }
    out.extend(STEPS.to_le_bytes());
    out.push(codes.len() as u8);
    freq.fill(255);
    for (i, &v) in codes.iter().enumerate() {
        out.extend(v.to_le_bytes());
        freq[v as usize] = i as u32;
    }
    out.extend(deltas.iter().map(|&v| freq[v as usize] as u8));
    for &v in deltas {
        if freq[v as usize] == 255 {
            out.extend(v.to_le_bytes());
        }
    }
    true
}

#[cfg(feature = "compact")]
fn axis(out: &mut Vec<u8>, values: impl Iterator<Item = u16>) {
    let mut values: Vec<_> = values.collect();
    let mut table = values.clone();
    table.sort_unstable();
    table.dedup();
    // The two-byte table entries should cost less than half a byte per sample.
    let ranked = table.len() <= values.len() / 4 && table.len() < STEPS as usize;
    if ranked {
        out.extend((table.len() as u16).to_le_bytes());
        for v in &mut values {
            *v = table.binary_search(v).unwrap() as u16;
        }
        for i in (1..table.len()).rev() {
            table[i] -= table[i - 1];
        }
        lanes(out, &table);
    }
    let mut prev = 0;
    for v in &mut values {
        let d = v.wrapping_sub(prev) as i16;
        prev = *v;
        *v = ((d << 1) ^ (d >> 15)) as u16;
    }
    if !ranked {
        if values.len() >= 512 && steps(out, &values) {
            return;
        }
        out.extend(0u16.to_le_bytes());
    }
    lanes(out, &values);
}

#[cfg(feature = "compact")]
pub(super) fn pack(tier: &super::super::surfel_codec::Tier<'_>) -> Result<Vec<u8>> {
    use super::super::{narrow, surfel_codec::components};
    let n = tier.points.len();
    let mut out = narrow(n)?.to_le_bytes().to_vec();
    for k in 0..4 {
        axis(&mut out, tier.points.iter().map(|p| components(p)[k]));
    }
    let (attributes, skin) = tier.raw[tier.attributes..].split_at(n * 8);
    // Store changes in red and blue relative to the green channel.
    let green = &attributes[n..2 * n];
    for channel in 0..3 {
        let lane = &attributes[n * channel..n * (channel + 1)];
        if channel == 1 {
            out.extend_from_slice(green);
        } else {
            out.extend(
                lane.iter()
                    .zip(green)
                    .map(|(&v, &g)| zigzag_u8(unzigzag_u8(v).wrapping_sub(unzigzag_u8(g)))),
            );
        }
    }
    out.extend_from_slice(&attributes[3 * n..]);
    let m = n.div_ceil(4);
    if skin.len() == 1 + m + 3 * n
        && skin[0] == 0
        && skin[1..1 + m]
            .iter()
            .enumerate()
            .all(|(i, &v)| v == pair_modes(i, n))
    {
        let (first, rest) = skin[1 + m..].split_at(n);
        let (second, w) = rest.split_at(n);
        if first
            .iter()
            .zip(second)
            .all(|(&a, &b)| a.checked_add(1) == Some(b))
        {
            // The two joint IDs become a single segment number and one
            // weight. The canonical skin already elides the complementary weight.
            out.push(1);
            out.extend(first);
            let mut prev = 0;
            for &v in w {
                out.push(zigzag_u8(v.wrapping_sub(prev)));
                prev = v;
            }
            return Ok(out);
        }
    }
    out.push(0);
    out.extend(skin);
    Ok(out)
}

fn pair_modes(i: usize, n: usize) -> u8 {
    0x55 >> (2 * (4 - (n - 4 * i).min(4)))
}

pub(super) fn unpack(bytes: &[u8], expected: usize, out: &mut Vec<u8>) -> Result<Positions> {
    let mut input = Reader(bytes);
    let n = input.u32()? as usize;
    if n > expected / 8 || n > bytes.len() / 12 {
        return Err(bad("invalid dense point count"));
    }
    let mut points = vec![[0u32; 4]; n];
    for k in 0..4 {
        let mode = input.u16()?;
        let (table, lo, hi) = if mode == STEPS {
            let size = input.byte()? as usize;
            let table = input
                .take(size * 2)?
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>();
            (table, input.take(n)?, &[][..])
        } else {
            let size = mode as usize;
            let mut sum = 0u16;
            let table = input
                .take(size)?
                .iter()
                .zip(input.take(size)?)
                .map(|(&l, &h)| {
                    sum = sum.wrapping_add(u16::from_le_bytes([l, h]));
                    sum
                })
                .collect::<Vec<_>>();
            (table, input.take(n)?, input.take(n)?)
        };
        let mut prev = 0u16;
        for (i, p) in points.iter_mut().enumerate() {
            let z = if mode != STEPS {
                u16::from_le_bytes([lo[i], hi[i]])
            } else if lo[i] == 255 {
                input.u16()?
            } else {
                *table
                    .get(lo[i] as usize)
                    .ok_or_else(|| bad("invalid dense step"))?
            };
            prev = prev.wrapping_add((z >> 1) ^ 0u16.wrapping_sub(z & 1));
            let v = if mode == 0 || mode == STEPS {
                prev
            } else {
                *table
                    .get(prev as usize)
                    .ok_or_else(|| bad("invalid dense coordinate rank"))?
            };
            p[k / 2] |= u32::from(v) << ((k % 2) * 16);
        }
    }
    let start = out.len();
    for block in points.chunks(BLOCK) {
        pack_block(block, out);
        if out.len() - start > expected - 8 * n {
            return Err(bad("invalid dense position length"));
        }
    }
    let positions = Positions {
        points,
        packed_len: out.len() - start,
    };
    let attrs = input.take(8 * n)?;
    let (red, rest) = attrs.split_at(n);
    let (green, rest) = rest.split_at(n);
    let (blue, rest) = rest.split_at(n);
    let restore = |(&v, &g): (&u8, &u8)| zigzag_u8(unzigzag_u8(v).wrapping_add(unzigzag_u8(g)));
    out.extend(red.iter().zip(green).map(restore));
    out.extend_from_slice(green);
    out.extend(blue.iter().zip(green).map(restore));
    out.extend_from_slice(rest);
    let remaining = expected - (out.len() - start);
    match input.byte()? {
        0 => out.extend(input.take(remaining)?),
        1 if remaining == 1 + n.div_ceil(4) + 3 * n => {
            out.push(0);
            out.extend((0..n.div_ceil(4)).map(|i| pair_modes(i, n)));
            let first = input.take(n)?;
            out.extend(first);
            for &j in first {
                out.push(
                    j.checked_add(1)
                        .ok_or_else(|| bad("dense joint overflow"))?,
                );
            }
            let mut prev = 0u8;
            for &v in input.take(n)? {
                prev = prev.wrapping_add(unzigzag_u8(v));
                out.push(prev);
            }
        }
        _ => return Err(bad("invalid dense skin")),
    }
    input.finish()?;
    Ok(positions)
}
