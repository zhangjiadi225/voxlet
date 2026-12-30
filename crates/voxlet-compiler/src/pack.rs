//! Source Asset Pack Manifest (`pack.json`) & Binary `.vxpack` Loader / Compiler.
//!
//! An Asset Pack directory cleanly bundles reusable creative assets outside the engine:
//! - `pack.json`       — Metadata, named 256-slot material palette entries, and asset references
//! - `bricks/*.vox`    — Standard MagicaVoxel `.vox` 3D voxel parts
//! - `cards/*.png`     — Standard RGBA `.png` 2.5D pixel sprites
//! - `rigs/*.rig.json` — Quaternion + 2-bone IK skeletons and seamless motion clips

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use voxlet_format::{
    AssetPackMeta, CardFacing, FormatError, MaterialKind, MaterialPalette, MaterialSlot,
    PixelCardAsset, RigTemplate, VoxletAssetPack, VoxletLimits, VXPACK_MAGIC,
};

use crate::importers::{
    import_png_as_pixel_card, import_png_as_rgba_card, parse_magicavoxel_vox, ImportError,
};
use crate::mesh_baker::{bake_mesh_to_sparse_brick, load_mesh_file};

#[derive(Debug, Error)]
pub enum CompileError {
    #[error("asset merge failed: {0}")]
    Merge(String),
    #[error("I/O error reading '{path}': {message}")]
    Io { path: String, message: String },
    #[error("JSON parse error in '{path}': {message}")]
    Json { path: String, message: String },
    #[error("asset import error in '{path}': {source}")]
    Import {
        path: String,
        #[source]
        source: ImportError,
    },
    #[error("format error: {0}")]
    Format(#[from] FormatError),
}

fn default_roughness() -> u8 {
    205
}

fn default_brick_pivot() -> [f32; 3] {
    [0.5, 0.5, 0.0]
}

fn default_card_pivot() -> [f32; 2] {
    [0.5, 0.0]
}

/// Compact human- & AI-readable palette slot definition (omits unused zero slots in JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaletteSlotEntry {
    pub index: u8,
    #[serde(default)]
    pub name: String,
    pub albedo_rgba: [u8; 4],
    #[serde(default)]
    pub night_rgba: Option<[u8; 4]>,
    #[serde(default)]
    pub emissive: u8,
    #[serde(default = "default_roughness")]
    pub roughness: u8,
    #[serde(default)]
    pub wind_weight: u8,
    #[serde(default)]
    pub kind: MaterialKind,
}

