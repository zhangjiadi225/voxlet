//! Declarative Scene Compiler (`scene.json` + imported Asset Packs -> `VoxletWorldBundle` `.vxc`).
//!
//! 100% domain-agnostic: imports reusable Asset Packs (`pack.json` or `.vxpack`), stamps
//! parameterized CSG world geometry, wires splines, actors, and Director choreography, and outputs `.vxc`.

mod merge;
mod sockets;
pub use merge::{Assets, Imported};
pub use sockets::{bind_equipment, Equipment};

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use voxlet_format::{
    BundleMetadata, CameraKeyframe, CameraPreset, DirectorCueSpec, EnvironmentSpec,
    MaterialPalette, MaterialSlot, NavSpline, PixelCardAsset, PlacedPixelCard, RigTemplate,
    SceneActorSpec, SurfelAsset, SurfelRigBinding, VoxelBrickAsset, VoxletAssetPack, VoxletLimits,
    VoxletWorldBundle,
};

use crate::csg::{RiverEmbankmentSpec, WorldVoxelCanvas};
use crate::pack::{load_asset_pack, CompileError, PaletteManifestSpec};
use crate::spatial::{resolve_recipe_spatial_rules, ActorPlacementSpec, AutoFrameCameraRule};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum CsgRecipeOp {
    FillBox {
        min: [i32; 3],
        max: [i32; 3],
        material: u8,
    },
    DitheredBox {
        min: [i32; 3],
        max: [i32; 3],
        material_primary: u8,
        material_alt: u8,
        period: i32,
    },
    SubtractBox {
        min: [i32; 3],
        max: [i32; 3],
    },
    RiverEmbankmentTerrain(RiverEmbankmentSpec),
    CurvedPitchedRoof {
        center_x: i32,
        center_y: i32,
        half_w: i32,
        half_d: i32,
        eave_z: i32,
        ridge_rise: i32,
        ridge_along_x: bool,
        mat_tile_dark: u8,
        mat_tile_light: u8,
        mat_ridge: u8,
        mat_rafter: u8,
    },
    TimberPavilion {
        center_x: i32,
        center_y: i32,
        width: i32,
        depth: i32,
        base_z: i32,
        stories: i32,
        ridge_along_x: bool,
        mat_plinth: u8,
        mat_pillar: u8,
        mat_wall: u8,
        mat_lattice: u8,
        mat_lantern: u8,
        mat_tile_dark: u8,
        mat_tile_light: u8,
    },
    WovenArchBridge {
        center_x: i32,
        center_y: i32,
        arch_half_span: i32,
        deck_half_width: i32,
        abutment_z: i32,
        crown_rise_z: i32,
        arch_along_x: bool,
        mat_abutment: u8,
        mat_arch_dark: u8,
        mat_arch_light: u8,
        mat_deck: u8,
        mat_railing: u8,
    },
    CanopyStall {
        center_x: i32,
        center_y: i32,
        base_z: i32,
        mat_table: u8,
        mat_pole: u8,
        mat_canopy_primary: u8,
        mat_canopy_alt: u8,
        #[serde(default)]
        mat_goods_a: u8,
        #[serde(default)]
        mat_goods_b: u8,
    },
    FoliageTree {
        trunk_x: i32,
        trunk_y: i32,
        base_z: i32,
        trunk_height: i32,
        #[serde(default)]
        lean_dir: [i32; 2],
        crown_radius: i32,
        mat_bark: u8,
        mat_leaf_primary: u8,
        mat_leaf_alt: u8,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneRecipeSpec {
    pub meta: BundleMetadata,
    /// Relative paths (from the scene JSON file) to Asset Packs (`pack.json`, pack dir, or `.vxpack`).
    #[serde(default)]
    pub packs: Vec<String>,
    /// Optional scene-level palette definition or slot overrides applied on top of imported packs.
    #[serde(default)]
    pub palette: Option<PaletteManifestSpec>,
    pub environment: EnvironmentSpec,
    #[serde(default)]
    pub world_ops: Vec<CsgRecipeOp>,
    #[serde(default)]
    pub extra_bricks: Vec<VoxelBrickAsset>,
    #[serde(default)]
    pub extra_cards: Vec<PixelCardAsset>,
    #[serde(default)]
    pub placed_cards: Vec<PlacedPixelCard>,
    #[serde(default)]
    pub extra_rigs: Vec<RigTemplate>,
    #[serde(default)]
    pub extra_surfels: Vec<SurfelAsset>,
    #[serde(default)]
    pub extra_surfel_bindings: Vec<SurfelRigBinding>,
    #[serde(default)]
    pub splines: Vec<NavSpline>,
    #[serde(default)]
    pub actors: Vec<SceneActorSpec>,
    #[serde(default)]
    pub director_cues: Vec<DirectorCueSpec>,
    #[serde(default)]
    pub camera_presets: Vec<CameraPreset>,
    #[serde(default)]
    pub scroll_tour: Vec<CameraKeyframe>,
    #[serde(default)]
    pub spatial_placements: Vec<ActorPlacementSpec>,
    #[serde(default)]
    pub auto_frame_cameras: Vec<AutoFrameCameraRule>,
}

pub(crate) fn upsert_by_id<T, F>(list: &mut Vec<T>, item: T, id_fn: F) -> usize
where
    F: Fn(&T) -> &str,
{
    let target_id = id_fn(&item);
    if let Some(index) = list.iter().position(|x| id_fn(x) == target_id) {
        list[index] = item;
        index
    } else {
        list.push(item);
        list.len() - 1
    }
}

/// Unlike the checked import path, overlays can replace an existing named surface.
/// Capture the actual slot for each local index before inserting the corresponding rigs.
fn overlay_surfaces(
    surfels: &mut Vec<SurfelAsset>,
    rigs: &mut Vec<RigTemplate>,
    incoming: &[SurfelAsset],
    templates: &[RigTemplate],
) {
    let slots: Vec<_> = incoming
        .iter()
        .map(|s| upsert_by_id(surfels, s.clone(), |a| a.id.as_str()))
        .collect();
    for mut rig in templates.iter().cloned() {
        if let Some(ext) = &mut rig.extensions {
            for driver in &mut ext.drivers {
                if let voxlet_format::RigDriverTarget::MorphWeight { surfel_index, .. } =
                    &mut driver.target
                {
                    if let Some(slot) = slots.get(usize::from(*surfel_index)) {
                        *surfel_index = u16::try_from(*slot).unwrap_or(u16::MAX);
                    }
                }
            }
        }
        upsert_by_id(rigs, rig, |r| r.id.as_str());
    }
}

/// Loads a `scene.json` file, resolves all referenced Asset Packs relative to its parent directory,
/// and compiles the complete `VoxletWorldBundle`.
pub fn compile_scene_file(
    scene_path: &Path,
    limits: &VoxletLimits,
) -> Result<VoxletWorldBundle, CompileError> {
    let bytes = fs::read(scene_path).map_err(|e| CompileError::Io {
        path: scene_path.display().to_string(),
        message: e.to_string(),
    })?;
    let recipe: SceneRecipeSpec =
        serde_json::from_slice(&bytes).map_err(|e| CompileError::Json {
            path: scene_path.display().to_string(),
            message: e.to_string(),
        })?;
    let base_dir = scene_path.parent().unwrap_or_else(|| Path::new("."));

    let mut loaded_packs = Vec::with_capacity(recipe.packs.len());
    for pack_rel in &recipe.packs {
        let pack_path = base_dir.join(pack_rel);
        loaded_packs.push(load_asset_pack(&pack_path, limits)?);
    }

    try_compile_recipe_with_packs(&recipe, loaded_packs, limits)
}

/// Checked path for external files. Keep the first pack's scene palette and
/// rebase every additional pack before resolving placement and camera rules.
pub fn try_compile_recipe_with_packs(
    recipe: &SceneRecipeSpec,
    packs: Vec<VoxletAssetPack>,
    limits: &VoxletLimits,
) -> Result<VoxletWorldBundle, CompileError> {
    let mut iter = packs.into_iter();
    let first = iter.next();
    let mut world = assemble(recipe, first.as_slice());
    for pack in iter {
        world = Assets::from(pack)
            .merge(world, "", limits)
            .map_err(CompileError::Merge)?
            .0;
    }
    world.validate_limits(limits)?;
    Ok(resolve(recipe, world))
}

pub fn compile_recipe(recipe: &SceneRecipeSpec) -> VoxletWorldBundle {
    compile_recipe_with_packs(recipe, &[])
}

/// Infallible overlay for pre-resolved in-memory data. File importers must
/// use `try_compile_recipe_with_packs` to surface naming and palette conflicts.
pub fn compile_recipe_with_packs(
    recipe: &SceneRecipeSpec,
    packs: &[VoxletAssetPack],
) -> VoxletWorldBundle {
    resolve(recipe, assemble(recipe, packs))
}

fn assemble(recipe: &SceneRecipeSpec, packs: &[VoxletAssetPack]) -> VoxletWorldBundle {
    let mut palette = MaterialPalette {
        name: "default".into(),
        slots: vec![MaterialSlot::default(); 256],
    };
    let mut bricks: Vec<VoxelBrickAsset> = Vec::new();
    let mut cards: Vec<PixelCardAsset> = Vec::new();
    let mut rigs: Vec<RigTemplate> = Vec::new();
    let mut surfels: Vec<SurfelAsset> = Vec::new();
    let mut surfel_bindings: Vec<SurfelRigBinding> = Vec::new();

    for pack in packs {
        if let Some(pack_pal) = &pack.palette {
            if !pack_pal.name.is_empty() {
                palette.name = pack_pal.name.clone();
            }
            for (idx, slot) in pack_pal.slots.iter().enumerate().skip(1) {
                if slot.albedo_rgba[3] > 0 {
                    palette.set_slot(idx as u8, *slot);
                }
            }
        }
        for b in &pack.bricks {
            upsert_by_id(&mut bricks, b.clone(), |x| x.id.as_str());
        }
        for c in &pack.cards {
            upsert_by_id(&mut cards, c.clone(), |x| x.id.as_str());
        }
        overlay_surfaces(&mut surfels, &mut rigs, &pack.surfels, &pack.rigs);
        for sb in &pack.surfel_bindings {
            if let Some(existing) = surfel_bindings
                .iter_mut()
                .find(|x| x.rig_id == sb.rig_id && x.surfel_id == sb.surfel_id)
            {
                *existing = sb.clone();
            } else {
                surfel_bindings.push(sb.clone());
            }
        }
    }

    if let Some(scene_pal) = &recipe.palette {
        scene_pal.apply_into(&mut palette);
    }

    for b in &recipe.extra_bricks {
        upsert_by_id(&mut bricks, b.clone(), |x| x.id.as_str());
    }
    for c in &recipe.extra_cards {
        upsert_by_id(&mut cards, c.clone(), |x| x.id.as_str());
    }
    overlay_surfaces(
        &mut surfels,
        &mut rigs,
        &recipe.extra_surfels,
        &recipe.extra_rigs,
    );
    for sb in &recipe.extra_surfel_bindings {
        if let Some(existing) = surfel_bindings
            .iter_mut()
            .find(|x| x.rig_id == sb.rig_id && x.surfel_id == sb.surfel_id)
        {
            *existing = sb.clone();
        } else {
            surfel_bindings.push(sb.clone());
        }
    }

    let mut canvas = WorldVoxelCanvas::new();
    for op in &recipe.world_ops {
        match op {
            CsgRecipeOp::FillBox { min, max, material } => {
                canvas.fill_box(*min, *max, *material);
            }
            CsgRecipeOp::DitheredBox {
                min,
                max,
                material_primary,
                material_alt,
                period,
            } => {
                canvas.fill_dithered_box(*min, *max, *material_primary, *material_alt, *period);
            }
            CsgRecipeOp::SubtractBox { min, max } => {
                canvas.subtract_box(*min, *max);
            }
            CsgRecipeOp::RiverEmbankmentTerrain(spec) => {
                canvas.stamp_river_embankment_terrain(spec);
            }
            CsgRecipeOp::CurvedPitchedRoof {
                center_x,
                center_y,
                half_w,
                half_d,
                eave_z,
                ridge_rise,
                ridge_along_x,
                mat_tile_dark,
                mat_tile_light,
                mat_ridge,
                mat_rafter,
            } => {
                canvas.stamp_curved_pitched_roof(
                    *center_x,
                    *center_y,
                    *half_w,
                    *half_d,
                    *eave_z,
                    *ridge_rise,
                    *ridge_along_x,
                    *mat_tile_dark,
                    *mat_tile_light,
                    *mat_ridge,
                    *mat_rafter,
                );
            }
            CsgRecipeOp::TimberPavilion {
                center_x,
                center_y,
                width,
                depth,
                base_z,
                stories,
                ridge_along_x,
                mat_plinth,
                mat_pillar,
                mat_wall,
                mat_lattice,
                mat_lantern,
                mat_tile_dark,
                mat_tile_light,
            } => {
                canvas.stamp_timber_pavilion(
                    *center_x,
                    *center_y,
                    *width,
                    *depth,
                    *base_z,
                    *stories,
                    *ridge_along_x,
                    *mat_plinth,
                    *mat_pillar,
                    *mat_wall,
                    *mat_lattice,
                    *mat_lantern,
                    *mat_tile_dark,
                    *mat_tile_light,
                );
            }
            CsgRecipeOp::WovenArchBridge {
                center_x,
                center_y,
                arch_half_span,
                deck_half_width,
                abutment_z,
                crown_rise_z,
                arch_along_x,
                mat_abutment,
                mat_arch_dark,
                mat_arch_light,
                mat_deck,
                mat_railing,
            } => {
                canvas.stamp_woven_arch_bridge(
                    *center_x,
                    *center_y,
                    *arch_half_span,
                    *deck_half_width,
                    *abutment_z,
                    *crown_rise_z,
                    *arch_along_x,
                    *mat_abutment,
                    *mat_arch_dark,
                    *mat_arch_light,
                    *mat_deck,
                    *mat_railing,
                );
            }
            CsgRecipeOp::CanopyStall {
                center_x,
                center_y,
                base_z,
                mat_table,
                mat_pole,
                mat_canopy_primary,
                mat_canopy_alt,
                mat_goods_a,
                mat_goods_b,
            } => {
                canvas.stamp_canopy_stall(
                    *center_x,
                    *center_y,
                    *base_z,
                    *mat_table,
                    *mat_pole,
                    *mat_canopy_primary,
                    *mat_canopy_alt,
                    *mat_goods_a,
                    *mat_goods_b,
                );
            }
            CsgRecipeOp::FoliageTree {
                trunk_x,
                trunk_y,
                base_z,
                trunk_height,
                lean_dir,
                crown_radius,
                mat_bark,
                mat_leaf_primary,
                mat_leaf_alt,
            } => {
                canvas.stamp_foliage_tree(
                    *trunk_x,
                    *trunk_y,
                    *base_z,
                    *trunk_height,
                    *lean_dir,
                    *crown_radius,
                    *mat_bark,
                    *mat_leaf_primary,
                    *mat_leaf_alt,
                );
            }
        }
    }

    let presets = if recipe.camera_presets.is_empty() {
        vec![CameraPreset::default()]
    } else {
        recipe.camera_presets.clone()
    };

    VoxletWorldBundle {
        meta: recipe.meta.clone(),
        palette,
        environment: recipe.environment.clone(),
        chunks: canvas.compile_chunks(),
        bricks,
        cards,
        placed_cards: recipe.placed_cards.clone(),
        rigs,
        splines: recipe.splines.clone(),
        actors: recipe.actors.clone(),
        director_cues: recipe.director_cues.clone(),
        camera_presets: presets,
        scroll_tour: recipe.scroll_tour.clone(),
        surfels,
        surfel_bindings,
    }
}

fn resolve(recipe: &SceneRecipeSpec, mut bundle: VoxletWorldBundle) -> VoxletWorldBundle {
    resolve_recipe_spatial_rules(
        &mut bundle,
        &recipe.spatial_placements,
        &recipe.auto_frame_cameras,
    );

    bundle
}
