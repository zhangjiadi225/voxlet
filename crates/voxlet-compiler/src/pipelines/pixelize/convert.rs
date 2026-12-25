//! Pure in-memory (WASM-safe, zero `std::fs`) converters from image/GLB bytes to `.vxc` bundles.

use image::RgbaImage;
use serde::{Deserialize, Serialize};
use voxlet_format::{
    ActorBehavior, BoneKeyframe, BoneTrack, BoneVisual, BundleMetadata, CameraKeyframe,
    CameraPreset, CardFacing, EasingKind, EnvironmentSpec, LoopMode, MaterialKind, MotionClip3D,
    PixelCardAsset, PointLightSpec, RigBoneSpec, RigTemplate, SceneActorSpec, SurfaceMode,
    VoxelBrickAsset,
};

use super::contrast::{pixelize_rgba_image, PixelizeConfig};
use crate::importers::ImportError;
use crate::pack::{CompileError, PaletteManifestSpec, PaletteSlotEntry};
use crate::pipelines::mesh::{
    bake_animated_glb_parts, bake_mesh_to_sparse_brick, build_showroom_from_parts,
    build_showroom_stage_bundle, load_animated_glb_bytes, BakeMeshReport,
};
use crate::pipelines::sprite::{remove_background_floodfill, tight_alpha_bbox};
use crate::recipe::{compile_recipe, CsgRecipeOp, SceneRecipeSpec};

/// Options for converting raw PNG/WebP/JPEG bytes into a single-frame `.vxc` sprite bundle.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageConvertOptions {
    pub id: String,
    pub world_height_voxels: f32,
    pub pixelize: PixelizeConfig,
}

impl Default for ImageConvertOptions {
    fn default() -> Self {
        Self {
            id: "imported_sprite".into(),
            world_height_voxels: 24.0,
            pixelize: PixelizeConfig::default(),
        }
    }
}

/// Metrics returned by [`convert_image_bytes_to_vxc`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageConvertReport {
    pub width: u32,
    pub height: u32,
    pub opaque_pixels: usize,
    pub vxc_bytes: usize,
}

/// Metrics returned by [`convert_glb_bytes_to_vxc`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshConvertReport {
    pub dims: [u16; 3],
    pub active_voxels: usize,
    pub occupancy_pct: f32,
    pub vxc_bytes: usize,
}

fn sprite_stage_palette(name: &str) -> PaletteManifestSpec {
    PaletteManifestSpec {
        name: name.to_string(),
        slots: vec![
            PaletteSlotEntry {
                index: 1,
                name: "stage_dark".into(),
                albedo_rgba: [38, 46, 68, 255],
                night_rgba: Some([22, 28, 44, 255]),
                emissive: 0,
                roughness: 205,
                wind_weight: 0,
                kind: MaterialKind::SilkGround,
            },
            PaletteSlotEntry {
                index: 2,
                name: "stage_accent".into(),
                albedo_rgba: [77, 107, 254, 255],
                night_rgba: Some([92, 134, 255, 255]),
                emissive: 90,
                roughness: 160,
                wind_weight: 0,
                kind: MaterialKind::Solid,
            },
            PaletteSlotEntry {
                index: 3,
                name: "stage_tile".into(),
                albedo_rgba: [52, 64, 92, 255],
                night_rgba: Some([30, 38, 58, 255]),
                emissive: 0,
                roughness: 195,
                wind_weight: 0,
                kind: MaterialKind::SilkGround,
            },
        ],
    }
}

