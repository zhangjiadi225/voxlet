use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgba, RgbaImage};
use voxlet_compiler::{
    bake_mesh_file_to_outputs, compile_scene_file, dissect_actions_to_pack, dissect_dir_to_pack,
    dissect_layers_to_pack, dissect_spritesheet_to_pack, load_asset_pack, parse_clip_specs,
    validate_asset_pack, validate_world_bundle, DissectActionsOptions, DissectSpriteOptions,
    LayerSpec, SpriteActionInput, SpriteAlignMode,
};
use voxlet_format::{
    ActorBehavior, SceneActorSpec, SurfaceMode, VoxletLimits, VoxletWorldBundle, VXPACK_MAGIC,
};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;
use voxlet_sim::VoxletSimulation;

fn print_usage() {
    eprintln!(
        "Voxlet CLI v{} — Domain-Agnostic Rust + wgpu Hybrid Pixel Engine Toolchain\n\
         Usage:\n\
         \x20 voxlet dissect-sprite <image> --out-pack <dir> [--out-scene <dir> --id <name> --grid CxR | --auto-slice | --manifest <meta.json> --target-height 128 --world-height 24 --clips \"idle:0-3,...\" --fps 6 --stride 1 --max-frames <N> --align auto|union|per-frame --bg-tolerance 38]\n\
         \x20 voxlet dissect-sprite --action <clip_id>:<src1[,src2...]>[:<manifest.json>] ... --out-pack <dir> [--out-scene <dir> --id <name> --target-height 128 --world-height 24 --fps 6 --stride 1 --max-frames <N> --align auto|union|per-frame --bg-tolerance 38]\n\
         \x20 voxlet dissect-sprite --from-dir <dir> [--states s1,s2,...] --out-pack <dir> [--out-scene <dir> --id <name> --target-height 128 --world-height 24 --fps 2 --align auto|union|per-frame --bg-tolerance 38]\n\
         \x20 voxlet dissect-layers --layer <name:path:y:z:h[:sway]> ... --out-pack <dir> --out-scene <dir> [--id <name> --bg-tolerance 38]\n\
         \x20 voxlet bake-mesh <model.glb|model.obj> --out-pack <pack.vxpack> [--out-scene <scene.vxc> --id <name> --resolution 128]\n\
         \x20 voxlet pack-build <pack.json | pack_dir> --out <pack.vxpack>\n\
         \x20 voxlet build <scene.json> --out <bundle.vxc>\n\
         \x20 voxlet check <pack.json | pack.vxpack | scene.json | bundle.vxc>\n\
         \x20 voxlet render-qa <bundle.vxc | scene.json> --out <dir> [--width 1280 --height 640 --upscale 2 --preset <id> --clip <clip_id> --gif-frames 16 --gif-width 720 --gif-height 400 --gif-step-ms 650 --gif-delay-ms 120 --seek-ms 2200 --tour]\n\
         \x20 voxlet bench <bundle.vxc | scene.json> [--actors 820 --frames 180 --width 1920 --height 1080 --upscale 2]\n\
         \x20 voxlet batch <manifest.json> --out <dir> [--jobs <N>] [--render-qa] [--qa-size 360] [--bench-frames 60] [--upscale 2]",
        env!("CARGO_PKG_VERSION")
    );
}

fn load_or_compile_world(path_str: &str) -> Result<VoxletWorldBundle, String> {
    let path = Path::new(path_str);
    let bytes = fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    if bytes.starts_with(b"VXC1") {
        VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default())
            .map_err(|e| format!("failed to decode .vxc: {e}"))
    } else {
        compile_scene_file(path, &VoxletLimits::default()).map_err(|e| e.to_string())
    }
}

fn is_asset_pack_target(path: &Path) -> Result<bool, String> {
    if path.is_dir() {
        return Ok(path.join("pack.json").exists());
    }
    let bytes = fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    if bytes.starts_with(&VXPACK_MAGIC) {
        return Ok(true);
    }
    if bytes.starts_with(b"VXC1") {
        return Ok(false);
    }
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if file_name == "pack.json" || file_name.ends_with(".pack.json") {
        return Ok(true);
    }
    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&bytes) {
        if val.get("world_ops").is_some() || val.get("environment").is_some() {
            return Ok(false);
        }
        if val.get("rigs").is_some() || val.get("bricks").is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn parse_align_mode(s: &str) -> Result<SpriteAlignMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "auto" => Ok(SpriteAlignMode::Auto),
        "union" => Ok(SpriteAlignMode::Union),
        "per-frame" | "per_frame" | "perframe" => Ok(SpriteAlignMode::PerFrame),
        other => Err(format!(
            "invalid --align '{other}', expected auto, union, or per-frame"
        )),
    }
}

fn parse_action_spec(spec: &str) -> Result<SpriteActionInput, String> {
    let (clip_id, rest) = spec
        .split_once(':')
        .ok_or_else(|| format!("invalid --action '{spec}', expected clip_id:src1[,src2...][:manifest.json]"))?;
    let clip_id = clip_id.trim();
    if clip_id.is_empty() {
        return Err(format!("empty clip_id in --action '{spec}'"));
    }
    let (sources_part, manifest_path) = if let Some((left, right)) = rest.rsplit_once(':') {
        if right.trim().to_ascii_lowercase().ends_with(".json") && !left.is_empty() {
            (left, Some(PathBuf::from(right.trim())))
        } else {
            (rest, None)
        }
    } else {
        (rest, None)
    };
    let sources: Vec<PathBuf> = sources_part
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    if sources.is_empty() {
        return Err(format!("no source images in --action '{spec}'"));
    }
    Ok(SpriteActionInput {
        clip_id: clip_id.to_string(),
        sources,
        manifest_path,
        grid: None,
        fps: None,
    })
}

