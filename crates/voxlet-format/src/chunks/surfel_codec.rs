//! Incremental LOD slices. The first slice carries the header, subsequent slices
//! contain only new points and skin bytes. All arithmetic stays in quantized space.
use super::{bad, charge, deserialize, narrow, serialize, Reader, Result};
use crate::{
    surfel::{unzigzag_u8, zigzag_u8},
    SurfelAsset, SurfelLodLevel, SurfelSkinStream,
};

pub(super) const BLOCK: usize = 64;

pub fn tiers(levels: &[SurfelLodLevel], n: usize) -> usize {
    levels.len() + usize::from(levels.last().is_none_or(|l| (l.count as usize) < n))
}

pub fn tier_count(asset: &SurfelAsset) -> usize {
    tiers(&asset.lod_levels, asset.points.len())
}

fn end(asset: &SurfelAsset, tier: usize, total: usize) -> usize {
    asset
        .lod_levels
        .get(tier)
        .map_or(total, |l| l.count as usize)
}

pub(super) fn header_bytes(a: &SurfelAsset) -> Result<Vec<u8>> {
    let meta = SurfelAsset {
        id: a.id.clone(),
        bounds_min: a.bounds_min,
        bounds_max: a.bounds_max,
        radius_scale: a.radius_scale,
        surface_area: a.surface_area,
        points: vec![].into(),
        skin: a.skin.as_ref().map(|s| SurfelSkinStream {
            joint_palette: s.joint_palette.clone(),
            influences: vec![],
            extended_joints: vec![],
            bone_weighted_centroids: s.bone_weighted_centroids.clone(),
            bone_local_bounds: s.bone_local_bounds.clone(),
        }),
        lod_levels: a.lod_levels.clone(),
        outline_enabled: a.outline_enabled,
        double_sided: a.double_sided,
        unlit_shading: a.unlit_shading,
        morph_table: None,
    };
    serialize(&(meta, narrow(a.points.len())?))
}

pub(super) struct Tier<'a> {
    pub raw: Vec<u8>,
    pub points: &'a [[u32; 4]],
    pub attributes: usize,
}

pub(super) fn encode(a: &SurfelAsset, tier: usize) -> Result<Tier<'_>> {
    let n = a.points.len();
    let start = if tier == 0 { 0 } else { end(a, tier - 1, n) };
    let range = start..end(a, tier, n);
    let points = a
        .points
        .get(range.clone())
        .ok_or_else(|| bad("invalid LOD range"))?;
    let mut out = Vec::new();
    if tier == 0 {
        let header = header_bytes(a)?;
        out.extend(narrow(header.len())?.to_le_bytes());
        out.extend(header);
    }
    for block in points.chunks(BLOCK) {
        pack_block(block, &mut out);
    }
    let attributes = out.len();
    for channel in 0..8 {
        let mut prev = 0u8;
        for p in points {
            let value = p[2 + channel / 4].to_le_bytes()[channel % 4];
            out.push(zigzag_u8(value.wrapping_sub(prev)));
            prev = value;
        }
    }
    if let Some(s) = &a.skin {
        if s.influences.len() != n
            || (!s.extended_joints.is_empty() && s.extended_joints.len() != n)
        {
            return Err(bad("unaligned skin streams"));
        }
        let ext = (!s.extended_joints.is_empty()).then(|| &s.extended_joints[range.clone()]);
        encode_skin(&s.influences[range], ext, &mut out);
    }
    Ok(Tier {
        raw: out,
        points,
        attributes,
    })
}

pub fn header(bytes: &[u8]) -> Result<(SurfelAsset, usize, &[u8])> {
    let mut input = Reader(bytes);
    let size = input.u32()? as usize;
    let (asset, n): (SurfelAsset, u32) = deserialize(input.take(size)?)?;
    if !asset.points.is_empty()
        || asset
            .skin
            .as_ref()
            .is_some_and(|s| !s.influences.is_empty() || !s.extended_joints.is_empty())
        || asset.lod_levels.iter().any(|l| l.count == 0 || l.count > n)
        || asset.lod_levels.windows(2).any(|w| w[0].count > w[1].count)
    {
        return Err(bad("invalid surfel tier header"));
    }
    Ok((asset, n as usize, input.0))
}

// Dense tiers restore positions while reconstructing the canonical bytes
// for checksum verification. Carry them through so playback reads them once.
pub(super) struct Positions {
    pub points: Vec<[u32; 4]>,
    pub packed_len: usize,
}

