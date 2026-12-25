//! Standalone Reusable Asset Pack Container (`.vxpack`, magic `VXP1`).
//!
//! Separates reusable creative assets (material palettes, 3D `.vox` bricks, 2.5D `.png` pixel cards,
//! quaternion skeletons, and motion libraries) from scene/world layouts (`.vxc`).

use serde::{Deserialize, Serialize};

use crate::{
    fnv1a_64, FormatError, LegacyPixelCardAssetV2, LegacyRigTemplateV2, MaterialPalette,
    PixelCardAsset, RigTemplate, VoxelBrickAsset, VoxletLimits,
};

pub const VXPACK_MAGIC: [u8; 4] = *b"VXP1";
pub const VXPACK_SCHEMA_VERSION_V2: u16 = 2;
pub const VXPACK_SCHEMA_VERSION: u16 = 3;

#[derive(Deserialize)]
struct LegacyAssetPackV2 {
    meta: AssetPackMeta,
    palette: Option<MaterialPalette>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<LegacyPixelCardAssetV2>,
    rigs: Vec<LegacyRigTemplateV2>,
}

impl From<LegacyAssetPackV2> for VoxletAssetPack {
    fn from(v: LegacyAssetPackV2) -> Self {
        Self {
            meta: v.meta,
            palette: v.palette,
            bricks: v.bricks,
            cards: v.cards.into_iter().map(Into::into).collect(),
            rigs: v.rigs.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetPackMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Self-contained redistributable Voxlet Asset Pack (`.vxpack`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxletAssetPack {
    pub meta: AssetPackMeta,
    pub palette: Option<MaterialPalette>,
    pub bricks: Vec<VoxelBrickAsset>,
    pub cards: Vec<PixelCardAsset>,
    pub rigs: Vec<RigTemplate>,
}

impl VoxletAssetPack {
    pub fn encode_vxpack(&self) -> Result<Vec<u8>, FormatError> {
        let raw = bincode::serialize(self).map_err(|e| FormatError::Codec(e.to_string()))?;
        let checksum = fnv1a_64(&raw);
        let compressed = lz4_flex::compress_prepend_size(&raw);

        let mut out = Vec::with_capacity(14 + compressed.len());
        out.extend_from_slice(&VXPACK_MAGIC);
        out.extend_from_slice(&VXPACK_SCHEMA_VERSION.to_le_bytes());
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&compressed);
        Ok(out)
    }

    pub fn decode_vxpack(bytes: &[u8], limits: &VoxletLimits) -> Result<Self, FormatError> {
        if bytes.len() < 14 || bytes[0..4] != VXPACK_MAGIC {
            return Err(FormatError::InvalidMagic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != VXPACK_SCHEMA_VERSION && version != VXPACK_SCHEMA_VERSION_V2 {
            return Err(FormatError::UnsupportedVersion(version));
        }
        let expected_checksum = u64::from_le_bytes(bytes[6..14].try_into().unwrap());
        let payload = &bytes[14..];
        if payload.len() >= 4 {
            let uncompressed_len =
                u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
            if uncompressed_len > limits.max_uncompressed_bytes {
                return Err(FormatError::LimitExceeded(format!(
                    "uncompressed asset pack size {} exceeds budget {} bytes",
                    uncompressed_len, limits.max_uncompressed_bytes
                )));
            }
        }

        let raw = lz4_flex::decompress_size_prepended(payload)
            .map_err(|e| FormatError::Decompress(e.to_string()))?;
        let actual_checksum = fnv1a_64(&raw);
        if actual_checksum != expected_checksum {
            return Err(FormatError::ChecksumMismatch {
                expected: expected_checksum,
                actual: actual_checksum,
            });
        }

        let pack: Self = if version == VXPACK_SCHEMA_VERSION {
            bincode::deserialize(&raw).map_err(|e| FormatError::Codec(e.to_string()))?
        } else {
            let legacy: LegacyAssetPackV2 =
                bincode::deserialize(&raw).map_err(|e| FormatError::Codec(e.to_string()))?;
            legacy.into()
        };
        if pack.bricks.len() > limits.max_bricks {
            return Err(FormatError::LimitExceeded(format!(
                "asset pack bricks count {} exceeds limit {}",
                pack.bricks.len(),
                limits.max_bricks
            )));
        }
        Ok(pack)
    }
}
