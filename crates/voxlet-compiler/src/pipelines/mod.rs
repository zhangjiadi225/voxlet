//! Unified Asset Pipeline Registry (`voxlet_compiler::pipelines`).
//!
//! Centralizes dispatch for all heterogeneous asset factory job kinds so `voxlet-cli`
//! never duplicates per-kind dissection/baking glue.

pub mod image;
mod media;
pub mod mesh;
pub mod pixelize;
pub mod sprite;
pub mod video;
pub mod surface;

pub use media::{run_registered_media_pipeline, MediaPipelineContext, PipelineArtifact};

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::Value;
use voxlet_format::{VoxletLimits, VoxletWorldBundle};

use self::mesh::{bake_mesh_file_with_anim_options, BakeAnimMode, BakeAnimOptions, MeshRepresentation};
use self::sprite::{
    craft_pixel_grid_to_pack, dissect_actions_to_pack, dissect_dir_to_pack,
    dissect_layers_to_pack, dissect_spritesheet_to_pack, load_pixel_grid_recipe, parse_clip_specs,
    DissectActionsOptions, DissectSpriteOptions, LayerSpec, PixelGridRecipe, SpriteActionInput,
    SpriteAlignMode,
};
use crate::recipe::compile_scene_file;

pub struct PipelineJobContext<'a> {
    pub id: &'a str,
    pub job: &'a Value,
    pub base_dir: &'a Path,
    pub out_dir: &'a Path,
    pub limits: &'a VoxletLimits,
}

pub struct PipelineJobOutput {
    pub bundle: VoxletWorldBundle,
    pub dissect_ms: f64,
    pub compile_ms: f64,
    pub raw_input_bytes: u64,
    pub vxc_bytes: u64,
    pub frames: usize,
    pub active_voxels: usize,
    pub surfel_count: usize,
    pub surfel_vram_bytes: usize,
    pub clip_count: usize,
    pub representation: String,
    pub occupancy_pct: f32,
    pub resolution: String,
    pub pre_encoded_vxc: bool,
}

pub struct PipelineSpec {
    pub kind: &'static str,
    pub summary: &'static str,
    pub run: fn(&PipelineJobContext<'_>) -> Result<PipelineJobOutput, String>,
}

/// Single authoritative registry of supported asset factory pipeline kinds.
pub const PIPELINE_REGISTRY: &[PipelineSpec] = &[
    PipelineSpec {
        kind: "sprite_actions",
        summary: "Multi-action 2D spritesheets with optional JSON manifests",
        run: run_sprite_actions_job,
    },
    PipelineSpec {
        kind: "sprite_dir",
        summary: "Multi-state transparent portrait folder -> animated pack",
        run: run_sprite_dir_job,
    },
    PipelineSpec {
        kind: "sprite_sheet",
        summary: "Single chroma-key/grid/manifest spritesheet",
        run: run_sprite_sheet_job,
    },
    PipelineSpec {
        kind: "pixel_grid",
        summary: "Zero-image L0 declarative ASCII pixel-grid sprite recipe",
        run: run_pixel_grid_job,
    },
    PipelineSpec {
        kind: "layers",
        summary: "2.5D depth-ordered cutout layers",
        run: run_layers_job,
    },
    PipelineSpec {
        kind: "mesh",
        summary: "3D .glb / .vrm / .obj -> sparse micro-voxel PBR surface shell",
        run: run_mesh_job,
    },
    PipelineSpec {
        kind: "surface",
        summary: "Oriented particles from an entity -> bound 3D surface",
        run: surface::run_job,
    },
    media::IMAGE_HD,
    media::VIDEO_HD,
];

pub fn run_registered_pipeline(
    kind: &str,
    ctx: &PipelineJobContext<'_>,
) -> Result<PipelineJobOutput, String> {
    (registered_spec(kind)?.run)(ctx)
}

fn registered_spec(kind: &str) -> Result<&'static PipelineSpec, String> {
    PIPELINE_REGISTRY
        .iter()
        .find(|p| p.kind == kind)
        .ok_or_else(|| {
            let valid: Vec<&str> = PIPELINE_REGISTRY.iter().map(|p| p.kind).collect();
            format!(
                "unknown job kind '{kind}' (registered: {})",
                valid.join(", ")
            )
        })
}

