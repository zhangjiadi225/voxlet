use std::collections::HashSet;
use std::fs;
use std::path::Path;

use glam::Quat;
use voxlet_format::{
    AssetPackMeta, BundleMetadata, CameraPreset, EnvironmentSpec, MotionClip3D, RigBoneSpec,
    RigTemplate, SceneActorSpec, SurfaceMode, VoxelBrickAsset, VoxletAssetPack, VoxletWorldBundle,
};

use super::anim::{bake_animated_glb_frames, bake_animated_glb_parts};
use super::glb::load_animated_glb_file;
use super::retarget::{generate_retargeted_humanoid_clips, load_and_retarget_glb_clips};
use super::types::{BakeAnimMode, BakeAnimOptions, BakeMeshReport};
use super::voxelize::bake_mesh_to_sparse_brick;
use crate::pack::{CompileError, PaletteManifestSpec, PaletteSlotEntry};
use crate::recipe::SceneRecipeSpec;

fn showroom_palette(id: &str) -> voxlet_format::MaterialPalette {
    PaletteManifestSpec {
        name: format!("{id}-showroom"),
        slots: vec![
            PaletteSlotEntry {
                index: 1,
                name: "stage_basalt".into(),
                albedo_rgba: [32, 38, 52, 255],
                night_rgba: Some([14, 18, 28, 255]),
                emissive: 0,
                roughness: 215,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
            PaletteSlotEntry {
                index: 2,
                name: "stage_tile".into(),
                albedo_rgba: [46, 55, 76, 255],
                night_rgba: Some([22, 28, 44, 255]),
                emissive: 0,
                roughness: 205,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
            PaletteSlotEntry {
                index: 3,
                name: "stage_neon_rim".into(),
                albedo_rgba: [68, 138, 255, 255],
                night_rgba: Some([96, 175, 255, 255]),
                emissive: 165,
                roughness: 120,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::Solid,
            },
            PaletteSlotEntry {
                index: 4,
                name: "pillar_metal".into(),
                albedo_rgba: [62, 70, 88, 255],
                night_rgba: Some([28, 34, 48, 255]),
                emissive: 0,
                roughness: 170,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::Solid,
            },
        ],
    }
    .to_material_palette()
}

fn default_static_clips(max_dim: f32) -> Vec<MotionClip3D> {
    let quat_euler_zyx = |yaw: f32, pitch: f32, roll: f32| -> [f32; 4] {
        Quat::from_euler(glam::EulerRot::ZYX, yaw, pitch, roll)
            .normalize()
            .to_array()
    };

    let bob = (max_dim * 0.012).clamp(1.4, 3.6);
    let idle_clip = voxlet_format::MotionClip3D {
        id: "hero_idle".into(),
        duration_ms: 3600,
        mode: voxlet_format::LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![voxlet_format::BoneTrack {
            bone_id: "root".into(),
            keyframes: vec![
                voxlet_format::BoneKeyframe {
                    t: 0.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: quat_euler_zyx(0.0, 0.0, 0.0),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 0.25,
                    translation: [0.0, 0.0, bob * 0.75],
                    rotation_quat: quat_euler_zyx(0.28, 0.0, 0.045),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 0.5,
                    translation: [0.0, 0.0, bob],
                    rotation_quat: quat_euler_zyx(0.0, 0.0, 0.0),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 0.75,
                    translation: [0.0, 0.0, bob * 0.6],
                    rotation_quat: quat_euler_zyx(-0.28, 0.0, -0.045),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 1.0,
                    translation: [0.0, 0.0, 0.0],
                    rotation_quat: quat_euler_zyx(0.0, 0.0, 0.0),
                    easing: voxlet_format::EasingKind::EaseInOutSine,
                    ..Default::default()
                },
            ],
        }],
    };

    let turntable_clip = voxlet_format::MotionClip3D {
        id: "turntable".into(),
        duration_ms: 6400,
        mode: voxlet_format::LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![voxlet_format::BoneTrack {
            bone_id: "root".into(),
            keyframes: (0..=8)
                .map(|i| {
                    let u = i as f32 / 8.0;
                    voxlet_format::BoneKeyframe {
                        t: u,
                        rotation_quat: quat_euler_zyx(u * std::f32::consts::TAU, 0.0, 0.0),
                        easing: voxlet_format::EasingKind::Linear,
                        ..Default::default()
                    }
                })
                .collect(),
        }],
    };

    let inspect_tilt_clip = voxlet_format::MotionClip3D {
        id: "inspect_tilt".into(),
        duration_ms: 5200,
        mode: voxlet_format::LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![voxlet_format::BoneTrack {
            bone_id: "root".into(),
            keyframes: (0..=8)
                .map(|i| {
                    let u = i as f32 / 8.0;
                    let ang = u * std::f32::consts::TAU;
                    voxlet_format::BoneKeyframe {
                        t: u,
                        translation: [0.0, 0.0, bob * 1.2 + (ang * 2.0).sin() * (bob * 0.55)],
                        rotation_quat: quat_euler_zyx(ang, 0.24 * ang.sin(), 0.0),
                        easing: voxlet_format::EasingKind::Linear,
                        ..Default::default()
                    }
                })
                .collect(),
        }],
    };

    vec![idle_clip, turntable_clip, inspect_tilt_clip]
}

pub(crate) fn build_showroom_from_parts(
    bricks: Vec<VoxelBrickAsset>,
    rig: RigTemplate,
    report: &BakeMeshReport,
    id: &str,
) -> (VoxletAssetPack, VoxletWorldBundle) {
    let dims = report.brick_dims;
    let max_dim = dims[0].max(dims[1]).max(dims[2]) as f32;
    let height_z = dims[2] as f32;
    let pal = showroom_palette(id);

    let initial_clip_id = rig
        .clips
        .first()
        .map(|c| c.id.clone())
        .unwrap_or_else(|| "hero_idle".into());

    let pack = VoxletAssetPack {
        meta: AssetPackMeta {
            id: id.into(),
            name: format!("{id} Sparse Surface Brick"),
            version: "1.0.0".into(),
            author: "voxlet bake-mesh".into(),
            license: "MIT".into(),
            description: format!(
                "Sparse 8^3 micro-voxel surface shell ({}x{}x{}, {} bricks, {} active voxels, {:.1}% block occupancy).",
                dims[0],
                dims[1],
                dims[2],
                bricks.len(),
                report.active_voxels,
                report.occupancy_ratio * 100.0
            ),
            tags: vec!["3d-surface".into(), "sparse-voxel".into(), "baked".into()],
        },
        palette: Some(pal.clone()),
        bricks: bricks.clone(),
        cards: vec![],
        rigs: vec![rig.clone()],
    };

    let half_s = ((max_dim * 0.62).round() as i32).clamp(48, 224);
    let hf = half_s as f32;
    let light_pos = hf - 6.0;
    let tile_period = ((max_dim / 20.0).round() as i32).clamp(6, 16);
    let pillar_h = ((max_dim * 0.11).round() as i32).clamp(12, 34);
    let pillar_w = if max_dim >= 220.0 { 2 } else { 1 };
    let light_z = (pillar_h as f32) + max_dim * 0.18;
    let light_radius = max_dim * 1.85;
    let p_in = 3;
    let world_ops = vec![
        crate::recipe::CsgRecipeOp::DitheredBox {
            min: [-half_s, -half_s, 0],
            max: [half_s, half_s, 1],
            material_primary: 1,
            material_alt: 2,
            period: tile_period,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [-half_s, -half_s, 1],
            max: [half_s, -half_s, 1],
            material: 3,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [-half_s, half_s, 1],
            max: [half_s, half_s, 1],
            material: 3,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [-half_s, -half_s, 1],
            max: [-half_s, half_s, 1],
            material: 3,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [half_s, -half_s, 1],
            max: [half_s, half_s, 1],
            material: 3,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [-half_s + p_in, -half_s + p_in, 2],
            max: [-half_s + p_in + pillar_w, -half_s + p_in + pillar_w, pillar_h],
            material: 4,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [-half_s + p_in, -half_s + p_in, pillar_h + 1],
            max: [-half_s + p_in + pillar_w, -half_s + p_in + pillar_w, pillar_h + 2],
            material: 3,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [half_s - p_in - pillar_w, -half_s + p_in, 2],
            max: [half_s - p_in, -half_s + p_in + pillar_w, pillar_h],
            material: 4,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [half_s - p_in - pillar_w, -half_s + p_in, pillar_h + 1],
            max: [half_s - p_in, -half_s + p_in + pillar_w, pillar_h + 2],
            material: 3,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [-half_s + p_in, half_s - p_in - pillar_w, 2],
            max: [-half_s + p_in + pillar_w, half_s - p_in, pillar_h],
            material: 4,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [-half_s + p_in, half_s - p_in - pillar_w, pillar_h + 1],
            max: [-half_s + p_in + pillar_w, half_s - p_in, pillar_h + 2],
            material: 3,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [half_s - p_in - pillar_w, half_s - p_in - pillar_w, 2],
            max: [half_s - p_in, half_s - p_in, pillar_h],
            material: 4,
        },
        crate::recipe::CsgRecipeOp::FillBox {
            min: [half_s - p_in - pillar_w, half_s - p_in - pillar_w, pillar_h + 1],
            max: [half_s - p_in, half_s - p_in, pillar_h + 2],
            material: 3,
        },
    ];

    let target_z = 2.0 + height_z * 0.45;
    let tour_h = (max_dim * 1.42).max(40.0);
    let recipe = SceneRecipeSpec {
        meta: BundleMetadata {
            id: format!("{id}-stage"),
            title: format!("{id} — 3D Sparse Surface Showroom"),
            author: "voxlet bake-mesh".into(),
            description:
                "Baked sparse surface shell on a lighted voxel showroom stage with 3D skeletal animations.".into(),
        },
        packs: vec![],
        palette: None,
        environment: EnvironmentSpec {
            world_min: [-hf - 8.0, -hf - 8.0, 0.0],
            world_max: [hf + 8.0, hf + 8.0, max_dim + 24.0],
            base_ground_z: 2.0,
            lights: vec![
                voxlet_format::PointLightSpec {
                    position: [-light_pos, -light_pos, light_z],
                    color_rgb: [0.45, 0.78, 1.0],
                    radius: light_radius,
                    intensity: 1.35,
                    flicker_phase: 0.0,
                },
                voxlet_format::PointLightSpec {
                    position: [light_pos, -light_pos, light_z],
                    color_rgb: [1.0, 0.78, 0.52],
                    radius: light_radius,
                    intensity: 1.35,
                    flicker_phase: 0.0,
                },
                voxlet_format::PointLightSpec {
                    position: [-light_pos, light_pos, light_z],
                    color_rgb: [0.55, 0.72, 1.0],
                    radius: light_radius,
                    intensity: 1.35,
                    flicker_phase: 0.0,
                },
                voxlet_format::PointLightSpec {
                    position: [light_pos, light_pos, light_z],
                    color_rgb: [1.0, 0.82, 0.62],
                    radius: light_radius,
                    intensity: 1.35,
                    flicker_phase: 0.0,
                },
            ],
            silk_bg_day_rgba: [30, 36, 48, 255],
            silk_bg_night_rgba: [10, 14, 24, 255],
            ..EnvironmentSpec::default()
        },
        world_ops,
        extra_bricks: bricks,
        extra_cards: vec![],
        placed_cards: vec![],
        extra_rigs: vec![rig],
        splines: vec![],
        actors: vec![SceneActorSpec {
            id: "baked_mesh".into(),
            role_tag: "sculpture".into(),
            rig_id: format!("{id}_rig"),
            initial_position: [0.0, 0.0, 2.0],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 100,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: voxlet_format::ActorBehavior::Stationary {
                clip_id: initial_clip_id,
                phase_offset_ms: 0,
            },
        }],
        director_cues: vec![],
        camera_presets: vec![
            CameraPreset {
                id: "surface_overview".into(),
                name: "Hero 3/4".into(),
                target: [0.0, 0.0, target_z],
                yaw_rad: 0.52,
                pitch_rad: 0.30,
                ortho_height_voxels: tour_h,
            },
            CameraPreset {
                id: "low_hero".into(),
                name: "Low Dynamic".into(),
                target: [0.0, 0.0, target_z * 0.85],
                yaw_rad: -0.45,
                pitch_rad: 0.14,
                ortho_height_voxels: (max_dim * 1.22).max(36.0),
            },
            CameraPreset {
                id: "side_profile".into(),
                name: "Side Profile".into(),
                target: [0.0, 0.0, target_z],
                yaw_rad: 1.57,
                pitch_rad: 0.18,
                ortho_height_voxels: (max_dim * 1.32).max(38.0),
            },
            CameraPreset {
                id: "top_down".into(),
                name: "Top Blueprint".into(),
                target: [0.0, 0.0, target_z],
                yaw_rad: 0.0,
                pitch_rad: 1.15,
                ortho_height_voxels: (max_dim * 1.55).max(44.0),
            },
        ],
        scroll_tour: (0..=4)
            .map(|i| voxlet_format::CameraKeyframe {
                time_ms: i * 2000,
                target: [0.0, 0.0, target_z],
                yaw_rad: (i as f32) * std::f32::consts::FRAC_PI_2,
                pitch_rad: 0.28,
                ortho_height_voxels: tour_h,
                easing: voxlet_format::EasingKind::Linear,
            })
            .collect(),
        spatial_placements: vec![],
        auto_frame_cameras: vec![],
    };
    let mut bundle = crate::recipe::compile_recipe(&recipe);
    bundle.palette = pal;

    (pack, bundle)
}

/// Builds the adaptive dark-studio showroom pack and `.vxc` world bundle for a baked sparse brick.
pub(crate) fn build_showroom_stage_bundle(
    brick: VoxelBrickAsset,
    report: &BakeMeshReport,
    id: &str,
) -> (VoxletAssetPack, VoxletWorldBundle) {
    let max_dim = brick.dims[0].max(brick.dims[1]).max(brick.dims[2]) as f32;
    let rig = RigTemplate {
        id: format!("{id}_rig"),
        walk_reference_speed: 1.0,
        bones: vec![RigBoneSpec {
            id: "root".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: voxlet_format::BoneVisual::Brick {
                brick_id: id.into(),
                default_frame: 0,
            },
        }],
        clips: default_static_clips(max_dim),
    };
    build_showroom_from_parts(vec![brick], rig, report, id)
}

fn append_unique_clips(rig: &mut RigTemplate, extra: Vec<MotionClip3D>) {
    let mut existing: HashSet<String> = rig.clips.iter().map(|c| c.id.clone()).collect();
    for clip in extra {
        if existing.insert(clip.id.clone()) {
            rig.clips.push(clip);
        }
    }
}

fn write_outputs(
    pack: &VoxletAssetPack,
    bundle: &VoxletWorldBundle,
    out_pack_path: &Path,
    out_scene_path: Option<&Path>,
) -> Result<(), CompileError> {
    if let Some(parent) = out_pack_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| CompileError::Io {
                path: parent.display().to_string(),
                message: e.to_string(),
            })?;
        }
    }
    let encoded_pack = pack.encode_vxpack()?;
    fs::write(out_pack_path, encoded_pack).map_err(|e| CompileError::Io {
        path: out_pack_path.display().to_string(),
        message: e.to_string(),
    })?;

    if let Some(scene_out) = out_scene_path {
        if let Some(parent) = scene_out.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| CompileError::Io {
                    path: parent.display().to_string(),
                    message: e.to_string(),
                })?;
            }
        }
        fs::write(scene_out, bundle.encode_vxc()?).map_err(|e| CompileError::Io {
            path: scene_out.display().to_string(),
            message: e.to_string(),
        })?;
    }
    Ok(())
}

