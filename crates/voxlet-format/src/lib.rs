//! Universal Pixel World & Asset Container (`.vxc`) for Voxlet.
//!
//! Unifies four GPU-native pixel primitives in one compact LZ4-compressed binary bundle:
//! 1. `VoxelBrick` — Dynamic 3D voxel volumes raymarched via instanced OBB 3D-DDA on the GPU.
//! 2. `SparseWorldChunk` — `32×32×32` world architecture & terrain chunks (`8×8×8` bitmask sub-blocks).
//! 3. `PixelCardAsset` — 2.5D depth-tested pixel sprites/billboards (willow leaves, tavern banners, mist).
//! 4. `EnvironmentSpec` — Bian River flow/water field, multi-layer bridge/street elevation decks, day/night LUTs.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod agent;
pub mod card_codec;
pub mod drivers;
pub mod inventory;
pub mod media;
pub mod pack;
pub mod scene_graph;
pub mod storyboard;
pub mod surfel;
pub mod v5;
pub mod v6;
pub use agent::{
    AgentBehaviorState, AgentStateMachineSpec, AgentStateRule, SecondaryMotionSpec,
    SpeechBubbleSpec,
};
pub use card_codec::{
    decode_all_indexed_frames_rgba, decode_indexed_delta_frames, decode_indexed_frame_rgba,
    encode_rgba_frames_indexed_delta, IndexedDeltaAccessor,
};
pub use drivers::{
    ClipExtensions, DirectionVariantSpec, DiscreteAppearanceTrack, RigDriverCombine,
    RigDriverInput, RigDriverSample, RigDriverSampleValue, RigDriverScope, RigDriverSpec,
    RigDriverTarget, RigExtensions, RigMaterialEntry, RigParamKind, RigParamSpec, ScalarKeyframe,
    ScalarParamTrack,
};
pub use pack::{
    AssetPackMeta, VoxletAssetPack, VXPACK_MAGIC, VXPACK_SCHEMA_VERSION, VXPACK_SCHEMA_VERSION_V2,
    VXPACK_SCHEMA_VERSION_V3, VXPACK_SCHEMA_VERSION_V5,
};
pub use scene_graph::{
    CameraFramingReport, SceneGraphNode, SceneNodeKind, SemanticSceneGraph, SpatialEdge,
    SpatialInspectReport, SpatialIssue, SpatialIssueSeverity, SpatialRelationKind, WorldAabb,
};
pub use storyboard::{AspectPreset, StoryboardEvent, StoryboardEventKind, StoryboardSequence};
pub use surfel::{
    SurfelAsset, SurfelLodLevel, SurfelMorphDelta, SurfelMorphTable, SurfelMorphTarget,
    SurfelRigBinding, SurfelSkinStream, UnpackedSurfel, UnpackedSurfelSkin,
};
pub use v6::{
    CAP_DISCRETE_APPEARANCE, CAP_RIG_DRIVERS, CAP_SPARSE_MORPH, KNOWN_CAPABILITIES,
    VXC_SCHEMA_VERSION_V6,
};

pub use v5::{
    VxcChunkCodec, VxcChunkEntry, VxcChunkKind, VxcV5Archive, VxcV5Manifest, CARD_GOP_SIZE,
};

use crate::surfel::WireSurfelAsset;

pub const VXC_MAGIC: [u8; 4] = *b"VXC1";
pub const VXC_SCHEMA_VERSION_V2: u16 = 2;
pub const VXC_SCHEMA_VERSION_V3: u16 = 3;
pub const VXC_SCHEMA_VERSION_V4: u16 = 4;
pub const VXC_SCHEMA_VERSION_V5: u16 = 5;
pub const VXC_SCHEMA_VERSION: u16 = 5;
pub const CHUNK_SIDE: usize = 32;
pub const SUBBLOCK_SIDE: usize = 8;
pub const SUBBLOCKS_PER_AXIS: usize = CHUNK_SIDE / SUBBLOCK_SIDE; // 4
pub const SUBBLOCK_VOXELS: usize = SUBBLOCK_SIDE * SUBBLOCK_SIDE * SUBBLOCK_SIDE; // 512
pub const SURFACE_EMPTY_CELL: u32 = u32::MAX;
pub const SURFACE_BLOCK_WORDS: usize = SUBBLOCK_VOXELS * 2; // 512 voxels * (RGBA8 u32 + OctNormal/Rough/Emissive u32)

#[derive(Debug, Error)]
pub enum FormatError {
    #[error("invalid .vxc magic header")]
    InvalidMagic,
    #[error("unsupported .vxc schema version {0} (expected {VXC_SCHEMA_VERSION})")]
    UnsupportedVersion(u16),
    #[error(
        "checksum mismatch in .vxc payload (expected {expected:#018x}, actual {actual:#018x})"
    )]
    ChecksumMismatch { expected: u64, actual: u64 },
    #[error("bundle exceeds limit: {0}")]
    LimitExceeded(String),
    #[error("LZ4 decompression failed: {0}")]
    Decompress(String),
    #[error("binary codec error: {0}")]
    Codec(String),
}

/// Resource and sandbox guardrails modeled after `NshLimits` for safe mobile/RN embedding.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct VoxletLimits {
    pub max_uncompressed_bytes: usize,
    pub max_chunks: usize,
    pub max_bricks: usize,
    pub max_actors: usize,
    pub max_instances_per_frame: usize,
    #[serde(default = "default_max_surfels")]
    pub max_surfels: usize,
    #[serde(default = "default_max_surfel_points_per_asset")]
    pub max_surfel_points_per_asset: usize,
    #[serde(default = "default_max_surfel_points_per_frame")]
    pub max_surfel_points_per_frame: usize,
    #[serde(default = "default_max_morph_targets")]
    pub max_morph_targets: usize,
    #[serde(default = "default_max_morph_deltas_per_surfel")]
    pub max_morph_deltas_per_surfel: usize,
    #[serde(default = "default_max_morph_total_deltas")]
    pub max_morph_total_deltas: usize,
    #[serde(default = "default_max_drivers_per_rig")]
    pub max_drivers_per_rig: usize,
}

fn default_max_surfels() -> usize {
    1024
}

fn default_max_surfel_points_per_asset() -> usize {
    1_000_000
}

fn default_max_surfel_points_per_frame() -> usize {
    1_500_000
}

fn default_max_morph_targets() -> usize {
    64
}

fn default_max_morph_deltas_per_surfel() -> usize {
    8
}

fn default_max_morph_total_deltas() -> usize {
    2_000_000
}

fn default_max_drivers_per_rig() -> usize {
    256
}

