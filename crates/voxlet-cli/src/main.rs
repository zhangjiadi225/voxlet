use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::time::Instant;

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, RgbaImage};
use voxlet_compiler::{
    build_qingming_rainbow_bridge_world, compile_recipe, validate_world_bundle, SceneRecipeSpec,
};
use voxlet_format::{ActorBehavior, SceneActorSpec, VoxletLimits, VoxletWorldBundle};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;
use voxlet_sim::VoxletSimulation;

fn print_usage() {
    eprintln!(
        "Voxlet CLI v{} — Rust + wgpu Hybrid Pixel World Toolchain\n\
         Usage:\n\
         \x20 voxlet build [--preset qingming-rainbow-bridge | <recipe.json>] --out <bundle.vxc>\n\
         \x20 voxlet check <bundle.vxc | recipe.json>\n\
         \x20 voxlet render-qa <bundle.vxc> --out <dir> [--width 1280 --height 640 --upscale 2 --gif-frames 16]\n\
         \x20 voxlet bench [<bundle.vxc>] [--actors 820 --frames 180 --width 1920 --height 1080]",
        env!("CARGO_PKG_VERSION")
    );
}

fn load_or_compile_input(path_or_preset: &str) -> Result<VoxletWorldBundle, String> {
    if path_or_preset == "qingming-rainbow-bridge" {
        return Ok(build_qingming_rainbow_bridge_world());
    }
    let path = Path::new(path_or_preset);
    let bytes = fs::read(path).map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
    if bytes.starts_with(b"VXC1") {
        VoxletWorldBundle::decode_vxc(&bytes, &VoxletLimits::default())
            .map_err(|e| format!("failed to decode .vxc: {e}"))
    } else {
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        let recipe: SceneRecipeSpec =
            serde_json::from_str(&text).map_err(|e| format!("invalid recipe JSON: {e}"))?;
        Ok(compile_recipe(&recipe))
    }
}