/// Convenience helper baking a `.glb` / `.obj` directly into a binary `.vxpack` and optional showcase `.vxc` scene.
pub fn bake_mesh_file_to_outputs(
    mesh_path: &Path,
    out_pack_path: &Path,
    out_scene_path: Option<&Path>,
    id: &str,
    resolution: u16,
) -> Result<BakeMeshReport, CompileError> {
    bake_mesh_file_with_anim_options(
        mesh_path,
        out_pack_path,
        out_scene_path,
        id,
        resolution,
        &BakeAnimOptions {
            mode: BakeAnimMode::Static,
            bake_fps: 12.0,
            retarget_presets: false,
            retarget_clip_paths: Vec::new(),
        },
    )
}

/// Bakes a `.glb` / `.vrm` / `.obj` with explicit animation baking mode (`auto`, `static`,
/// `parts`, `frames`) and optional canonical humanoid retargeting presets.
pub fn bake_mesh_file_with_anim_options(
    mesh_path: &Path,
    out_pack_path: &Path,
    out_scene_path: Option<&Path>,
    id: &str,
    resolution: u16,
    anim_opts: &BakeAnimOptions,
) -> Result<BakeMeshReport, CompileError> {
    let loaded = load_animated_glb_file(mesh_path)?;
    let has_skin = !loaded.joints.is_empty() && !loaded.skinned_tris.is_empty();
    let has_anim = has_skin && !loaded.animations.is_empty();
    let has_retarget_clips = has_skin && !anim_opts.retarget_clip_paths.is_empty();

    let effective_mode = match anim_opts.mode {
        BakeAnimMode::Auto => {
            if has_anim || has_retarget_clips || (has_skin && anim_opts.retarget_presets) {
                BakeAnimMode::Parts
            } else {
                BakeAnimMode::Static
            }
        }
        BakeAnimMode::Parts if has_skin => BakeAnimMode::Parts,
        BakeAnimMode::Frames if has_anim => BakeAnimMode::Frames,
        _ => BakeAnimMode::Static,
    };

    let (pack, bundle, report) = match effective_mode {
        BakeAnimMode::Parts => {
            let (bricks, mut rig, report) = bake_animated_glb_parts(&loaded, id, resolution);
            for clip_path in &anim_opts.retarget_clip_paths {
                let extra = load_and_retarget_glb_clips(clip_path, &rig)?;
                append_unique_clips(&mut rig, extra);
            }
            if anim_opts.retarget_presets {
                let extra = generate_retargeted_humanoid_clips(&rig.bones);
                append_unique_clips(&mut rig, extra);
            }
            let (pack, bundle) = build_showroom_from_parts(bricks, rig, &report, id);
            (pack, bundle, report)
        }
        BakeAnimMode::Frames => {
            let (brick, mut rig, report) =
                bake_animated_glb_frames(&loaded, id, resolution, anim_opts.bake_fps);
            if anim_opts.retarget_presets {
                let extra = generate_retargeted_humanoid_clips(&rig.bones);
                append_unique_clips(&mut rig, extra);
            }
            let (pack, bundle) = build_showroom_from_parts(vec![brick], rig, &report, id);
            (pack, bundle, report)
        }
        _ => {
            let (brick, report) = bake_mesh_to_sparse_brick(&loaded.base_mesh, id, resolution);
            let (pack, bundle) = build_showroom_stage_bundle(brick, &report, id);
            (pack, bundle, report)
        }
    };

    write_outputs(&pack, &bundle, out_pack_path, out_scene_path)?;
    Ok(report)
}