pub fn parse_align_mode(s: &str) -> Result<SpriteAlignMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "auto" => Ok(SpriteAlignMode::Auto),
        "union" => Ok(SpriteAlignMode::Union),
        "per-frame" | "per_frame" | "perframe" => Ok(SpriteAlignMode::PerFrame),
        other => Err(format!(
            "invalid --align '{other}', expected auto, union, or per-frame"
        )),
    }
}

fn resolve_job_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

fn dir_or_file_size(path: &Path) -> u64 {
    if path.is_file() {
        fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    } else if path.is_dir() {
        fs::read_dir(path)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .map(|e| dir_or_file_size(&e.path()))
            .sum()
    } else {
        0
    }
}

fn compile_dissected_scene(
    scene_dir: &Path,
    limits: &VoxletLimits,
) -> Result<(VoxletWorldBundle, f64), String> {
    let t_comp = Instant::now();
    let bundle = compile_scene_file(&scene_dir.join("scene.json"), limits)
        .map_err(|e| e.to_string())?;
    Ok((bundle, t_comp.elapsed().as_secs_f64() * 1000.0))
}

fn run_sprite_actions_job(ctx: &PipelineJobContext<'_>) -> Result<PipelineJobOutput, String> {
    let t_dissect = Instant::now();
    let pack_dir = ctx.out_dir.join("work").join(ctx.id).join("pack");
    let scene_dir = ctx.out_dir.join("work").join(ctx.id).join("scene");
    let Some(actions_arr) = ctx.job["actions"].as_array() else {
        return Err("sprite_actions missing 'actions' array".into());
    };
    let mut raw_bytes = 0u64;
    let mut actions = Vec::with_capacity(actions_arr.len());
    for a in actions_arr {
        let clip_id = a["clip_id"]
            .as_str()
            .ok_or("action missing clip_id")?
            .to_string();
        let mut sources = Vec::new();
        if let Some(s_arr) = a["sources"].as_array() {
            for sv in s_arr {
                if let Some(s) = sv.as_str() {
                    let p = resolve_job_path(ctx.base_dir, s);
                    raw_bytes += dir_or_file_size(&p);
                    sources.push(p);
                }
            }
        } else if let Some(s) = a["src"].as_str() {
            let p = resolve_job_path(ctx.base_dir, s);
            raw_bytes += dir_or_file_size(&p);
            sources.push(p);
        }
        let manifest_path = a["manifest"].as_str().map(|m| {
            let p = resolve_job_path(ctx.base_dir, m);
            raw_bytes += dir_or_file_size(&p);
            p
        });
        actions.push(SpriteActionInput {
            clip_id,
            sources,
            manifest_path,
            grid: None,
            fps: None,
        });
    }
    let opts = DissectActionsOptions {
        id: ctx.id.to_string(),
        actions,
        target_height: ctx.job["target_height"].as_u64().unwrap_or(160) as u32,
        world_height_voxels: ctx.job["world_height"].as_f64().unwrap_or(28.0) as f32,
        default_fps: ctx.job["fps"].as_f64().unwrap_or(10.0) as f32,
        output_fps: ctx.job["output_fps"].as_f64().map(|v| v as f32),
        max_frames_per_action: ctx.job["max_frames"].as_u64().map(|v| v as usize),
        stride: ctx.job["stride"].as_u64().unwrap_or(1) as usize,
        bg_tolerance: ctx.job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32,
        align: parse_align_mode(ctx.job["align"].as_str().unwrap_or("auto"))?,
        pixelize: None,
        matting_cmd: ctx.job["matting_cmd"].as_str().map(str::to_string),
        ..DissectActionsOptions::default()
    };
    let _ = fs::remove_dir_all(&pack_dir);
    let _ = fs::remove_dir_all(&scene_dir);
    let rep = dissect_actions_to_pack(&pack_dir, Some(scene_dir.as_path()), &opts)
        .map_err(|e| e.to_string())?;
    let dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
    let (bundle, compile_ms) = compile_dissected_scene(&scene_dir, ctx.limits)?;

    let clip_count = bundle.rigs.first().map(|r| r.clips.len()).unwrap_or(0);
    Ok(PipelineJobOutput {
        bundle,
        dissect_ms,
        compile_ms,
        raw_input_bytes: raw_bytes,
        vxc_bytes: 0,
        frames: rep.frame_count,
        active_voxels: 0,
        surfel_count: 0,
        surfel_vram_bytes: 0,
        clip_count,
        representation: "2d_sprite".into(),
        occupancy_pct: 0.0,
        resolution: format!("{}x{}", rep.frame_size[0], rep.frame_size[1]),
        pre_encoded_vxc: false,
    })
}