fn cmd_dissect_sprite(args: &[String]) -> Result<(), String> {
    let mut image_path: Option<PathBuf> = None;
    let mut from_dir: Option<PathBuf> = None;
    let mut states_str: Option<String> = None;
    let mut actions: Vec<SpriteActionInput> = Vec::new();
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut id: String = "sprite".into();
    let mut grid: Option<(u32, u32)> = None;
    let mut auto_slice = false;
    let mut target_height: u32 = 128;
    let mut world_height_voxels: f32 = 24.0;
    let mut clips_str: Option<String> = None;
    let mut fps: f32 = 6.0;
    let mut stride: usize = 1;
    let mut max_frames: Option<usize> = None;
    let mut align: SpriteAlignMode = SpriteAlignMode::Auto;
    let mut bg_tolerance: f32 = 38.0;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-pack" => {
                i += 1;
                out_pack = Some(PathBuf::from(args.get(i).ok_or("missing --out-pack dir")?));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(args.get(i).ok_or("missing --out-scene dir")?));
            }
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--action" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("missing --action clip_id:src1[,src2...][:manifest.json]")?;
                actions.push(parse_action_spec(spec)?);
            }
            "--from-dir" => {
                i += 1;
                from_dir = Some(PathBuf::from(args.get(i).ok_or("missing --from-dir <dir>")?));
            }
            "--states" => {
                i += 1;
                states_str = Some(args.get(i).ok_or("missing --states s1,s2,...")?.to_string());
            }
            "--manifest" => {
                i += 1;
                manifest_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing --manifest <meta.json>")?,
                ));
            }
            "--grid" => {
                i += 1;
                let g = args.get(i).ok_or("missing --grid CxR")?;
                let (cs, rs) = g
                    .split_once('x')
                    .or_else(|| g.split_once('X'))
                    .ok_or("invalid --grid, expected CxR (e.g. 4x4)")?;
                let cols: u32 = cs.parse().map_err(|_| "invalid grid cols")?;
                let rows: u32 = rs.parse().map_err(|_| "invalid grid rows")?;
                grid = Some((cols, rows));
            }
            "--auto-slice" => {
                auto_slice = true;
            }
            "--target-height" => {
                i += 1;
                target_height = args
                    .get(i)
                    .ok_or("missing --target-height")?
                    .parse()
                    .map_err(|_| "invalid --target-height")?;
            }
            "--world-height" => {
                i += 1;
                world_height_voxels = args
                    .get(i)
                    .ok_or("missing --world-height")?
                    .parse()
                    .map_err(|_| "invalid --world-height")?;
            }
            "--clips" => {
                i += 1;
                clips_str = Some(args.get(i).ok_or("missing --clips")?.to_string());
            }
            "--fps" => {
                i += 1;
                fps = args
                    .get(i)
                    .ok_or("missing --fps")?
                    .parse()
                    .map_err(|_| "invalid --fps")?;
            }
            "--stride" => {
                i += 1;
                stride = args
                    .get(i)
                    .ok_or("missing --stride")?
                    .parse()
                    .map_err(|_| "invalid --stride")?;
            }
            "--max-frames" => {
                i += 1;
                max_frames = Some(
                    args.get(i)
                        .ok_or("missing --max-frames")?
                        .parse()
                        .map_err(|_| "invalid --max-frames")?,
                );
            }
            "--align" => {
                i += 1;
                align = parse_align_mode(args.get(i).ok_or("missing --align")?)?;
            }
            "--bg-tolerance" => {
                i += 1;
                bg_tolerance = args
                    .get(i)
                    .ok_or("missing --bg-tolerance")?
                    .parse()
                    .map_err(|_| "invalid --bg-tolerance")?;
            }
            other if !other.starts_with('-') => {
                image_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let pack_dir = out_pack.ok_or("--out-pack <dir> is required")?;
    let t0 = Instant::now();

    let rep = if !actions.is_empty() {
        dissect_actions_to_pack(
            &pack_dir,
            out_scene.as_deref(),
            &DissectActionsOptions {
                id: id.clone(),
                actions,
                target_height,
                world_height_voxels,
                default_fps: fps,
                output_fps: None,
                max_frames_per_action: max_frames,
                stride,
                bg_tolerance,
                align,
            },
        )
        .map_err(|e| e.to_string())?
    } else if let Some(dir) = from_dir {
        let states_filter: Option<Vec<String>> = states_str.map(|s| {
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        });
        dissect_dir_to_pack(
            &dir,
            states_filter.as_deref(),
            &pack_dir,
            out_scene.as_deref(),
            &DissectSpriteOptions {
                id: id.clone(),
                target_height,
                world_height_voxels,
                fps,
                bg_tolerance,
                align,
                ..DissectSpriteOptions::default()
            },
        )
        .map_err(|e| e.to_string())?
    } else {
        let img = image_path.ok_or("missing <image> path (or --action / --from-dir)")?;
        let clips = if let Some(cs) = clips_str {
            parse_clip_specs(&cs)?
        } else {
            Vec::new()
        };
        dissect_spritesheet_to_pack(
            &img,
            &pack_dir,
            out_scene.as_deref(),
            &DissectSpriteOptions {
                id: id.clone(),
                grid,
                auto_slice,
                target_height,
                clips,
                fps,
                bg_tolerance,
                world_height_voxels,
                max_frames_per_action: max_frames,
                stride,
                align,
                manifest_path,
            },
        )
        .map_err(|e| e.to_string())?
    };

    println!(
        "Dissected '{id}' spritesheet -> {} in {:.1} ms\n  frames: {} ({}x{} RGBA8 lossless), bg_key: {:?}, clips: [{}]",
        pack_dir.display(),
        t0.elapsed().as_secs_f64() * 1000.0,
        rep.frame_count,
        rep.frame_size[0],
        rep.frame_size[1],
        rep.detected_bg_rgb,
        rep.clip_ids.join(", ")
    );
    Ok(())
}

fn cmd_dissect_layers(args: &[String]) -> Result<(), String> {
    let mut id = "layered".to_string();
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut bg_tolerance: f32 = 38.0;
    let mut layers: Vec<LayerSpec> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--out-pack" => {
                i += 1;
                out_pack = Some(PathBuf::from(args.get(i).ok_or("missing --out-pack")?));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(args.get(i).ok_or("missing --out-scene")?));
            }
            "--bg-tolerance" => {
                i += 1;
                bg_tolerance = args
                    .get(i)
                    .ok_or("missing --bg-tolerance")?
                    .parse()
                    .map_err(|_| "invalid --bg-tolerance")?;
            }
            "--layer" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("missing --layer name:path:y:z:h[:sway]")?;
                let parts: Vec<&str> = spec.split(':').collect();
                if parts.len() < 5 {
                    return Err(format!(
                        "invalid --layer '{spec}', expected name:path:y:z:h[:sway]"
                    ));
                }
                layers.push(LayerSpec {
                    name: parts[0].into(),
                    image_path: parts[1].into(),
                    y_depth: parts[2].parse().map_err(|_| "invalid layer y")?,
                    z_base: parts[3].parse().map_err(|_| "invalid layer z")?,
                    height_voxels: parts[4].parse().map_err(|_| "invalid layer height")?,
                    roll_sway_rad: parts
                        .get(5)
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.0),
                });
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let pack_dir = out_pack.ok_or("--out-pack <dir> is required")?;
    let scene_dir = out_scene.ok_or("--out-scene <dir> is required")?;
    if layers.is_empty() {
        return Err("at least one --layer is required".into());
    }
    dissect_layers_to_pack(&id, &layers, &pack_dir, &scene_dir, bg_tolerance)
        .map_err(|e| e.to_string())?;
    println!(
        "Dissected {} 2.5D true-color layers -> {} & {}",
        layers.len(),
        pack_dir.display(),
        scene_dir.display()
    );
    Ok(())
}

fn cmd_bake_mesh(args: &[String]) -> Result<(), String> {
    let mut mesh_path: Option<PathBuf> = None;
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut id = "baked_mesh".to_string();
    let mut resolution: u16 = 128;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-pack" | "-o" => {
                i += 1;
                out_pack = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-pack <pack.vxpack>")?,
                ));
            }
            "--out-scene" => {
                i += 1;
                out_scene = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-scene <scene.vxc>")?,
                ));
            }
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--resolution" | "--res" => {
                i += 1;
                resolution = args
                    .get(i)
                    .ok_or("missing --resolution")?
                    .parse()
                    .map_err(|_| "invalid --resolution")?;
            }
            other if !other.starts_with('-') => {
                mesh_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let mp = mesh_path.ok_or("missing <model.glb|model.obj>")?;
    let op = out_pack.ok_or("--out-pack <pack.vxpack> is required")?;
    let t0 = Instant::now();
    let rep = bake_mesh_file_to_outputs(&mp, &op, out_scene.as_deref(), &id, resolution)
        .map_err(|e| e.to_string())?;

    println!(
        "Baked sparse surface '{}' -> {} in {:.1} ms\n  dims: {:?}, macro grid: {:?}, occupied 8^3 blocks: {}/{} ({:.1}%), active surface voxels: {}",
        id,
        op.display(),
        t0.elapsed().as_secs_f64() * 1000.0,
        rep.brick_dims,
        rep.macro_grid_dims,
        rep.occupied_blocks,
        rep.total_blocks,
        rep.occupancy_ratio * 100.0,
        rep.active_voxels
    );
    Ok(())
}

