//! Sparse targets carry an index and seven optional scalar columns. Omitted
//! columns must consist entirely of positive zero. Negative zero is data too.
use super::{bad, Reader, Result};

#[cfg(feature = "compact")]
fn decimal(value: f32, scale: f32) -> Option<i16> {
    if value.to_bits() == (-0f32).to_bits() {
        return Some(i16::MIN);
    }
    let integer = (value * scale).round() as i16;
    (integer != i16::MIN && (f32::from(integer) / scale).to_bits() == value.to_bits())
        .then_some(integer)
}

#[cfg(feature = "compact")]
pub(super) fn pack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut input = Reader(bytes);
    let mut out = Vec::new();
    let targets = input.u64()?;
    out.extend(targets.to_le_bytes());
    for _ in 0..targets {
        let name = input.u64()?;
        out.extend(name.to_le_bytes());
        out.extend(input.take(name as usize)?);
        out.extend(input.take(4)?);
        let count = input.u64()?;
        out.extend(count.to_le_bytes());
        let rows = input.take(
            (count as usize)
                .checked_mul(32)
                .ok_or_else(|| bad("morph count overflow"))?,
        )?;
        for k in 0..8 {
            let mut prev = 0;
            let values: Vec<_> = rows
                .as_chunks::<32>()
                .0
                .iter()
                .map(|row| {
                    let v = u32::from_le_bytes(row[k * 4..k * 4 + 4].try_into().unwrap());
                    if k != 0 {
                        return v;
                    }
                    let gap = v.wrapping_sub(prev);
                    prev = v;
                    gap
                })
                .collect();
            if values.iter().all(|&v| v == 0) {
                out.push(0);
                continue;
            }
            if k != 0 {
                // Use an integer column only if *every* value reconstructs
                // bit for bit. Full precision is always available per axis.
                if let Some((i, ticks)) = SCALES.iter().enumerate().find_map(|(i, &s)| {
                    values
                        .iter()
                        .map(|&v| decimal(f32::from_bits(v), s))
                        .collect::<Option<Vec<_>>>()
                        .map(|v| (i, v))
                }) {
                    out.push(5 + i as u8);
                    out.extend(ticks.iter().map(|&v| v as u8));
                    out.extend(ticks.iter().map(|&v| (v >> 8) as u8));
                    continue;
                }
            }
            let width = 4 - values.iter().copied().max().unwrap().leading_zeros() / 8;
            out.push(width as u8);
            for shift in 0..width {
                out.extend(values.iter().map(|v| (v >> (8 * shift)) as u8));
            }
        }
    }
    out.push(input.byte()?);
    input.finish()?;
    Ok(out)
}

const SCALES: [f32; 5] = [1., 10., 100., 1000., 10000.];

pub(super) fn unpack(bytes: &[u8], expected: usize, out: &mut Vec<u8>) -> Result<()> {
    let mut input = Reader(bytes);
    let start = out.len();
    let targets = input.u64()?;
    out.extend(targets.to_le_bytes());
    for _ in 0..targets {
        let name = input.u64()?;
        out.extend(name.to_le_bytes());
        let name = usize::try_from(name).map_err(|_| bad("morph name overflow"))?;
        if name > expected.saturating_sub(out.len() - start + 12) {
            return Err(bad("invalid morph header"));
        }
        out.extend_from_slice(input.take(name)?);
        out.extend(input.take(4)?);
        let count = input.u64()?;
        out.extend(count.to_le_bytes());
        let left = expected
            .checked_sub(out.len() - start)
            .ok_or_else(|| bad("invalid morph header"))?;
        if count > (left / 32) as u64 {
            return Err(bad("invalid dense morph count"));
        }
        let n = count as usize;
        let at = out.len();
        out.resize(at + n * 32, 0);
        for column in 0..8 {
            let mode = input.byte()? as usize;
            if mode == 0 {
                continue;
            }
            let ticks = mode >= 5;
            if ticks && (column == 0 || mode - 5 >= SCALES.len()) {
                return Err(bad("invalid morph encoding"));
            }
            let width = if ticks { 2 } else { mode };
            let planes = input.take(width * n)?;
            let mut prev = 0u32;
            for (i, row) in out[at..].as_chunks_mut::<32>().0.iter_mut().enumerate() {
                let mut value = 0;
                for j in 0..width {
                    value |= u32::from(planes[j * n + i]) << (8 * j);
                }
                if column == 0 {
                    prev = prev.wrapping_add(value);
                    value = prev;
                } else if ticks {
                    let tick = value as i16;
                    value = if tick == i16::MIN {
                        -0f32
                    } else {
                        f32::from(tick) / SCALES[mode - 5]
                    }
                    .to_bits();
                }
                row[4 * column..4 * column + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
    }
    out.push(input.byte()?);
    input.finish()
}