fn run_sprite_dir_job(ctx: &PipelineJobContext<'_>) -> Result<PipelineJobOutput, String> {
    let t_dissect = Instant::now();
    let pack_dir = ctx.out_dir.join("work").join(ctx.id).join("pack");
    let scene_dir = ctx.out_dir.join("work").join(ctx.id).join("scene");
    let dir_str = ctx.job["dir"].as_str().ok_or("sprite_dir missing 'dir'")?;
    let src_dir = resolve_job_path(ctx.base_dir, dir_str);
    let raw_bytes = dir_or_file_size(&src_dir);
    let states: Option<Vec<String>> = ctx.job["states"].as_array().map(|arr| {
        arr.iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    });
    let opts = DissectSpriteOptions {
        id: ctx.id.to_string(),
        target_height: ctx.job["target_height"].as_u64().unwrap_or(160) as u32,
        world_height_voxels: ctx.job["world_height"].as_f64().unwrap_or(28.0) as f32,
        fps: ctx.job["fps"].as_f64().unwrap_or(2.0) as f32,
        output_fps: ctx.job["output_fps"].as_f64().map(|v| v as f32),
        bg_tolerance: ctx.job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32,
        align: parse_align_mode(ctx.job["align"].as_str().unwrap_or("auto"))?,
        ..DissectSpriteOptions::default()
    };
    let _ = fs::remove_dir_all(&pack_dir);
    let _ = fs::remove_dir_all(&scene_dir);
    let rep = dissect_dir_to_pack(
        &src_dir,
        states.as_deref(),
        &pack_dir,
        Some(scene_dir.as_path()),
        &opts,
    )
    .map_err(|e| e.to_string())?;
    let dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
    let (bundle, compile_ms) = compile_dissected_scene(&scene_dir, ctx.limits)?;

    let clip_count = bundle.rigs.first().map(|r| r.clips.len()).unwrap_or(0);
    Ok(PipelineJobOutput {
        bundle,
        dissect_ms,
        compile_ms,
        raw_input_bytes: raw_bytes,
        vxc_bytes: 0,
        frames: rep.frame_count,
        active_voxels: 0,
        surfel_count: 0,
        surfel_vram_bytes: 0,
        clip_count,
        representation: "2d_sprite".into(),
        occupancy_pct: 0.0,
        resolution: format!("{}x{}", rep.frame_size[0], rep.frame_size[1]),
        pre_encoded_vxc: false,
    })
}