fn cmd_pack_build(args: &[String]) -> Result<(), String> {
    let mut source: Option<PathBuf> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing path after --out")?,
                ));
            }
            other if !other.starts_with('-') => {
                source = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let src = source.ok_or("missing <pack.json | pack_dir>")?;
    let out = out_path.ok_or("--out <pack.vxpack> is required")?;
    let t0 = Instant::now();
    let limits = VoxletLimits::default();
    let pack = load_asset_pack(&src, &limits).map_err(|e| e.to_string())?;
    let report = validate_asset_pack(&pack, &limits);
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    if !report.is_valid() {
        return Err(format!(
            "asset pack validation failed with {} error(s):\n  {}",
            report.errors.len(),
            report.errors.join("\n  ")
        ));
    }

    let encoded = pack.encode_vxpack().map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    fs::write(&out, &encoded).map_err(|e| format!("failed to write '{}': {e}", out.display()))?;

    println!(
        "Built Asset Pack '{}' v{} -> {} ({:.1} KB LZ4 .vxpack in {:.1} ms)\n  bricks: {}, 2.5D cards: {}, rigs: {}",
        pack.meta.name,
        pack.meta.version,
        out.display(),
        encoded.len() as f64 / 1024.0,
        t0.elapsed().as_secs_f64() * 1000.0,
        pack.bricks.len(),
        pack.cards.len(),
        pack.rigs.len(),
    );
    Ok(())
}

fn cmd_build(args: &[String]) -> Result<(), String> {
    let mut source: Option<String> = None;
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing path after --out")?,
                ));
            }
            other if !other.starts_with('-') => {
                source = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let src = source.ok_or("missing <scene.json> input path")?;
    let out = out_path.ok_or("--out <bundle.vxc> is required")?;
    let t0 = Instant::now();
    let bundle = load_or_compile_world(&src)?;
    let report = validate_world_bundle(&bundle, &VoxletLimits::default());
    for w in &report.warnings {
        eprintln!("warning: {w}");
    }
    if !report.is_valid() {
        return Err(format!(
            "validation failed with {} error(s):\n  {}",
            report.errors.len(),
            report.errors.join("\n  ")
        ));
    }

    let encoded = bundle.encode_vxc().map_err(|e| e.to_string())?;
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    fs::write(&out, &encoded).map_err(|e| format!("failed to write '{}': {e}", out.display()))?;

    println!(
        "Built Scene '{}' -> {} ({:.1} KB LZ4 .vxc in {:.1} ms)\n  chunks: {}, dynamic bricks: {}, 2.5D cards: {} ({} placed), actors: {}, director cues: {}",
        bundle.meta.title,
        out.display(),
        encoded.len() as f64 / 1024.0,
        t0.elapsed().as_secs_f64() * 1000.0,
        bundle.chunks.len(),
        bundle.bricks.len(),
        bundle.cards.len(),
        bundle.placed_cards.len(),
        bundle.actors.len(),
        bundle.director_cues.len(),
    );
    Ok(())
}

fn cmd_check(args: &[String]) -> Result<(), String> {
    let target = args
        .first()
        .ok_or("missing <pack.json | pack.vxpack | scene.json | bundle.vxc>")?;
    let path = Path::new(target);
    let limits = VoxletLimits::default();

    if is_asset_pack_target(path)? {
        let pack = load_asset_pack(path, &limits).map_err(|e| e.to_string())?;
        let report = validate_asset_pack(&pack, &limits);
        for w in &report.warnings {
            println!("WARN: {w}");
        }
        if !report.is_valid() {
            for err in &report.errors {
                eprintln!("ERROR: {err}");
            }
            return Err(format!("check failed ({} errors)", report.errors.len()));
        }
        println!(
            "OK: Asset Pack '{}' v{} passed all structural, IK/loop-continuity, and VoxletLimits checks (bricks={}, cards={}, rigs={}).",
            pack.meta.id,
            pack.meta.version,
            pack.bricks.len(),
            pack.cards.len(),
            pack.rigs.len()
        );
        return Ok(());
    }

    let bundle = load_or_compile_world(target)?;
    let report = validate_world_bundle(&bundle, &limits);
    for w in &report.warnings {
        println!("WARN: {w}");
    }
    if !report.is_valid() {
        for err in &report.errors {
            eprintln!("ERROR: {err}");
        }
        return Err(format!("check failed ({} errors)", report.errors.len()));
    }
    println!(
        "OK: Scene '{}' passed all structural, IK/loop-continuity, and VoxletLimits checks (chunks={}, bricks={}, actors={}).",
        bundle.meta.id,
        bundle.chunks.len(),
        bundle.bricks.len(),
        bundle.actors.len()
    );
    Ok(())
}

