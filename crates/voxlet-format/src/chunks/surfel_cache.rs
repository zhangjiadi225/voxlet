//! Retain verified, independently compressed tiers across edits to a core world.
use super::{
    encode_with, narrow, surfel_codec, Result, SurfelLodTier, VxcChunkEntry, VxcCoreArchive,
};
use crate::{SurfelAsset, VoxletWorldBundle};
use std::{
    collections::BTreeMap,
    hash::{BuildHasher, RandomState},
};

type StoredTier = (VxcChunkEntry, Box<[u8]>);

/// In-memory cache from a fully decoded core archive. No references into the
/// caller's mutable file or world are kept, and keys never enter the format.
#[derive(Debug)]
pub struct SurfelCache {
    hasher: RandomState,
    tiers: BTreeMap<u64, Vec<StoredTier>>,
}

impl VxcCoreArchive<'_> {
    /// Verify the full archive before retaining any static payloads for reuse.
    pub fn decode_reusable(&self) -> Result<(VoxletWorldBundle, SurfelCache)> {
        let world = self.decode_full()?;
        let mut cache = SurfelCache {
            hasher: RandomState::new(),
            tiers: BTreeMap::new(),
        };
        for (i, asset) in world.surfels.iter().enumerate() {
            let mut tiers = Vec::new();
            for j in 0..surfel_codec::tier_count(asset) {
                let (entry, payload) = self.stored(SurfelLodTier, narrow(i)?, narrow(j)?)?;
                tiers.push((entry, payload.into()));
            }
            cache.tiers.insert(cache.key(asset)?, tiers);
        }
        Ok((world, cache))
    }
}

impl SurfelCache {
    // Hash exactly the header (including ID and float bits) and the integer
    // streams it omits. Flatten the planes to hash contiguous primitive slices.
    fn key(&self, asset: &SurfelAsset) -> Result<u64> {
        Ok(self.hasher.hash_one((
            surfel_codec::header_bytes(asset)?,
            asset.points.as_flattened(),
            asset.skin.as_ref().map(|skin| {
                (
                    skin.influences.as_flattened(),
                    skin.extended_joints.as_flattened(),
                )
            }),
        )))
    }

    pub(super) fn get(&self, asset: &SurfelAsset) -> Result<Option<&[StoredTier]>> {
        Ok(self.tiers.get(&self.key(asset)?).map(Vec::as_slice))
    }

    /// Encode a new directory and motion tracks, preserving the stored tier
    /// payloads of unchanged assets even if their indices moved.
    pub(crate) fn encode(&self, world: &VoxletWorldBundle) -> Result<Vec<u8>> {
        encode_with(world, Some(self))
    }
}
