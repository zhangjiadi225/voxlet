use std::fs;
use std::path::Path;

use voxlet_format::{
    ActorBehavior, AssetPackMeta, BoneKeyframe, BoneTrack, BoneVisual, BundleMetadata,
    CameraPreset, CardFacing, EnvironmentSpec, LoopMode, MotionClip3D, RigBoneSpec, RigTemplate,
    SceneActorSpec, SurfaceMode,
};

use super::chroma::{remove_background_floodfill, tight_alpha_bbox};
use super::pack_writer::{default_stage_palette, load_rgba_file, relative_path_between};
use super::types::LayerSpec;
use crate::pack::{AssetPackManifest, CardManifestEntry, CompileError};
use crate::recipe::SceneRecipeSpec;

/// Dissects multiple 2D cutout layers into a 2.5D depth-ordered true-color Asset Pack & articulated sway scene.
pub fn dissect_layers_to_pack(
    id: &str,
    layers: &[LayerSpec],
    out_pack_dir: &Path,
    out_scene_dir: &Path,
    bg_tolerance: f32,
) -> Result<(), CompileError> {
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
    fs::create_dir_all(out_scene_dir).map_err(|e| CompileError::Io {
        path: out_scene_dir.display().to_string(),
        message: e.to_string(),
    })?;

    let mut card_entries = Vec::with_capacity(layers.len());
    let mut actors = Vec::with_capacity(layers.len());
    let mut rig_rels = Vec::with_capacity(layers.len());

    for (idx, layer) in layers.iter().enumerate() {
        let mut img = load_rgba_file(Path::new(&layer.image_path))?;
        let _ = remove_background_floodfill(&mut img, bg_tolerance);
        let cropped = if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(&img) {
            image::imageops::crop_imm(&img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
        } else {
            img
        };

        let fname = format!("{}.png", layer.name);
        let fpath = cards_dir.join(&fname);
        cropped.save(&fpath).map_err(|e| CompileError::Io {
            path: fpath.display().to_string(),
            message: e.to_string(),
        })?;
        let aspect = cropped.width() as f32 / cropped.height().max(1) as f32;
        let card_h = layer.height_voxels.max(4.0);
        let card_w = card_h * aspect;
        let card_id = format!("{}_{}", id, layer.name);
        let rig_id = format!("{}_{}_rig", id, layer.name);

        card_entries.push(CardManifestEntry {
            id: card_id.clone(),
            file: format!("cards/{fname}"),
            frames: Vec::new(),
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            true_color: true,
        });

        let sway = layer.roll_sway_rad;
        let q_pos = glam::Quat::from_rotation_x(sway).to_array();
        let q_neg = glam::Quat::from_rotation_x(-sway).to_array();
        let rig = RigTemplate {
            id: rig_id.clone(),
            walk_reference_speed: 1.0,
            bones: vec![RigBoneSpec {
                id: "layer_card".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::PixelCard {
                    card_id,
                    size_voxels: [card_w, card_h],
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle_sway".into(),
                duration_ms: 2400,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "layer_card".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            rotation_quat: q_neg,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 0.5,
                            rotation_quat: q_pos,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 1.0,
                            rotation_quat: q_neg,
                            ..BoneKeyframe::default()
                        },
                    ],
                }],
            }],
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
        rig_rels.push(rig_rel);

        actors.push(SceneActorSpec {
            id: format!("layer_{}", layer.name),
            role_tag: "layer_2_5d".into(),
            rig_id,
            initial_position: [0.0, layer.y_depth, layer.z_base],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 100 + idx as u16,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: "idle_sway".into(),
                phase_offset_ms: (idx as u32) * 280,
            },
        });
    }

    let manifest = AssetPackManifest {
        meta: AssetPackMeta {
            id: id.into(),
            name: format!("{id} 2.5D Layered Cutout Pack"),
            version: "1.0.0".into(),
            author: "voxlet dissect-layers".into(),
            license: "MIT".into(),
            description: format!("{} depth-ordered RGBA8 2.5D cutout layers.", layers.len()),
            tags: vec!["2.5d-layers".into(), "true-color".into(), "dissected".into()],
        },
        palette: Some(default_stage_palette(&format!("{id}-stage"))),
        bricks: vec![],
        cards: card_entries,
        rigs: rig_rels,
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

    let rel_pack = match (fs::canonicalize(out_scene_dir), fs::canonicalize(&pack_path)) {
        (Ok(sc), Ok(pk)) => {
            relative_path_between(&sc, &pk).unwrap_or_else(|| pk.display().to_string())
        }
        _ => format!(
            "../../packs/{}/pack.json",
            out_pack_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(id)
        ),
    };
    let max_h = layers
        .iter()
        .map(|l| l.z_base + l.height_voxels)
        .fold(32.0f32, f32::max);
    let scene = SceneRecipeSpec {
        meta: BundleMetadata {
            id: format!("{id}-layered"),
            title: format!("{id} — 2.5D Layered Stage"),
            author: "voxlet dissect-layers".into(),
            description: "2.5D depth-ordered cutout stage generated by `voxlet dissect-layers`."
                .into(),
        },
        packs: vec![rel_pack],
        palette: None,
        environment: EnvironmentSpec {
            world_min: [-96.0, -96.0, 0.0],
            world_max: [96.0, 96.0, max_h + 24.0],
            base_ground_z: 0.0,
            ..EnvironmentSpec::default()
        },
        world_ops: vec![],
        extra_bricks: vec![],
        extra_cards: vec![],
        placed_cards: vec![],
        extra_rigs: vec![],
        splines: vec![],
        actors,
        director_cues: vec![],
        camera_presets: vec![CameraPreset {
            id: "layers_overview".into(),
            name: "2.5D Front Layered View".into(),
            target: [0.0, 0.0, max_h * 0.45],
            yaw_rad: 0.0,
            pitch_rad: 0.14,
            ortho_height_voxels: max_h * 1.25,
        }],
        scroll_tour: vec![],
    };
    let scene_path = out_scene_dir.join("scene.json");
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

    Ok(())
}

