//! Canonical Entity Manifest (`entity.json`) compiler unifying L0–L4 representations under one `entity_id`.
//!
//! Keeps human- and LLM-readable JSON recipes as the single source of truth while sharing canonical
//! anchor art, Oklab palette locking, physical world height, and `@rep_key` storyboard resolution
//! across L0 (`pixel_grid`), L1 (`sprite_sheet` / `sprite_video`), L2 (`layers_auto`), L3 (`mesh`),
//! and L4 (`storyboard`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use voxlet_format::{StoryboardEventKind, StoryboardSequence, VoxletLimits};

use crate::media::{storage::check_id, AnchorMode};
use crate::pack::CompileError;
use crate::pipelines::image::{dissect_hd_image, HdImageOptions};
use crate::pipelines::mesh::{bake_mesh_assets, BakeAnimMode, BakeAnimOptions, MeshRepresentation};
use crate::pipelines::pixelize::{PixelDownscaleMode, PixelizeConfig};
use crate::pipelines::sprite::{
    auto_depth_layers_from_image, craft_pixel_grid_to_pack, dissect_layers_to_pack,
    dissect_single_video_to_pack, dissect_spritesheet_to_pack, load_pixel_grid_recipe,
    parse_clip_specs, DissectSpriteOptions, DissectVideoOptions, LayerSpec, SpriteAlignMode,
};
use crate::recipe::compile_scene_file;

mod directory;
pub use directory::lock_entity_directory;
mod document;
pub(crate) use document::unique_names;
pub mod drivers;
mod edit;
pub use drivers::{
    AppearanceTrack, DirectionVariantMap, DriverInputSpec, DriverSpec, DriverTargetSpec,
    MaterialKey, ParamKey, ParamSpec, VisibilityKey,
};
pub use edit::{Change, Edit};
mod joint;
pub use joint::{JointEdit, PivotPoint};
mod product;
mod sockets;
mod source;
pub(crate) mod tracks;
pub use document::{
    Action, ActionProvenance, Document, Lock, Part, Representation, Selector, AUTHORING_VERSION,
    REST,
};
pub(crate) use product::PartReuse;
pub use product::{
    AssetDescriptor, BuildWork, Compilation, Encoded, EntityArchive, Product, SourceMap,
};
pub use sockets::{select_equipment, Socket, Sockets};
pub use tracks::{AngleKey, JointTrack, PoseKey, TrsKey};

pub const ENTITY_SCHEMA_VERSION: u32 = 1;
/// New actions with independent joint keys opt into this source version.
pub const TRACK_VERSION: u32 = 3;
/// Parameters, drivers, sparse morph targets, and discrete appearance opt into v4.
pub const DRIVER_VERSION: u32 = 4;
/// Original RGBA drawings, evaluated per layer at playback time.
pub const LIVE_LAYER_VERSION: u32 = 5;

pub fn supports_authoring_version(version: u32) -> bool {
    matches!(
        version,
        AUTHORING_VERSION | TRACK_VERSION | DRIVER_VERSION | LIVE_LAYER_VERSION
    )
}

fn default_schema_version() -> u32 {
    ENTITY_SCHEMA_VERSION
}

fn default_license() -> String {
    "MIT".into()
}

fn default_world_height() -> f32 {
    28.0
}

fn default_bg_tolerance() -> f32 {
    38.0
}

fn default_sprite_fps() -> f32 {
    6.0
}

fn default_video_fps() -> f32 {
    24.0
}

fn default_target_height() -> u32 {
    128
}

fn default_auto_layers() -> usize {
    3
}

