//! Declarative JSON Scene Recipe Compiler (`*.recipe.json` -> `VoxletWorldBundle`).
//!
//! Enables AI agents to author or extend long-scroll worlds declaratively using high-level
//! Song Dynasty architectural primitives (`rainbow_bridge`, `song_tavern`, `pitched_roof`,
//! `dithered_box`, `subtract_box`), splines, actors, and Director choreography without recompiling Rust.

use serde::{Deserialize, Serialize};
use voxlet_format::{
    BundleMetadata, CameraKeyframe, CameraPreset, DirectorCueSpec, EnvironmentSpec,
    MaterialPalette, NavSpline, PixelCardAsset, PlacedPixelCard, RigTemplate, SceneActorSpec,
    VoxelBrickAsset, VoxletWorldBundle,
};

use crate::csg::WorldVoxelCanvas;
use crate::qingming::{build_qingming_palette, build_standard_song_bricks_and_rigs};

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
    SongTavern {
        center_x: i32,
        center_y: i32,
        width: i32,
        depth: i32,
        base_z: i32,
        stories: i32,
        ridge_along_x: bool,
    },
    RainbowArchBridge {
        center_x: i32,
        center_y: i32,
        arch_half_span: i32,
        deck_half_width: i32,
        abutment_z: i32,
        crown_rise_z: i32,
        arch_along_x: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneRecipeSpec {
    pub meta: BundleMetadata,
    #[serde(default = "default_true")]
    pub include_song_standard_kit: bool,
    #[serde(default)]
    pub palette: Option<MaterialPalette>,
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
    pub splines: Vec<NavSpline>,
    #[serde(default)]
    pub actors: Vec<SceneActorSpec>,
    #[serde(default)]
    pub director_cues: Vec<DirectorCueSpec>,
    #[serde(default)]
    pub camera_presets: Vec<CameraPreset>,
    #[serde(default)]
    pub scroll_tour: Vec<CameraKeyframe>,
}

fn default_true() -> bool {
    true
}

pub fn compile_recipe(recipe: &SceneRecipeSpec) -> VoxletWorldBundle {
    let palette = recipe.palette.clone().unwrap_or_else(build_qingming_palette);
    let mut canvas = WorldVoxelCanvas::new();

    // Standard Song Dynasty material slot indices from `build_qingming_palette`
    const MAT_STONE: u8 = 5;
    const MAT_TIMBER_DARK: u8 = 8;
    const MAT_TIMBER_WARM: u8 = 9;
    const MAT_DECK_PLANK: u8 = 10;
    const MAT_PLASTER: u8 = 11;
    const MAT_TILE_DARK: u8 = 12;
    const MAT_TILE_LIGHT: u8 = 13;
    const MAT_LANTERN: u8 = 18;

    for op in &recipe.world_ops {
        match *op {
            CsgRecipeOp::FillBox { min, max, material } => {
                canvas.fill_box(min, max, material);
            }
            CsgRecipeOp::DitheredBox {
                min,
                max,
                material_primary,
                material_alt,
                period,
            } => {
                canvas.fill_dithered_box(min, max, material_primary, material_alt, period);
            }
            CsgRecipeOp::SubtractBox { min, max } => {
                canvas.subtract_box(min, max);
            }
            CsgRecipeOp::SongTavern {
                center_x,
                center_y,
                width,
                depth,
                base_z,
                stories,
                ridge_along_x,
            } => {
                canvas.stamp_song_tavern_building(
                    center_x,
                    center_y,
                    width,
                    depth,
                    base_z,
                    stories,
                    ridge_along_x,
                    MAT_STONE,
                    MAT_TIMBER_DARK,
                    MAT_PLASTER,
                    MAT_TIMBER_WARM,
                    MAT_LANTERN,
                    MAT_TILE_DARK,
                    MAT_TILE_LIGHT,
                );
            }
            CsgRecipeOp::RainbowArchBridge {
                center_x,
                center_y,
                arch_half_span,
                deck_half_width,
                abutment_z,
                crown_rise_z,
                arch_along_x,
            } => {
                canvas.stamp_rainbow_arch_bridge(
                    center_x,
                    center_y,
                    arch_half_span,
                    deck_half_width,
                    abutment_z,
                    crown_rise_z,
                    arch_along_x,
                    MAT_STONE,
                    MAT_TIMBER_DARK,
                    MAT_TIMBER_WARM,
                    MAT_DECK_PLANK,
                    MAT_TIMBER_WARM,
                );
            }
        }
    }

    let mut bricks = Vec::new();
    let mut cards = Vec::new();
    let mut rigs = Vec::new();

    if recipe.include_song_standard_kit {
        let (std_bricks, std_cards, std_rigs) = build_standard_song_bricks_and_rigs();
        bricks.extend(std_bricks);
        cards.extend(std_cards);
        rigs.extend(std_rigs);
    }

    bricks.extend(recipe.extra_bricks.clone());
    cards.extend(recipe.extra_cards.clone());
    rigs.extend(recipe.extra_rigs.clone());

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
    }
}
