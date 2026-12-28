use std::collections::HashSet;
use std::fs;
use std::path::Path;

use glam::Quat;
use voxlet_format::{
    AssetPackMeta, BundleMetadata, CameraPreset, EnvironmentSpec, MotionClip3D, RigBoneSpec,
    RigTemplate, SceneActorSpec, SurfaceMode, SurfelAsset, SurfelRigBinding, VoxelBrickAsset,
    VoxletAssetPack, VoxletWorldBundle,
};

use super::anim::{bake_animated_glb_frames, bake_animated_glb_parts};
use super::glb::load_animated_glb_file;
use super::retarget::{generate_retargeted_humanoid_clips, retarget_with_report};
use super::sockets::attach_modular_sockets_to_rig;
use super::surfel::{bake_animated_glb_to_surfel, bake_mesh_to_surfel};
use super::types::{BakeAnimMode, BakeAnimOptions, BakeMeshReport, MeshRepresentation};
use super::voxelize::bake_mesh_to_sparse_brick;
use crate::pack::CompileError;
use crate::recipe::upsert_by_id;

fn default_static_clips(_max_dim: f32) -> Vec<MotionClip3D> {
    let quat_euler_zyx = |yaw: f32, pitch: f32, roll: f32| -> [f32; 4] {
        Quat::from_euler(glam::EulerRot::ZYX, yaw, pitch, roll)
            .normalize()
            .to_array()
    };

    // Pure rigid showroom turntable (zero bobbing, zero roll wobble, zero deformation).
    let turntable_clip = voxlet_format::MotionClip3D {
        id: "turntable".into(),
        duration_ms: 8000,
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

    // Stationary rigid inspection pose (zero deformation).
    let stand_clip = voxlet_format::MotionClip3D {
        id: "stand".into(),
        duration_ms: 2000,
        mode: voxlet_format::LoopMode::Loop,
        art_tick_hz: 0,
        tracks: vec![voxlet_format::BoneTrack {
            bone_id: "root".into(),
            keyframes: vec![
                voxlet_format::BoneKeyframe {
                    t: 0.0,
                    easing: voxlet_format::EasingKind::StepHold,
                    ..Default::default()
                },
                voxlet_format::BoneKeyframe {
                    t: 1.0,
                    easing: voxlet_format::EasingKind::StepHold,
                    ..Default::default()
                },
            ],
        }],
    };

    vec![turntable_clip, stand_clip]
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
    let pal = voxlet_format::MaterialPalette::default();

    let initial_clip_id = rig
        .clips
        .iter()
        .find(|c| c.id.eq_ignore_ascii_case("idle"))
        .or_else(|| {
            rig.clips
                .iter()
                .find(|c| c.id.to_ascii_lowercase().contains("idle"))
        })
        .or_else(|| rig.clips.first())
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
        surfels: vec![],
        surfel_bindings: vec![],
    };

    let half_s = ((max_dim * 0.62).round() as i32).clamp(48, 224);
    let hf = half_s as f32;
    let light_pos = hf - 6.0;
    let light_z = max_dim * 0.30;
    let light_radius = max_dim * 1.85;
    let target_z = height_z * 0.45;
    let tour_h = (max_dim * 1.42).max(40.0);
    // The stage has a fixed camera tour and no world operations. Keep the
    // recipe's last-write-wins brick IDs without cloning a second full scene.
    let mut stage_bricks = Vec::with_capacity(bricks.len());
    for brick in bricks {
        upsert_by_id(&mut stage_bricks, brick, |b| b.id.as_str());
    }
    let bundle = VoxletWorldBundle {
        meta: BundleMetadata {
            id: format!("{id}-stage"),
            title: format!("{id} — 3D Sparse Surface Showroom"),
            author: "voxlet bake-mesh".into(),
            description:
                "Baked sparse surface shell with studio lighting and 3D skeletal animations.".into(),
        },
        palette: pal,
        environment: EnvironmentSpec {
            world_min: [-hf - 8.0, -hf - 8.0, 0.0],
            world_max: [hf + 8.0, hf + 8.0, max_dim + 24.0],
            base_ground_z: 0.0,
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
        chunks: vec![],
        bricks: stage_bricks,
        cards: vec![],
        placed_cards: vec![],
        rigs: vec![rig],
        surfels: vec![],
        surfel_bindings: vec![],
        splines: vec![],
        actors: vec![SceneActorSpec {
            id: "baked_mesh".into(),
            role_tag: "sculpture".into(),
            rig_id: format!("{id}_rig"),
            initial_position: [0.0, 0.0, 0.0],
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
    };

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
        sockets: Vec::new(),
        extensions: None,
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

/// Builds the adaptive dark-studio showroom pack and `.vxc` world bundle for a hollow `SurfelAsset`.
pub(crate) fn build_showroom_from_surfel(
    surfel: SurfelAsset,
    binding: SurfelRigBinding,
    rig: RigTemplate,
    extra_bricks: Vec<VoxelBrickAsset>,
    report: &BakeMeshReport,
    id: &str,
) -> (VoxletAssetPack, VoxletWorldBundle) {
    let (mut pack, mut bundle) = build_showroom_from_parts(extra_bricks, rig, report, id);
    pack.meta.name = format!("{id} Hollow Surfel Shell");
    pack.meta.description = format!(
        "Hollow 3D surface particle shell ({}x{}x{}, {} surfels, {} skinned joints, {:.2} MiB VRAM, {:.1}% verified coverage).",
        report.brick_dims[0],
        report.brick_dims[1],
        report.brick_dims[2],
        report.surfel_count,
        report.surfel_skinned_joints,
        report.surfel_vram_bytes as f64 / (1024.0 * 1024.0),
        report.surfel_coverage_ratio * 100.0
    );
    pack.meta.tags = vec![
        "3d-surface".into(),
        "surfel".into(),
        "hollow-particle".into(),
    ];
    pack.surfels.push(surfel.clone());
    pack.surfel_bindings.push(binding.clone());
    bundle.surfels.push(surfel);
    bundle.surfel_bindings.push(binding);
    (pack, bundle)
}

/// Builds a showroom pack & bundle for a static (rigid) `SurfelAsset`.
pub(crate) fn build_showroom_stage_bundle_surfel(
    surfel: SurfelAsset,
    report: &BakeMeshReport,
    id: &str,
) -> (VoxletAssetPack, VoxletWorldBundle) {
    let max_dim = report.brick_dims[0]
        .max(report.brick_dims[1])
        .max(report.brick_dims[2]) as f32;
    let rig_id = format!("{id}_rig");
    let rig = RigTemplate {
        id: rig_id.clone(),
        walk_reference_speed: 1.0,
        bones: vec![RigBoneSpec {
            id: "root".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: voxlet_format::BoneVisual::Empty,
        }],
        clips: default_static_clips(max_dim),
        sockets: Vec::new(),
        extensions: None,
    };
    let binding = SurfelRigBinding {
        rig_id,
        surfel_id: surfel.id.clone(),
        root_bone_id: Some("root".into()),
        inverse_bind_matrices: Vec::new(),
    };
    build_showroom_from_surfel(surfel, binding, rig, Vec::new(), report, id)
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
            representation: MeshRepresentation::SparseVoxel,
            mode: BakeAnimMode::Static,
            bake_fps: 12.0,
            retarget_presets: false,
            retarget_clip_paths: Vec::new(),
            attach_modular_sockets: false,
            max_surfels: None,
            surfel_outline: false,
        },
    )
}

/// Bakes a `.glb` / `.vrm` / `.obj` with explicit representation (`sparse_voxel` or `surfel`),
/// animation baking mode (`auto`, `static`, `parts`, `frames`), and optional humanoid retargeting.
pub fn bake_mesh_file_with_anim_options(
    mesh_path: &Path,
    out_pack_path: &Path,
    out_scene_path: Option<&Path>,
    id: &str,
    resolution: u16,
    anim_opts: &BakeAnimOptions,
) -> Result<BakeMeshReport, CompileError> {
    let (pack, bundle, report) = bake_mesh_assets(mesh_path, id, resolution, anim_opts)?;
    write_outputs(&pack, &bundle, out_pack_path, out_scene_path)?;
    Ok(report)
}

/// Loads a model and produces reusable assets and a preview without staging output files.
pub fn bake_mesh_assets(
    mesh_path: &Path,
    id: &str,
    resolution: u16,
    anim_opts: &BakeAnimOptions,
) -> Result<(VoxletAssetPack, VoxletWorldBundle, BakeMeshReport), CompileError> {
    let loaded = load_animated_glb_file(mesh_path)?;
    let has_skin = !loaded.joints.is_empty() && !loaded.skinned_tris.is_empty();
    let has_anim = has_skin && !loaded.animations.is_empty();
    let has_retarget_clips = has_skin && !anim_opts.retarget_clip_paths.is_empty();

    if anim_opts.representation == MeshRepresentation::Surfel {
        let use_skinned = has_skin
            && anim_opts.mode != BakeAnimMode::Static
            && (has_anim
                || has_retarget_clips
                || anim_opts.retarget_presets
                || anim_opts.attach_modular_sockets
                || anim_opts.mode == BakeAnimMode::Parts);
        let (pack, bundle, report) = if use_skinned {
            let (surfel, binding, mut rig, mut report) = bake_animated_glb_to_surfel(
                &loaded,
                id,
                resolution,
                anim_opts.max_surfels,
                anim_opts.surfel_outline,
            );
            for clip_path in &anim_opts.retarget_clip_paths {
                let source = load_animated_glb_file(clip_path)?;
                let extra = retarget_with_report(
                    &source,
                    &rig,
                    None,
                    report.anim_report.get_or_insert_default(),
                );
                append_unique_clips(&mut rig, extra);
            }
            if anim_opts.retarget_presets {
                let extra = generate_retargeted_humanoid_clips(&rig.bones);
                append_unique_clips(&mut rig, extra);
            }
            let mut socket_bricks = Vec::new();
            if anim_opts.attach_modular_sockets {
                attach_modular_sockets_to_rig(&mut rig, &mut socket_bricks, report.brick_dims);
            }
            if rig.clips.is_empty() {
                let max_dim = report.brick_dims[0]
                    .max(report.brick_dims[1])
                    .max(report.brick_dims[2]) as f32;
                rig.clips = default_static_clips(max_dim);
            }
            let (pack, bundle) =
                build_showroom_from_surfel(surfel, binding, rig, socket_bricks, &report, id);
            (pack, bundle, report)
        } else {
            let (surfel, report) = bake_mesh_to_surfel(
                &loaded.base_mesh,
                id,
                resolution,
                anim_opts.max_surfels,
                anim_opts.surfel_outline,
            );
            let (pack, bundle) = build_showroom_stage_bundle_surfel(surfel, &report, id);
            (pack, bundle, report)
        };
        return Ok((pack, bundle, report));
    }

    let effective_mode = match anim_opts.mode {
        BakeAnimMode::Auto => {
            if has_anim
                || has_retarget_clips
                || (has_skin && (anim_opts.retarget_presets || anim_opts.attach_modular_sockets))
            {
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
            let (mut bricks, mut rig, mut report) =
                bake_animated_glb_parts(&loaded, id, resolution);
            for clip_path in &anim_opts.retarget_clip_paths {
                let source = load_animated_glb_file(clip_path)?;
                let extra = retarget_with_report(
                    &source,
                    &rig,
                    None,
                    report.anim_report.get_or_insert_default(),
                );
                append_unique_clips(&mut rig, extra);
            }
            if anim_opts.retarget_presets {
                let extra = generate_retargeted_humanoid_clips(&rig.bones);
                append_unique_clips(&mut rig, extra);
            }
            if anim_opts.attach_modular_sockets {
                attach_modular_sockets_to_rig(&mut rig, &mut bricks, report.brick_dims);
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

    Ok((pack, bundle, report))
}