fn default_mesh_resolution() -> u32 {
    192
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntityRepresentationSpec {
    PixelGrid {
        src: String,
        #[serde(default)]
        world_height_voxels: Option<f32>,
    },
    SpriteSheet {
        src: String,
        #[serde(default)]
        grid: Option<String>,
        #[serde(default)]
        auto_slice: bool,
        #[serde(default)]
        clips: Option<String>,
        #[serde(default = "default_sprite_fps")]
        fps: f32,
        #[serde(default = "default_target_height")]
        target_height: u32,
        #[serde(default)]
        world_height_voxels: Option<f32>,
        #[serde(default)]
        pixelize_mode: Option<PixelDownscaleMode>,
        #[serde(default)]
        outline_expand: Option<f32>,
        #[serde(default)]
        palette_colors: Option<u16>,
        #[serde(default)]
        palette_ref: Option<String>,
        #[serde(default)]
        indexed_delta: Option<bool>,
        #[serde(default = "default_bg_tolerance")]
        bg_tolerance: f32,
    },
    SpriteVideo {
        src: String,
        #[serde(default = "default_video_fps")]
        fps: f32,
        #[serde(default)]
        auto_loop: bool,
        #[serde(default)]
        min_loop_frames: Option<usize>,
        #[serde(default)]
        max_loop_frames: Option<usize>,
        #[serde(default = "default_target_height")]
        target_height: u32,
        #[serde(default)]
        world_height_voxels: Option<f32>,
        #[serde(default)]
        palette_colors: Option<u16>,
        #[serde(default)]
        palette_ref: Option<String>,
        #[serde(default = "default_bg_tolerance")]
        bg_tolerance: f32,
    },
    LayersAuto {
        src: String,
        #[serde(default = "default_auto_layers")]
        auto_layers: usize,
        #[serde(default = "default_bg_tolerance")]
        bg_tolerance: f32,
    },
    Mesh {
        src: String,
        #[serde(default = "default_mesh_resolution")]
        resolution: u32,
        #[serde(default)]
        representation: Option<String>,
        #[serde(default)]
        surfel_outline: bool,
    },
}

impl EntityRepresentationSpec {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::PixelGrid { .. } => "pixel_grid",
            Self::SpriteSheet { .. } => "sprite_sheet",
            Self::SpriteVideo { .. } => "sprite_video",
            Self::LayersAuto { .. } => "layers_auto",
            Self::Mesh { .. } => "mesh",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub entity_id: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default = "default_license")]
    pub license: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Optional canonical anchor image or `.vxasset` directory shared across representations.
    #[serde(default)]
    pub anchor: Option<String>,
    /// Canonical Oklab palette size extracted from `anchor` when locking colors across forms.
    #[serde(default)]
    pub palette_colors: Option<u16>,
    /// Canonical physical height in voxels shared across L0/L1/L2/L3 representations.
    #[serde(default = "default_world_height")]
    pub world_height_voxels: f32,
    /// Named representations mounted under this entity (`l0_pixel`, `l1_sprite`, `l2_layers`, `l3_mesh`).
    #[serde(default)]
    pub representations: BTreeMap<String, EntityRepresentationSpec>,
    /// Optional L4 storyboard JSON path; `"@<rep_key>"` in `CrossFormMorph.target_bundle_path`
    /// resolves automatically to the compiled `.vxc` path.
    #[serde(default)]
    pub storyboard: Option<String>,
    /// Optional primary representation key used as the starting bundle for `storyboard`.
    #[serde(default)]
    pub primary_representation: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompiledRepresentation {
    pub key: String,
    pub kind: String,
    pub vxc_path: String,
    pub vxc_bytes: usize,
    pub frames: usize,
    pub resolution: String,
    pub clip_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<AssetDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityBuildReport {
    pub schema_version: u32,
    pub entity_id: String,
    pub display_name: String,
    pub license: String,
    pub anchor_asset_path: Option<String>,
    pub primary_vxc_path: Option<String>,
    pub resolved_storyboard_path: Option<String>,
    pub representations: BTreeMap<String, CompiledRepresentation>,
}

/// Read an editable document, leaving v1 path-based recipes to the original loader.
pub fn load_document(path: &Path) -> Result<Option<Document>, CompileError> {
    #[derive(Deserialize)]
    struct Version {
        source_chunks: Option<u32>,
        schema_version: Option<u32>,
    }
    let raw = fs::read(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    let error = |e: serde_json::Error| CompileError::Json {
        path: path.display().to_string(),
        message: e.to_string(),
    };
    let ver = serde_json::from_slice::<Version>(&raw).map_err(error)?;
    if ver.source_chunks.is_some() {
        return Document::decode_source(&raw, None, |id| {
            let file = crate::media::storage::local_path(
                path.parent().unwrap_or(Path::new(".")),
                &format!("blocks/{id}.json"),
            )
            .map_err(|e| e.to_string())?;
            fs::read(file).map_err(|e| e.to_string())
        })
        .map(Some)
        .map_err(|message| CompileError::Json {
            path: path.display().to_string(),
            message,
        });
    }
    match ver.schema_version.unwrap_or(ENTITY_SCHEMA_VERSION) {
        ENTITY_SCHEMA_VERSION => Ok(None),
        version if supports_authoring_version(version) => {
            let doc: Document = serde_json::from_slice(&raw).map_err(error)?;
            doc.validate().map_err(|message| CompileError::Json {
                path: path.display().to_string(),
                message,
            })?;
            Ok(Some(doc))
        }
        version => Err(CompileError::Json {
            path: path.display().to_string(),
            message: format!("unsupported entity schema_version {version}"),
        }),
    }
}

pub fn load_entity_manifest(path: &Path) -> Result<EntityManifest, CompileError> {
    let raw = fs::read_to_string(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    let manifest: EntityManifest = serde_json::from_str(&raw).map_err(|e| CompileError::Json {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    if manifest.schema_version != ENTITY_SCHEMA_VERSION {
        return Err(CompileError::Json {
            path: path.display().to_string(),
            message: format!(
                "unsupported entity schema_version {} (expected {ENTITY_SCHEMA_VERSION})",
                manifest.schema_version
            ),
        });
    }
    check_id(&manifest.entity_id).map_err(|e| CompileError::Json {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    Ok(manifest)
}

pub fn scaffold_entity_manifest(entity_id: &str, anchor: Option<&str>) -> EntityManifest {
    let mut representations = BTreeMap::new();
    if let Some(a) = anchor {
        representations.insert(
            "l2_layers".into(),
            EntityRepresentationSpec::LayersAuto {
                src: a.to_string(),
                auto_layers: 3,
                bg_tolerance: 38.0,
            },
        );
    }
    EntityManifest {
        schema_version: ENTITY_SCHEMA_VERSION,
        entity_id: entity_id.to_string(),
        display_name: entity_id.to_string(),
        license: "MIT".into(),
        tags: vec!["original".into()],
        anchor: anchor.map(str::to_string),
        palette_colors: Some(32),
        world_height_voxels: 28.0,
        representations,
        storyboard: None,
        primary_representation: None,
    }
}

fn resolve_rel(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

fn parse_grid_str(g: &str) -> Result<(u32, u32), CompileError> {
    let (cs, rs) = g
        .split_once('x')
        .or_else(|| g.split_once('X'))
        .ok_or_else(|| CompileError::Json {
            path: g.into(),
            message: format!("invalid grid '{g}', expected CxR (e.g. 4x2)"),
        })?;
    let cols: u32 = cs.trim().parse().map_err(|_| CompileError::Json {
        path: g.into(),
        message: format!("invalid grid cols in '{g}'"),
    })?;
    let rows: u32 = rs.trim().parse().map_err(|_| CompileError::Json {
        path: g.into(),
        message: format!("invalid grid rows in '{g}'"),
    })?;
    Ok((cols, rows))
}

/// Compiles every representation (or only `only_rep` when specified) declared in `manifest_path`
/// into `<out_dir>/reps/<key>.vxc`, prepares the canonical `anchor.vxasset`, resolves `@<key>`
/// storyboard references, and writes `<out_dir>/entity-build.json`.
pub fn compile_entity_manifest(
    manifest_path: &Path,
    out_dir: &Path,
    only_rep: Option<&str>,
) -> Result<EntityBuildReport, CompileError> {
    if let Some(source) = load_document(manifest_path)? {
        return source
            .build(out_dir, only_rep)
            .map_err(|message| CompileError::Json {
                path: manifest_path.display().to_string(),
                message,
            });
    }
    let manifest = load_entity_manifest(manifest_path)?;
    let output_error = |message| CompileError::Io {
        path: out_dir.display().to_string(),
        message,
    };
    let output = directory::BuildDirectory::open(out_dir).map_err(output_error)?;
    let base_dir = manifest_path.parent().unwrap_or(Path::new("."));
    let reps_dir = out_dir.join("reps");
    let work_dir = out_dir.join("work");
    fs::create_dir_all(&reps_dir).map_err(|e| CompileError::Io {
        path: reps_dir.display().to_string(),
        message: e.to_string(),
    })?;
    fs::create_dir_all(&work_dir).map_err(|e| CompileError::Io {
        path: work_dir.display().to_string(),
        message: e.to_string(),
    })?;

    // 1. Materialize canonical anchor.vxasset if `anchor` is an image file (or reuse `.vxasset` directly).
    let canonical_anchor: Option<PathBuf> = if let Some(anchor_raw) = manifest.anchor.as_deref() {
        let src = resolve_rel(base_dir, anchor_raw);
        if src.is_dir() && src.join("asset.json").is_file() {
            Some(src)
        } else {
            let anchor_out = out_dir.join("anchor.vxasset");
            if anchor_out.exists() {
                let _ = fs::remove_dir_all(&anchor_out);
            }
            dissect_hd_image(
                &src,
                &anchor_out,
                &HdImageOptions {
                    id: format!("{}_anchor", manifest.entity_id),
                    entity_id: Some(manifest.entity_id.clone()),
                    tags: manifest.tags.clone(),
                    anchor: AnchorMode::BottomCenter,
                    bg_tolerance: Some(38.0),
                    ..Default::default()
                },
            )
            .map_err(|e| CompileError::Io {
                path: src.display().to_string(),
                message: e.to_string(),
            })?;
            Some(anchor_out)
        }
    } else {
        None
    };

    if let Some(target_key) = only_rep {
        if !manifest.representations.contains_key(target_key) {
            return Err(CompileError::Json {
                path: manifest_path.display().to_string(),
                message: format!("representation '{target_key}' not found in entity.json"),
            });
        }
    }

    let limits = VoxletLimits::default();
    let mut compiled = BTreeMap::new();

    for (key, spec) in &manifest.representations {
        if only_rep.is_some_and(|only| only != key) {
            continue;
        }
        check_id(key).map_err(|e| CompileError::Json {
            path: manifest_path.display().to_string(),
            message: e.to_string(),
        })?;
        let rep_id = format!("{}_{}", manifest.entity_id, key);
        let pack_dir = work_dir.join(key).join("pack");
        let scene_dir = work_dir.join(key).join("scene");
        let _ = fs::remove_dir_all(&pack_dir);
        let _ = fs::remove_dir_all(&scene_dir);
        let vxc_path = reps_dir.join(format!("{key}.vxc"));

        let (bundle, frames, resolution) = match spec {
            EntityRepresentationSpec::PixelGrid {
                src,
                world_height_voxels,
            } => {
                let mut recipe = load_pixel_grid_recipe(&resolve_rel(base_dir, src))?;
                recipe.id = rep_id;
                if let Some(wh) = world_height_voxels {
                    recipe.world_height_voxels = *wh;
                }
                let rep = craft_pixel_grid_to_pack(&recipe, &pack_dir, Some(&scene_dir))?;
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), &limits)?;
                (
                    bundle,
                    rep.frame_count,
                    format!("{}x{}", rep.frame_size[0], rep.frame_size[1]),
                )
            }
            EntityRepresentationSpec::SpriteSheet {
                src,
                grid,
                auto_slice,
                clips,
                fps,
                target_height,
                world_height_voxels,
                pixelize_mode,
                outline_expand,
                palette_colors,
                palette_ref,
                indexed_delta,
                bg_tolerance,
            } => {
                let parsed_grid = grid.as_deref().map(parse_grid_str).transpose()?;
                let parsed_clips = match clips.as_deref() {
                    Some(cs) => parse_clip_specs(cs).map_err(|message| CompileError::Json {
                        path: manifest_path.display().to_string(),
                        message,
                    })?,
                    None => Vec::new(),
                };
                let eff_palette_colors = palette_colors.or(manifest.palette_colors);
                let eff_palette_ref = palette_ref
                    .as_deref()
                    .map(|p| resolve_rel(base_dir, p))
                    .or_else(|| canonical_anchor.clone());
                let pixelize = Some(PixelizeConfig {
                    mode: pixelize_mode.unwrap_or(PixelDownscaleMode::Contrast),
                    outline_expand: outline_expand.unwrap_or(0.45),
                    palette_colors: eff_palette_colors,
                    bg_tolerance: *bg_tolerance,
                    ..PixelizeConfig::default()
                });
                let rep = dissect_spritesheet_to_pack(
                    &resolve_rel(base_dir, src),
                    &pack_dir,
                    Some(&scene_dir),
                    &DissectSpriteOptions {
                        id: rep_id,
                        grid: parsed_grid,
                        auto_slice: *auto_slice,
                        target_height: *target_height,
                        clips: parsed_clips,
                        fps: *fps,
                        bg_tolerance: *bg_tolerance,
                        world_height_voxels: world_height_voxels
                            .unwrap_or(manifest.world_height_voxels),
                        align: SpriteAlignMode::Auto,
                        pixelize,
                        palette_ref: eff_palette_ref,
                        indexed_delta: indexed_delta.or(Some(true)),
                        ..DissectSpriteOptions::default()
                    },
                )?;
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), &limits)?;
                (
                    bundle,
                    rep.frame_count,
                    format!("{}x{}", rep.frame_size[0], rep.frame_size[1]),
                )
            }
            EntityRepresentationSpec::SpriteVideo {
                src,
                fps,
                auto_loop,
                min_loop_frames,
                max_loop_frames,
                target_height,
                world_height_voxels,
                palette_colors,
                palette_ref,
                bg_tolerance,
            } => {
                let eff_palette_colors = palette_colors.or(manifest.palette_colors);
                let eff_palette_ref = palette_ref
                    .as_deref()
                    .map(|p| resolve_rel(base_dir, p))
                    .or_else(|| canonical_anchor.clone());
                let rep = dissect_single_video_to_pack(
                    &resolve_rel(base_dir, src),
                    &pack_dir,
                    Some(&scene_dir),
                    &DissectVideoOptions {
                        id: rep_id,
                        fps: *fps,
                        target_height: *target_height,
                        world_height_voxels: world_height_voxels
                            .unwrap_or(manifest.world_height_voxels),
                        bg_tolerance: *bg_tolerance,
                        pixelize: Some(PixelizeConfig {
                            mode: PixelDownscaleMode::Contrast,
                            outline_expand: 0.55,
                            palette_colors: eff_palette_colors,
                            bg_tolerance: *bg_tolerance,
                            ..PixelizeConfig::default()
                        }),
                        palette_ref: eff_palette_ref,
                        auto_loop: *auto_loop,
                        min_loop_frames: *min_loop_frames,
                        max_loop_frames: *max_loop_frames,
                        ..DissectVideoOptions::default()
                    },
                )?;
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), &limits)?;
                (
                    bundle,
                    rep.frame_count,
                    format!("{}x{}", rep.frame_size[0], rep.frame_size[1]),
                )
            }
            EntityRepresentationSpec::LayersAuto {
                src,
                auto_layers,
                bg_tolerance,
            } => {
                let bands = auto_depth_layers_from_image(
                    &resolve_rel(base_dir, src),
                    *auto_layers,
                    *bg_tolerance,
                )?;
                let cards_dir = pack_dir.join("cards");
                fs::create_dir_all(&cards_dir).map_err(|e| CompileError::Io {
                    path: cards_dir.display().to_string(),
                    message: e.to_string(),
                })?;
                let full_h = bands
                    .iter()
                    .map(|(_, band_img, _, z_base)| {
                        let frac = ((24.0 - *z_base) / 24.0).max(0.05);
                        band_img.height() as f32 / frac
                    })
                    .fold(1.0f32, f32::max);
                let mut generated = Vec::with_capacity(bands.len());
                let layer_count = bands.len();
                for (idx, (name, band_img, y_depth, z_base)) in bands.into_iter().enumerate() {
                    let out_png = cards_dir.join(format!("{name}.png"));
                    band_img.save(&out_png).map_err(|e| CompileError::Io {
                        path: out_png.display().to_string(),
                        message: e.to_string(),
                    })?;
                    let height_voxels = (band_img.height() as f32 / full_h) * 24.0;
                    generated.push(LayerSpec {
                        name,
                        image_path: out_png.display().to_string(),
                        y_depth,
                        z_base,
                        height_voxels,
                        roll_sway_rad: 0.02 + 0.012 * idx as f32,
                    });
                }
                dissect_layers_to_pack(&rep_id, &generated, &pack_dir, &scene_dir, 0.0)?;
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), &limits)?;
                (bundle, layer_count, format!("{layer_count} layers"))
            }
            EntityRepresentationSpec::Mesh {
                src,
                resolution,
                representation,
                surfel_outline,
            } => {
                let mesh_rep = match representation.as_deref().unwrap_or("sparse_voxel") {
                    "surfel" => MeshRepresentation::Surfel,
                    _ => MeshRepresentation::SparseVoxel,
                };
                let vxpack_path = work_dir.join(key).join(format!("{rep_id}.vxpack"));
                if let Some(parent) = vxpack_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| CompileError::Io {
                        path: parent.display().to_string(),
                        message: e.to_string(),
                    })?;
                }
                let (pack, bundle, bake_rep) = bake_mesh_assets(
                    &resolve_rel(base_dir, src),
                    &rep_id,
                    (*resolution).clamp(16, 384) as u16,
                    &BakeAnimOptions {
                        representation: mesh_rep,
                        mode: BakeAnimMode::Auto,
                        bake_fps: 12.0,
                        retarget_presets: false,
                        retarget_clip_paths: Vec::new(),
                        attach_modular_sockets: false,
                        max_surfels: None,
                        surfel_outline: *surfel_outline,
                    },
                )?;
                fs::write(&vxpack_path, pack.encode_vxpack()?).map_err(|e| CompileError::Io {
                    path: vxpack_path.display().to_string(),
                    message: e.to_string(),
                })?;
                (
                    bundle,
                    1,
                    format!(
                        "{}x{}x{}",
                        bake_rep.brick_dims[0], bake_rep.brick_dims[1], bake_rep.brick_dims[2]
                    ),
                )
            }
        };

        let bytes = bundle.encode_vxc()?;
        drop(bundle);
        let clip_ids = voxlet_format::v6::clip_ids(&bytes, &limits)?;
        let vxc_bytes = bytes.len();
        fs::write(&vxc_path, bytes).map_err(|e| CompileError::Io {
            path: vxc_path.display().to_string(),
            message: e.to_string(),
        })?;
        compiled.insert(
            key.clone(),
            CompiledRepresentation {
                key: key.clone(),
                kind: spec.kind_name().to_string(),
                vxc_path: vxc_path.display().to_string(),
                vxc_bytes,
                frames,
                resolution,
                clip_ids,
                asset: None,
            },
        );
    }

    let primary_key = manifest
        .primary_representation
        .as_deref()
        .filter(|k| compiled.contains_key(*k))
        .map(str::to_string)
        .or_else(|| compiled.keys().next().cloned());
    let primary_vxc_path = primary_key
        .as_ref()
        .and_then(|k| compiled.get(k))
        .map(|r| r.vxc_path.clone());

    // 2. Resolve optional L4 storyboard `@<rep_key>` bundle references into real compiled paths.
    let resolved_storyboard_path = if let Some(sb_raw) = manifest.storyboard.as_deref() {
        let sb_src = resolve_rel(base_dir, sb_raw);
        let raw = fs::read_to_string(&sb_src).map_err(|e| CompileError::Io {
            path: sb_src.display().to_string(),
            message: e.to_string(),
        })?;
        let mut sb: StoryboardSequence =
            serde_json::from_str(&raw).map_err(|e| CompileError::Json {
                path: sb_src.display().to_string(),
                message: e.to_string(),
            })?;
        for ev in &mut sb.events {
            if let StoryboardEventKind::CrossFormMorph {
                target_bundle_path, ..
            } = &mut ev.event
            {
                if let Some(rep_key) = target_bundle_path.strip_prefix('@') {
                    let target = compiled.get(rep_key).ok_or_else(|| CompileError::Json {
                        path: sb_src.display().to_string(),
                        message: format!(
                            "storyboard references '@{rep_key}', which was not compiled in this entity build"
                        ),
                    })?;
                    *target_bundle_path = target.vxc_path.clone();
                }
            }
        }
        let resolved_out = out_dir.join("storyboard.resolved.json");
        let text = serde_json::to_string_pretty(&sb).map_err(|e| CompileError::Json {
            path: resolved_out.display().to_string(),
            message: e.to_string(),
        })?;
        fs::write(&resolved_out, text).map_err(|e| CompileError::Io {
            path: resolved_out.display().to_string(),
            message: e.to_string(),
        })?;
        Some(resolved_out.display().to_string())
    } else {
        None
    };

    let report = EntityBuildReport {
        schema_version: ENTITY_SCHEMA_VERSION,
        entity_id: manifest.entity_id,
        display_name: manifest.display_name,
        license: manifest.license,
        anchor_asset_path: canonical_anchor.map(|p| p.display().to_string()),
        primary_vxc_path,
        resolved_storyboard_path,
        representations: compiled,
    };

    output.publish(&report).map_err(output_error)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};
    use voxlet_format::VoxletWorldBundle;

    #[test]
    fn entity_manifest_compiles_l0_l1_l2_and_resolves_storyboard_refs() {
        let tmp = std::env::temp_dir().join("voxlet-entity-manifest-test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // Anchor image on solid white backdrop
        let anchor_path = tmp.join("anchor.png");
        let mut anchor = RgbaImage::from_pixel(32, 32, Rgba([255, 255, 255, 255]));
        for y in 4..28 {
            for x in 8..24 {
                let c = if y < 14 {
                    Rgba([50, 95, 110, 255])
                } else {
                    Rgba([235, 98, 68, 255])
                };
                anchor.put_pixel(x, y, c);
            }
        }
        anchor.save(&anchor_path).unwrap();

        // 2x1 sprite sheet
        let sheet_path = tmp.join("sheet.png");
        let mut sheet = RgbaImage::from_pixel(64, 32, Rgba([255, 255, 255, 255]));
        for f in 0..2u32 {
            for y in 4..28 {
                for x in (f * 32 + 8)..(f * 32 + 24) {
                    let c = if y < 14 {
                        Rgba([58, 102, 116, 255])
                    } else {
                        Rgba([244, 108, 76, 255])
                    };
                    sheet.put_pixel(x, y, c);
                }
            }
        }
        sheet.save(&sheet_path).unwrap();

        // L0 pixel grid recipe
        let l0_path = tmp.join("l0.json");
        fs::write(
            &l0_path,
            serde_json::to_string_pretty(&serde_json::json!({
                "id": "mini",
                "mirror_x": true,
                "auto_outline": "#18202c",
                "palette": { "T": "#325f6e", "O": "#eb6244" },
                "frames": [[".TT", "TTT", "OOO", "OOO"]]
            }))
            .unwrap(),
        )
        .unwrap();

        // L4 storyboard referencing @l2_layers and @l0_pixel
        let sb_path = tmp.join("storyboard.json");
        fs::write(
            &sb_path,
            serde_json::to_string_pretty(&serde_json::json!({
                "id": "demo",
                "title": "Demo",
                "fps": 30,
                "duration_ms": 2000,
                "aspect": "landscape16x9",
                "events": [
                    { "time_ms": 500, "event": { "kind": "cross_form_morph", "target_bundle_path": "@l2_layers", "duration_ms": 400.0, "style": 1 } },
                    { "time_ms": 1200, "event": { "kind": "cross_form_morph", "target_bundle_path": "@l0_pixel", "duration_ms": 400.0, "style": 0 } }
                ]
            }))
            .unwrap(),
        )
        .unwrap();

        let entity_path = tmp.join("entity.json");
        fs::write(
            &entity_path,
            serde_json::to_string_pretty(&serde_json::json!({
                "schema_version": 1,
                "entity_id": "test_kit",
                "display_name": "Test Kit",
                "license": "MIT",
                "anchor": "anchor.png",
                "palette_colors": 8,
                "world_height_voxels": 24.0,
                "primary_representation": "l1_sprite",
                "storyboard": "storyboard.json",
                "representations": {
                    "l0_pixel": { "kind": "pixel_grid", "src": "l0.json" },
                    "l1_sprite": { "kind": "sprite_sheet", "src": "sheet.png", "grid": "2x1", "target_height": 24 },
                    "l2_layers": { "kind": "layers_auto", "src": "anchor.png", "auto_layers": 3 }
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let out_dir = tmp.join("out");
        let report = compile_entity_manifest(&entity_path, &out_dir, None).unwrap();
        assert_eq!(report.entity_id, "test_kit");
        assert!(report.anchor_asset_path.is_some());
        assert_eq!(report.representations.len(), 3);
        assert_eq!(
            report.representations["l2_layers"].clip_ids,
            ["idle_sway", "breathe_active"]
        );
        assert!(out_dir.join("entity-build.json").is_file());

        // Verify compiled L1 bundle decodes cleanly as indexed-delta.
        let l1_bytes = fs::read(&report.representations["l1_sprite"].vxc_path).unwrap();
        let l1_bundle = VoxletWorldBundle::decode_vxc(&l1_bytes, &VoxletLimits::default()).unwrap();
        assert!(l1_bundle.cards[0].is_indexed_palette());

        // Verify storyboard @rep_key references resolved to actual compiled .vxc paths.
        let resolved_sb: StoryboardSequence = serde_json::from_str(
            &fs::read_to_string(report.resolved_storyboard_path.as_ref().unwrap()).unwrap(),
        )
        .unwrap();
        let expected_l2 = &report.representations["l2_layers"].vxc_path;
        let expected_l0 = &report.representations["l0_pixel"].vxc_path;
        match &resolved_sb.events[0].event {
            StoryboardEventKind::CrossFormMorph {
                target_bundle_path, ..
            } => assert_eq!(target_bundle_path, expected_l2),
            other => panic!("unexpected event {other:?}"),
        }
        match &resolved_sb.events[1].event {
            StoryboardEventKind::CrossFormMorph {
                target_bundle_path, ..
            } => assert_eq!(target_bundle_path, expected_l0),
            other => panic!("unexpected event {other:?}"),
        }

        let _ = fs::remove_dir_all(&tmp);
    }
}
