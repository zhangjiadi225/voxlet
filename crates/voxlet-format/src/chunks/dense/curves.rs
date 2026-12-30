//! Reorder channel words without resampling any key. Repeated timestamp
//! indices, constant quaternion lanes and precision escapes then compress
//! together. A mixed-width track can retain its original tail.
use super::{bad, Reader, Result};

fn count(input: &mut Reader<'_>) -> Result<usize> {
    usize::try_from(input.u64()?).map_err(|_| bad("clip length overflow"))
}

// Predict linearly in the integer word domain. A predictable sample costs
// a zero residual and needs no floating-point interpolation at playback.
fn planes(data: &[u8], out: &mut [u8], stride: usize, reverse: bool) {
    let n = data.len() / stride;
    for offset in (0..stride).step_by(4) {
        let (mut prev, mut step) = (0u32, 0u32);
        for i in 0..n {
            let pos = i * stride + offset;
            let predicted = prev.wrapping_add(step);
            let word = if reverse {
                let bytes = std::array::from_fn(|k| data[(offset + k) * n + i]);
                let word = predicted.wrapping_add(u32::from_le_bytes(bytes));
                out[pos..pos + 4].copy_from_slice(&word.to_le_bytes());
                word
            } else {
                let word = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
                for (k, v) in word
                    .wrapping_sub(predicted)
                    .to_le_bytes()
                    .iter()
                    .enumerate()
                {
                    out[(offset + k) * n + i] = *v;
                }
                word
            };
            step = word.wrapping_sub(prev);
            prev = word;
        }
    }
}

pub(super) fn transform(bytes: &[u8], reverse: bool) -> Result<Vec<u8>> {
    let mut input = Reader(bytes);
    let mut out = bytes.to_vec();
    let name = count(&mut input)?;
    input.take(name)?;
    input.take(9)?; // duration, loop mode, art tick
    let times = count(&mut input)?;
    let size = times
        .checked_mul(4)
        .ok_or_else(|| bad("clip time overflow"))?;
    let at = bytes.len() - input.0.len();
    let stamps = input.take(size)?;
    planes(stamps, &mut out[at..at + size], 4, reverse);
    let flags = count(&mut input)?;
    let all = input.take(flags)?;
    let tracks = count(&mut input)?;
    if flags != tracks.div_ceil(8) {
        return Err(bad("invalid dense track count"));
    }
    for t in 0..tracks {
        let name = count(&mut input)?;
        input.take(name)?;
        let present = input.byte()?;
        let animated = input.byte()?;
        let len = count(&mut input)?;
        let mut data = Reader(input.take(len)?);
        let mut dest = &mut out[bytes.len() - input.0.len() - len..][..len];
        let n = if all[t / 8] & (1 << (t % 8)) != 0 {
            times
        } else {
            let n = data.u32()? as usize;
            let raw = data.take(n.checked_mul(4).ok_or_else(|| bad("clip index overflow"))?)?;
            dest = &mut dest[4..];
            planes(raw, dest, 4, reverse);
            dest = &mut dest[raw.len()..];
            n
        };
        // The rotation lane may mix 4-byte codes with 20-byte precision
        // escapes. Work backwards over the fixed-width channels after it,
        // then transform rotations only when their stride is unambiguous.
        let rows = |flag: u8| {
            if present & flag == 0 {
                0
            } else if animated & flag == 0 {
                1
            } else {
                n
            }
        };
        let mut end = dest.len();
        for (flag, stride) in [(128, 4), (64, 2), (32, 12), (16, 4), (8, 4), (4, 12)] {
            let start = end
                .checked_sub(
                    rows(flag)
                        .checked_mul(stride)
                        .ok_or_else(|| bad("clip channel overflow"))?,
                )
                .ok_or_else(|| bad("short clip channel"))?;
            if stride != 2 && rows(flag) > 1 {
                planes(&data.0[start..end], &mut dest[start..end], stride, reverse);
            }
            end = start;
        }
        let trans = rows(1)
            .checked_mul(12)
            .filter(|&t| t <= end)
            .ok_or_else(|| bad("invalid translation size"))?;
        if trans > 12 {
            planes(&data.0[..trans], dest, 12, reverse);
        }
        if n > 1 && animated & 2 != 0 && (end - trans).is_multiple_of(n) {
            let stride = (end - trans) / n;
            if matches!(stride, 4 | 20) {
                planes(&data.0[trans..end], &mut dest[trans..end], stride, reverse);
            }
        }
    }
    input.finish()?;
    Ok(out)
}