impl Default for VoxletLimits {
    fn default() -> Self {
        Self {
            max_uncompressed_bytes: 256 * 1024 * 1024, // 256 MB budget for true-color sprites & sparse surface volumes
            max_chunks: 4096,
            max_bricks: 2048,
            max_actors: 8192,
            max_instances_per_frame: 65_536,
            max_surfels: default_max_surfels(),
            max_surfel_points_per_asset: default_max_surfel_points_per_asset(),
            max_surfel_points_per_frame: default_max_surfel_points_per_frame(),
            max_morph_targets: default_max_morph_targets(),
            max_morph_deltas_per_surfel: default_max_morph_deltas_per_surfel(),
            max_morph_total_deltas: default_max_morph_total_deltas(),
            max_drivers_per_rig: default_max_drivers_per_rig(),
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum MaterialKind {
    #[default]
    Solid = 0,
    Water = 1,
    FoliageWind = 2,
    ClothBanner = 3,
    EmissiveLantern = 4,
    SmokeMist = 5,
    SilkGround = 6,
    /// Lossless RGBA8 illustration/anime sprite card preserving exact original RGB colors in daylight.
    TrueColorSprite = 7,
    /// Modeling-grade sparse micro-voxel or surfel outer surface shaded with studio PBR + GGX + clearcoat + ACES.
    SparsePbrSurface = 8,
    /// Studio PBR surface with optional 1px object silhouette outline (`outline_group` edge detection).
    SparsePbrOutlined = 9,
}

/// Single slot in the 256-entry shared pixel material palette (index 0 is always transparent air).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialSlot {
    pub albedo_rgba: [u8; 4],
    pub night_rgba: [u8; 4],
    pub emissive: u8,
    pub roughness: u8,
    pub wind_weight: u8,
    pub kind: MaterialKind,
}

impl Default for MaterialSlot {
    fn default() -> Self {
        Self {
            albedo_rgba: [0, 0, 0, 0],
            night_rgba: [0, 0, 0, 0],
            emissive: 0,
            roughness: 200,
            wind_weight: 0,
            kind: MaterialKind::Solid,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterialPalette {
    pub name: String,
    pub slots: Vec<MaterialSlot>, // Up to 256 entries; slot 0 is transparent
}

impl Default for MaterialPalette {
    fn default() -> Self {
        Self {
            name: "default".to_string(),
            slots: vec![MaterialSlot::default(); 256],
        }
    }
}

impl MaterialPalette {
    #[inline]
    pub fn slot(&self, index: u8) -> MaterialSlot {
        self.slots.get(index as usize).copied().unwrap_or_default()
    }

    pub fn set_slot(&mut self, index: u8, slot: MaterialSlot) {
        if self.slots.len() < 256 {
            self.slots.resize(256, MaterialSlot::default());
        }
        self.slots[index as usize] = slot;
    }
}

/// Encodes a unit 3D surface normal into 2-byte signed octahedral coordinates (`[0..255]`).
pub fn encode_octahedral_normal(n: [f32; 3]) -> [u8; 2] {
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    let (mut x, mut y, z) = if len > 1e-6 {
        (n[0] / len, n[1] / len, n[2] / len)
    } else {
        (0.0, 0.0, 1.0)
    };
    let l1 = x.abs() + y.abs() + z.abs();
    x /= l1;
    y /= l1;
    if z < 0.0 {
        let ox = (1.0 - y.abs()) * if x >= 0.0 { 1.0 } else { -1.0 };
        let oy = (1.0 - x.abs()) * if y >= 0.0 { 1.0 } else { -1.0 };
        x = ox;
        y = oy;
    }
    [
        ((x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
        ((y * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

/// Decodes 2-byte octahedral coordinates back into a unit 3D normal (mirrors WGSL `oct_decode`).
pub fn decode_octahedral_normal(oct: [u8; 2]) -> [f32; 3] {
    let x = (oct[0] as f32 / 255.0) * 2.0 - 1.0;
    let y = (oct[1] as f32 / 255.0) * 2.0 - 1.0;
    let z = 1.0 - x.abs() - y.abs();
    let (mut nx, mut ny) = (x, y);
    if z < 0.0 {
        nx = (1.0 - y.abs()) * if x >= 0.0 { 1.0 } else { -1.0 };
        ny = (1.0 - x.abs()) * if y >= 0.0 { 1.0 } else { -1.0 };
    }
    let len = (nx * nx + ny * ny + z * z).sqrt().max(1e-6);
    [nx / len, ny / len, z / len]
}

/// 2-level `8×8×8` sparse micro-voxel surface shell volume with true-color RGB8 and smooth normals.
/// Empty `8³` macro cells store `SURFACE_EMPTY_CELL` (`u32::MAX`) and consume zero leaf block memory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SparseSurfaceVolume {
    /// Number of `8×8×8` macro cells along `[X, Y, Z]` (voxel span is `<= grid_dims * 8`).
    pub grid_dims: [u16; 3],
    /// Flat `gz * (gy * gx) + gy * gx + gx` table mapping macro cell -> leaf block index or `SURFACE_EMPTY_CELL`.
    pub macro_cells: Vec<u32>,
    /// Occupied `8×8×8` leaf blocks; each block has `SURFACE_BLOCK_WORDS = 1024` `u32` words
    /// (`512` interleaved `[rgba8_le_u32, oct_normal_rough_emissive_u32]` pairs).
    pub blocks: Vec<Vec<u32>>,
}

impl SparseSurfaceVolume {
    /// Fraction of macro `8×8×8` cells occupied by surface voxels (`0.0 ..= 1.0`).
    pub fn occupancy_ratio(&self) -> f32 {
        if self.macro_cells.is_empty() {
            return 0.0;
        }
        self.blocks.len() as f32 / self.macro_cells.len() as f32
    }

    /// Total non-empty surface voxel count (`alpha > 0`).
    pub fn active_voxel_count(&self) -> usize {
        let mut count = 0usize;
        for blk in &self.blocks {
            for pair in blk.as_chunks::<2>().0 {
                if (pair[0] >> 24) > 0 {
                    count += 1;
                }
            }
        }
        count
    }
}

/// One discrete animation/expression frame of a 3D `VoxelBrick` (`W * D * H` palette indices OR sparse surface).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxelBrickFrame {
    pub name: String,
    /// Flat `z * (depth * width) + y * width + x` array of `u8` palette indices (`0` = empty).
    /// Empty when `sparse_surface` is `Some`.
    pub voxels: Vec<u8>,
    /// Optional modeling-grade 2-level sparse true-color + smooth-normal surface shell.
    #[serde(default)]
    pub sparse_surface: Option<SparseSurfaceVolume>,
}

/// Dynamic 3D voxel asset raymarched on GPU via oriented bounding-box (OBB) 3D DDA.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxelBrickAsset {
    pub id: String,
    pub dims: [u16; 3], // [width (X), depth (Y), height (Z)]
    /// Normalized anatomical joint pivot in `[0..1]^3` (`[0.5, 0.5, 0.0]` = bottom-center).
    pub pivot: [f32; 3],
    pub frames: Vec<VoxelBrickFrame>,
}

impl VoxelBrickAsset {
    pub fn voxel_len(&self) -> usize {
        (self.dims[0] as usize) * (self.dims[1] as usize) * (self.dims[2] as usize)
    }
}

/// `32×32×32` sparse world architecture/terrain chunk partitioned into `4×4×4 = 64` sub-blocks of `8³`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SparseWorldChunk {
    pub coord: [i32; 3],
    /// Bit `b` (`0..64`, `bz * 16 + by * 4 + bx`) is `1` iff that `8×8×8` sub-block contains non-zero voxels.
    pub occupancy_mask: u64,
    /// Concatenated `512`-byte blocks ONLY for set bits in `occupancy_mask` (popcount * 512 bytes).
    pub packed_subblocks: Vec<u8>,
}

impl SparseWorldChunk {
    pub fn new_empty(coord: [i32; 3]) -> Self {
        Self {
            coord,
            occupancy_mask: 0,
            packed_subblocks: Vec::new(),
        }
    }

    pub fn from_dense(coord: [i32; 3], dense: &[u8]) -> Self {
        assert_eq!(dense.len(), CHUNK_SIDE * CHUNK_SIDE * CHUNK_SIDE);
        let mut mask: u64 = 0;
        let mut packed = Vec::new();
        let mut block_buf = [0u8; SUBBLOCK_VOXELS];

        for bz in 0..SUBBLOCKS_PER_AXIS {
            for by in 0..SUBBLOCKS_PER_AXIS {
                for bx in 0..SUBBLOCKS_PER_AXIS {
                    let bit_idx = bz * 16 + by * 4 + bx;
                    let mut has_solid = false;
                    for lz in 0..SUBBLOCK_SIDE {
                        let gz = bz * SUBBLOCK_SIDE + lz;
                        for ly in 0..SUBBLOCK_SIDE {
                            let gy = by * SUBBLOCK_SIDE + ly;
                            for lx in 0..SUBBLOCK_SIDE {
                                let gx = bx * SUBBLOCK_SIDE + lx;
                                let v = dense[(gz * CHUNK_SIDE + gy) * CHUNK_SIDE + gx];
                                block_buf[(lz * SUBBLOCK_SIDE + ly) * SUBBLOCK_SIDE + lx] = v;
                                if v != 0 {
                                    has_solid = true;
                                }
                            }
                        }
                    }
                    if has_solid {
                        mask |= 1u64 << bit_idx;
                        packed.extend_from_slice(&block_buf);
                    }
                }
            }
        }

        Self {
            coord,
            occupancy_mask: mask,
            packed_subblocks: packed,
        }
    }

    pub fn unpack_dense(&self) -> Vec<u8> {
        let mut dense = vec![0u8; CHUNK_SIDE * CHUNK_SIDE * CHUNK_SIDE];
        if self.occupancy_mask == 0 {
            return dense;
        }
        let mut cursor = 0usize;
        for bit_idx in 0..64 {
            if (self.occupancy_mask & (1u64 << bit_idx)) == 0 {
                continue;
            }
            if cursor + SUBBLOCK_VOXELS > self.packed_subblocks.len() {
                break;
            }
            let sub = &self.packed_subblocks[cursor..cursor + SUBBLOCK_VOXELS];
            cursor += SUBBLOCK_VOXELS;
            let bz = bit_idx / 16;
            let rem = bit_idx % 16;
            let by = rem / 4;
            let bx = rem % 4;
            for lz in 0..SUBBLOCK_SIDE {
                let gz = bz * SUBBLOCK_SIDE + lz;
                for ly in 0..SUBBLOCK_SIDE {
                    let gy = by * SUBBLOCK_SIDE + ly;
                    for lx in 0..SUBBLOCK_SIDE {
                        let gx = bx * SUBBLOCK_SIDE + lx;
                        dense[(gz * CHUNK_SIDE + gy) * CHUNK_SIDE + gx] =
                            sub[(lz * SUBBLOCK_SIDE + ly) * SUBBLOCK_SIDE + lx];
                    }
                }
            }
        }
        dense
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardFacing {
    /// Rotates around +Z to face camera azimuth while staying upright (foliage clusters, smoke, distant figures).
    #[default]
    CameraBillboardYaw,
    /// Fixed plane in world space (lattice screens, calligraphic shop signs, painted murals).
    FixedPlane,
    /// Top-hinged cloth banner swaying in GPU wind field (`新酒` tavern flags, willow curtains, lanterns).
    HangingBanner,
}

/// 2.5D depth-tested pixel sprite/card asset (global palette-indexed, raw RGBA8, or 256-color indexed-delta).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PixelCardAsset {
    pub id: String,
    pub width: u16,
    pub height: u16,
    /// Normalized anchor `[0..1]^2` (`[0.5, 1.0]` for top-hung banner, `[0.5, 0.0]` for ground sprite).
    pub pivot_uv: [f32; 2],
    pub facing: CardFacing,
    /// Global material-palette indexed frames (`width * height` bytes per frame, row 0 = top).
    pub frames: Vec<Vec<u8>>,
    /// Optional lossless RGBA8 true-color frames (`width * height * 4` bytes per frame, row 0 = top).
    #[serde(default)]
    pub rgba_frames: Vec<Vec<u8>>,
    /// Optional per-card adaptive RGBA palette (up to 256 entries, slot `0 = [0, 0, 0, 0]`).
    #[serde(default)]
    pub card_palette: Vec<[u8; 4]>,
    /// Optional XOR inter-frame delta `u8` palette-index frames (`width * height` bytes per frame).
    /// Takes precedence over `rgba_frames` & `frames` when non-empty, compressing 5x–10x smaller.
    #[serde(default)]
    pub indexed_delta_frames: Vec<Vec<u8>>,
}

impl PixelCardAsset {
    #[inline]
    pub fn is_indexed_palette(&self) -> bool {
        !self.indexed_delta_frames.is_empty() && !self.card_palette.is_empty()
    }

    #[inline]
    pub fn is_true_color(&self) -> bool {
        !self.rgba_frames.is_empty() || self.is_indexed_palette()
    }

    #[inline]
    pub fn frame_count(&self) -> usize {
        if self.is_indexed_palette() {
            self.indexed_delta_frames.len()
        } else if !self.rgba_frames.is_empty() {
            self.rgba_frames.len()
        } else {
            self.frames.len()
        }
    }

    #[inline]
    pub fn codec_name(&self) -> &'static str {
        if self.is_indexed_palette() {
            "indexed-delta-256"
        } else if !self.rgba_frames.is_empty() {
            "rgba8"
        } else {
            "material-palette"
        }
    }

    /// Compresses `rgba_frames` into `card_palette` (<= `max_colors` opaque + transparent slot 0)
    /// + `indexed_delta_frames` (XOR inter-frame delta) and clears redundant `rgba_frames`.
    pub fn encode_indexed_delta(&mut self, max_colors: usize) {
        if self.rgba_frames.is_empty() {
            return;
        }
        let (pal, deltas) = encode_rgba_frames_indexed_delta(
            &self.rgba_frames,
            self.width,
            self.height,
            max_colors,
        );
        if !deltas.is_empty() {
            self.card_palette = pal;
            self.indexed_delta_frames = deltas;
            self.rgba_frames.clear();
        }
    }

    /// Reconstructs all `u8` palette-index frames (`width * height` bytes per frame) from `indexed_delta_frames`.
    pub fn decode_indexed_frames(&self) -> Vec<Vec<u8>> {
        let px = (self.width as usize).saturating_mul(self.height as usize);
        decode_indexed_delta_frames(&self.indexed_delta_frames, px)
    }

    /// Reconstructs a single frame as flat RGBA8 (`width * height * 4` bytes) for indexed-delta or rgba8 cards.
    pub fn decode_true_color_frame_rgba(&self, frame_idx: usize) -> Option<Vec<u8>> {
        let px = (self.width as usize).saturating_mul(self.height as usize);
        if px == 0 {
            return None;
        }
        if self.is_indexed_palette() {
            return decode_indexed_frame_rgba(
                &self.card_palette,
                &self.indexed_delta_frames,
                px,
                frame_idx,
            );
        }
        if !self.rgba_frames.is_empty() {
            let fi = frame_idx.min(self.rgba_frames.len() - 1);
            let f = &self.rgba_frames[fi];
            if f.len() >= px * 4 {
                return Some(f[..px * 4].to_vec());
            }
        }
        None
    }

    /// Reconstructs all frames as flat RGBA8 (`width * height * 4` bytes per frame) for true-color cards.
    pub fn decode_all_true_color_frames_rgba(&self) -> Vec<Vec<u8>> {
        let px = (self.width as usize).saturating_mul(self.height as usize);
        if self.is_indexed_palette() {
            decode_all_indexed_frames_rgba(&self.card_palette, &self.indexed_delta_frames, px)
        } else {
            self.rgba_frames.clone()
        }
    }
}

/// Static/environmental 2.5D pixel card instance placed in the world (e.g., swaying willow fronds, shop banners).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlacedPixelCard {
    pub card_id: String,
    pub position: [f32; 3],
    pub size_voxels: [f32; 2],
    pub yaw: f32,
    pub pitch: f32,
    #[serde(default)]
    pub roll: f32,
    pub wind_phase: f32,
    pub wind_amplitude: f32,
    pub outline_group: u16,
}

/// Elevated walkable deck (e.g. Rainbow Bridge curved arch deck or 2nd-floor tavern balcony)
/// enabling multi-level actors directly above river boats!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ElevatedDeckSpan {
    pub id: String,
    pub x_min: f32,
    pub x_max: f32,
    pub y_min: f32,
    pub y_max: f32,
    pub edge_z: f32,
    pub crown_rise_z: f32,
    /// `0` = flat balcony, `1` = arch along X, `2` = arch along Y (North-South bridge across East-West river).
    pub arch_axis: u8,
}

impl ElevatedDeckSpan {
    pub fn sample_z(&self, x: f32, y: f32) -> Option<f32> {
        if x < self.x_min || x > self.x_max || y < self.y_min || y > self.y_max {
            return None;
        }
        match self.arch_axis {
            1 => {
                let span = (self.x_max - self.x_min).max(1e-3);
                let u = ((x - self.x_min) / span).clamp(0.0, 1.0);
                let arch = (u * std::f32::consts::PI).sin().powf(0.85);
                Some(self.edge_z + self.crown_rise_z * arch)
            }
            2 => {
                let span = (self.y_max - self.y_min).max(1e-3);
                let u = ((y - self.y_min) / span).clamp(0.0, 1.0);
                let arch = (u * std::f32::consts::PI).sin().powf(0.85);
                Some(self.edge_z + self.crown_rise_z * arch)
            }
            _ => Some(self.edge_z + self.crown_rise_z),
        }
    }
}

/// Point light emitter (lanterns, tavern windows, braziers) for quantized cel-stepped night illumination.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PointLightSpec {
    pub position: [f32; 3],
    pub color_rgb: [f32; 3],
    pub radius: f32,
    pub intensity: f32,
    pub flicker_phase: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaterRegionSpec {
    pub x_min: f32,
    pub x_max: f32,
    pub y_min: f32,
    pub y_max: f32,
    pub surface_z: f32,
    pub flow_velocity: [f32; 2],
    pub deep_color_rgba: [u8; 4],
    pub shallow_color_rgba: [u8; 4],
    pub foam_color_rgba: [u8; 4],
    pub reflection_strength: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EnvironmentSpec {
    pub world_min: [f32; 3],
    pub world_max: [f32; 3],
    pub base_ground_z: f32,
    /// Optional 2D terrain heightfield (`grid_w * grid_d` height values covering `world_min.xy .. world_max.xy`).
    pub height_grid_dims: [u32; 2],
    pub height_grid_z: Vec<f32>,
    pub elevated_decks: Vec<ElevatedDeckSpan>,
    pub water: Option<WaterRegionSpec>,
    pub lights: Vec<PointLightSpec>,
    /// `0.0` = Song Dynasty silk-scroll daylight (`绢本设色`), `1.0` = Bianjing Lantern Night (`元宵灯火`).
    pub night_blend: f32,
    pub wind_direction: [f32; 2],
    pub wind_strength: f32,
    pub silk_bg_day_rgba: [u8; 4],
    pub silk_bg_night_rgba: [u8; 4],
}

impl Default for EnvironmentSpec {
    fn default() -> Self {
        Self {
            world_min: [-200.0, -120.0, 0.0],
            world_max: [200.0, 120.0, 128.0],
            base_ground_z: 8.0,
            height_grid_dims: [0, 0],
            height_grid_z: Vec::new(),
            elevated_decks: Vec::new(),
            water: None,
            lights: Vec::new(),
            night_blend: 0.0,
            wind_direction: [0.85, 0.35],
            wind_strength: 1.0,
            silk_bg_day_rgba: [232, 216, 184, 255], // Warm Song Dynasty aged silk (`绢本底色`)
            silk_bg_night_rgba: [18, 24, 42, 255],  // Deep Bianjing night indigo
        }
    }
}

/// Analytic 2-bone IK chain specification attached to a rig bone (arms, legs, boat poles).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoBoneIkSpec {
    pub upper_len: f32,
    pub lower_len: f32,
    pub rest_target: [f32; 3],
    pub pole_hint: [f32; 3],
    pub upper_brick_id: String,
    pub lower_brick_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BoneVisual {
    Empty,
    Brick {
        brick_id: String,
        default_frame: u16,
    },
    PixelCard {
        card_id: String,
        size_voxels: [f32; 2],
    },
    IkLimb(TwoBoneIkSpec),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RigBoneSpec {
    pub id: String,
    pub parent_index: Option<u16>,
    pub rest_offset: [f32; 3],
    pub rest_rotation_quat: [f32; 4], // [x, y, z, w]
    pub rest_scale: [f32; 3],
    pub visual: BoneVisual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EasingKind {
    Linear,
    EaseInOutSine,
    EaseOutCubic,
    EaseInOutCubic,
    StepHold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoopMode {
    Loop,
    Once,
    Hold,
    PingPong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BoneKeyframe {
    pub t: f32, // normalized [0.0 .. 1.0]
    pub translation: [f32; 3],
    pub rotation_quat: [f32; 4],
    pub scale: [f32; 3],
    pub twist_yaw: f32,
    pub bend: f32,
    pub ik_target_delta: [f32; 3],
    pub frame_index: u16,
    pub easing: EasingKind,
}

impl Default for BoneKeyframe {
    fn default() -> Self {
        Self {
            t: 0.0,
            translation: [0.0, 0.0, 0.0],
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            twist_yaw: 0.0,
            bend: 0.0,
            ik_target_delta: [0.0, 0.0, 0.0],
            frame_index: 0,
            easing: EasingKind::EaseInOutSine,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneTrack {
    pub bone_id: String,
    pub keyframes: Vec<BoneKeyframe>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionClip3D {
    pub id: String,
    pub duration_ms: u32,
    pub mode: LoopMode,
    /// `0` = continuous 60/120Hz interpolation; `> 0` (e.g. `12`) = crisp pixel-art stepped frame cadence.
    pub art_tick_hz: u8,
    pub tracks: Vec<BoneTrack>,
}

/// A swappable modular rigid accessory/part option attachable to a [`RigSocketSpec`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SocketPartOption {
    pub id: String,
    pub label: String,
    pub visual: BoneVisual,
}

/// Named modular attachment socket mounted rigidly to a skeleton bone (`head_top`, `hand_r`, `back`, etc.).
/// Enables Lego-style runtime part swapping (hats, props, wings, tools) with zero mesh deformation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RigSocketSpec {
    pub id: String,
    pub label: String,
    pub bone_id: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub local_offset: [f32; 3],
    #[serde(default = "default_identity_quat")]
    pub local_rotation_quat: [f32; 4],
    #[serde(default = "default_unit_scale")]
    pub local_scale: [f32; 3],
    #[serde(default)]
    pub default_part_id: Option<String>,
    #[serde(default)]
    pub allowed_parts: Vec<SocketPartOption>,
    /// Optional bone IDs whose base visuals are hidden whenever a part is equipped in this socket
    /// (e.g., hiding an antenna bone when equipping a crown or helmet on `head_top`).
    #[serde(default)]
    pub hides_bones: Vec<String>,
}

fn default_identity_quat() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

fn default_unit_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RigTemplate {
    pub id: String,
    pub bones: Vec<RigBoneSpec>,
    pub clips: Vec<MotionClip3D>,
    /// Reference stride speed (voxels/sec) for `walk` clips to eliminate foot-sliding automatically.
    pub walk_reference_speed: f32,
    /// Optional modular rigid attachment sockets for runtime part/accessory swapping.
    #[serde(default)]
    pub sockets: Vec<RigSocketSpec>,
    /// Optional P1 runtime parameters, drivers, directional variants, and appearance tracks (`.vxc` v6 / `.vxpack` v5).
    /// Skipped in legacy `bincode` v2–v5 layouts to preserve bit-for-bit wire compatibility;
    /// carried explicitly by `v6::encode`/`decode` and `pack` v5.
    #[serde(skip)]
    pub extensions: Option<drivers::RigExtensions>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceMode {
    /// Snaps to base terrain heightmap (`Ground`).
    Ground,
    /// Snaps to named `ElevatedDeckSpan` if inside bounds, falling back to `Ground` on approach ramps.
    ElevatedOrGround,
    /// Floats on `WaterRegionSpec.surface_z` with gentle current roll/pitch buoyancy.
    WaterBuoyant,
    /// Uses raw world Z without surface clamping (flying birds, hanging lanterns).
    Free3D,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NavSpline {
    pub id: String,
    pub waypoints: Vec<[f32; 3]>,
    pub closed_loop: bool,
    pub surface_mode: SurfaceMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SplineStop {
    /// Normalized progress `[0.0 .. 1.0]` along the spline where the citizen pauses.
    pub progress_u: f32,
    pub hold_ms: u32,
    pub clip_id: String,
    pub face_yaw: Option<f32>,
}

/// Autonomous continuous animation behavior for living crowds, boats, trackers, and merchants.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ActorBehavior {
    Stationary {
        clip_id: String,
        phase_offset_ms: u32,
    },
    SplinePatrol {
        spline_id: String,
        speed_vps: f32,
        initial_progress_u: f32,
        lateral_offset: f32,
        walk_clip_id: String,
        stops: Vec<SplineStop>,
    },
    /// Towpath trackers (`纤夫`) or escort guards moving in formation with a lead boat/carriage!
    FormationFollow {
        leader_actor_id: String,
        spline_id: String,
        progress_delta_u: f32,
        lateral_offset: f32,
        active_clip_id: String,
    },
}

/// Per-actor bone visual override enabling 1 shared rig template + 50 costume/hat/prop bricks -> 800 unique citizens!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneVisualOverride {
    pub bone_id: String,
    pub brick_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneActorSpec {
    pub id: String,
    pub role_tag: String,
    pub rig_id: String,
    pub initial_position: [f32; 3],
    pub initial_yaw: f32,
    pub scale: f32,
    pub surface_mode: SurfaceMode,
    pub outline_group: u16,
    /// Optional palette index remap `(from_slot, to_slot)` for instant costume color variation!
    #[serde(default)]
    pub palette_remap: Vec<(u8, u8)>,
    #[serde(default)]
    pub visual_overrides: Vec<BoneVisualOverride>,
    pub behavior: ActorBehavior,
}

/// Multi-actor choreographed story event (e.g. Rainbow Bridge boat mast lowering + bridge crowd gathering!).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DirectorTrigger {
    /// Fires continuously with smooth envelope `[0..1]` while `actor_id`'s world X is inside `[x_enter .. x_exit]`.
    ActorXWindow {
        actor_id: String,
        x_enter: f32,
        x_peak_start: f32,
        x_peak_end: f32,
        x_exit: f32,
    },
    /// Fires on global timeline window `[start_ms .. end_ms]` (modular over `cycle_ms`).
    TimeWindow {
        cycle_ms: u32,
        start_ms: u32,
        peak_start_ms: u32,
        peak_end_ms: u32,
        end_ms: u32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DirectorAction {
    /// Smoothly rotates a specific bone (e.g. boat `"mast"` pitching `80°` horizontal to clear Rainbow Bridge!).
    BoneRotationOverride {
        actor_id: String,
        bone_id: String,
        target_euler_zyx: [f32; 3], // [yaw, pitch, roll] in radians
    },
    /// Switches matching actors (by exact ID or `role_tag` prefix) to a dramatic reaction clip & facing target!
    CrowdReaction {
        role_tag_match: String,
        reaction_clip_id: String,
        look_at_actor_id: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectorCueSpec {
    pub id: String,
    pub name: String,
    pub trigger: DirectorTrigger,
    pub actions: Vec<DirectorAction>,
}

/// Oblique handscroll camera bookmark & scroll tour configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraPreset {
    pub id: String,
    pub name: String,
    pub target: [f32; 3],
    /// Horizontal view azimuth (`0` = looking from South bank toward North bank across Bian River).
    pub yaw_rad: f32,
    /// Oblique elevation angle (`~0.52 rad` / `30°` classic Song Dynasty handscroll cavalier/isometric angle).
    pub pitch_rad: f32,
    /// Visible vertical world span in voxels (orthographic zoom).
    pub ortho_height_voxels: f32,
}

impl Default for CameraPreset {
    fn default() -> Self {
        Self {
            id: "overview".to_string(),
            name: "Overview".to_string(),
            target: [0.0, 0.0, 18.0],
            yaw_rad: 0.22,
            pitch_rad: 0.52,
            ortho_height_voxels: 115.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraKeyframe {
    pub time_ms: u32,
    pub target: [f32; 3],
    pub yaw_rad: f32,
    pub pitch_rad: f32,
    pub ortho_height_voxels: f32,
    pub easing: EasingKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundleMetadata {
    pub id: String,
    pub title: String,
    pub author: String,
    pub description: String,
}

/// Complete self-contained Voxlet World / Asset Bundle (`.vxc`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoxletWorldBundle {
    pub meta: BundleMetadata,
    pub palette: MaterialPalette,
    pub environment: EnvironmentSpec,
    pub chunks: Vec<SparseWorldChunk>,
    pub bricks: Vec<VoxelBrickAsset>,
    pub cards: Vec<PixelCardAsset>,
    pub placed_cards: Vec<PlacedPixelCard>,
    pub rigs: Vec<RigTemplate>,
    pub splines: Vec<NavSpline>,
    pub actors: Vec<SceneActorSpec>,
    pub director_cues: Vec<DirectorCueSpec>,
    pub camera_presets: Vec<CameraPreset>,
    /// Optional automated handscroll unroll tour (`右起左收`).
    pub scroll_tour: Vec<CameraKeyframe>,
    /// Hollow 3D surface particle shells (Schema v4).
    #[serde(default)]
    pub surfels: Vec<SurfelAsset>,
    /// Rig-to-surfel bindings carrying inverse bind matrices for GPU skinning (Schema v4).
    #[serde(default)]
    pub surfel_bindings: Vec<SurfelRigBinding>,
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

impl VoxletWorldBundle {
    pub fn validate_limits(&self, limits: &VoxletLimits) -> Result<(), FormatError> {
        if self.chunks.len() > limits.max_chunks {
            return Err(FormatError::LimitExceeded(format!(
                "chunks count {} exceeds limit {}",
                self.chunks.len(),
                limits.max_chunks
            )));
        }
        if self.bricks.len() > limits.max_bricks {
            return Err(FormatError::LimitExceeded(format!(
                "bricks count {} exceeds limit {}",
                self.bricks.len(),
                limits.max_bricks
            )));
        }
        if self.actors.len() > limits.max_actors {
            return Err(FormatError::LimitExceeded(format!(
                "actors count {} exceeds limit {}",
                self.actors.len(),
                limits.max_actors
            )));
        }
        if self.surfels.len() > limits.max_surfels {
            return Err(FormatError::LimitExceeded(format!(
                "surfels count {} exceeds limit {}",
                self.surfels.len(),
                limits.max_surfels
            )));
        }
        drivers::validate_extensions(&self.rigs, &self.surfels, limits)?;
        for s in &self.surfels {
            s.validate(limits)?;
        }
        for binding in &self.surfel_bindings {
            for m in &binding.inverse_bind_matrices {
                if !m.iter().all(|v| v.is_finite()) {
                    return Err(FormatError::Codec(format!(
                        "surfel binding '{}' -> '{}' contains non-finite inverse bind matrix",
                        binding.rig_id, binding.surfel_id
                    )));
                }
            }
        }
        Ok(())
    }

    /// Required capability bitmask for `.vxc` v6 encoding (`0` means legacy v5 suffices).
    pub fn required_v6_capabilities(&self) -> u32 {
        let mut caps = 0u32;
        for r in &self.rigs {
            if let Some(ext) = &r.extensions {
                if ext.has_drivers() {
                    caps |= CAP_RIG_DRIVERS;
                }
                if ext.has_appearance() {
                    caps |= CAP_DISCRETE_APPEARANCE;
                }
            }
        }
        if self.surfels.iter().any(|s| s.morph_table.is_some()) {
            caps |= CAP_SPARSE_MORPH;
        }
        caps
    }

    /// Write an independently addressable v5 container (or v6 when capability-gated P1 features exist).
    pub fn encode_vxc(&self) -> Result<Vec<u8>, FormatError> {
        if self.required_v6_capabilities() != 0 {
            v6::encode(self)
        } else {
            self.encode_vxc_v5()
        }
    }

    pub fn encode_vxc_v5(&self) -> Result<Vec<u8>, FormatError> {
        self.require_legacy_features()?;
        v5::encode(self)
    }

    fn require_legacy_features(&self) -> Result<(), FormatError> {
        if self.required_v6_capabilities() != 0 {
            return Err(FormatError::Codec(
                "cannot downgrade required v6 capabilities".into(),
            ));
        }
        Ok(())
    }

    /// Legacy monolithic LZ4 format. As before, assets without surfels use v3.
    pub fn encode_vxc_v4(&self) -> Result<Vec<u8>, FormatError> {
        self.require_legacy_features()?;
        let (version, raw) = if self.surfels.is_empty() && self.surfel_bindings.is_empty() {
            let v3 = WorldBundleV3Ref {
                meta: &self.meta,
                palette: &self.palette,
                environment: &self.environment,
                chunks: &self.chunks,
                bricks: &self.bricks,
                cards: &self.cards,
                placed_cards: &self.placed_cards,
                rigs: &self.rigs,
                splines: &self.splines,
                actors: &self.actors,
                director_cues: &self.director_cues,
                camera_presets: &self.camera_presets,
                scroll_tour: &self.scroll_tour,
            };
            (
                VXC_SCHEMA_VERSION_V3,
                bincode::serialize(&v3).map_err(|e| FormatError::Codec(e.to_string()))?,
            )
        } else {
            let wire_surfels: Vec<WireSurfelAsset> = self
                .surfels
                .iter()
                .map(WireSurfelAsset::from_asset)
                .collect();
            let v4 = WorldBundleV4Ref {
                meta: &self.meta,
                palette: &self.palette,
                environment: &self.environment,
                chunks: &self.chunks,
                bricks: &self.bricks,
                cards: &self.cards,
                placed_cards: &self.placed_cards,
                rigs: &self.rigs,
                splines: &self.splines,
                actors: &self.actors,
                director_cues: &self.director_cues,
                camera_presets: &self.camera_presets,
                scroll_tour: &self.scroll_tour,
                surfels: &wire_surfels,
                surfel_bindings: &self.surfel_bindings,
            };
            (
                VXC_SCHEMA_VERSION_V4,
                bincode::serialize(&v4).map_err(|e| FormatError::Codec(e.to_string()))?,
            )
        };
        let checksum = fnv1a_64(&raw);
        let compressed = lz4_flex::compress_prepend_size(&raw);

        let mut out = Vec::with_capacity(14 + compressed.len());
        out.extend_from_slice(&VXC_MAGIC);
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&checksum.to_le_bytes());
        out.extend_from_slice(&compressed);
        Ok(out)
    }

    /// Decodes and verifies a `.vxc` binary bundle against `VoxletLimits` (supports v2 through v5).
    pub fn decode_vxc(bytes: &[u8], limits: &VoxletLimits) -> Result<Self, FormatError> {
        if bytes.len() < 14 || bytes[0..4] != VXC_MAGIC {
            return Err(FormatError::InvalidMagic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version == VXC_SCHEMA_VERSION_V6 {
            return v6::decode(bytes, limits);
        }
        if version == VXC_SCHEMA_VERSION_V5 {
            return VxcV5Archive::open(bytes, limits)?.decode_full();
        }
        if version != VXC_SCHEMA_VERSION_V4
            && version != VXC_SCHEMA_VERSION_V3
            && version != VXC_SCHEMA_VERSION_V2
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
                    "uncompressed bundle size {} exceeds budget {} bytes",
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

        let bundle: Self = if version == VXC_SCHEMA_VERSION_V4 {
            let wire: WorldBundleV4Wire =
                bincode::deserialize(&raw).map_err(|e| FormatError::Codec(e.to_string()))?;
            wire.into_bundle()?
        } else if version == VXC_SCHEMA_VERSION_V3 {
            let legacy: LegacyWorldBundleV3 =
                bincode::deserialize(&raw).map_err(|e| FormatError::Codec(e.to_string()))?;
            legacy.into()
        } else {
            let legacy: LegacyWorldBundleV2 =
                bincode::deserialize(&raw).map_err(|e| FormatError::Codec(e.to_string()))?;
            legacy.into()
        };
        bundle.validate_limits(limits)?;
        Ok(bundle)
    }
}

#[derive(Serialize)]
struct WorldBundleV4Ref<'a> {
    meta: &'a BundleMetadata,
    palette: &'a MaterialPalette,
    environment: &'a EnvironmentSpec,
    chunks: &'a [SparseWorldChunk],
    bricks: &'a [VoxelBrickAsset],
    cards: &'a [PixelCardAsset],
    placed_cards: &'a [PlacedPixelCard],
    rigs: &'a [RigTemplate],
    splines: &'a [NavSpline],
    actors: &'a [SceneActorSpec],
    director_cues: &'a [DirectorCueSpec],
    camera_presets: &'a [CameraPreset],
    scroll_tour: &'a [CameraKeyframe],
    surfels: &'a [WireSurfelAsset],
    surfel_bindings: &'a [SurfelRigBinding],
}

#[derive(Deserialize)]
struct WorldBundleV4Wire {
    meta: BundleMetadata,
    palette: MaterialPalette,
    environment: EnvironmentSpec,
    chunks: Vec<SparseWorldChunk>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<PixelCardAsset>,
    placed_cards: Vec<PlacedPixelCard>,
    rigs: Vec<RigTemplate>,
    splines: Vec<NavSpline>,
    actors: Vec<SceneActorSpec>,
    director_cues: Vec<DirectorCueSpec>,
    camera_presets: Vec<CameraPreset>,
    scroll_tour: Vec<CameraKeyframe>,
    surfels: Vec<WireSurfelAsset>,
    surfel_bindings: Vec<SurfelRigBinding>,
}

impl WorldBundleV4Wire {
    fn into_bundle(self) -> Result<VoxletWorldBundle, FormatError> {
        let mut surfels = Vec::with_capacity(self.surfels.len());
        for ws in self.surfels {
            surfels.push(ws.into_asset()?);
        }
        Ok(VoxletWorldBundle {
            meta: self.meta,
            palette: self.palette,
            environment: self.environment,
            chunks: self.chunks,
            bricks: self.bricks,
            cards: self.cards,
            placed_cards: self.placed_cards,
            rigs: self.rigs,
            splines: self.splines,
            actors: self.actors,
            director_cues: self.director_cues,
            camera_presets: self.camera_presets,
            scroll_tour: self.scroll_tour,
            surfels,
            surfel_bindings: self.surfel_bindings,
        })
    }
}

#[derive(Serialize)]
struct WorldBundleV3Ref<'a> {
    meta: &'a BundleMetadata,
    palette: &'a MaterialPalette,
    environment: &'a EnvironmentSpec,
    chunks: &'a [SparseWorldChunk],
    bricks: &'a [VoxelBrickAsset],
    cards: &'a [PixelCardAsset],
    placed_cards: &'a [PlacedPixelCard],
    rigs: &'a [RigTemplate],
    splines: &'a [NavSpline],
    actors: &'a [SceneActorSpec],
    director_cues: &'a [DirectorCueSpec],
    camera_presets: &'a [CameraPreset],
    scroll_tour: &'a [CameraKeyframe],
}

#[derive(Deserialize)]
struct LegacyWorldBundleV3 {
    meta: BundleMetadata,
    palette: MaterialPalette,
    environment: EnvironmentSpec,
    chunks: Vec<SparseWorldChunk>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<PixelCardAsset>,
    placed_cards: Vec<PlacedPixelCard>,
    rigs: Vec<RigTemplate>,
    splines: Vec<NavSpline>,
    actors: Vec<SceneActorSpec>,
    director_cues: Vec<DirectorCueSpec>,
    camera_presets: Vec<CameraPreset>,
    scroll_tour: Vec<CameraKeyframe>,
}

impl From<LegacyWorldBundleV3> for VoxletWorldBundle {
    fn from(v: LegacyWorldBundleV3) -> Self {
        Self {
            meta: v.meta,
            palette: v.palette,
            environment: v.environment,
            chunks: v.chunks,
            bricks: v.bricks,
            cards: v.cards,
            placed_cards: v.placed_cards,
            rigs: v.rigs,
            splines: v.splines,
            actors: v.actors,
            director_cues: v.director_cues,
            camera_presets: v.camera_presets,
            scroll_tour: v.scroll_tour,
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct LegacyPixelCardAssetV2 {
    id: String,
    width: u16,
    height: u16,
    pivot_uv: [f32; 2],
    facing: CardFacing,
    frames: Vec<Vec<u8>>,
    rgba_frames: Vec<Vec<u8>>,
}

impl From<LegacyPixelCardAssetV2> for PixelCardAsset {
    fn from(v: LegacyPixelCardAssetV2) -> Self {
        Self {
            id: v.id,
            width: v.width,
            height: v.height,
            pivot_uv: v.pivot_uv,
            facing: v.facing,
            frames: v.frames,
            rgba_frames: v.rgba_frames,
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct LegacyRigTemplateV2 {
    id: String,
    bones: Vec<RigBoneSpec>,
    clips: Vec<MotionClip3D>,
    walk_reference_speed: f32,
}

impl From<LegacyRigTemplateV2> for RigTemplate {
    fn from(v: LegacyRigTemplateV2) -> Self {
        Self {
            id: v.id,
            bones: v.bones,
            clips: v.clips,
            walk_reference_speed: v.walk_reference_speed,
            sockets: Vec::new(),
            extensions: None,
        }
    }
}

#[derive(Deserialize)]
struct LegacyWorldBundleV2 {
    meta: BundleMetadata,
    palette: MaterialPalette,
    environment: EnvironmentSpec,
    chunks: Vec<SparseWorldChunk>,
    bricks: Vec<VoxelBrickAsset>,
    cards: Vec<LegacyPixelCardAssetV2>,
    placed_cards: Vec<PlacedPixelCard>,
    rigs: Vec<LegacyRigTemplateV2>,
    splines: Vec<NavSpline>,
    actors: Vec<SceneActorSpec>,
    director_cues: Vec<DirectorCueSpec>,
    camera_presets: Vec<CameraPreset>,
    scroll_tour: Vec<CameraKeyframe>,
}

impl From<LegacyWorldBundleV2> for VoxletWorldBundle {
    fn from(v: LegacyWorldBundleV2) -> Self {
        Self {
            meta: v.meta,
            palette: v.palette,
            environment: v.environment,
            chunks: v.chunks,
            bricks: v.bricks,
            cards: v.cards.into_iter().map(Into::into).collect(),
            placed_cards: v.placed_cards,
            rigs: v.rigs.into_iter().map(Into::into).collect(),
            splines: v.splines,
            actors: v.actors,
            director_cues: v.director_cues,
            camera_presets: v.camera_presets,
            scroll_tour: v.scroll_tour,
            surfels: Vec::new(),
            surfel_bindings: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_world_and_pack_keep_raw_card_alpha_without_an_indexed_accessor() {
        // Serialize the original field order independently of the current card schema.
        fn v2_bytes(magic: [u8; 4], raw: Vec<u8>) -> Vec<u8> {
            let mut bytes = magic.to_vec();
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&fnv1a_64(&raw).to_le_bytes());
            bytes.extend_from_slice(&lz4_flex::compress_prepend_size(&raw));
            bytes
        }
        let rgba = vec![12u8, 34, 56, 1, 78, 90, 123, 127];
        let cards = vec![(
            "v2-card",
            2u16,
            1u16,
            [0.5f32, 0.0],
            CardFacing::FixedPlane,
            Vec::<Vec<u8>>::new(),
            vec![rgba.clone()],
        )];
        let limits = VoxletLimits::default();
        let empty: &[u8] = &[];
        let world = bincode::serialize(&(
            ("v2", "World", "Test", ""),
            MaterialPalette::default(),
            EnvironmentSpec::default(),
            empty, // chunks
            empty, // bricks
            &cards,
            empty, // placed cards
            empty, // rigs
            empty, // splines
            empty, // actors
            empty, // director cues
            empty, // camera presets
            empty, // scroll tour
        ))
        .unwrap();
        let pack = bincode::serialize(&(
            ("v2", "Pack", "1", "Test", "", "", empty),
            None::<MaterialPalette>,
            empty,
            &cards,
            empty,
        ))
        .unwrap();
        let world = VoxletWorldBundle::decode_vxc(&v2_bytes(VXC_MAGIC, world), &limits).unwrap();
        let pack = VoxletAssetPack::decode_vxpack(&v2_bytes(VXPACK_MAGIC, pack), &limits).unwrap();
        for card in [&world.cards[0], &pack.cards[0]] {
            assert!(IndexedDeltaAccessor::new(card).is_none());
            assert_eq!(card.decode_true_color_frame_rgba(0).unwrap(), rgba);
        }
    }

    #[test]
    fn sparse_chunk_roundtrip_and_vxc_compression() {
        let mut dense = vec![0u8; CHUNK_SIDE * CHUNK_SIDE * CHUNK_SIDE];
        dense[0] = 3;
        dense[(15 * CHUNK_SIDE + 12) * CHUNK_SIDE + 9] = 42;
        let chunk = SparseWorldChunk::from_dense([2, 0, 1], &dense);
        assert_eq!(chunk.occupancy_mask.count_ones(), 2);
        assert_eq!(chunk.packed_subblocks.len(), 2 * SUBBLOCK_VOXELS);
        assert_eq!(chunk.unpack_dense(), dense);

        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "test-scroll".into(),
                title: "Test Scroll".into(),
                author: "Voxlet".into(),
                description: "Unit test bundle".into(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: vec![chunk],
            bricks: vec![],
            cards: vec![],
            placed_cards: vec![],
            rigs: vec![],
            splines: vec![],
            actors: vec![],
            director_cues: vec![],
            camera_presets: vec![CameraPreset::default()],
            scroll_tour: vec![],
            surfels: vec![],
            surfel_bindings: vec![],
        };

        let bytes = bundle.encode_vxc_v4().expect("encode v3 .vxc");
        assert_eq!(
            u16::from_le_bytes([bytes[4], bytes[5]]),
            VXC_SCHEMA_VERSION_V3
        );
        let decoded =
            VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default()).expect("decode .vxc");
        assert_eq!(decoded.meta.id, "test-scroll");
        assert_eq!(decoded.chunks[0].unpack_dense(), dense);

        // Verify Schema v4 roundtrip with surfel shell + binding
        let mut v4_bundle = bundle;
        let packed = SurfelAsset::pack_point(
            [-1.0, -1.0, 0.0],
            [1.0, 1.0, 2.0],
            1.0,
            &UnpackedSurfel {
                pos: [0.0, 0.0, 1.0],
                radius: 0.25,
                rgb: [220, 100, 40],
                metallic: 0.5,
                normal: [0.0, 0.0, 1.0],
                roughness: 0.3,
                emissive: 0.0,
            },
        );
        v4_bundle.surfels.push(SurfelAsset {
            id: "test_shell".into(),
            bounds_min: [-1.0, -1.0, 0.0],
            bounds_max: [1.0, 1.0, 2.0],
            radius_scale: 1.0,
            surface_area: 12.0,
            points: vec![packed],
            skin: None,
            lod_levels: vec![SurfelLodLevel {
                count: 1,
                radius_multiplier: 1.0,
            }],
            outline_enabled: false,
            double_sided: false,
            unlit_shading: false,
            morph_table: None,
        });
        v4_bundle.surfel_bindings.push(SurfelRigBinding {
            rig_id: "r0".into(),
            surfel_id: "test_shell".into(),
            root_bone_id: None,
            inverse_bind_matrices: vec![],
        });
        let v4_bytes = v4_bundle.encode_vxc_v4().expect("encode v4 .vxc");
        assert_eq!(
            u16::from_le_bytes([v4_bytes[4], v4_bytes[5]]),
            VXC_SCHEMA_VERSION_V4
        );
        let v4_dec = VoxletWorldBundle::decode_vxc(&v4_bytes, &VoxletLimits::default())
            .expect("decode v4 .vxc");
        assert_eq!(v4_dec.surfels.len(), 1);
        assert_eq!(v4_dec.surfel_bindings.len(), 1);
        assert_eq!(v4_dec.surfels[0].points, vec![packed]);
    }

    #[test]
    fn indexed_delta_card_codec_compresses_and_roundtrips_cleanly() {
        let (w, h) = (32u16, 32u16);
        let mut rgba_frames = Vec::new();
        for fi in 0..24u8 {
            let mut fr = vec![0u8; (w as usize) * (h as usize) * 4];
            for y in 4..28 {
                for x in 4..28 {
                    let idx = (y * (w as usize) + x) * 4;
                    let moving = x == (6 + (fi as usize % 16));
                    let col = if moving {
                        [240, 80, 60, 255]
                    } else if y < 12 {
                        [50, 120, 220, 255]
                    } else {
                        [245, 240, 230, 255]
                    };
                    fr[idx..idx + 4].copy_from_slice(&col);
                }
            }
            rgba_frames.push(fr);
        }
        let raw_card = PixelCardAsset {
            id: "test_card".into(),
            width: w,
            height: h,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: vec![],
            rgba_frames: rgba_frames.clone(),
            card_palette: vec![],
            indexed_delta_frames: vec![],
        };
        let mut delta_card = raw_card.clone();
        delta_card.encode_indexed_delta(255);
        assert!(delta_card.is_indexed_palette());
        assert!(delta_card.rgba_frames.is_empty());
        assert_eq!(delta_card.frame_count(), 24);
        assert_eq!(delta_card.card_palette[0], [0, 0, 0, 0]);
        assert_eq!(delta_card.card_palette.len(), 4);

        let decoded_all = delta_card.decode_all_true_color_frames_rgba();
        assert_eq!(decoded_all, rgba_frames);
        assert_eq!(
            delta_card.decode_true_color_frame_rgba(17).unwrap(),
            rgba_frames[17]
        );

        let raw_vxc = bincode::serialize(&raw_card).unwrap();
        let raw_lz4 = lz4_flex::compress_prepend_size(&raw_vxc);
        let delta_vxc = bincode::serialize(&delta_card).unwrap();
        let delta_lz4 = lz4_flex::compress_prepend_size(&delta_vxc);
        assert!(
            delta_lz4.len() * 3 < raw_lz4.len(),
            "expected >=3x LZ4 compression via indexed-delta: raw={} delta={}",
            raw_lz4.len(),
            delta_lz4.len()
        );
    }
}