pub(super) fn append(
    asset: &mut SurfelAsset,
    tier: usize,
    total: usize,
    data: &[u8],
    positions: Option<Positions>,
    budget: &mut usize,
) -> Result<()> {
    let mut input = Reader(data);
    let start = asset.points.len();
    let stop = end(asset, tier, total);
    let len = stop
        .checked_sub(start)
        .ok_or_else(|| bad("invalid tier length"))?;
    charge(budget, len, 16)?;
    if len > data.len() / 8 {
        return Err(bad("truncated point planes"));
    }
    if let Some(decoded) = positions {
        if decoded.points.len() != len {
            return Err(bad("dense tier count mismatch"));
        }
        input.take(decoded.packed_len)?;
        if start == 0 {
            asset.points = decoded.points.into();
        } else {
            asset.points.extend_from_slice(&decoded.points);
        }
    } else {
        asset.points.resize(stop, [0; 4]);
        for block in asset.points[start..].chunks_mut(BLOCK) {
            unpack_block(&mut input, block)?;
        }
    }
    let points = &mut asset.points[start..];
    for channel in 0..8 {
        let mut prev = 0u8;
        for (p, &zz) in points.iter_mut().zip(input.take(len)?) {
            prev = prev.wrapping_add(unzigzag_u8(zz));
            p[2 + channel / 4] |= (prev as u32) << (8 * (channel % 4));
        }
    }
    if let Some(s) = &mut asset.skin {
        decode_skin(&mut input, s, len, budget)?;
    }
    input.finish()
}

pub(super) fn components(p: &[u32; 4]) -> [u16; 4] {
    [
        p[0] as u16,
        (p[0] >> 16) as u16,
        p[1] as u16,
        (p[1] >> 16) as u16,
    ]
}

pub(super) fn pack_block(block: &[[u32; 4]], out: &mut Vec<u8>) {
    let mut min = [u16::MAX; 4];
    let mut max = [0u16; 4];
    for p in block {
        let v = components(p);
        for k in 0..4 {
            min[k] = min[k].min(v[k]);
            max[k] = max[k].max(v[k]);
        }
    }
    let widths: [u32; 4] = std::array::from_fn(|k| 16 - (max[k] - min[k]).leading_zeros());
    let mut codes = 0u16;
    let mut wide = 0u8;
    for k in 0..4 {
        out.extend(min[k].to_le_bytes());
        codes |= (widths[k].min(15) as u16) << (k * 4);
        wide |= u8::from(widths[k] == 16) << k;
    }
    out.extend(codes.to_le_bytes());
    // 17 widths do not fit a nibble. Escape 15 with a shared 16-bit-channel mask.
    if widths.iter().any(|&w| w >= 15) {
        out.push(wide);
    }
    let (mut bits, mut used) = (0u32, 0u32);
    for k in 0..4 {
        for p in block {
            bits |= ((components(p)[k] - min[k]) as u32) << used;
            used += widths[k];
            while used >= 8 {
                out.push(bits as u8);
                bits >>= 8;
                used -= 8;
            }
        }
    }
    if used > 0 {
        out.push(bits as u8);
    }
}

fn unpack_block(input: &mut Reader<'_>, block: &mut [[u32; 4]]) -> Result<()> {
    let min = [input.u16()?, input.u16()?, input.u16()?, input.u16()?];
    let codes = input.u16()?;
    let mut widths = [0, 4, 8, 12].map(|s| (codes as u32 >> s) & 15);
    if widths.contains(&15) {
        let wide = input.byte()?;
        if wide > 0x0f {
            return Err(bad("invalid width mask"));
        }
        for (k, w) in widths.iter_mut().enumerate() {
            if wide & (1 << k) != 0 {
                if *w != 15 {
                    return Err(bad("invalid width escape"));
                }
                *w = 16;
            }
        }
    }
    let (mut bits, mut used) = (0u32, 0u32);
    for k in 0..4 {
        let width = widths[k];
        for p in &mut *block {
            while used < width {
                bits |= (input.byte()? as u32) << used;
                used += 8;
            }
            let v = min[k] as u32 + (bits & ((1 << width) - 1));
            if v > 65535 {
                return Err(bad("surfel delta overflow"));
            }
            p[k / 2] |= v << ((k % 2) * 16);
            bits >>= width;
            used -= width;
        }
    }
    Ok(())
}

