//! Standalone Reusable Asset Pack Container (`.vxpack`, magic `VXP1`).
//!
//! Separates reusable creative assets (material palettes, 3D `.vox` bricks, 2.5D `.png` pixel cards,
//! quaternion skeletons, and motion libraries) from scene/world layouts (`.vxc`).

use serde::{Deserialize, Serialize};

use crate::surfel::WireSurfelAsset;
use crate::{
    fnv1a_64, FormatError, LegacyPixelCardAssetV2, LegacyRigTemplateV2, MaterialPalette,
    PixelCardAsset, RigTemplate, SurfelAsset, SurfelRigBinding, VoxelBrickAsset, VoxletLimits,
};

pub const VXPACK_MAGIC: [u8; 4] = *b"VXP1";
pub const VXPACK_SCHEMA_VERSION_V2: u16 = 2;
pub const VXPACK_SCHEMA_VERSION_V3: u16 = 3;
pub const VXPACK_SCHEMA_VERSION: u16 = 4;
pub const VXPACK_SCHEMA_VERSION_V5: u16 = 5;
pub const VXPACK_SCHEMA_VERSION_V6: u16 = 6;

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
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        }
    }
}

#[derive(Serialize)]
struct AssetPackV4Ref<'a> {
    meta: &'a AssetPackMeta,
    palette: &'a Option<MaterialPalette>,
    bricks: &'a [VoxelBrickAsset],
    cards: &'a [PixelCardAsset],
    rigs: &'a [RigTemplate],
    surfels: &'a [WireSurfelAsset],
    surfel_bindings: &'a [SurfelRigBinding],
}

#[derive(Deserialize)]
struct AssetPackV4Wire {
    meta: AssetPackMeta,
    palette: Option<MaterialPalette>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<PixelCardAsset>,
    rigs: Vec<RigTemplate>,
    surfels: Vec<WireSurfelAsset>,
    surfel_bindings: Vec<SurfelRigBinding>,
}

impl AssetPackV4Wire {
    fn into_pack(self) -> Result<VoxletAssetPack, FormatError> {
        let mut surfels = Vec::with_capacity(self.surfels.len());
        for ws in self.surfels {
            surfels.push(ws.into_asset()?);
        }
        Ok(VoxletAssetPack {
            meta: self.meta,
            palette: self.palette,
            bricks: self.bricks,
            cards: self.cards,
            rigs: self.rigs,
            surfels,
            surfel_bindings: self.surfel_bindings,
        })
    }
}

#[derive(Serialize)]
struct AssetPackV3Ref<'a> {
    meta: &'a AssetPackMeta,
    palette: &'a Option<MaterialPalette>,
    bricks: &'a [VoxelBrickAsset],
    cards: &'a [PixelCardAsset],
    rigs: &'a [RigTemplate],
}

#[derive(Deserialize)]
struct LegacyAssetPackV3 {
    meta: AssetPackMeta,
    palette: Option<MaterialPalette>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<PixelCardAsset>,
    rigs: Vec<RigTemplate>,
}