fn run_sprite_sheet_job(ctx: &PipelineJobContext<'_>) -> Result<PipelineJobOutput, String> {
    let t_dissect = Instant::now();
    let pack_dir = ctx.out_dir.join("work").join(ctx.id).join("pack");
    let scene_dir = ctx.out_dir.join("work").join(ctx.id).join("scene");
    let src_str = ctx.job["src"].as_str().ok_or("sprite_sheet missing 'src'")?;
    let src = resolve_job_path(ctx.base_dir, src_str);
    let mut raw_bytes = dir_or_file_size(&src);
    let manifest_path = ctx.job["manifest"].as_str().map(|m| {
        let p = resolve_job_path(ctx.base_dir, m);
        raw_bytes += dir_or_file_size(&p);
        p
    });
    let grid = ctx.job["grid"].as_str().and_then(|g| {
        let (c, r) = g.split_once('x').or_else(|| g.split_once('X'))?;
        Some((c.trim().parse::<u32>().ok()?, r.trim().parse::<u32>().ok()?))
    });
    let clips = if let Some(cs) = ctx.job["clips"].as_str() {
        parse_clip_specs(cs)?
    } else {
        Vec::new()
    };
    let opts = DissectSpriteOptions {
        id: ctx.id.to_string(),
        grid,
        auto_slice: ctx.job["auto_slice"].as_bool().unwrap_or(false),
        target_height: ctx.job["target_height"].as_u64().unwrap_or(160) as u32,
        world_height_voxels: ctx.job["world_height"].as_f64().unwrap_or(28.0) as f32,
        clips,
        fps: ctx.job["fps"].as_f64().unwrap_or(8.0) as f32,
        output_fps: ctx.job["output_fps"].as_f64().map(|v| v as f32),
        bg_tolerance: ctx.job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32,
        manifest_path,
        stride: ctx.job["stride"].as_u64().unwrap_or(1) as usize,
        max_frames_per_action: ctx.job["max_frames"].as_u64().map(|v| v as usize),
        align: parse_align_mode(ctx.job["align"].as_str().unwrap_or("auto"))?,
        pixelize: None,
        matting_cmd: ctx.job["matting_cmd"].as_str().map(str::to_string),
        export_normal_map: ctx.job["export_normal_map"].as_bool().unwrap_or(false),
        ..DissectSpriteOptions::default()
    };
    let _ = fs::remove_dir_all(&pack_dir);
    let _ = fs::remove_dir_all(&scene_dir);
    let rep = dissect_spritesheet_to_pack(&src, &pack_dir, Some(scene_dir.as_path()), &opts)
        .map_err(|e| e.to_string())?;
    let dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
    let (bundle, compile_ms) = compile_dissected_scene(&scene_dir, ctx.limits)?;

    let clip_count = bundle.rigs.first().map(|r| r.clips.len()).unwrap_or(0);
    Ok(PipelineJobOutput {
        bundle,
        dissect_ms,
        compile_ms,
        raw_input_bytes: raw_bytes,
        vxc_bytes: 0,
        frames: rep.frame_count,
        active_voxels: 0,
        surfel_count: 0,
        surfel_vram_bytes: 0,
        clip_count,
        representation: "2d_sprite".into(),
        occupancy_pct: 0.0,
        resolution: format!("{}x{}", rep.frame_size[0], rep.frame_size[1]),
        pre_encoded_vxc: false,
    })
}

