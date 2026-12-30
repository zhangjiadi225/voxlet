//! Addressable .vxc core chunks. Each payload has its own compression context and checksum.
//!
//! The 20-byte header is followed by 36 bytes per directory entry (including
//! the full 64-bit offset and both 32-bit lengths). All integers are little-endian.
//! The optional dense layout retains independent chunk addresses and budgets.
//! A raw or LZ4 block has no length prefix. Integrity covers the directory and
//! the uncompressed bytes of each requested block independently.
//!
//! The archive borrows the file. Decode a manifest to enumerate assets, or use
//! known indices directly. Partial reads require no manifest or cross-GOP state.
mod brick;
mod card_blocks;
mod dense;
mod directory;
mod rig_codec;
mod surfel_cache;
mod surfel_codec;
#[cfg(test)]
mod tests;

use crate::{
    FormatError, MotionClip3D, PixelCardAsset, RigTemplate, SurfelAsset, VoxelBrickAsset,
    VoxletWorldBundle,
};
use bincode::Options;
pub use card_blocks::CARD_GOP_SIZE;
pub use directory::{
    VxcChunkCodec, VxcChunkEntry, VxcChunkKind, VxcCoreArchive, ENTRY_SIZE, HEADER_SIZE,
};
use rig_codec::Rotations;
use serde::{Deserialize, Serialize};
pub use surfel_cache::SurfelCache;
use VxcChunkKind::*;

type Result<T> = std::result::Result<T, FormatError>;

/// Measure the compact rotation encoding used by the skinned mesh sampler.
pub fn roundtrip_rig_clip(clip: &MotionClip3D) -> Result<MotionClip3D> {
    let mut budget = crate::VoxletLimits::default().max_uncompressed_bytes;
    rig_codec::decode(&rig_codec::encode(clip, Rotations::Compact)?, &mut budget)
}

fn bad(reason: &str) -> FormatError {
    FormatError::Codec(reason.into())
}

fn limit(reason: &str) -> FormatError {
    FormatError::LimitExceeded(reason.into())
}

fn narrow(n: usize) -> Result<u32> {
    n.try_into().map_err(|_| limit("core field exceeds u32"))
}

fn charge(budget: &mut usize, count: usize, stride: usize) -> Result<()> {
    *budget = count
        .checked_mul(stride)
        .and_then(|n| budget.checked_sub(n))
        .ok_or_else(|| limit("expanded core data exceeds byte budget"))?;
    Ok(())
}

fn serialize<T: Serialize + ?Sized>(v: &T) -> Result<Vec<u8>> {
    bincode::serialize(v).map_err(|e| bad(&e.to_string()))
}

fn deserialize<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T> {
    bincode::options()
        .with_fixint_encoding()
        .deserialize(bytes)
        .map_err(|e| bad(&e.to_string()))
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| bad("truncated core data"))?;
        self.0 = tail;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn finish(self) -> Result<()> {
        if !self.0.is_empty() {
            return Err(bad("trailing core data"));
        }
        Ok(())
    }
}