/// Converts raw PNG/WebP/JPEG bytes in memory into a self-contained `.vxc` bundle featuring a
/// lossless RGBA8 `PixelCardAsset` with a gentle breathing idle clip on a minimal showcase stage.
pub fn convert_image_bytes_to_vxc(
    image_bytes: &[u8],
    opts: &ImageConvertOptions,
) -> Result<(Vec<u8>, ImageConvertReport), CompileError> {
    let mut img = image::load_from_memory(image_bytes)
        .map_err(|e| CompileError::Import {
            path: opts.id.clone(),
            source: ImportError::Image(e.to_string()),
        })?
        .to_rgba8();

    if opts.pixelize.bg_tolerance > 0.0 {
        let _ = remove_background_floodfill(&mut img, opts.pixelize.bg_tolerance);
    }

    let Some((x0, y0, x1, y1)) = tight_alpha_bbox(&img) else {
        return Err(CompileError::Import {
            path: opts.id.clone(),
            source: ImportError::Image(
                "image contains no opaque pixels after background removal".into(),
            ),
        });
    };

    let cw = x1 - x0 + 1;
    let ch = y1 - y0 + 1;
    let pad = (ch / 25).max(2);
    let mut cropped = RgbaImage::new(cw + pad * 2, ch + pad * 2);
    let sub = image::imageops::crop_imm(&img, x0, y0, cw, ch).to_image();
    image::imageops::overlay(&mut cropped, &sub, pad as i64, pad as i64);

    let pixelized = pixelize_rgba_image(&cropped, &opts.pixelize);
    let (width, height) = pixelized.dimensions();
    if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err(CompileError::Import {
            path: opts.id.clone(),
            source: ImportError::Image(format!(
                "pixelized image dimensions {width}x{height} out of u16 bounds"
            )),
        });
    }

    let opaque_pixels = pixelized.pixels().filter(|p| p[3] >= 128).count();
    let card_id = format!("{}_card", opts.id);
    let rig_id = format!("{}_rig", opts.id);
    let card = PixelCardAsset {
        id: card_id.clone(),
        width: width as u16,
        height: height as u16,
        pivot_uv: [0.5, 0.0],
        facing: CardFacing::CameraBillboardYaw,
        frames: Vec::new(),
        rgba_frames: vec![pixelized.into_raw()],
    };

    let aspect = width as f32 / height.max(1) as f32;
    let card_h = opts.world_height_voxels.max(12.0);
    let card_w = card_h * aspect;
    let bob = (card_h * 0.018).clamp(0.25, 0.65);

    let hop = (card_h * 0.06).clamp(0.8, 2.2);
    let wiggle_pos = glam::Quat::from_rotation_x(0.08).to_array();
    let wiggle_neg = glam::Quat::from_rotation_x(-0.08).to_array();
    let tilt_pos = glam::Quat::from_rotation_x(0.065).to_array();
    let tilt_neg = glam::Quat::from_rotation_x(-0.065).to_array();
    let q_ident = [0.0, 0.0, 0.0, 1.0];

    let idle_clip = MotionClip3D {
        id: "idle".into(),
        duration_ms: 2600,
        mode: LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![BoneTrack {
            bone_id: "sprite_body".into(),
            keyframes: vec![
                BoneKeyframe {
                    t: 0.0,
                    translation: [0.0, 0.0, 0.0],
                    scale: [1.0, 1.0, 1.0],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 0.5,
                    translation: [0.0, 0.0, bob],
                    scale: [0.988, 1.0, 1.018],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 1.0,
                    translation: [0.0, 0.0, 0.0],
                    scale: [1.0, 1.0, 1.0],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
            ],
        }],
    };

    let happy_clip = MotionClip3D {
        id: "happy".into(),
        duration_ms: 1100,
        mode: LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![BoneTrack {
            bone_id: "sprite_body".into(),
            keyframes: vec![
                BoneKeyframe {
                    t: 0.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: q_ident,
                    scale: [1.05, 1.0, 0.94],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 0.25,
                    translation: [0.0, 0.0, hop],
                    rotation_quat: wiggle_pos,
                    scale: [0.95, 1.0, 1.06],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 0.5,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: q_ident,
                    scale: [1.04, 1.0, 0.95],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 0.75,
                    translation: [0.0, 0.0, hop * 0.85],
                    rotation_quat: wiggle_neg,
                    scale: [0.96, 1.0, 1.05],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 1.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: q_ident,
                    scale: [1.05, 1.0, 0.94],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
            ],
        }],
    };

    let thinking_clip = MotionClip3D {
        id: "thinking".into(),
        duration_ms: 3000,
        mode: LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![BoneTrack {
            bone_id: "sprite_body".into(),
            keyframes: vec![
                BoneKeyframe {
                    t: 0.0,
                    translation: [0.0, 0.0, bob * 0.5],
                    rotation_quat: tilt_neg,
                    scale: [1.0, 1.0, 1.0],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 0.5,
                    translation: [0.0, 0.0, bob * 1.4],
                    rotation_quat: tilt_pos,
                    scale: [0.992, 1.0, 1.012],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
                BoneKeyframe {
                    t: 1.0,
                    translation: [0.0, 0.0, bob * 0.5],
                    rotation_quat: tilt_neg,
                    scale: [1.0, 1.0, 1.0],
                    easing: EasingKind::EaseInOutSine,
                    ..BoneKeyframe::default()
                },
            ],
        }],
    };

    let rig = RigTemplate {
        id: rig_id.clone(),
        walk_reference_speed: 10.0,
        bones: vec![RigBoneSpec {
            id: "sprite_body".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::PixelCard {
                card_id,
                size_voxels: [card_w, card_h],
            },
        }],
        clips: vec![idle_clip, happy_clip, thinking_clip],
    };

    let target_z = 2.5 + card_h * 0.48;
    let ortho_h = card_h * 1.28;
    let half_pad = ((card_w * 0.58).round() as i32).max(4);
    let recipe = SceneRecipeSpec {
        meta: BundleMetadata {
            id: format!("{}-stage", opts.id),
            title: format!("{} — Imported Pixel Sprite", opts.id),
            author: "voxlet pixelize".into(),
            description: "Lossless RGBA8 sprite converted in-memory from source artwork.".into(),
        },
        packs: Vec::new(),
        palette: Some(sprite_stage_palette(&format!("{}-stage", opts.id))),
        environment: EnvironmentSpec {
            world_min: [-48.0, -48.0, 0.0],
            world_max: [48.0, 48.0, card_h + 24.0],
            base_ground_z: 2.0,
            lights: vec![PointLightSpec {
                position: [6.0, -18.0, card_h * 0.7],
                color_rgb: [0.55, 0.78, 1.0],
                radius: card_h * 1.8,
                intensity: 1.15,
                flicker_phase: 0.0,
            }],
            silk_bg_day_rgba: [232, 240, 250, 255],
            silk_bg_night_rgba: [14, 20, 36, 255],
            ..EnvironmentSpec::default()
        },
        world_ops: vec![
            CsgRecipeOp::DitheredBox {
                min: [-half_pad, -half_pad / 2 - 4, 0],
                max: [half_pad, half_pad / 2 + 4, 1],
                material_primary: 1,
                material_alt: 3,
                period: 3,
            },
            CsgRecipeOp::FillBox {
                min: [-half_pad, -half_pad / 2 - 4, 1],
                max: [half_pad, -half_pad / 2 - 4, 1],
                material: 2,
            },
        ],
        extra_bricks: Vec::new(),
        extra_cards: vec![card],
        placed_cards: Vec::new(),
        extra_rigs: vec![rig],
        splines: Vec::new(),
        actors: vec![SceneActorSpec {
            id: "hero_sprite".into(),
            role_tag: "sprite_avatar".into(),
            rig_id,
            initial_position: [0.0, 0.0, 2.0],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Ground,
            outline_group: 100,
            palette_remap: Vec::new(),
            visual_overrides: Vec::new(),
            behavior: ActorBehavior::Stationary {
                clip_id: "idle".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: Vec::new(),
        camera_presets: vec![CameraPreset {
            id: "sprite_overview".into(),
            name: "Front Sprite View".into(),
            target: [0.0, 0.0, target_z],
            yaw_rad: 0.0,
            pitch_rad: 0.14,
            ortho_height_voxels: ortho_h,
        }],
        scroll_tour: vec![
            CameraKeyframe {
                time_ms: 0,
                target: [0.0, 0.0, target_z],
                yaw_rad: -0.06,
                pitch_rad: 0.14,
                ortho_height_voxels: ortho_h,
                easing: EasingKind::EaseInOutSine,
            },
            CameraKeyframe {
                time_ms: 1500,
                target: [0.0, 0.0, target_z],
                yaw_rad: 0.06,
                pitch_rad: 0.14,
                ortho_height_voxels: ortho_h,
                easing: EasingKind::EaseInOutSine,
            },
            CameraKeyframe {
                time_ms: 3000,
                target: [0.0, 0.0, target_z],
                yaw_rad: -0.06,
                pitch_rad: 0.14,
                ortho_height_voxels: ortho_h,
                easing: EasingKind::EaseInOutSine,
            },
        ],
        spatial_placements: Vec::new(),
        auto_frame_cameras: Vec::new(),
    };

    let bundle = compile_recipe(&recipe);
    let encoded = bundle.encode_vxc()?;
    let report = ImageConvertReport {
        width,
        height,
        opaque_pixels,
        vxc_bytes: encoded.len(),
    };
    Ok((encoded, report))
}

/// Converts raw `.glb`/`.vrm` bytes in memory into a sparse micro-voxel showroom `.vxc` bundle.
/// Automatically preserves multi-bone skeletal animations (`Parts` mode) when the `.glb` is rigged and animated.
pub fn convert_glb_bytes_to_vxc(
    glb_bytes: &[u8],
    id: &str,
    resolution: u16,
) -> Result<(Vec<u8>, MeshConvertReport), CompileError> {
    let loaded = load_animated_glb_bytes(glb_bytes, id)?;
    let has_skin = !loaded.joints.is_empty() && !loaded.skinned_tris.is_empty();
    let has_anim = has_skin && !loaded.animations.is_empty();

    let (bundle, report): (voxlet_format::VoxletWorldBundle, BakeMeshReport) = if has_anim {
        let (bricks, rig, rep) = bake_animated_glb_parts(&loaded, id, resolution);
        let (_pack, bundle) = build_showroom_from_parts(bricks, rig, &rep, id);
        (bundle, rep)
    } else {
        let (brick, rep): (VoxelBrickAsset, BakeMeshReport) =
            bake_mesh_to_sparse_brick(&loaded.base_mesh, id, resolution);
        let (_pack, bundle) = build_showroom_stage_bundle(brick, &rep, id);
        (bundle, rep)
    };
    let dims = report.brick_dims;
    let active_voxels = report.active_voxels;
    let occupancy_pct = report.occupancy_ratio * 100.0;
    let encoded = bundle.encode_vxc()?;
    let vxc_bytes = encoded.len();
    Ok((
        encoded,
        MeshConvertReport {
            dims,
            active_voxels,
            occupancy_pct,
            vxc_bytes,
        },
    ))
}