const JOINTS: [usize; 4] = [1, 2, 4, 4];
const WEIGHTS: [usize; 4] = [0, 1, 3, 4];

fn mode(j: [u16; 4], w: [u8; 4]) -> usize {
    if w == [255, 0, 0, 0] && j[1..] == [0; 3] {
        0
    } else if w[2..] == [0; 2] && j[2..] == [0; 2] && w[0] as u16 + w[1] as u16 == 255 {
        1
    } else if w.iter().map(|&v| v as u16).sum::<u16>() == 255 {
        2
    } else {
        3
    }
}

fn encode_skin(influences: &[[u32; 2]], ext: Option<&[[u16; 4]]>, out: &mut Vec<u8>) {
    // Extended joints supersede the compact word. Preserve even unused, nonzero words.
    let extra = ext.is_some() && influences.iter().any(|p| p[0] != 0);
    out.push(u8::from(ext.is_some()) | (u8::from(extra) << 1));
    let mut modes = vec![0; influences.len().div_ceil(4)];
    let mut planes = std::array::from_fn::<_, 4, _>(|m| {
        vec![Vec::new(); JOINTS[m] * (1 + usize::from(ext.is_some())) + WEIGHTS[m]]
    });
    for (i, &[jw, ww]) in influences.iter().enumerate() {
        let j = ext.map_or_else(|| jw.to_le_bytes().map(u16::from), |e| e[i]);
        let w = ww.to_le_bytes();
        let m = mode(j, w);
        modes[i / 4] |= (m as u8) << (2 * (i % 4));
        let mut channels = planes[m].iter_mut();
        for joint in &j[..JOINTS[m]] {
            channels.next().unwrap().push(*joint as u8);
            if ext.is_some() {
                channels.next().unwrap().push((joint >> 8) as u8);
            }
        }
        for (plane, &weight) in channels.zip(&w) {
            plane.push(weight);
        }
    }
    out.extend(modes);
    for plane in planes.into_iter().flatten() {
        out.extend(plane);
    }
    if extra {
        for pair in influences {
            out.extend(pair[0].to_le_bytes());
        }
    }
}

fn decode_skin(
    input: &mut Reader<'_>,
    s: &mut SurfelSkinStream,
    n: usize,
    budget: &mut usize,
) -> Result<()> {
    let flags = input.byte()?;
    let ext = flags & 1 != 0;
    if !matches!(flags, 0 | 1 | 3)
        || (!s.influences.is_empty() && ext == s.extended_joints.is_empty())
    {
        return Err(bad("inconsistent skin flags"));
    }
    charge(budget, n, if ext { 16 } else { 8 })?;
    let modes = input.take(n.div_ceil(4))?;
    let mode_at = |i: usize| ((modes[i / 4] >> (2 * (i % 4))) & 3) as usize;
    let mut counts = [0usize; 4];
    for i in 0..n {
        counts[mode_at(i)] += 1;
    }
    let mut planes = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for m in 0..4 {
        for _ in 0..JOINTS[m] * (1 + usize::from(ext)) + WEIGHTS[m] {
            planes[m].push(input.take(counts[m])?);
        }
    }
    let mut positions = [0usize; 4];
    for i in 0..n {
        let m = mode_at(i);
        let index = positions[m];
        positions[m] += 1;
        let mut channels = planes[m].iter().map(|p| p[index]);
        let mut j = [0u16; 4];
        for joint in &mut j[..JOINTS[m]] {
            *joint = channels.next().unwrap() as u16;
            if ext {
                *joint |= (channels.next().unwrap() as u16) << 8;
            }
        }
        let mut w = [0u8; 4];
        for (dest, value) in w.iter_mut().zip(channels) {
            *dest = value;
        }
        if m != 3 {
            let sum = w.iter().map(|&v| v as u16).sum::<u16>();
            w[WEIGHTS[m]] = 255u16
                .checked_sub(sum)
                .ok_or_else(|| bad("skin weight overflow"))? as u8;
        }
        let word = if ext {
            s.extended_joints.push(j);
            if flags & 2 != 0 {
                input.u32()?
            } else {
                0
            }
        } else {
            u32::from_le_bytes(j.map(|v| v as u8))
        };
        s.influences.push([word, u32::from_le_bytes(w)]);
    }
    Ok(())
}
