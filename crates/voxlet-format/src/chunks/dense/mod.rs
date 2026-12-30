//! An optional, chunk-local storage layout. The outer raw record contains a
//! scene-specific prefix and an independent DEFLATE stream of reversible planes.
//! Directory lengths, allocation budgets and checksums refer to the canonical
//! bytes, including the prefix. Old readers reject the layout flag on open.
mod curves;
mod morph;
mod points;

use super::{bad, Reader, Result, VxcChunkKind as Kind};

pub(super) const DENSE: u8 = 1;

pub(super) fn supported(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::SurfelLodTier | Kind::RigClip | Kind::RigDrivers | Kind::SurfelMorphTable
    )
}

// Leave local surface headers and rig/morph indices outside the stream. The
// same prototype can have a different name, palette or index in another cast.
pub(super) fn prefix_len(kind: Kind, sub: u32, bytes: &[u8]) -> Result<usize> {
    let n = match kind {
        Kind::SurfelLodTier if sub == 0 => 4usize
            .checked_add(Reader(bytes).u32()? as usize)
            .ok_or_else(|| bad("surface header overflow"))?,
        Kind::SurfelMorphTable | Kind::RigDrivers => 4,
        _ => 0,
    };
    if n > bytes.len() {
        return Err(bad("truncated dense prefix"));
    }
    Ok(n)
}

#[cfg(feature = "compact")]
pub(super) fn pack(
    kind: Kind,
    sub: u32,
    raw: &[u8],
    tier: Option<&super::surfel_codec::Tier<'_>>,
) -> Result<Vec<u8>> {
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;
    let (prefix, body) = raw.split_at(prefix_len(kind, sub, raw)?);
    let planes = match kind {
        Kind::SurfelLodTier => points::pack(tier.ok_or_else(|| bad("missing tier"))?)?,
        Kind::RigClip => curves::transform(body, false)?,
        Kind::SurfelMorphTable => morph::pack(body)?,
        Kind::RigDrivers => body.to_vec(),
        _ => return Err(bad("unsupported dense layout")),
    };
    // Incompressible tiny tiers can have more layout metadata than data.
    // Never emit a candidate that the budgeted reader would reject.
    if planes.len() > plane_budget(body.len()) {
        return Ok(raw.to_vec());
    }
    let mut out = prefix.to_vec();
    out.extend(super::narrow(planes.len())?.to_le_bytes());
    let mut encoder = DeflateEncoder::new(out, Compression::best());
    encoder
        .write_all(&planes)
        .map_err(|e| bad(&e.to_string()))?;
    encoder.finish().map_err(|e| bad(&e.to_string()))
}

fn plane_budget(canonical: usize) -> usize {
    // At least eight attribute bytes per point in the original, at most
    // eight more for expanded position/radius planes plus a small header.
    canonical.saturating_mul(2).saturating_add(8)
}

pub(super) fn unpack(
    kind: Kind,
    sub: u32,
    stored: &[u8],
    len: usize,
    positions: &mut Option<super::surfel_codec::Positions>,
) -> Result<Vec<u8>> {
    use flate2::{Decompress, FlushDecompress, Status};
    let (prefix, body) = stored.split_at(prefix_len(kind, sub, stored)?);
    let expected = len
        .checked_sub(prefix.len())
        .ok_or_else(|| bad("oversized dense prefix"))?;
    let mut input = Reader(body);
    let n = input.u32()? as usize;
    if n > plane_budget(expected) {
        return Err(bad("dense planes exceed chunk budget"));
    }
    let mut planes = vec![0; n];
    let mut stream = Decompress::new(false);
    let status = stream
        .decompress(input.0, &mut planes, FlushDecompress::Finish)
        .map_err(|e| crate::FormatError::Decompress(e.to_string()))?;
    if status != Status::StreamEnd
        || stream.total_in() != input.0.len() as u64
        || stream.total_out() != n as u64
    {
        return Err(bad("dense stream length mismatch"));
    }
    if kind == Kind::RigClip && n == expected {
        return curves::transform(&planes, true);
    }
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(prefix);
    match kind {
        Kind::SurfelLodTier => *positions = Some(points::unpack(&planes, expected, &mut out)?),
        Kind::SurfelMorphTable => morph::unpack(&planes, expected, &mut out)?,
        Kind::RigDrivers if n == expected => out.extend_from_slice(&planes),
        _ => return Err(bad("invalid dense layout")),
    }
    if out.len() != len {
        return Err(bad("restored dense length mismatch"));
    }
    Ok(out)
}