impl PaletteSlotEntry {
    pub fn to_material_slot(&self) -> MaterialSlot {
        let night = self.night_rgba.unwrap_or([
            (self.albedo_rgba[0] as u16 * 72 / 100) as u8,
            (self.albedo_rgba[1] as u16 * 76 / 100) as u8,
            (self.albedo_rgba[2] as u16 * 88 / 100).min(255) as u8,
            self.albedo_rgba[3],
        ]);
        MaterialSlot {
            albedo_rgba: self.albedo_rgba,
            night_rgba: night,
            emissive: self.emissive,
            roughness: self.roughness,
            wind_weight: self.wind_weight,
            kind: self.kind,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaletteManifestSpec {
    pub name: String,
    pub slots: Vec<PaletteSlotEntry>,
}

impl PaletteManifestSpec {
    pub fn to_material_palette(&self) -> MaterialPalette {
        let mut pal = MaterialPalette {
            name: self.name.clone(),
            slots: vec![MaterialSlot::default(); 256],
        };
        self.apply_into(&mut pal);
        pal
    }

    pub fn apply_into(&self, target: &mut MaterialPalette) {
        if !self.name.is_empty() {
            target.name = self.name.clone();
        }
        for entry in &self.slots {
            if entry.index != 0 {
                target.set_slot(entry.index, entry.to_material_slot());
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrickManifestEntry {
    pub id: String,
    pub file: String,
    #[serde(default = "default_brick_pivot")]
    pub pivot: [f32; 3],
    /// When `file` is a `.glb` or `.obj` mesh, automatically bake into a 2-level sparse surface shell.
    #[serde(default)]
    pub surface_resolution: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardManifestEntry {
    pub id: String,
    pub file: String,
    #[serde(default)]
    pub frames: Vec<String>,
    #[serde(default = "default_card_pivot")]
    pub pivot_uv: [f32; 2],
    #[serde(default)]
    pub facing: CardFacing,
    #[serde(default)]
    pub true_color: bool,
    /// Optional 256-color adaptive palette + XOR inter-frame delta compression override.
    /// Defaults to `None` (auto-enabled for multi-frame true-color sprites with `>= 4` frames).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indexed_delta: Option<bool>,
}

/// Resolve the true-color card codec identically for compiled packs, in-memory
/// scenes and CLI reports. An explicit choice always wins over the legacy default.
pub fn use_indexed_delta(requested: Option<bool>, frame_count: usize) -> bool {
    frame_count != 0 && requested.unwrap_or(frame_count >= 4)
}

/// Use exact RGBA slots first, even for partially transparent drawings.
/// Only the existing indexed sprite option may fall back to quantization.
pub(crate) fn encode_sprite_palette(card: &mut PixelCardAsset, requested: Option<bool>) {
    if use_indexed_delta(requested, card.rgba_frames.len()) && !card.try_encode_grid_palette() {
        card.encode_indexed_delta(255);
    }
}

/// Source Asset Pack manifest (`pack.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetPackManifest {
    pub meta: AssetPackMeta,
    #[serde(default)]
    pub palette: Option<PaletteManifestSpec>,
    #[serde(default)]
    pub bricks: Vec<BrickManifestEntry>,
    #[serde(default)]
    pub cards: Vec<CardManifestEntry>,
    /// Relative paths to `*.rig.json` files defining `RigTemplate` skeletons & motion clips.
    #[serde(default)]
    pub rigs: Vec<String>,
}

/// Loads either a compiled `.vxpack` binary file OR a source `pack.json` (or directory containing `pack.json`).
pub fn load_asset_pack(
    path: &Path,
    limits: &VoxletLimits,
) -> Result<VoxletAssetPack, CompileError> {
    let resolved = if path.is_dir() {
        path.join("pack.json")
    } else {
        path.to_path_buf()
    };

    let bytes = fs::read(&resolved).map_err(|e| CompileError::Io {
        path: resolved.display().to_string(),
        message: e.to_string(),
    })?;

    if bytes.starts_with(&VXPACK_MAGIC) {
        return Ok(VoxletAssetPack::decode_vxpack(&bytes, limits)?);
    }

    let manifest: AssetPackManifest =
        serde_json::from_slice(&bytes).map_err(|e| CompileError::Json {
            path: resolved.display().to_string(),
            message: e.to_string(),
        })?;
    let base_dir = resolved.parent().unwrap_or_else(|| Path::new("."));
    compile_asset_pack_from_dir(&manifest, base_dir)
}

pub fn compile_asset_pack_from_dir(
    manifest: &AssetPackManifest,
    base_dir: &Path,
) -> Result<VoxletAssetPack, CompileError> {
    let has_explicit_palette = manifest.palette.is_some();
    let mut palette = manifest
        .palette
        .as_ref()
        .map(PaletteManifestSpec::to_material_palette)
        .unwrap_or_default();

    let mut bricks = Vec::with_capacity(manifest.bricks.len());
    for entry in &manifest.bricks {
        let brick_path = base_dir.join(&entry.file);
        let lower = entry.file.to_ascii_lowercase();
        if lower.ends_with(".glb") || lower.ends_with(".obj") {
            let mesh = load_mesh_file(&brick_path)?;
            let res = entry.surface_resolution.unwrap_or(128);
            let (mut brick, _) = bake_mesh_to_sparse_brick(&mesh, entry.id.clone(), res);
            brick.pivot = entry.pivot;
            bricks.push(brick);
        } else {
            let vox_bytes = fs::read(&brick_path).map_err(|e| CompileError::Io {
                path: brick_path.display().to_string(),
                message: e.to_string(),
            })?;
            let brick = parse_magicavoxel_vox(
                &vox_bytes,
                entry.id.clone(),
                entry.pivot,
                if has_explicit_palette {
                    None
                } else {
                    Some(&mut palette)
                },
            )
            .map_err(|source| CompileError::Import {
                path: brick_path.display().to_string(),
                source,
            })?;
            bricks.push(brick);
        }
    }

    let mut cards = Vec::with_capacity(manifest.cards.len());
    for entry in &manifest.cards {
        if entry.true_color {
            let frame_paths: Vec<String> = if entry.frames.is_empty() {
                vec![entry.file.clone()]
            } else {
                entry.frames.clone()
            };
            let mut raw_bufs = Vec::with_capacity(frame_paths.len());
            for rel in &frame_paths {
                let p = base_dir.join(rel);
                let b = fs::read(&p).map_err(|e| CompileError::Io {
                    path: p.display().to_string(),
                    message: e.to_string(),
                })?;
                raw_bufs.push(b);
            }
            let refs: Vec<&[u8]> = raw_bufs.iter().map(|b| b.as_slice()).collect();
            let mut card =
                import_png_as_rgba_card(&refs, entry.id.clone(), entry.pivot_uv, entry.facing)
                    .map_err(|source| CompileError::Import {
                        path: base_dir.join(&frame_paths[0]).display().to_string(),
                        source,
                    })?;
            encode_sprite_palette(&mut card, entry.indexed_delta);
            cards.push(card);
        } else {
            let png_path = base_dir.join(&entry.file);
            let png_bytes = fs::read(&png_path).map_err(|e| CompileError::Io {
                path: png_path.display().to_string(),
                message: e.to_string(),
            })?;
            let card = import_png_as_pixel_card(
                &png_bytes,
                entry.id.clone(),
                entry.pivot_uv,
                entry.facing,
                &palette,
            )
            .map_err(|source| CompileError::Import {
                path: png_path.display().to_string(),
                source,
            })?;
            cards.push(card);
        }
    }

    let mut rigs = Vec::with_capacity(manifest.rigs.len());
    for rig_rel in &manifest.rigs {
        let rig_path = base_dir.join(rig_rel);
        let rig_bytes = fs::read(&rig_path).map_err(|e| CompileError::Io {
            path: rig_path.display().to_string(),
            message: e.to_string(),
        })?;
        let rig: RigTemplate =
            serde_json::from_slice(&rig_bytes).map_err(|e| CompileError::Json {
                path: rig_path.display().to_string(),
                message: e.to_string(),
            })?;
        rigs.push(rig);
    }

    Ok(VoxletAssetPack {
        meta: manifest.meta.clone(),
        palette: if has_explicit_palette || !bricks.is_empty() {
            Some(palette)
        } else {
            None
        },
        bricks,
        cards,
        rigs,
        surfels: Vec::new(),
        surfel_bindings: Vec::new(),
    })
}