impl From<LegacyAssetPackV3> for VoxletAssetPack {
    fn from(v: LegacyAssetPackV3) -> Self {
        Self {
            meta: v.meta,
            palette: v.palette,
            bricks: v.bricks,
            cards: v.cards,
            rigs: v.rigs,
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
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
    /// Hollow 3D surface particle shells (Schema v4).
    #[serde(default)]
    pub surfels: Vec<SurfelAsset>,
    /// Rig-to-surfel bindings carrying inverse bind matrices (Schema v4).
    #[serde(default)]
    pub surfel_bindings: Vec<SurfelRigBinding>,
}

#[derive(Serialize)]
struct AssetPackV5Ref<'a> {
    required_capabilities: u32,
    meta: &'a AssetPackMeta,
    palette: &'a Option<MaterialPalette>,
    bricks: &'a [VoxelBrickAsset],
    cards: &'a [PixelCardAsset],
    rigs: &'a [RigTemplate],
    surfels: &'a [WireSurfelAsset],
    surfel_bindings: &'a [SurfelRigBinding],
    rig_extensions: Vec<Option<&'a crate::RigExtensions>>,
    morph_tables: Vec<Option<&'a crate::SurfelMorphTable>>,
}

#[derive(Deserialize)]
struct AssetPackV5Wire {
    required_capabilities: u32,
    meta: AssetPackMeta,
    palette: Option<MaterialPalette>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<PixelCardAsset>,
    rigs: Vec<RigTemplate>,
    surfels: Vec<WireSurfelAsset>,
    surfel_bindings: Vec<SurfelRigBinding>,
    rig_extensions: Vec<Option<crate::drivers::RigExtensions>>,
    morph_tables: Vec<Option<crate::surfel::SurfelMorphTable>>,
}

impl AssetPackV5Wire {
    fn into_pack(
        self,
        limits: &VoxletLimits,
        layers: Option<&[u8]>,
    ) -> Result<VoxletAssetPack, FormatError> {
        if (self.required_capabilities & !crate::KNOWN_CAPABILITIES) != 0
            || (self.required_capabilities & crate::CAP_LIVE_LAYERS != 0) != layers.is_some()
        {
            return Err(FormatError::Codec(format!(
                "unsupported vxpack capability bits for this version: {:#x}",
                self.required_capabilities
            )));
        }
        if self.rig_extensions.len() != self.rigs.len()
            || self.morph_tables.len() != self.surfels.len()
        {
            return Err(FormatError::Codec(
                "vxpack extension table length mismatch".into(),
            ));
        }
        let mut rigs = self.rigs;
        for (rig, ext) in rigs.iter_mut().zip(self.rig_extensions) {
            rig.extensions = ext;
        }
        if let Some(layers) = layers {
            crate::live_layers::apply_table(&mut rigs, layers)?;
        }
        let mut surfels = Vec::with_capacity(self.surfels.len());
        for (ws, mt) in self.surfels.into_iter().zip(self.morph_tables) {
            let mut asset = ws.into_asset()?;
            if let Some(ref t) = mt {
                t.validate(asset.point_count(), limits)?;
            }
            asset.morph_table = mt;
            surfels.push(asset);
        }
        let pack = VoxletAssetPack {
            meta: self.meta,
            palette: self.palette,
            bricks: self.bricks,
            cards: self.cards,
            rigs,
            surfels,
            surfel_bindings: self.surfel_bindings,
        };
        if self.required_capabilities == 0
            || self.required_capabilities != pack.required_capabilities()
        {
            return Err(FormatError::Codec("vxpack capability mismatch".into()));
        }
        crate::drivers::validate_extensions(&pack.rigs, &pack.surfels, &pack.cards, limits)?;
        Ok(pack)
    }
}

impl VoxletAssetPack {
    pub fn required_capabilities(&self) -> u32 {
        crate::v6::required_capabilities(&self.rigs, &self.surfels)
    }