fn run_pixel_grid_job(ctx: &PipelineJobContext<'_>) -> Result<PipelineJobOutput, String> {
    let t_dissect = Instant::now();
    let pack_dir = ctx.out_dir.join("work").join(ctx.id).join("pack");
    let scene_dir = ctx.out_dir.join("work").join(ctx.id).join("scene");
    let (mut recipe, raw_bytes) = if let Some(src_str) = ctx.job["src"].as_str() {
        let src = resolve_job_path(ctx.base_dir, src_str);
        let bytes = dir_or_file_size(&src);
        let r = load_pixel_grid_recipe(&src).map_err(|e| e.to_string())?;
        (r, bytes)
    } else {
        let r: PixelGridRecipe =
            serde_json::from_value(ctx.job.clone()).map_err(|e| format!("invalid pixel_grid job: {e}"))?;
        let bytes = ctx.job.to_string().len() as u64;
        (r, bytes)
    };
    recipe.id = ctx.id.to_string();
    let _ = fs::remove_dir_all(&pack_dir);
    let _ = fs::remove_dir_all(&scene_dir);
    let rep = craft_pixel_grid_to_pack(&recipe, &pack_dir, Some(scene_dir.as_path()))
        .map_err(|e| e.to_string())?;
    let dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
    let (bundle, compile_ms) = compile_dissected_scene(&scene_dir, ctx.limits)?;

    let clip_count = bundle.rigs.first().map(|r| r.clips.len()).unwrap_or(0);
    Ok(PipelineJobOutput {
        bundle,
        dissect_ms,
        compile_ms,
        raw_input_bytes: raw_bytes,
        vxc_bytes: 0,
        frames: rep.frame_count,
        active_voxels: 0,
        surfel_count: 0,
        surfel_vram_bytes: 0,
        clip_count,
        representation: "l0_pixel".into(),
        occupancy_pct: 0.0,
        resolution: format!("{}x{}", rep.frame_size[0], rep.frame_size[1]),
        pre_encoded_vxc: false,
    })
}

fn run_layers_job(ctx: &PipelineJobContext<'_>) -> Result<PipelineJobOutput, String> {
    let t_dissect = Instant::now();
    let pack_dir = ctx.out_dir.join("work").join(ctx.id).join("pack");
    let scene_dir = ctx.out_dir.join("work").join(ctx.id).join("scene");
    let Some(arr) = ctx.job["layers"].as_array() else {
        return Err("layers missing 'layers' array".into());
    };
    let mut raw_bytes = 0u64;
    let mut specs = Vec::with_capacity(arr.len());
    for lv in arr {
        let src_str = lv["src"].as_str().ok_or("layer missing 'src'")?;
        let p = resolve_job_path(ctx.base_dir, src_str);
        raw_bytes += dir_or_file_size(&p);
        specs.push(LayerSpec {
            name: lv["name"].as_str().unwrap_or("layer").to_string(),
            image_path: p.to_string_lossy().to_string(),
            y_depth: lv["y"].as_f64().unwrap_or(0.0) as f32,
            z_base: lv["z"].as_f64().unwrap_or(0.0) as f32,
            height_voxels: lv["h"].as_f64().unwrap_or(28.0) as f32,
            roll_sway_rad: lv["sway"].as_f64().unwrap_or(0.0) as f32,
        });
    }
    let bg_tol = ctx.job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32;
    let _ = fs::remove_dir_all(&pack_dir);
    let _ = fs::remove_dir_all(&scene_dir);
    dissect_layers_to_pack(ctx.id, &specs, &pack_dir, &scene_dir, bg_tol)
        .map_err(|e| e.to_string())?;
    let dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
    let (bundle, compile_ms) = compile_dissected_scene(&scene_dir, ctx.limits)?;

    let clip_count = bundle.rigs.first().map(|r| r.clips.len()).unwrap_or(0);
    Ok(PipelineJobOutput {
        bundle,
        dissect_ms,
        compile_ms,
        raw_input_bytes: raw_bytes,
        vxc_bytes: 0,
        frames: specs.len(),
        active_voxels: 0,
        surfel_count: 0,
        surfel_vram_bytes: 0,
        clip_count,
        representation: "2.5d_layers".into(),
        occupancy_pct: 0.0,
        resolution: format!("{} layers", specs.len()),
        pre_encoded_vxc: false,
    })
}