fn cmd_render_qa(args: &[String]) -> Result<(), String> {
    let mut input: Option<String> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut width: u32 = 1280;
    let mut height: u32 = 640;
    let mut upscale: u32 = 2;
    let mut gif_frames: u32 = 16;
    let mut gif_width: Option<u32> = None;
    let mut gif_height: Option<u32> = None;
    let mut gif_step_ms: f32 = 650.0;
    let mut gif_delay_ms: u32 = 120;
    let mut seek_ms: u64 = 2200;
    let mut tour_gif: bool = false;
    let mut shatter_gif: bool = false;
    let mut implode_gif: bool = false;
    let mut override_clip: Option<String> = None;
    let mut override_preset: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--preset" => {
                i += 1;
                override_preset = Some(
                    args.get(i)
                        .ok_or("missing --preset <preset_id>")?
                        .to_string(),
                );
            }
            "--clip" => {
                i += 1;
                override_clip = Some(
                    args.get(i)
                        .ok_or("missing --clip <clip_id>")?
                        .to_string(),
                );
            }
            "--out" | "-o" => {
                i += 1;
                out_dir = Some(PathBuf::from(args.get(i).ok_or("missing --out dir")?));
            }
            "--width" => {
                i += 1;
                width = args
                    .get(i)
                    .ok_or("missing --width")?
                    .parse()
                    .map_err(|_| "invalid --width")?;
            }
            "--height" => {
                i += 1;
                height = args
                    .get(i)
                    .ok_or("missing --height")?
                    .parse()
                    .map_err(|_| "invalid --height")?;
            }
            "--upscale" => {
                i += 1;
                upscale = args
                    .get(i)
                    .ok_or("missing --upscale")?
                    .parse()
                    .map_err(|_| "invalid --upscale")?;
            }
            "--gif-frames" => {
                i += 1;
                gif_frames = args
                    .get(i)
                    .ok_or("missing --gif-frames")?
                    .parse()
                    .map_err(|_| "invalid --gif-frames")?;
            }
            "--gif-width" => {
                i += 1;
                gif_width = Some(
                    args.get(i)
                        .ok_or("missing --gif-width")?
                        .parse()
                        .map_err(|_| "invalid --gif-width")?,
                );
            }
            "--gif-height" => {
                i += 1;
                gif_height = Some(
                    args.get(i)
                        .ok_or("missing --gif-height")?
                        .parse()
                        .map_err(|_| "invalid --gif-height")?,
                );
            }
            "--gif-step-ms" => {
                i += 1;
                gif_step_ms = args
                    .get(i)
                    .ok_or("missing --gif-step-ms")?
                    .parse()
                    .map_err(|_| "invalid --gif-step-ms")?;
            }
            "--gif-delay-ms" => {
                i += 1;
                gif_delay_ms = args
                    .get(i)
                    .ok_or("missing --gif-delay-ms")?
                    .parse()
                    .map_err(|_| "invalid --gif-delay-ms")?;
            }
            "--seek-ms" => {
                i += 1;
                seek_ms = args
                    .get(i)
                    .ok_or("missing --seek-ms")?
                    .parse()
                    .map_err(|_| "invalid --seek-ms")?;
            }
            "--tour" => {
                tour_gif = true;
            }
            "--shatter" => {
                shatter_gif = true;
            }
            "--implode" => {
                implode_gif = true;
            }
            other if !other.starts_with('-') => {
                input = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let source = input.ok_or("missing <bundle.vxc | scene.json> input path")?;
    let out = out_dir.ok_or("--out <dir> is required")?;
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;

    let t_start = Instant::now();
    let bundle = load_or_compile_world(&source)?;
    let mut renderer =
        VoxletGpuRenderer::new_headless(upscale).map_err(|e| format!("wgpu init error: {e}"))?;
    renderer.upload_bundle(&bundle);

    let mut sim = VoxletSimulation::new(bundle.clone());
    if let Some(cid) = &override_clip {
        sim.apply_packet(HostPacket::PlayActorClip {
            actor_id: "*".into(),
            clip_id: cid.clone(),
        });
    }

    // 1. Wide Overview (or explicit --preset) — Daylight
    let selected_preset = if let Some(pid) = &override_preset {
        Some(
            bundle
                .camera_presets
                .iter()
                .find(|p| p.id == *pid)
                .ok_or_else(|| format!("camera preset '{pid}' not found in scene"))?,
        )
    } else {
        bundle
            .camera_presets
            .iter()
            .find(|p| p.id.contains("overview"))
            .or_else(|| bundle.camera_presets.last())
    };
    if let Some(p) = selected_preset {
        sim.camera = p.into();
    }
    sim.reset_and_seek(seek_ms);
    let snap_day = sim.evaluate_snapshot();
    let (rgba_day, stats_day) = renderer
        .render_rgba8_frame(&bundle, &snap_day, width, height)
        .map_err(|e| e.to_string())?;
    let day_path = out.join("scroll-day.png");
    RgbaImage::from_raw(width, height, rgba_day)
        .ok_or("failed to wrap RGBA image")?
        .save(&day_path)
        .map_err(|e| e.to_string())?;

    // 2. Night / Emissive Lighting Pass
    sim.apply_packet(HostPacket::SetNightBlend { value: 0.92 });
    let snap_night = sim.evaluate_snapshot();
    let (rgba_night, _) = renderer
        .render_rgba8_frame(&bundle, &snap_night, width, height)
        .map_err(|e| e.to_string())?;
    let night_path = out.join("scroll-night.png");
    RgbaImage::from_raw(width, height, rgba_night)
        .ok_or("failed to wrap night image")?
        .save(&night_path)
        .map_err(|e| e.to_string())?;

    // 3. 4-Panel Choreography Contact Sheet (uses --preset or primary focus preset)
    sim.apply_packet(HostPacket::SetNightBlend { value: 0.0 });
    if let Some(p) = selected_preset.or_else(|| bundle.camera_presets.first()) {
        sim.camera = p.into();
    }
    let panel_w = 640u32;
    let panel_h = 420u32;
    let mut strip = RgbaImage::new(panel_w * 2, panel_h * 2);
    let beat_timestamps_ms = [200u64, 2300u64, 6700u64, 12100u64];

    for (bi, &ts) in beat_timestamps_ms.iter().enumerate() {
        sim.reset_and_seek(ts);
        let snap = sim.evaluate_snapshot();
        let (rgba, _) = renderer
            .render_rgba8_frame(&bundle, &snap, panel_w, panel_h)
            .map_err(|e| e.to_string())?;
        let panel = RgbaImage::from_raw(panel_w, panel_h, rgba).unwrap();
        let ox = ((bi as u32) % 2) * panel_w;
        let oy = ((bi as u32) / 2) * panel_h;
        for y in 0..panel_h {
            for x in 0..panel_w {
                strip.put_pixel(ox + x, oy + y, *panel.get_pixel(x, y));
            }
        }
    }
    let strip_path = out.join("choreography-4panel.png");
    strip.save(&strip_path).map_err(|e| e.to_string())?;

    // 4. Deterministic GPU-Rendered Animated GIF
    let gif_path = out.join("living-scroll.gif");
    if gif_frames > 0 {
        let gw = gif_width.unwrap_or(720);
        let gh = gif_height.unwrap_or(400);
        let gif_file = fs::File::create(&gif_path).map_err(|e| e.to_string())?;
        let mut enc = GifEncoder::new_with_speed(gif_file, 10);
        enc.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;

        sim.apply_packet(HostPacket::SetTourPlaying { playing: tour_gif });
        sim.reset_and_seek(if tour_gif { 0 } else { 1200 });
        if implode_gif {
            sim.apply_packet(HostPacket::TriggerImplode);
        } else if shatter_gif {
            sim.apply_packet(HostPacket::TriggerShatter);
        }
        for fi in 0..gif_frames {
            let snap = if fi == 0 && (tour_gif || shatter_gif || implode_gif) {
                sim.evaluate_snapshot()
            } else {
                sim.step(gif_step_ms)
            };
            let (rgba, _) = renderer
                .render_rgba8_frame(&bundle, &snap, gw, gh)
                .map_err(|e| e.to_string())?;
            let img = RgbaImage::from_raw(gw, gh, rgba).unwrap();
            let frame =
                Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(gif_delay_ms, 1));
            enc.encode_frame(frame).map_err(|e| e.to_string())?;
        }
    }

    println!(
        "GPU QA Render complete in {:.1} ms (virtual pixel grid {}x{}, visible chunks {}/{}, OBB bricks {}, 2.5D cards {}):\n  - {}\n  - {}\n  - {}\n  - {}",
        t_start.elapsed().as_secs_f64() * 1000.0,
        stats_day.virtual_width,
        stats_day.virtual_height,
        stats_day.visible_chunks,
        stats_day.total_chunks,
        stats_day.brick_instances,
        stats_day.card_instances,
        day_path.display(),
        night_path.display(),
        strip_path.display(),
        gif_path.display(),
    );
    Ok(())
}

