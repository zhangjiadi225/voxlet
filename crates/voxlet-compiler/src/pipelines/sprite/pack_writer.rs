use std::fs;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use voxlet_format::{
    ActorBehavior, AssetPackMeta, BoneKeyframe, BoneTrack, BoneVisual, BundleMetadata,
    CameraKeyframe, CameraPreset, CardFacing, EasingKind, EnvironmentSpec, LoopMode, MotionClip3D,
    RigBoneSpec, RigTemplate, SceneActorSpec, SurfaceMode,
};

use super::types::{ActionClipRange, DissectSpriteReport};
use crate::pack::{
    AssetPackManifest, CardManifestEntry, CompileError, PaletteManifestSpec, PaletteSlotEntry,
};
use crate::recipe::{CsgRecipeOp, SceneRecipeSpec};

pub(crate) fn default_stage_palette(name: &str) -> PaletteManifestSpec {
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
                kind: voxlet_format::MaterialKind::SilkGround,
            },
            PaletteSlotEntry {
                index: 2,
                name: "stage_accent".into(),
                albedo_rgba: [77, 107, 254, 255],
                night_rgba: Some([92, 134, 255, 255]),
                emissive: 90,
                roughness: 160,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::Solid,
            },
            PaletteSlotEntry {
                index: 3,
                name: "stage_tile".into(),
                albedo_rgba: [52, 64, 92, 255],
                night_rgba: Some([30, 38, 58, 255]),
                emissive: 0,
                roughness: 195,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
        ],
    }
}

pub(crate) fn load_rgba_file(path: &Path) -> Result<RgbaImage, CompileError> {
    let bytes = fs::read(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    image::load_from_memory(&bytes)
        .map_err(|e| CompileError::Import {
            path: path.display().to_string(),
            source: crate::importers::ImportError::Image(e.to_string()),
        })
        .map(|im| im.to_rgba8())
}

pub(crate) struct PackWriteParams<'a> {
    pub(crate) id: &'a str,
    pub(crate) norm_frames: &'a [RgbaImage],
    pub(crate) frame_size: [u32; 2],
    pub(crate) clip_ranges: &'a [ActionClipRange],
    pub(crate) world_height_voxels: f32,
    pub(crate) detected_bg_rgb: Option<[u8; 3]>,
}