fn run_mesh_job(ctx: &PipelineJobContext<'_>) -> Result<PipelineJobOutput, String> {
    let t_dissect = Instant::now();
    let src_str = ctx.job["src"].as_str().ok_or("mesh missing 'src'")?;
    let src = resolve_job_path(ctx.base_dir, src_str);
    let mut raw_bytes = dir_or_file_size(&src);
    let resolution = ctx.job["resolution"].as_u64().unwrap_or(128) as u16;
    let representation = match ctx.job["representation"].as_str().unwrap_or("sparse_voxel") {
        "surfel" | "surfels" | "particles" => MeshRepresentation::Surfel,
        _ => MeshRepresentation::SparseVoxel,
    };
    let surfel_outline = ctx.job["surfel_outline"].as_bool().unwrap_or(false);
    let max_surfels = ctx.job["max_surfels"].as_u64().map(|v| v as usize);
    let retarget_presets = ctx.job["retarget_presets"].as_bool().unwrap_or(false);
    let attach_modular_sockets = ctx.job["attach_modular_sockets"].as_bool().unwrap_or(false);
    let bake_fps = ctx.job["bake_fps"].as_f64().unwrap_or(12.0) as f32;
    let mut retarget_clip_paths: Vec<PathBuf> = Vec::new();
    if let Some(arr) = ctx.job["retarget_clips"].as_array() {
        for v in arr {
            if let Some(s) = v.as_str() {
                let p = resolve_job_path(ctx.base_dir, s);
                raw_bytes += dir_or_file_size(&p);
                retarget_clip_paths.push(p);
            }
        }
    } else if let Some(s) = ctx.job["retarget_clip"].as_str() {
        let p = resolve_job_path(ctx.base_dir, s);
        raw_bytes += dir_or_file_size(&p);
        retarget_clip_paths.push(p);
    }
    let default_anim_mode = if representation == MeshRepresentation::Surfel
        || retarget_presets
        || !retarget_clip_paths.is_empty()
        || attach_modular_sockets
    {
        "auto"
    } else {
        "static"
    };
    let pack_out = ctx.out_dir.join("packs").join(format!("{}.vxpack", ctx.id));
    let vxc_path = ctx.out_dir.join("bundles").join(format!("{}.vxc", ctx.id));
    let opts = BakeAnimOptions {
        representation,
        mode: match ctx.job["anim_mode"].as_str().unwrap_or(default_anim_mode) {
            "auto" => BakeAnimMode::Auto,
            "parts" => BakeAnimMode::Parts,
            "frames" => BakeAnimMode::Frames,
            _ => BakeAnimMode::Static,
        },
        bake_fps,
        retarget_presets,
        retarget_clip_paths,
        attach_modular_sockets,
        surfel_outline,
        max_surfels,
    };
    let rep = bake_mesh_file_with_anim_options(&src, &pack_out, Some(&vxc_path), ctx.id, resolution, &opts)
        .map_err(|e| e.to_string())?;
    let dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;

    let t_comp = Instant::now();
    let bytes = fs::read(&vxc_path).map_err(|e| e.to_string())?;
    let vxc_bytes = bytes.len() as u64;
    let bundle = VoxletWorldBundle::decode_vxc(&bytes, ctx.limits).map_err(|e| e.to_string())?;
    let compile_ms = t_comp.elapsed().as_secs_f64() * 1000.0;
    let clip_count = bundle.rigs.first().map(|r| r.clips.len()).unwrap_or(0);
    let is_surfel = rep.surfel_count > 0;

    Ok(PipelineJobOutput {
        bundle,
        dissect_ms,
        compile_ms,
        raw_input_bytes: raw_bytes,
        vxc_bytes,
        frames: 0,
        active_voxels: if is_surfel { 0 } else { rep.active_voxels },
        surfel_count: rep.surfel_count,
        surfel_vram_bytes: rep.surfel_vram_bytes,
        clip_count,
        representation: if is_surfel {
            "surfel".into()
        } else {
            "sparse_voxel".into()
        },
        occupancy_pct: if is_surfel {
            rep.surfel_coverage_ratio * 100.0
        } else {
            rep.occupancy_ratio * 100.0
        },
        resolution: format!(
            "{}x{}x{}",
            rep.brick_dims[0], rep.brick_dims[1], rep.brick_dims[2]
        ),
        pre_encoded_vxc: true,
    })
}