    pub fn encode_vxpack(&self) -> Result<Vec<u8>, FormatError> {
        let caps = self.required_capabilities();
        if caps != 0 {
            crate::drivers::validate_extensions(
                &self.rigs,
                &self.surfels,
                &self.cards,
                &VoxletLimits::default(),
            )?;
        }
        let (version, raw) = if caps != 0 {
            let wire_surfels: Vec<WireSurfelAsset> = self
                .surfels
                .iter()
                .map(WireSurfelAsset::from_asset)
                .collect();
            let rig_extensions = self.rigs.iter().map(|r| r.extensions.as_ref()).collect();
            let morph_tables = self
                .surfels
                .iter()
                .map(|s| s.morph_table.as_ref())
                .collect();
            let v5 = AssetPackV5Ref {
                required_capabilities: caps,
                meta: &self.meta,
                palette: &self.palette,
                bricks: &self.bricks,
                cards: &self.cards,
                rigs: &self.rigs,
                surfels: &wire_surfels,
                surfel_bindings: &self.surfel_bindings,
                rig_extensions,
                morph_tables,
            };
            // v6 appends one rig-aligned table. Never extend the nested v5
            // bincode records in place: their boundaries are implicit.
            let (version, bytes) = if caps & crate::CAP_LIVE_LAYERS != 0 {
                (
                    VXPACK_SCHEMA_VERSION_V6,
                    bincode::serialize(&(v5, crate::live_layers::encode_table(&self.rigs)?)),
                )
            } else {
                (VXPACK_SCHEMA_VERSION_V5, bincode::serialize(&v5))
            };
            (
                version,
                bytes.map_err(|e| FormatError::Codec(e.to_string()))?,
            )
        } else if self.surfels.is_empty() && self.surfel_bindings.is_empty() {
            let v3 = AssetPackV3Ref {
                meta: &self.meta,
                palette: &self.palette,
                bricks: &self.bricks,
                cards: &self.cards,
                rigs: &self.rigs,
            };
            (
                VXPACK_SCHEMA_VERSION_V3,
                bincode::serialize(&v3).map_err(|e| FormatError::Codec(e.to_string()))?,
            )
        } else {
            let wire_surfels: Vec<WireSurfelAsset> = self
                .surfels
                .iter()
                .map(WireSurfelAsset::from_asset)
                .collect();
            let v4 = AssetPackV4Ref {
                meta: &self.meta,
                palette: &self.palette,
                bricks: &self.bricks,
                cards: &self.cards,
                rigs: &self.rigs,
                surfels: &wire_surfels,
                surfel_bindings: &self.surfel_bindings,
            };
            (
                VXPACK_SCHEMA_VERSION,
                bincode::serialize(&v4).map_err(|e| FormatError::Codec(e.to_string()))?,
            )
        };
        let checksum = fnv1a_64(&raw);
        let compressed = lz4_flex::compress_prepend_size(&raw);

        let mut out = Vec::with_capacity(14 + compressed.len());
        out.extend_from_slice(&VXPACK_MAGIC);
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&compressed);
        Ok(out)
    }

    pub fn decode_vxpack(bytes: &[u8], limits: &VoxletLimits) -> Result<Self, FormatError> {
        if bytes.len() < 14 || bytes[0..4] != VXPACK_MAGIC {
            return Err(FormatError::InvalidMagic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != VXPACK_SCHEMA_VERSION_V6
            && version != VXPACK_SCHEMA_VERSION_V5
            && version != VXPACK_SCHEMA_VERSION
            && version != VXPACK_SCHEMA_VERSION_V3
            && version != VXPACK_SCHEMA_VERSION_V2
        {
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

        let pack: Self = if version == VXPACK_SCHEMA_VERSION_V6 {
            let (wire, layers): (AssetPackV5Wire, _) = crate::v6::decode_extension(&raw)?;
            wire.into_pack(limits, Some(layers))?
        } else if version == VXPACK_SCHEMA_VERSION_V5 {
            let wire: AssetPackV5Wire = crate::v6::decode_extension(&raw)?;
            wire.into_pack(limits, None)?
        } else if version == VXPACK_SCHEMA_VERSION {
            let wire: AssetPackV4Wire =
                bincode::deserialize(&raw).map_err(|e| FormatError::Codec(e.to_string()))?;
            wire.into_pack()?
        } else if version == VXPACK_SCHEMA_VERSION_V3 {
            let legacy: LegacyAssetPackV3 =
                bincode::deserialize(&raw).map_err(|e| FormatError::Codec(e.to_string()))?;
            legacy.into()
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
        if pack.surfels.len() > limits.max_surfels {
            return Err(FormatError::LimitExceeded(format!(
                "asset pack surfels count {} exceeds limit {}",
                pack.surfels.len(),
                limits.max_surfels
            )));
        }
        for s in &pack.surfels {
            s.validate(limits)?;
        }
        Ok(pack)
    }
}