pub(crate) fn write_dissected_pack_and_scene(
    params: &PackWriteParams<'_>,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
) -> Result<DissectSpriteReport, CompileError> {
    let PackWriteParams {
        id,
        norm_frames,
        frame_size,
        clip_ranges,
        world_height_voxels,
        detected_bg_rgb,
    } = params;
    let id = *id;
    let norm_frames = *norm_frames;
    let frame_size = *frame_size;
    let clip_ranges = *clip_ranges;
    let world_height_voxels = *world_height_voxels;
    let detected_bg_rgb = *detected_bg_rgb;
    let cards_dir = out_pack_dir.join("cards");
    let rigs_dir = out_pack_dir.join("rigs");
    fs::create_dir_all(&cards_dir).map_err(|e| CompileError::Io {
        path: cards_dir.display().to_string(),
        message: e.to_string(),
    })?;
    fs::create_dir_all(&rigs_dir).map_err(|e| CompileError::Io {
        path: rigs_dir.display().to_string(),
        message: e.to_string(),
    })?;

    let use_3_digits = norm_frames.len() >= 100;
    let mut frame_rels = Vec::with_capacity(norm_frames.len());
    for (i, fr) in norm_frames.iter().enumerate() {
        let fname = if use_3_digits {
            format!("{id}_f{i:03}.png")
        } else {
            format!("{id}_f{i:02}.png")
        };
        let fpath = cards_dir.join(&fname);
        fr.save(&fpath).map_err(|e| CompileError::Io {
            path: fpath.display().to_string(),
            message: e.to_string(),
        })?;
        frame_rels.push(format!("cards/{fname}"));
    }

    let aspect = frame_size[0] as f32 / frame_size[1].max(1) as f32;
    let card_h = world_height_voxels.max(12.0);
    let card_w = card_h * aspect;
    let card_id = format!("{id}_card");
    let rig_id = format!("{id}_rig");

    let mut rig_clips = Vec::with_capacity(clip_ranges.len());
    let mut clip_ids = Vec::with_capacity(clip_ranges.len());
    for cspec in clip_ranges {
        let s = cspec.start_frame.min(norm_frames.len().saturating_sub(1));
        let e = cspec.end_frame_incl.min(norm_frames.len().saturating_sub(1));
        let count = (e - s + 1).max(1);
        let eff_fps = if cspec.fps.is_finite() && cspec.fps > 0.0 {
            cspec.fps
        } else {
            6.0
        };
        let dur_ms = ((count as f32 * 1000.0) / eff_fps).round() as u32;

        let mut kfs = Vec::with_capacity(count + 1);
        for step in 0..count {
            let fi = (s + step) as u16;
            let t = step as f32 / count as f32;
            kfs.push(BoneKeyframe {
                t,
                frame_index: fi,
                easing: EasingKind::StepHold,
                ..BoneKeyframe::default()
            });
        }
        kfs.push(BoneKeyframe {
            t: 1.0,
            frame_index: s as u16,
            easing: EasingKind::StepHold,
            ..BoneKeyframe::default()
        });

        clip_ids.push(cspec.id.clone());
        rig_clips.push(MotionClip3D {
            id: cspec.id.clone(),
            duration_ms: dur_ms.max(120),
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "sprite_body".into(),
                keyframes: kfs,
            }],
        });
    }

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
                card_id: card_id.clone(),
                size_voxels: [card_w, card_h],
            },
        }],
        clips: rig_clips,
    };

    let rig_rel = format!("rigs/{rig_id}.rig.json");
    let rig_path = out_pack_dir.join(&rig_rel);
    fs::write(
        &rig_path,
        serde_json::to_string_pretty(&rig).map_err(|e| CompileError::Json {
            path: rig_path.display().to_string(),
            message: e.to_string(),
        })?,
    )
    .map_err(|e| CompileError::Io {
        path: rig_path.display().to_string(),
        message: e.to_string(),
    })?;

    let manifest = AssetPackManifest {
        meta: AssetPackMeta {
            id: id.to_string(),
            name: format!("{id} True-Color Sprite Pack"),
            version: "1.0.0".into(),
            author: "voxlet dissect-sprite".into(),
            license: "MIT".into(),
            description: format!(
                "Dissected lossless RGBA8 {}x{} spritesheet ({} frames, {} clips).",
                frame_size[0],
                frame_size[1],
                norm_frames.len(),
                clip_ids.len()
            ),
            tags: vec!["2d-sprite".into(), "true-color".into(), "dissected".into()],
        },
        palette: Some(default_stage_palette(&format!("{id}-stage"))),
        bricks: Vec::new(),
        cards: vec![CardManifestEntry {
            id: card_id,
            file: frame_rels[0].clone(),
            frames: frame_rels,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            true_color: true,
        }],
        rigs: vec![rig_rel],
    };

    let pack_path = out_pack_dir.join("pack.json");
    fs::write(
        &pack_path,
        serde_json::to_string_pretty(&manifest).map_err(|e| CompileError::Json {
            path: pack_path.display().to_string(),
            message: e.to_string(),
        })?,
    )
    .map_err(|e| CompileError::Io {
        path: pack_path.display().to_string(),
        message: e.to_string(),
    })?;

    if let Some(scene_dir) = out_scene_dir {
        fs::create_dir_all(scene_dir).map_err(|e| CompileError::Io {
            path: scene_dir.display().to_string(),
            message: e.to_string(),
        })?;
        // Compute a clean relative path from `scene_dir` to `pack.json`.
        let rel_pack = match (fs::canonicalize(scene_dir), fs::canonicalize(&pack_path)) {
            (Ok(sc), Ok(pk)) => relative_path_between(&sc, &pk)
                .unwrap_or_else(|| pk.display().to_string()),
            _ => format!(
                "../../packs/{}/pack.json",
                out_pack_dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(id)
            ),
        };
        let default_clip = clip_ids
            .first()
            .cloned()
            .unwrap_or_else(|| "idle".to_string());
        let target_z = 2.5 + card_h * 0.48;
        let ortho_h = card_h * 1.28;
        let half_pad = (card_w * 0.58).round() as i32;

        let scene = SceneRecipeSpec {
            meta: BundleMetadata {
                id: format!("{id}-stage"),
                title: format!("{id} — True-Color Animated Sprite Stage"),
                author: "voxlet dissect-sprite".into(),
                description: "Lossless RGBA8 sprite stage generated by `voxlet dissect-sprite`."
                    .into(),
            },
            packs: vec![rel_pack],
            palette: None,
            environment: EnvironmentSpec {
                world_min: [-48.0, -48.0, 0.0],
                world_max: [48.0, 48.0, card_h + 24.0],
                base_ground_z: 2.0,
                lights: vec![voxlet_format::PointLightSpec {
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
            extra_bricks: vec![],
            extra_cards: vec![],
            placed_cards: vec![],
            extra_rigs: vec![],
            splines: vec![],
            actors: vec![SceneActorSpec {
                id: "hero_sprite".into(),
                role_tag: "sprite_avatar".into(),
                rig_id,
                initial_position: [0.0, 0.0, 2.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Ground,
                outline_group: 100,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: ActorBehavior::Stationary {
                    clip_id: default_clip,
                    phase_offset_ms: 0,
                },
            }],
            director_cues: vec![],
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

        let scene_path = scene_dir.join("scene.json");
        fs::write(
            &scene_path,
            serde_json::to_string_pretty(&scene).map_err(|e| CompileError::Json {
                path: scene_path.display().to_string(),
                message: e.to_string(),
            })?,
        )
        .map_err(|e| CompileError::Io {
            path: scene_path.display().to_string(),
            message: e.to_string(),
        })?;
    }

    Ok(DissectSpriteReport {
        frame_count: norm_frames.len(),
        frame_size,
        detected_bg_rgb,
        clip_ids,
    })
}

pub(crate) fn relative_path_between(from_dir: &Path, to_file: &Path) -> Option<String> {
    let from_parts: Vec<_> = from_dir.components().collect();
    let to_parts: Vec<_> = to_file.components().collect();
    let common = from_parts
        .iter()
        .zip(to_parts.iter())
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..from_parts.len() {
        out.push("..");
    }
    for comp in &to_parts[common..] {
        out.push(comp.as_os_str());
    }
    Some(out.to_string_lossy().replace('\\', "/"))
}