/// Scene metadata and lightweight asset headers. The world has no chunk, brick frame,
/// card plane, clip or surfel payloads. Surfel headers live in tier zero for direct access.
#[derive(Debug, Serialize, Deserialize)]
pub struct VxcManifest {
    pub world: VoxletWorldBundle,
    pub brick_frame_counts: Vec<u32>,
    /// Indexed, RGBA and material frame counts, respectively.
    pub card_frame_counts: Vec<[u32; 3]>,
    pub rig_clip_counts: Vec<u32>,
    pub surfels: Vec<SurfelInfo>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SurfelInfo {
    pub id: String,
    pub point_count: u32,
    pub tier_count: u32,
}

fn gops(counts: &[u32; 3]) -> usize {
    (*counts.iter().max().unwrap() as usize).div_ceil(CARD_GOP_SIZE)
}

impl VxcManifest {
    fn from_world(b: &VoxletWorldBundle) -> Result<Self> {
        let world = VoxletWorldBundle {
            meta: b.meta.clone(),
            palette: b.palette.clone(),
            environment: b.environment.clone(),
            chunks: vec![],
            bricks: b
                .bricks
                .iter()
                .map(|a| VoxelBrickAsset {
                    id: a.id.clone(),
                    dims: a.dims,
                    pivot: a.pivot,
                    frames: vec![],
                })
                .collect(),
            cards: b
                .cards
                .iter()
                .map(|a| PixelCardAsset {
                    id: a.id.clone(),
                    width: a.width,
                    height: a.height,
                    pivot_uv: a.pivot_uv,
                    facing: a.facing,
                    card_palette: a.card_palette.clone(),
                    frames: vec![],
                    rgba_frames: vec![],
                    indexed_delta_frames: vec![],
                })
                .collect(),
            placed_cards: b.placed_cards.clone(),
            rigs: b
                .rigs
                .iter()
                .map(|a| RigTemplate {
                    id: a.id.clone(),
                    bones: a.bones.clone(),
                    clips: vec![],
                    walk_reference_speed: a.walk_reference_speed,
                    sockets: a.sockets.clone(),
                    extensions: None,
                })
                .collect(),
            splines: b.splines.clone(),
            actors: b.actors.clone(),
            director_cues: b.director_cues.clone(),
            camera_presets: b.camera_presets.clone(),
            scroll_tour: b.scroll_tour.clone(),
            surfels: vec![],
            surfel_bindings: b.surfel_bindings.clone(),
        };
        Ok(Self {
            world,
            brick_frame_counts: b
                .bricks
                .iter()
                .map(|b| narrow(b.frames.len()))
                .collect::<Result<_>>()?,
            card_frame_counts: b
                .cards
                .iter()
                .map(|c| {
                    Ok([
                        narrow(c.indexed_delta_frames.len())?,
                        narrow(c.rgba_frames.len())?,
                        narrow(c.frames.len())?,
                    ])
                })
                .collect::<Result<_>>()?,
            rig_clip_counts: b
                .rigs
                .iter()
                .map(|r| narrow(r.clips.len()))
                .collect::<Result<_>>()?,
            surfels: b
                .surfels
                .iter()
                .map(|s| {
                    Ok(SurfelInfo {
                        id: s.id.clone(),
                        point_count: narrow(s.points.len())?,
                        tier_count: narrow(surfel_codec::tier_count(s))?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }

    fn chunk_count(&self) -> Result<usize> {
        self.brick_frame_counts
            .iter()
            .chain(&self.rig_clip_counts)
            .map(|&n| n as usize)
            .chain(self.card_frame_counts.iter().map(gops))
            .chain(self.surfels.iter().map(|s| s.tier_count as usize))
            .try_fold(2usize, usize::checked_add)
            .ok_or_else(|| limit("core chunk count overflow"))
    }
}

pub(crate) fn encode(
    bundle: &VoxletWorldBundle,
    cache: Option<&SurfelCache>,
    caps: u16,
    extensions: Vec<(VxcChunkKind, u32, u32, Vec<u8>)>,
    compact: bool,
) -> Result<Vec<u8>> {
    let manifest = VxcManifest::from_world(bundle)?;
    let count = manifest
        .chunk_count()?
        .checked_add(extensions.len())
        .ok_or_else(|| limit("scene chunk count overflow"))?;
    if caps != 0 && count > crate::VoxletLimits::default().max_chunks {
        return Err(limit("too many scene chunks"));
    }
    // A single directory covers core and extension records. Point data is
    // written once at its final offset, including tiers reused from the cache.
    let mut out = directory::Writer::new(count, caps, compact)?;
    out.push(Manifest, 0, 0, &serialize(&manifest)?)?;
    out.push(WorldChunks, 0, 0, &serialize(&bundle.chunks)?)?;
    for (i, brick) in bundle.bricks.iter().enumerate() {
        for (j, frame) in brick.frames.iter().enumerate() {
            out.push(BrickFrame, i, j, &brick::encode(frame)?)?;
        }
    }
    for (i, card) in bundle.cards.iter().enumerate() {
        let mut prev = Vec::new();
        for j in 0..gops(&manifest.card_frame_counts[i]) {
            out.push(CardGop, i, j, &card_blocks::encode(card, j, &mut prev)?)?;
        }
    }
    // A small angular error at any ancestor moves a rigid attachment's contact
    // point. Preserve the whole chain, including when rebuilding a cached scene.
    let rigid: std::collections::HashSet<_> = bundle
        .surfel_bindings
        .iter()
        .filter(|binding| binding.inverse_bind_matrices.is_empty())
        .map(|binding| binding.rig_id.as_str())
        .collect();
    for (i, rig) in bundle.rigs.iter().enumerate() {
        let rotations = if rigid.contains(rig.id.as_str()) {
            Rotations::Exact
        } else {
            Rotations::Compact
        };
        for (j, clip) in rig.clips.iter().enumerate() {
            out.push(RigClip, i, j, &rig_codec::encode(clip, rotations)?)?;
        }
    }
    for (i, asset) in bundle.surfels.iter().enumerate() {
        if let Some(cache) = cache {
            if let Some(tiers) = cache.get(asset)? {
                for (entry, payload) in tiers {
                    let mut entry = *entry;
                    entry.asset_index = narrow(i)?;
                    out.append(entry, payload);
                }
                continue;
            }
        }
        for j in 0..surfel_codec::tier_count(asset) {
            out.push_tier(i, j, &surfel_codec::encode(asset, j)?)?;
        }
    }
    for (kind, asset, sub, raw) in extensions {
        out.push(kind, asset as usize, sub as usize, &raw)?;
    }
    Ok(out.finish())
}

#[cfg(feature = "compact")]
pub(crate) fn repack(
    bytes: &[u8],
    caps: u16,
    core: &[VxcChunkEntry],
    extensions: &[VxcChunkEntry],
    world: &VoxletWorldBundle,
) -> Result<Vec<u8>> {
    let mut entries: Vec<_> = core.iter().chain(extensions).copied().collect();
    entries.sort_unstable_by_key(|e| e.offset);
    let mut writer = directory::Writer::new(entries.len(), caps, true)?;
    for entry in entries {
        let start = entry.offset as usize;
        writer.repack(
            entry,
            &bytes[start..start + entry.compressed_len as usize],
            world,
        )?;
    }
    Ok(writer.finish())
}

impl VxcCoreArchive<'_> {
    pub fn decode_manifest(&self) -> Result<VxcManifest> {
        let m: VxcManifest = deserialize(&self.payload(Manifest, 0, 0)?)?;
        let b = &m.world;
        if b.bricks.len() != m.brick_frame_counts.len()
            || b.cards.len() != m.card_frame_counts.len()
            || b.rigs.len() != m.rig_clip_counts.len()
            || m.chunk_count()? != self.chunks().len()
            || !b.chunks.is_empty()
            || !b.surfels.is_empty()
            || b.bricks.iter().any(|v| !v.frames.is_empty())
            || b.cards.iter().any(|c| {
                !c.frames.is_empty()
                    || !c.rgba_frames.is_empty()
                    || !c.indexed_delta_frames.is_empty()
            })
            || b.rigs.iter().any(|r| !r.clips.is_empty())
        {
            return Err(bad("inconsistent core manifest"));
        }
        if m.surfels.len() > self.limits.max_surfels
            || m.surfels
                .iter()
                .any(|s| s.point_count as usize > self.limits.max_surfel_points_per_asset)
        {
            return Err(limit("surfel manifest exceeds limits"));
        }
        b.validate_limits(&self.limits)?;
        Ok(m)
    }

    /// Returns reconstructed palette indices, or the card's native RGBA/material frames.
    pub fn decode_card_gop(&self, card_idx: u32, gop_idx: u32) -> Result<Vec<Vec<u8>>> {
        let mut budget = self.limits.max_uncompressed_bytes;
        let group = card_blocks::decode(&self.payload(CardGop, card_idx, gop_idx)?, &mut budget)?;
        Ok(group.primary())
    }

    /// Decode one clip. Animated unit rotations are approximate, with a raw
    /// escape for non-unit samples or errors reaching 0.002 radians.
    pub fn decode_rig_clip(&self, rig_idx: u32, clip_idx: u32) -> Result<MotionClip3D> {
        let mut budget = self.limits.max_uncompressed_bytes;
        rig_codec::decode(&self.payload(RigClip, rig_idx, clip_idx)?, &mut budget)
    }

    /// Load the requested prefix, including any final uncalibrated remainder
    /// when the index reaches or exceeds the last tier.
    pub fn decode_surfel_up_to_lod(
        &self,
        surfel_idx: u32,
        max_tier_idx: u32,
    ) -> Result<SurfelAsset> {
        let mut budget = self.limits.max_uncompressed_bytes;
        let asset = self.read_surfel(surfel_idx, max_tier_idx, &mut budget)?;
        asset.validate(&self.limits)?;
        Ok(asset)
    }

    fn read_surfel(&self, idx: u32, max_tier: u32, budget: &mut usize) -> Result<SurfelAsset> {
        let tier = |j| {
            let (entry, bytes) = self.stored(SurfelLodTier, idx, j)?;
            let mut positions = None;
            let raw = entry.unpack_with_positions(bytes, &mut positions)?;
            Ok::<_, FormatError>((raw, positions))
        };
        let (first, positions) = tier(0)?;
        let (mut asset, total, data) = surfel_codec::header(&first)?;
        if total > self.limits.max_surfel_points_per_asset {
            return Err(limit("too many surfel points"));
        }
        let tiers = surfel_codec::tiers(&asset.lod_levels, total);
        surfel_codec::append(&mut asset, 0, total, data, positions, budget)?;
        drop(first);
        for j in 1..tiers.min((max_tier as usize).saturating_add(1)) {
            let (data, positions) = tier(narrow(j)?)?;
            surfel_codec::append(&mut asset, j, total, &data, positions, budget)?;
        }
        asset
            .lod_levels
            .retain(|l| l.count as usize <= asset.points.len());
        Ok(asset)
    }

    pub fn decode_full(&self) -> Result<VoxletWorldBundle> {
        let m = self.decode_manifest()?;
        let mut b = m.world;
        let mut budget = self.limits.max_uncompressed_bytes;
        b.chunks = deserialize(&self.payload(WorldChunks, 0, 0)?)?;
        for (i, brick) in b.bricks.iter_mut().enumerate() {
            for j in 0..m.brick_frame_counts[i] {
                brick.frames.push(brick::decode(
                    &self.payload(BrickFrame, narrow(i)?, j)?,
                    &mut budget,
                )?);
            }
        }
        for (i, card) in b.cards.iter_mut().enumerate() {
            let mut prev = Vec::new();
            let counts = &m.card_frame_counts[i];
            for j in 0..gops(counts) {
                let group = card_blocks::decode(
                    &self.payload(CardGop, narrow(i)?, narrow(j)?)?,
                    &mut budget,
                )?;
                group.append(card, &mut prev, counts, j)?;
            }
        }
        for (i, rig) in b.rigs.iter_mut().enumerate() {
            for j in 0..m.rig_clip_counts[i] {
                rig.clips.push(rig_codec::decode(
                    &self.payload(RigClip, narrow(i)?, j)?,
                    &mut budget,
                )?);
            }
        }
        for (i, info) in m.surfels.iter().enumerate() {
            let s = self.read_surfel(narrow(i)?, u32::MAX, &mut budget)?;
            if s.id != info.id
                || s.points.len() != info.point_count as usize
                || surfel_codec::tier_count(&s) != info.tier_count as usize
            {
                return Err(bad("surfel manifest mismatch"));
            }
            b.surfels.push(s);
        }
        b.validate_limits(&self.limits)?;
        Ok(b)
    }
}