fn cmd_bench(args: &[String]) -> Result<(), String> {
    let mut input: Option<String> = None;
    let mut target_actors: usize = 820;
    let mut frames: usize = 180;
    let mut width: u32 = 1920;
    let mut height: u32 = 1080;
    let mut upscale: u32 = 2;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--upscale" => {
                i += 1;
                upscale = args
                    .get(i)
                    .ok_or("missing --upscale")?
                    .parse()
                    .map_err(|_| "invalid --upscale")?;
            }
            "--actors" => {
                i += 1;
                target_actors = args
                    .get(i)
                    .ok_or("missing --actors")?
                    .parse()
                    .map_err(|_| "invalid --actors")?;
            }
            "--frames" => {
                i += 1;
                frames = args
                    .get(i)
                    .ok_or("missing --frames")?
                    .parse()
                    .map_err(|_| "invalid --frames")?;
            }
            "--width" => {
                i += 1;
                width = args
                    .get(i)
                    .ok_or("missing --width")?
                    .parse()
                    .map_err(|_| "invalid --width")?;
            }
            "--height" => {
                i += 1;
                height = args
                    .get(i)
                    .ok_or("missing --height")?
                    .parse()
                    .map_err(|_| "invalid --height")?;
            }
            other if !other.starts_with('-') => {
                input = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let src = input.ok_or("missing <bundle.vxc | scene.json> input path")?;
    let mut bundle = load_or_compile_world(&src)?;

    // Generically clone land/elevated spline-patrolling actors from the scene up to `target_actors`
    let templates: Vec<SceneActorSpec> = bundle
        .actors
        .iter()
        .filter(|a| {
            matches!(a.behavior, ActorBehavior::SplinePatrol { .. })
                && a.surface_mode != SurfaceMode::WaterBuoyant
        })
        .cloned()
        .collect();

    if !templates.is_empty() {
        while bundle.actors.len() < target_actors {
            let idx = bundle.actors.len();
            let mut cloned = templates[idx % templates.len()].clone();
            cloned.id = format!("bench_actor_{idx}");
            cloned.outline_group = (200 + (idx % 60000)) as u16;
            if let ActorBehavior::SplinePatrol {
                ref mut speed_vps,
                ref mut initial_progress_u,
                ref mut lateral_offset,
                ref mut stops,
                ..
            } = cloned.behavior
            {
                *speed_vps = 5.0 + (idx % 5) as f32 * 0.6;
                *initial_progress_u = ((idx * 37) % 1000) as f32 / 1000.0;
                *lateral_offset = ((idx % 5) as f32 - 2.0) * 0.9;
                stops.clear();
            }
            bundle.actors.push(cloned);
        }
    }

    let mut renderer = VoxletGpuRenderer::new_headless(upscale).map_err(|e| e.to_string())?;
    renderer.upload_bundle(&bundle);
    let out_tex = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench-target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let mut sim = VoxletSimulation::new(bundle.clone());
    for _ in 0..8 {
        let snap = sim.step(16.667);
        let _ = renderer.render_to_view(&bundle, &snap, &out_view, width, height);
    }
    renderer.device.poll(wgpu::Maintain::Wait);

    let mut sim_times_ms = Vec::with_capacity(frames);
    let mut total_frame_times_ms = Vec::with_capacity(frames);
    let mut last_stats = None;

    for _ in 0..frames {
        let t0 = Instant::now();
        let snap = sim.step(16.667);
        let sim_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let stats = renderer.render_to_view(&bundle, &snap, &out_view, width, height);
        renderer.device.poll(wgpu::Maintain::Wait);
        let total_ms = t0.elapsed().as_secs_f64() * 1000.0;

        sim_times_ms.push(sim_ms);
        total_frame_times_ms.push(total_ms);
        last_stats = Some(stats);
    }

    sim_times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    total_frame_times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let p50_sim = sim_times_ms[frames / 2];
    let p95_sim = sim_times_ms[(frames * 95) / 100];
    let p50_tot = total_frame_times_ms[frames / 2];
    let p95_tot = total_frame_times_ms[(frames * 95) / 100];
    let st = last_stats.unwrap();

    println!(
        "=== Voxlet Scale Benchmark ({width}x{height}, {} rigged actors, {} dynamic OBB bricks/frame) ===\n  \
         Simulation + IK + Crowd AI : p50 = {:.3} ms | p95 = {:.3} ms\n  \
         Total Sim + GPU Sync Frame : p50 = {:.3} ms ({:.0} FPS) | p95 = {:.3} ms ({:.0} FPS)\n  \
         GPU Draw Batching          : {} visible chunks + 1 instanced OBB draw ({} bricks) + 1 instanced card draw ({} cards)",
        bundle.actors.len(),
        st.brick_instances,
        p50_sim,
        p95_sim,
        p50_tot,
        1000.0 / p50_tot.max(0.01),
        p95_tot,
        1000.0 / p95_tot.max(0.01),
        st.visible_chunks,
        st.brick_instances,
        st.card_instances,
    );
    Ok(())
}

#[derive(Clone)]
struct BatchJobResult {
    id: String,
    kind: String,
    label: String,
    license: String,
    dissect_ms: f64,
    compile_ms: f64,
    check_ok: bool,
    raw_input_bytes: u64,
    vxc_bytes: u64,
    frames: usize,
    active_voxels: usize,
    occupancy_pct: f32,
    resolution: String,
    vxc_path: PathBuf,
    gpu_p50_ms: f64,
    gpu_p95_ms: f64,
    fps_p50: f64,
    fps_p95: f64,
    error: Option<String>,
}

fn dir_or_file_size(path: &Path) -> u64 {
    if let Ok(meta) = fs::metadata(path) {
        if meta.is_file() {
            return meta.len();
        }
        if meta.is_dir() {
            let mut sum = 0u64;
            if let Ok(rd) = fs::read_dir(path) {
                for entry in rd.flatten() {
                    sum += dir_or_file_size(&entry.path());
                }
            }
            return sum;
        }
    }
    0
}

fn resolve_job_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