fn cmd_build(args: &[String]) -> Result<(), String> {
    let mut source = "qingming-rainbow-bridge".to_string();
    let mut out_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--preset" => {
                i += 1;
                source = args.get(i).cloned().ok_or("missing value after --preset")?;
            }
            "--out" | "-o" => {
                i += 1;
                out_path = Some(PathBuf::from(
                    args.get(i).ok_or("missing path after --out")?,
                ));
            }
            other if !other.starts_with('-') => {
                source = other.to_string();
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let out = out_path.ok_or("--out <bundle.vxc> is required")?;
    let t0 = Instant::now();
    let bundle = load_or_compile_input(&source)?;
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
        "Built '{}' -> {} ({:.1} KB LZ4 .vxc in {:.1} ms)\n  chunks: {}, dynamic bricks: {}, 2.5D cards: {} ({} placed), actors: {}, director cues: {}",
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
    let target = args.first().ok_or("missing <bundle.vxc | recipe.json>")?;
    let bundle = load_or_compile_input(target)?;
    let report = validate_world_bundle(&bundle, &VoxletLimits::default());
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
        "OK: '{}' passed all structural, IK/loop-continuity, and VoxletLimits checks (chunks={}, bricks={}, actors={}).",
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

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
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
            other if !other.starts_with('-') => {
                input = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    let source = input.unwrap_or_else(|| "qingming-rainbow-bridge".into());
    let out = out_dir.ok_or("--out <dir> is required")?;
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;

    let t_start = Instant::now();
    let bundle = load_or_compile_input(&source)?;
    let mut renderer =
        VoxletGpuRenderer::new_headless(upscale).map_err(|e| format!("wgpu init error: {e}"))?;
    renderer.upload_bundle(&bundle);

    let mut sim = VoxletSimulation::new(bundle.clone());

    // 1. Wide Scroll Overview — Song Dynasty Daylight (`绢本设色`)
    if bundle
        .camera_presets
        .iter()
        .any(|p| p.id == "full_scroll_overview")
    {
        sim.apply_packet(HostPacket::SelectPreset {
            id: "full_scroll_overview".into(),
        });
        // Snap immediately to preset
        if let Some(p) = bundle
            .camera_presets
            .iter()
            .find(|p| p.id == "full_scroll_overview")
        {
            sim.camera = p.into();
        }
    }
    sim.reset_and_seek(2200);
    let snap_day = sim.evaluate_snapshot();
    let (rgba_day, stats_day) = renderer
        .render_rgba8_frame(&bundle, &snap_day, width, height)
        .map_err(|e| e.to_string())?;
    let day_path = out.join("scroll-day.png");
    RgbaImage::from_raw(width, height, rgba_day)
        .ok_or("failed to wrap RGBA image")?
        .save(&day_path)
        .map_err(|e| e.to_string())?;

    // 2. Bianjing Lantern Night (`万家灯火`) with glowing tavern windows & water reflections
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

    // 3. 4-Panel Choreography Contact Sheet (`虹桥落桅过船`: Approach -> Lowering Mast -> Under Hollow Bridge Arch -> Raising Mast West)
    sim.apply_packet(HostPacket::SetNightBlend { value: 0.0 });
    if let Some(p) = bundle
        .camera_presets
        .iter()
        .find(|p| p.id == "rainbow_bridge_climax")
    {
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

    // 4. Deterministic GPU-Rendered Animated GIF (`living-scroll.gif`)
    let gif_path = out.join("living-scroll.gif");
    if gif_frames > 0 {
        let gw = 720u32;
        let gh = 400u32;
        let gif_file = fs::File::create(&gif_path).map_err(|e| e.to_string())?;
        let mut enc = GifEncoder::new_with_speed(gif_file, 10);
        enc.set_repeat(Repeat::Infinite).map_err(|e| e.to_string())?;

        sim.reset_and_seek(1200);
        let step_ms = 650.0f32;
        for _ in 0..gif_frames {
            let snap = sim.step(step_ms);
            let (rgba, _) = renderer
                .render_rgba8_frame(&bundle, &snap, gw, gh)
                .map_err(|e| e.to_string())?;
            let img = RgbaImage::from_raw(gw, gh, rgba).unwrap();
            let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(120, 1));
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
    let mut target_actors: usize = 820; // Full 《清明上河图》 814+ human scale benchmark!
    let mut frames: usize = 180;
    let mut width: u32 = 1920;
    let mut height: u32 = 1080;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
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

    let mut bundle =
        load_or_compile_input(&input.unwrap_or_else(|| "qingming-rainbow-bridge".into()))?;

    // Scale crowd up to `target_actors` (default 820 rigged 2-bone IK Song Dynasty citizens!)
    let splines = [
        "north_market_boulevard",
        "south_willow_promenade",
        "rainbow_bridge_loop",
    ];
    while bundle.actors.len() < target_actors {
        let idx = bundle.actors.len();
        let sp = splines[idx % splines.len()];
        let surface_mode = if sp == "rainbow_bridge_loop" {
            voxlet_format::SurfaceMode::ElevatedOrGround
        } else {
            voxlet_format::SurfaceMode::Ground
        };
        bundle.actors.push(SceneActorSpec {
            id: format!("bench_citizen_{idx}"),
            role_tag: "citizen_bench".into(),
            rig_id: "song_citizen_rig".into(),
            initial_position: [0.0, 0.0, 11.0],
            initial_yaw: 0.0,
            scale: 0.74,
            surface_mode,
            outline_group: (200 + (idx % 60000)) as u16,
            palette_remap: vec![(33, (33 + (idx % 6)) as u8)],
            visual_overrides: vec![],
            behavior: ActorBehavior::SplinePatrol {
                spline_id: sp.into(),
                speed_vps: 5.0 + (idx % 5) as f32 * 0.6,
                initial_progress_u: ((idx * 37) % 1000) as f32 / 1000.0,
                lateral_offset: ((idx % 5) as f32 - 2.0) * 0.9,
                walk_clip_id: "walk".into(),
                stops: vec![],
            },
        });
    }

    let mut renderer = VoxletGpuRenderer::new_headless(2).map_err(|e| e.to_string())?;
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
    // Warmup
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
        "=== Voxlet Full-Scroll Scale Benchmark ({width}x{height}, {} rigged actors, {} dynamic OBB bricks/frame) ===\n  \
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

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((sub, rest)) = args.split_first() else {
        print_usage();
        process::exit(1);
    };

    let res = match sub.as_str() {
        "build" => cmd_build(rest),
        "check" => cmd_check(rest),
        "render-qa" => cmd_render_qa(rest),
        "bench" => cmd_bench(rest),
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
