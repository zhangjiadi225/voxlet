use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, RgbaImage};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;
use voxlet_sim::VoxletSimulation;

use super::load_or_compile_world;

pub fn run(args: &[String]) -> Result<(), String> {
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