fn run_single_batch_job(
    job: &serde_json::Value,
    base_dir: &Path,
    out_dir: &Path,
    limits: &VoxletLimits,
) -> BatchJobResult {
    let id = job["id"].as_str().unwrap_or("unnamed").to_string();
    let kind = job["kind"].as_str().unwrap_or("unknown").to_string();
    let label = job["label"].as_str().unwrap_or(&id).to_string();
    let license = job["license"].as_str().unwrap_or("—").to_string();
    let vxc_path = out_dir.join("bundles").join(format!("{id}.vxc"));
    let pack_dir = out_dir.join("packs").join(&id);
    let scene_dir = out_dir.join("scenes").join(&id);

    let mut res = BatchJobResult {
        id: id.clone(),
        kind: kind.clone(),
        label,
        license,
        dissect_ms: 0.0,
        compile_ms: 0.0,
        check_ok: false,
        raw_input_bytes: 0,
        vxc_bytes: 0,
        frames: 0,
        active_voxels: 0,
        occupancy_pct: 0.0,
        resolution: String::new(),
        vxc_path: vxc_path.clone(),
        gpu_p50_ms: 0.0,
        gpu_p95_ms: 0.0,
        fps_p50: 0.0,
        fps_p95: 0.0,
        error: None,
    };

    let t_dissect = Instant::now();
    let job_outcome: Result<(VoxletWorldBundle, f64), String> = (|| {
        match kind.as_str() {
            "sprite_actions" => {
                let Some(arr) = job["actions"].as_array() else {
                    return Err("missing 'actions' array".into());
                };
                let mut actions = Vec::with_capacity(arr.len());
                for a in arr {
                    let clip_id = a["clip_id"]
                        .as_str()
                        .ok_or("action missing clip_id")?
                        .to_string();
                    let mut sources = Vec::new();
                    if let Some(s_arr) = a["sources"].as_array() {
                        for sv in s_arr {
                            if let Some(s) = sv.as_str() {
                                let p = resolve_job_path(base_dir, s);
                                res.raw_input_bytes += dir_or_file_size(&p);
                                sources.push(p);
                            }
                        }
                    } else if let Some(s) = a["src"].as_str() {
                        let p = resolve_job_path(base_dir, s);
                        res.raw_input_bytes += dir_or_file_size(&p);
                        sources.push(p);
                    }
                    let manifest_path = a["manifest"].as_str().map(|m| {
                        let p = resolve_job_path(base_dir, m);
                        res.raw_input_bytes += dir_or_file_size(&p);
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
                let align = parse_align_mode(job["align"].as_str().unwrap_or("auto"))?;
                let opts = DissectActionsOptions {
                    id: id.clone(),
                    actions,
                    target_height: job["target_height"].as_u64().unwrap_or(160) as u32,
                    world_height_voxels: job["world_height"].as_f64().unwrap_or(28.0) as f32,
                    default_fps: job["fps"].as_f64().unwrap_or(10.0) as f32,
                    output_fps: job["output_fps"].as_f64().map(|v| v as f32),
                    max_frames_per_action: job["max_frames"].as_u64().map(|v| v as usize),
                    stride: job["stride"].as_u64().unwrap_or(1) as usize,
                    bg_tolerance: job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32,
                    align,
                };
                let _ = fs::remove_dir_all(&pack_dir);
                let _ = fs::remove_dir_all(&scene_dir);
                let rep = dissect_actions_to_pack(&pack_dir, Some(scene_dir.as_path()), &opts)
                    .map_err(|e| e.to_string())?;
                res.dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
                res.frames = rep.frame_count;
                res.resolution = format!("{}x{}", rep.frame_size[0], rep.frame_size[1]);

                let t_comp = Instant::now();
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), limits)
                    .map_err(|e| e.to_string())?;
                let c_ms = t_comp.elapsed().as_secs_f64() * 1000.0;
                Ok((bundle, c_ms))
            }
            "sprite_dir" => {
                let dir_str = job["dir"].as_str().ok_or("sprite_dir missing 'dir'")?;
                let src_dir = resolve_job_path(base_dir, dir_str);
                res.raw_input_bytes += dir_or_file_size(&src_dir);
                let states: Option<Vec<String>> = job["states"].as_array().map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                });
                let align = parse_align_mode(job["align"].as_str().unwrap_or("auto"))?;
                let opts = DissectSpriteOptions {
                    id: id.clone(),
                    target_height: job["target_height"].as_u64().unwrap_or(160) as u32,
                    world_height_voxels: job["world_height"].as_f64().unwrap_or(28.0) as f32,
                    fps: job["fps"].as_f64().unwrap_or(2.0) as f32,
                    bg_tolerance: job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32,
                    align,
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
                res.dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
                res.frames = rep.frame_count;
                res.resolution = format!("{}x{}", rep.frame_size[0], rep.frame_size[1]);

                let t_comp = Instant::now();
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), limits)
                    .map_err(|e| e.to_string())?;
                let c_ms = t_comp.elapsed().as_secs_f64() * 1000.0;
                Ok((bundle, c_ms))
            }
            "sprite_sheet" => {
                let src_str = job["src"].as_str().ok_or("sprite_sheet missing 'src'")?;
                let src = resolve_job_path(base_dir, src_str);
                res.raw_input_bytes += dir_or_file_size(&src);
                let manifest_path = job["manifest"].as_str().map(|m| {
                    let p = resolve_job_path(base_dir, m);
                    res.raw_input_bytes += dir_or_file_size(&p);
                    p
                });
                let grid = job["grid"].as_str().and_then(|g| {
                    let (c, r) = g.split_once('x').or_else(|| g.split_once('X'))?;
                    Some((c.trim().parse::<u32>().ok()?, r.trim().parse::<u32>().ok()?))
                });
                let clips = if let Some(cs) = job["clips"].as_str() {
                    parse_clip_specs(cs)?
                } else {
                    Vec::new()
                };
                let opts = DissectSpriteOptions {
                    id: id.clone(),
                    grid,
                    auto_slice: job["auto_slice"].as_bool().unwrap_or(false),
                    target_height: job["target_height"].as_u64().unwrap_or(160) as u32,
                    world_height_voxels: job["world_height"].as_f64().unwrap_or(28.0) as f32,
                    clips,
                    fps: job["fps"].as_f64().unwrap_or(8.0) as f32,
                    bg_tolerance: job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32,
                    manifest_path,
                    stride: job["stride"].as_u64().unwrap_or(1) as usize,
                    max_frames_per_action: job["max_frames"].as_u64().map(|v| v as usize),
                    align: parse_align_mode(job["align"].as_str().unwrap_or("auto"))?,
                };
                let _ = fs::remove_dir_all(&pack_dir);
                let _ = fs::remove_dir_all(&scene_dir);
                let rep = dissect_spritesheet_to_pack(&src, &pack_dir, Some(scene_dir.as_path()), &opts)
                    .map_err(|e| e.to_string())?;
                res.dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
                res.frames = rep.frame_count;
                res.resolution = format!("{}x{}", rep.frame_size[0], rep.frame_size[1]);

                let t_comp = Instant::now();
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), limits)
                    .map_err(|e| e.to_string())?;
                let c_ms = t_comp.elapsed().as_secs_f64() * 1000.0;
                Ok((bundle, c_ms))
            }
            "layers" => {
                let Some(arr) = job["layers"].as_array() else {
                    return Err("layers missing 'layers' array".into());
                };
                let mut specs = Vec::with_capacity(arr.len());
                for lv in arr {
                    let src_str = lv["src"].as_str().ok_or("layer missing 'src'")?;
                    let p = resolve_job_path(base_dir, src_str);
                    res.raw_input_bytes += dir_or_file_size(&p);
                    specs.push(LayerSpec {
                        name: lv["name"].as_str().unwrap_or("layer").to_string(),
                        image_path: p.to_string_lossy().to_string(),
                        y_depth: lv["y"].as_f64().unwrap_or(0.0) as f32,
                        z_base: lv["z"].as_f64().unwrap_or(0.0) as f32,
                        height_voxels: lv["h"].as_f64().unwrap_or(28.0) as f32,
                        roll_sway_rad: lv["sway"].as_f64().unwrap_or(0.0) as f32,
                    });
                }
                let bg_tol = job["bg_tolerance"].as_f64().unwrap_or(38.0) as f32;
                let _ = fs::remove_dir_all(&pack_dir);
                let _ = fs::remove_dir_all(&scene_dir);
                dissect_layers_to_pack(&id, &specs, &pack_dir, &scene_dir, bg_tol)
                    .map_err(|e| e.to_string())?;
                res.dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
                res.frames = specs.len();
                res.resolution = format!("{} layers", specs.len());

                let t_comp = Instant::now();
                let bundle = compile_scene_file(&scene_dir.join("scene.json"), limits)
                    .map_err(|e| e.to_string())?;
                let c_ms = t_comp.elapsed().as_secs_f64() * 1000.0;
                Ok((bundle, c_ms))
            }
            "mesh" => {
                let src_str = job["src"].as_str().ok_or("mesh missing 'src'")?;
                let src = resolve_job_path(base_dir, src_str);
                res.raw_input_bytes += dir_or_file_size(&src);
                let resolution = job["resolution"].as_u64().unwrap_or(128) as u16;
                let pack_out = out_dir.join("packs").join(format!("{id}.vxpack"));
                let rep = bake_mesh_file_to_outputs(&src, &pack_out, Some(&vxc_path), &id, resolution)
                    .map_err(|e| e.to_string())?;
                res.dissect_ms = t_dissect.elapsed().as_secs_f64() * 1000.0;
                res.active_voxels = rep.active_voxels;
                res.occupancy_pct = rep.occupancy_ratio * 100.0;
                res.resolution = format!(
                    "{}x{}x{}",
                    rep.brick_dims[0], rep.brick_dims[1], rep.brick_dims[2]
                );

                let t_comp = Instant::now();
                let bytes = fs::read(&vxc_path).map_err(|e| e.to_string())?;
                res.vxc_bytes = bytes.len() as u64;
                let bundle = VoxletWorldBundle::decode_vxc(&bytes, limits)
                    .map_err(|e| e.to_string())?;
                let c_ms = t_comp.elapsed().as_secs_f64() * 1000.0;
                Ok((bundle, c_ms))
            }
            other => Err(format!("unknown job kind '{other}'")),
        }
    })();

    match job_outcome {
        Ok((bundle, compile_ms)) => {
            res.compile_ms = compile_ms;
            let report = validate_world_bundle(&bundle, limits);
            if !report.is_valid() {
                res.error = Some(format!("validation failed: {:?}", report.errors));
                return res;
            }
            if res.vxc_bytes == 0 {
                match bundle.encode_vxc() {
                    Ok(bytes) => {
                        if let Err(e) = fs::write(&vxc_path, &bytes) {
                            res.error = Some(format!("failed to write vxc: {e}"));
                            return res;
                        }
                        res.vxc_bytes = bytes.len() as u64;
                    }
                    Err(e) => {
                        res.error = Some(format!("failed to encode vxc: {e}"));
                        return res;
                    }
                }
            }
            res.check_ok = true;
        }
        Err(err) => {
            res.error = Some(err);
        }
    }
    res
}

fn build_contact_sheet(tiles: &[(String, RgbaImage)], tile_size: u32, cols: usize) -> RgbaImage {
    let cols = cols.max(1).min(tiles.len().max(1));
    let rows = tiles.len().div_ceil(cols).max(1);
    let pad = 12u32;
    let border = 2u32;
    let cell = tile_size + border * 2;
    let sheet_w = pad + (cols as u32) * (cell + pad);
    let sheet_h = pad + (rows as u32) * (cell + pad);
    let mut sheet = RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([17, 22, 32, 255]));
    let frame_col = Rgba([40, 52, 74, 255]);

    for (idx, (_, img)) in tiles.iter().enumerate() {
        let r = (idx / cols) as u32;
        let c = (idx % cols) as u32;
        let x0 = pad + c * (cell + pad);
        let y0 = pad + r * (cell + pad);
        for y in y0..(y0 + cell) {
            for x in x0..(x0 + cell) {
                sheet.put_pixel(x, y, frame_col);
            }
        }
        let inner_x = x0 + border;
        let inner_y = y0 + border;
        let iw = img.width().min(tile_size);
        let ih = img.height().min(tile_size);
        for y in 0..ih {
            for x in 0..iw {
                sheet.put_pixel(inner_x + x, inner_y + y, *img.get_pixel(x, y));
            }
        }
    }
    sheet
}

fn cmd_batch(args: &[String]) -> Result<(), String> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut num_jobs: usize = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let mut render_qa = false;
    let mut qa_size: u32 = 360;
    let mut bench_frames: usize = 0;
    let mut upscale: u32 = 2;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out" => {
                i += 1;
                out_dir = args.get(i).map(PathBuf::from);
            }
            "--jobs" => {
                i += 1;
                num_jobs = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(num_jobs)
                    .max(1);
            }
            "--render-qa" => {
                render_qa = true;
            }
            "--qa-size" => {
                i += 1;
                qa_size = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(360)
                    .max(64);
            }
            "--bench-frames" => {
                i += 1;
                bench_frames = args.get(i).and_then(|s| s.parse().ok()).unwrap_or(60);
            }
            "--upscale" => {
                i += 1;
                upscale = args
                    .get(i)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(2)
                    .max(1);
            }
            other if !other.starts_with('-') => {
                manifest_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown batch flag '{other}'")),
        }
        i += 1;
    }

    let manifest_path = manifest_path.ok_or("usage: voxlet batch <manifest.json> --out <dir>")?;
    let out_dir = out_dir.ok_or("missing --out <dir>")?;
    let raw_manifest = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read '{}': {e}", manifest_path.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&raw_manifest)
        .map_err(|e| format!("invalid manifest JSON: {e}"))?;
    let jobs = doc["jobs"]
        .as_array()
        .ok_or("manifest JSON missing 'jobs' array")?;
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));

    fs::create_dir_all(out_dir.join("bundles")).map_err(|e| e.to_string())?;
    fs::create_dir_all(out_dir.join("packs")).map_err(|e| e.to_string())?;
    fs::create_dir_all(out_dir.join("scenes")).map_err(|e| e.to_string())?;
    if render_qa {
        fs::create_dir_all(out_dir.join("qa")).map_err(|e| e.to_string())?;
    }

    let limits = VoxletLimits::default();
    let workers = num_jobs.min(jobs.len().max(1));
    println!(
        "=== Voxlet Asset Factory: {} jobs across {workers} CPU thread(s) ===",
        jobs.len()
    );

    let t_cpu = Instant::now();
    let next_idx = AtomicUsize::new(0);
    let results_mu: Mutex<Vec<(usize, BatchJobResult)>> =
        Mutex::new(Vec::with_capacity(jobs.len()));

    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                if idx >= jobs.len() {
                    break;
                }
                let r = run_single_batch_job(&jobs[idx], base_dir, &out_dir, &limits);
                println!(
                    "  [{}/{}] {:<20} ({:<14}) dissect={:7.1}ms compile={:5.1}ms vxc={:6.1}KB {}",
                    idx + 1,
                    jobs.len(),
                    r.id,
                    r.kind,
                    r.dissect_ms,
                    r.compile_ms,
                    r.vxc_bytes as f64 / 1024.0,
                    if r.check_ok {
                        "OK"
                    } else {
                        r.error.as_deref().unwrap_or("ERR")
                    }
                );
                results_mu.lock().unwrap().push((idx, r));
            });
        }
    });

    let cpu_stage_wall_ms = t_cpu.elapsed().as_secs_f64() * 1000.0;
    let mut indexed = results_mu.into_inner().unwrap();
    indexed.sort_by_key(|(idx, _)| *idx);
    let mut results: Vec<BatchJobResult> = indexed.into_iter().map(|(_, r)| r).collect();

    let mut gpu_qa_wall_ms = 0.0f64;
    let mut gpu_bench_wall_ms = 0.0f64;

    if render_qa || bench_frames > 0 {
        let mut renderer_qa = if render_qa {
            Some(VoxletGpuRenderer::new_headless(1).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let mut renderer_bench = if bench_frames > 0 {
            Some(VoxletGpuRenderer::new_headless(upscale).map_err(|e| e.to_string())?)
        } else {
            None
        };

        let mut qa_tiles: Vec<(String, RgbaImage)> = Vec::new();
        if let Some(rend) = renderer_qa.as_mut() {
            let t_qa = Instant::now();
            for r in &results {
                if !r.check_ok {
                    continue;
                }
                let bytes = fs::read(&r.vxc_path).map_err(|e| e.to_string())?;
                let bundle =
                    VoxletWorldBundle::decode_vxc(&bytes, &limits).map_err(|e| e.to_string())?;
                rend.upload_bundle(&bundle);
                let mut sim = VoxletSimulation::new(bundle.clone());
                let snap = if r.kind == "mesh" {
                    sim.evaluate_snapshot()
                } else {
                    sim.step(16.667)
                };
                let (rgba, _) = rend
                    .render_rgba8_frame(&bundle, &snap, qa_size, qa_size)
                    .map_err(|e| e.to_string())?;
                let img = RgbaImage::from_raw(qa_size, qa_size, rgba)
                    .ok_or("QA frame dimension mismatch")?;
                img.save(out_dir.join("qa").join(format!("{}.png", r.id)))
                    .map_err(|e| e.to_string())?;
                qa_tiles.push((r.id.clone(), img));
            }
            if !qa_tiles.is_empty() {
                let cols = if qa_tiles.len() <= 4 {
                    qa_tiles.len()
                } else if qa_tiles.len() == 9 {
                    3
                } else {
                    5
                };
                let sheet = build_contact_sheet(&qa_tiles, qa_size, cols);
                sheet
                    .save(out_dir.join("factory-contact-sheet.png"))
                    .map_err(|e| e.to_string())?;
            }
            gpu_qa_wall_ms = t_qa.elapsed().as_secs_f64() * 1000.0;
        }

        if let Some(rend) = renderer_bench.as_mut() {
            let t_bench = Instant::now();
            let bw = 1280u32;
            let bh = 720u32;
            let out_tex = rend.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("batch-bench-target"),
                size: wgpu::Extent3d {
                    width: bw,
                    height: bh,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

            for r in &mut results {
                if !r.check_ok {
                    continue;
                }
                let bytes = fs::read(&r.vxc_path).map_err(|e| e.to_string())?;
                let bundle =
                    VoxletWorldBundle::decode_vxc(&bytes, &limits).map_err(|e| e.to_string())?;
                rend.upload_bundle(&bundle);
                let mut sim = VoxletSimulation::new(bundle.clone());
                for _ in 0..5 {
                    let snap = sim.step(16.667);
                    let _ = rend.render_to_view(&bundle, &snap, &out_view, bw, bh);
                }
                rend.device.poll(wgpu::Maintain::Wait);
                let mut times = Vec::with_capacity(bench_frames);
                for _ in 0..bench_frames {
                    let t0 = Instant::now();
                    let snap = sim.step(16.667);
                    let _ = rend.render_to_view(&bundle, &snap, &out_view, bw, bh);
                    rend.device.poll(wgpu::Maintain::Wait);
                    times.push(t0.elapsed().as_secs_f64() * 1000.0);
                }
                times.sort_by(|a, b| a.partial_cmp(b).unwrap());
                r.gpu_p50_ms = times[bench_frames / 2];
                r.gpu_p95_ms = times[(bench_frames * 95) / 100];
                r.fps_p50 = 1000.0 / r.gpu_p50_ms.max(0.01);
                r.fps_p95 = 1000.0 / r.gpu_p95_ms.max(0.01);
            }
            gpu_bench_wall_ms = t_bench.elapsed().as_secs_f64() * 1000.0;
        }
    }

    let jobs_total = results.len();
    let jobs_passed = results.iter().filter(|r| r.check_ok).count();
    let total_frames: usize = results.iter().map(|r| r.frames).sum();
    let total_voxels: usize = results.iter().map(|r| r.active_voxels).sum();
    let total_raw_bytes: u64 = results.iter().map(|r| r.raw_input_bytes).sum();
    let total_vxc_bytes: u64 = results.iter().map(|r| r.vxc_bytes).sum();
    let total_raw_kb = total_raw_bytes as f64 / 1024.0;
    let total_vxc_kb = total_vxc_bytes as f64 / 1024.0;
    let compression_ratio = if total_raw_bytes > 0 {
        total_vxc_bytes as f64 / total_raw_bytes as f64
    } else {
        0.0
    };
    let assets_per_sec = if cpu_stage_wall_ms > 0.0 {
        (jobs_passed as f64) / (cpu_stage_wall_ms / 1000.0)
    } else {
        0.0
    };

    let jobs_json: Vec<serde_json::Value> = results
        .iter()
        .map(|r| {
            serde_json::json!({
                "id": r.id,
                "kind": r.kind,
                "label": r.label,
                "license": r.license,
                "dissect_ms": r.dissect_ms,
                "compile_ms": r.compile_ms,
                "check_ok": r.check_ok,
                "raw_input_bytes": r.raw_input_bytes,
                "vxc_bytes": r.vxc_bytes,
                "frames": r.frames,
                "active_voxels": r.active_voxels,
                "occupancy_pct": r.occupancy_pct,
                "resolution": r.resolution,
                "gpu_p50_ms": r.gpu_p50_ms,
                "gpu_p95_ms": r.gpu_p95_ms,
                "fps_p50": r.fps_p50,
                "fps_p95": r.fps_p95,
                "error": r.error,
            })
        })
        .collect();

    let report_json = serde_json::json!({
        "jobs_total": jobs_total,
        "jobs_passed": jobs_passed,
        "threads": workers,
        "cpu_stage_wall_ms": cpu_stage_wall_ms,
        "gpu_qa_wall_ms": gpu_qa_wall_ms,
        "gpu_bench_wall_ms": gpu_bench_wall_ms,
        "total_frames": total_frames,
        "total_voxels": total_voxels,
        "total_raw_kb": total_raw_kb,
        "total_vxc_kb": total_vxc_kb,
        "compression_ratio": compression_ratio,
        "assets_per_sec": assets_per_sec,
        "jobs": jobs_json,
    });
    fs::write(
        out_dir.join("factory-report.json"),
        serde_json::to_string_pretty(&report_json).unwrap(),
    )
    .map_err(|e| e.to_string())?;

    let mut md = format!(
        "# Voxlet Asset Factory Report\n\n\
         - **Jobs**: {jobs_passed} / {jobs_total} passed\n\
         - **CPU Stage**: `{cpu_stage_wall_ms:.1} ms` across **{workers}** thread(s) (**{assets_per_sec:.2} assets/s**)\n\
         - **GPU QA Wall**: `{gpu_qa_wall_ms:.1} ms` | **GPU Bench Wall**: `{gpu_bench_wall_ms:.1} ms`\n\
         - **Totals**: `{total_frames}` RGBA8 frames · `{total_voxels}` sparse 3D voxels · `{total_raw_kb:.1} KB` raw → `{total_vxc_kb:.1} KB` `.vxc` (`{:.2}×`)\n\n\
         | Asset | Kind | Resolution | Content | Dissect | Compile | Raw KB | `.vxc` KB | GPU p50 / p95 | FPS p50 | Status |\n\
         | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |\n",
        compression_ratio
    );
    for r in &results {
        let content = if r.active_voxels > 0 {
            format!("{} vox ({:.1}%)", r.active_voxels, r.occupancy_pct)
        } else {
            format!("{}f", r.frames)
        };
        let gpu_col = if r.gpu_p50_ms > 0.0 {
            format!("{:.2} / {:.2} ms", r.gpu_p50_ms, r.gpu_p95_ms)
        } else {
            "—".to_string()
        };
        let fps_col = if r.fps_p50 > 0.0 {
            format!("{:.0}", r.fps_p50)
        } else {
            "—".to_string()
        };
        let status = if r.check_ok { "PASS" } else { "FAIL" };
        md.push_str(&format!(
            "| `{}` | `{}` | `{}` | {} | {:.1} ms | {:.1} ms | {:.1} | {:.1} | {} | {} | {} |\n",
            r.id,
            r.kind,
            r.resolution,
            content,
            r.dissect_ms,
            r.compile_ms,
            r.raw_input_bytes as f64 / 1024.0,
            r.vxc_bytes as f64 / 1024.0,
            gpu_col,
            fps_col,
            status
        ));
    }
    fs::write(out_dir.join("factory-report.md"), &md).map_err(|e| e.to_string())?;

    println!(
        "\n=== Factory Summary ===\n  Passed          : {jobs_passed}/{jobs_total}\n  CPU Wall ({workers}t)  : {cpu_stage_wall_ms:.1} ms ({assets_per_sec:.2} assets/s)\n  GPU QA Wall     : {gpu_qa_wall_ms:.1} ms\n  GPU Bench Wall  : {gpu_bench_wall_ms:.1} ms\n  Payload         : {total_raw_kb:.1} KB raw -> {total_vxc_kb:.1} KB .vxc\n  Report          : {}",
        out_dir.join("factory-report.md").display()
    );
    if jobs_passed != jobs_total {
        return Err(format!(
            "{} of {} factory jobs failed (see factory-report.md)",
            jobs_total - jobs_passed,
            jobs_total
        ));
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((sub, rest)) = args.split_first() else {
        print_usage();
        process::exit(1);
    };

    let res = match sub.as_str() {
        "dissect-sprite" => cmd_dissect_sprite(rest),
        "dissect-layers" => cmd_dissect_layers(rest),
        "bake-mesh" => cmd_bake_mesh(rest),
        "pack-build" => cmd_pack_build(rest),
        "build" => cmd_build(rest),
        "check" => cmd_check(rest),
        "render-qa" => cmd_render_qa(rest),
        "bench" => cmd_bench(rest),
        "batch" => cmd_batch(rest),
        "--help" | "-h" | "help" => {
            print_usage();
            Ok(())
        }
        other => Err(format!("unknown subcommand '{other}'")),
    };

    if let Err(err) = res {
        eprintln!("error: {err}");
        process::exit(1);
    }
}
