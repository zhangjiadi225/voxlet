mod calibration;
mod hand_drawn;
mod sprite_qa;

pub(crate) use sprite_qa::{evaluate_sprite_qa, render_sprite_filmstrip};

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgba, RgbaImage};
use voxlet_compiler::{estimate_actor_aabb, inspect_world_bundle};
use voxlet_format::{
    SceneNodeKind, SpatialInspectReport, SpatialIssueSeverity, VoxletWorldBundle, WorldAabb,
};
use voxlet_gpu::VoxletGpuRenderer;
use voxlet_sim::packet::HostPacket;
use voxlet_sim::{CameraState, VoxletSimulation};

use super::load_or_compile_world;

pub fn run(args: &[String]) -> Result<(), String> {
    let hand_drawn = args.iter().any(|arg| arg == "--hand-drawn");
    let mut input: Option<String> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut subject = None;
    let mut dense_particles = false;
    let mut width: u32 = 1280;
    let mut height: Option<u32> = None;
    let mut upscale: u32 = 2;
    let mut gif_frames: u32 = 16;
    let mut gif_width: Option<u32> = None;
    let mut gif_height: Option<u32> = None;
    let mut gif_step_ms: f32 = 650.0;
    let mut gif_delay_ms: u32 = 120;
    let mut requested_seek: Option<u64> = None;
    let mut transparent = false;
    let mut tour_gif: bool = false;
    let mut shatter_gif: bool = false;
    let mut implode_gif: bool = false;
    let mut diag_views: bool = false;
    let mut sprite_qa: bool = false;
    let mut dual_view: bool = false;
    let mut calibration_compare: Option<PathBuf> = None;
    let mut shading_mode: Option<String> = None;
    let mut outline_override: Option<bool> = None;
    let mut lod_bias: Option<f32> = None;
    let mut override_clip: Option<String> = None;
    let mut override_preset: Option<String> = None;
    let mut rig_rejected_flag: Option<&str> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg.starts_with('-')
            && !matches!(arg, "--out" | "-o" | "--transparent")
            && rig_rejected_flag.is_none()
        {
            rig_rejected_flag = Some(arg);
        }
        match arg {
            "--hand-drawn" => {}
            flag if hand_drawn
                && flag.starts_with('-')
                && !matches!(flag, "--out" | "-o" | "--height") =>
            {
                return Err(format!(
                    "--hand-drawn accepts only --out and optional --height, got {flag}"
                ));
            }
            "--transparent" => transparent = true,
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
                override_clip = Some(args.get(i).ok_or("missing --clip <clip_id>")?.to_string());
            }
            "--layer" => {
                i += 1;
                subject = Some(args.get(i).ok_or("missing --layer id")?.as_str());
            }
            "--dense-particles" => {
                dense_particles = true;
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
                height = Some(
                    args.get(i)
                        .ok_or("missing --height")?
                        .parse()
                        .map_err(|_| "invalid --height")?,
                );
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
                requested_seek = Some(
                    args.get(i)
                        .ok_or("missing --seek-ms")?
                        .parse()
                        .map_err(|_| "invalid --seek-ms")?,
                );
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
            "--diag-views" => {
                diag_views = true;
            }
            "--sprite-qa" => {
                sprite_qa = true;
            }
            "--dual-view" => {
                dual_view = true;
            }
            "--calibration-compare" => {
                i += 1;
                calibration_compare = Some(PathBuf::from(
                    args.get(i)
                        .ok_or("missing --calibration-compare <manifest.json>")?,
                ));
            }
            "--shading" => {
                i += 1;
                let mode = args.get(i).ok_or("missing --shading <raw|anime>")?;
                if mode != "raw" && mode != "anime" {
                    return Err(format!("invalid --shading '{mode}' (expected raw|anime)"));
                }
                shading_mode = Some(mode.clone());
            }
            "--outline" => {
                i += 1;
                let flag = args.get(i).ok_or("missing --outline <on|off>")?;
                outline_override = Some(match flag.as_str() {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    _ => return Err(format!("invalid --outline '{flag}' (expected on|off)")),
                });
            }
            "--lod-bias" => {
                i += 1;
                let v: f32 = args
                    .get(i)
                    .ok_or("missing --lod-bias <f32>")?
                    .parse()
                    .map_err(|_| "invalid --lod-bias")?;
                if !v.is_finite() || !(0.25..=2.0).contains(&v) {
                    return Err("--lod-bias must lie in [0.25, 2.0]".into());
                }
                lod_bias = Some(v);
            }
            other if !other.starts_with('-') => {
                if hand_drawn && input.is_some() {
                    return Err("--hand-drawn expects a single input".into());
                }
                input = Some(other.to_string());
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    if hand_drawn && height == Some(0) {
        return Err("--hand-drawn requires a positive --height".into());
    }
    let source = input.ok_or("missing <bundle.vxc | scene.json> input path")?;
    let out = out_dir.ok_or("--out <dir> is required")?;

    let path = std::path::Path::new(&source);
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("vxrig"))
    {
        if let Some(flag) = rig_rejected_flag {
            return Err(format!(
                ".vxrig render-qa accepts only --out and optional --transparent, got {flag}"
            ));
        }
        fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        return super::rig_live::render_neutral(path, &out);
    }
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    if hand_drawn {
        return hand_drawn::run(&source, &out, height);
    }
    let height = height.unwrap_or(640);
    if super::video::manifest(path).is_some() {
        let mode = if dense_particles {
            voxlet_format::media::ReconstructionMode::DenseParticleField
        } else {
            voxlet_format::media::ReconstructionMode::LayersLinear
        };
        let metrics = super::video::qa::run_with_mode(path, &out, subject, mode)
            .map_err(|e| e.to_string())?;
        println!("{metrics}");
        return Ok(());
    }
    if subject.is_some() || dense_particles {
        return Err("--layer / --dense-particles requires a media project or asset".into());
    }

    let t_start = Instant::now();
    let study = calibration_compare
        .as_deref()
        .map(calibration::Study::read)
        .transpose()?;
    if let Some(config) = &study {
        shading_mode.get_or_insert_with(|| config.frozen_render.shading.clone());
        outline_override.get_or_insert(config.frozen_render.outline);
        lod_bias.get_or_insert(config.frozen_render.lod_bias);
    }
    let mut bundle = load_or_compile_world(&source)?;
    if shading_mode.as_deref() == Some("anime") {
        for asset in &mut bundle.surfels {
            asset.unlit_shading = true;
        }
    }
    let mut renderer =
        VoxletGpuRenderer::new_headless(upscale).map_err(|e| format!("wgpu init error: {e}"))?;
    renderer.set_raw_surfel_color(shading_mode.as_deref() == Some("raw"));
    if let Some(config) = &study {
        renderer.set_max_surfel_points_per_frame(config.frozen_render.particle_budget);
        renderer.set_surfel_detail(config.frozen_render.detail);
    }
    renderer
        .try_upload_bundle(&bundle)
        .map_err(|e| format!("GPU upload failed for '{source}': {e}"))?;

    let mut sim = VoxletSimulation::new(bundle.clone());
    sim.transparent_bg = transparent;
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
    if outline_override.is_some() || lod_bias.is_some() {
        sim.apply_packet(HostPacket::SetSurfelStyle {
            outline: outline_override,
            lod_bias: lod_bias.unwrap_or(1.),
            use_compute_skin: false,
        });
    }
    let seek_ms = requested_seek.unwrap_or(2200);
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
        enc.set_repeat(Repeat::Infinite)
            .map_err(|e| e.to_string())?;

        sim.apply_packet(HostPacket::SetTourPlaying { playing: tour_gif });
        // Explicit still and animation samples must start at the same time.
        // Preserve the original warm-up when no time was requested.
        let gif_start = if tour_gif { Some(0) } else { requested_seek };
        sim.reset_and_seek(gif_start.unwrap_or(1200));
        if implode_gif {
            sim.apply_packet(HostPacket::TriggerImplode);
        } else if shatter_gif {
            sim.apply_packet(HostPacket::TriggerShatter);
        }
        for fi in 0..gif_frames {
            let snap = if fi == 0 && (gif_start.is_some() || shatter_gif || implode_gif) {
                sim.evaluate_snapshot()
            } else {
                sim.step(gif_step_ms)
            };
            let (rgba, _) = renderer
                .render_rgba8_frame(&bundle, &snap, gw, gh)
                .map_err(|e| e.to_string())?;
            let img = RgbaImage::from_raw(gw, gh, rgba).unwrap();
            let frame = Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(gif_delay_ms, 1));
            enc.encode_frame(frame).map_err(|e| e.to_string())?;
        }
    }

    let mut extra_paths_msg = String::new();
    if diag_views {
        let diag_img = render_diag_6views_image(&bundle, &mut renderer, &mut sim, seek_ms)?;
        let diag_path = out.join("diag-6views.png");
        diag_img.save(&diag_path).map_err(|e| e.to_string())?;
        extra_paths_msg.push_str(&format!("\n  - {}", diag_path.display()));
    }

    if let (Some(cal_path), Some(config)) = (&calibration_compare, &study) {
        let mut cal_sim = VoxletSimulation::new(bundle.clone());
        config.configure(&mut cal_sim);
        cal_sim.apply_packet(HostPacket::SetSurfelStyle {
            outline: outline_override,
            lod_bias: lod_bias.unwrap_or(1.0),
            use_compute_skin: false,
        });
        let cam_size = config.size();
        let mut view_reports = Vec::new();
        let mut prev_frame: Option<Vec<u8>> = None;
        for entry in &config.views {
            let vid = &entry.view_id;
            let role = &entry.role;
            let time_ms = entry.time_ms;
            let t_view = Instant::now();
            calibration::seek(&mut cal_sim, override_clip.as_deref(), time_ms)?;
            let measured = cal_sim.evaluate_rendered();
            let actual = measured
                .actors
                .first()
                .and_then(|a| a.sampled)
                .ok_or("missing calibration sample")?
                .sampled_ms;
            let snap = cal_sim.main_view_frame(&measured);
            let (rgba, stats) = renderer
                .render_rgba8_frame(&bundle, &snap, cam_size[0], cam_size[1])
                .map_err(|e| e.to_string())?;
            let render_ms = t_view.elapsed().as_secs_f64() * 1000.;
            let round_trip_delta = prev_frame.as_ref().map(|prev| {
                let changed = rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(prev.as_chunks::<4>().0)
                    .filter(|(a, b)| (0..4).any(|k| a[k].abs_diff(b[k]) > 1))
                    .count();
                changed as f32 / (cam_size[0] * cam_size[1]).max(1) as f32
            });
            prev_frame = Some(rgba.clone());
            let file_name = format!("cal-{vid}.png");
            let file_path = out.join(&file_name);
            RgbaImage::from_raw(cam_size[0], cam_size[1], rgba)
                .ok_or("failed to wrap calibration RGBA image")?
                .save(&file_path)
                .map_err(|e| e.to_string())?;
            view_reports.push(serde_json::json!({
                "view_id": vid,
                "role": role,
                "time_ms": time_ms, "sampled_ms": actual,
                "image": file_name,
                "overlay_included": false,
                "shading": shading_mode.as_deref().unwrap_or("default"),
                "outline": outline_override,
                "lod_bias": lod_bias.unwrap_or(1.0),
                "active_surfels": stats.active_surfels,
                "frame_ms": render_ms, "clip": override_clip, "camera_target":snap.camera.target.to_array(), "ortho_height":snap.camera.ortho_height_voxels,
                "step_changed_ratio": round_trip_delta,
            }));
        }
        // Revisit each frozen pose from the opposite direction. Comparing two
        // adjacent poses measures motion, not same-time temporal stability.
        for (entry, record) in config.views.iter().zip(&mut view_reports).rev() {
            calibration::seek(&mut cal_sim, override_clip.as_deref(), entry.time_ms)?;
            let snap = cal_sim.evaluate_snapshot();
            let (repeat, _) = renderer
                .render_rgba8_frame(&bundle, &snap, cam_size[0], cam_size[1])
                .map_err(|e| e.to_string())?;
            let saved = image::open(out.join(format!("cal-{}.png", entry.view_id)))
                .map_err(|e| e.to_string())?
                .into_rgba8();
            let changed = saved
                .pixels()
                .zip(repeat.as_chunks::<4>().0)
                .filter(|(a, b)| a.0 != **b)
                .count();
            record["round_trip_flicker"] =
                serde_json::json!(changed as f64 / f64::from(cam_size[0] * cam_size[1]));
        }
        let report_path = out.join("calibration-compare-report.json");
        let report = serde_json::json!({
            "manifest": cal_path.display().to_string(),
            "overlay_included": false,
            "free_view_evidence": false,
            "views": view_reports,
        });
        fs::write(
            &report_path,
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        extra_paths_msg.push_str(&format!("\n  - {}", report_path.display()));
    }

    if dual_view {
        // M4: Step simulation once, derive front and 45-degree side views read-only,
        // and verify front->side->front == side->front->side order invariance.
        let mut dv_sim = VoxletSimulation::new(bundle.clone());
        if let Some(cid) = &override_clip {
            dv_sim.apply_packet(HostPacket::PlayActorClip {
                actor_id: "*".into(),
                clip_id: cid.clone(),
            });
        }
        dv_sim.reset_and_seek(seek_ms);
        if let Some(config) = &study {
            config.configure(&mut dv_sim);
            calibration::seek(&mut dv_sim, override_clip.as_deref(), seek_ms)?;
        }
        dv_sim.apply_packet(HostPacket::SetSurfelStyle {
            outline: outline_override,
            lod_bias: lod_bias.unwrap_or(1.),
            use_compute_skin: false,
        });
        let t_single = Instant::now();
        let observed = dv_sim.evaluate_rendered();
        let single_eval_ms = t_single.elapsed().as_secs_f64() * 1000.0;
        let front_cam = observed.frame.camera;
        let side_cam = voxlet_sim::CameraState {
            yaw_rad: front_cam.yaw_rad + 45f32.to_radians(),
            ..front_cam
        };
        let front_spec = voxlet_sim::ViewSpec {
            view_id: "view_a_front".into(),
            camera: front_cam,
            camera_version: 1,
            parallax_strength: 0.0,
            lod_bias: lod_bias.unwrap_or(1.0),
        };
        let side_spec = voxlet_sim::ViewSpec {
            view_id: "view_b_side45".into(),
            camera: side_cam,
            camera_version: 2,
            parallax_strength: 0.0,
            lod_bias: lod_bias.unwrap_or(1.0),
        };
        let t_views = Instant::now();
        let va1 = dv_sim.evaluate_view(&observed, &front_spec);
        let first_view_ms = t_views.elapsed().as_secs_f64() * 1000.;
        let vb1 = dv_sim.evaluate_view(&observed, &side_spec);
        let both_views_ms = t_views.elapsed().as_secs_f64() * 1000.;
        let vb2 = dv_sim.evaluate_view(&observed, &side_spec);
        let va2 = dv_sim.evaluate_view(&observed, &front_spec);
        let order_invariant = va1.frame_id == vb1.frame_id
            && va1.actors.len() == va2.actors.len()
            && va1
                .actors
                .iter()
                .zip(&va2.actors)
                .all(|(a, b)| a.bones == b.bones)
            && vb1
                .actors
                .iter()
                .zip(&vb2.actors)
                .all(|(a, b)| a.bones == b.bones);
        let t_render_a = Instant::now();
        let (rgba_a, stats_a) = renderer
            .render_rgba8_frame(&bundle, &va1.frame, width, height)
            .map_err(|e| e.to_string())?;
        let render_a_ms = t_render_a.elapsed().as_secs_f64() * 1000.0;
        let t_render_b = Instant::now();
        let (rgba_b, stats_b) = renderer
            .render_rgba8_frame(&bundle, &vb1.frame, width, height)
            .map_err(|e| e.to_string())?;
        let render_b_ms = t_render_b.elapsed().as_secs_f64() * 1000.0;

        let mut pixels_match = true;
        for (view, expected) in [(&vb2, &rgba_b), (&va2, &rgba_a)] {
            let (repeat, _) = renderer
                .render_rgba8_frame(&bundle, &view.frame, width, height)
                .map_err(|e| e.to_string())?;
            pixels_match &= &repeat == expected;
        }
        let path_a = out.join("dual-view-front.png");
        let path_b = out.join("dual-view-side45.png");
        RgbaImage::from_raw(width, height, rgba_a)
            .ok_or("failed to wrap dual-view front image")?
            .save(&path_a)
            .map_err(|e| e.to_string())?;
        RgbaImage::from_raw(width, height, rgba_b)
            .ok_or("failed to wrap dual-view side image")?
            .save(&path_b)
            .map_err(|e| e.to_string())?;
        let dv_report_path = out.join("dual-view-report.json");
        let dv_report = serde_json::json!({
            "frame_id": observed.frame.frame_id,
            "order_invariant": order_invariant && pixels_match, "pixels_match":pixels_match,
            "single_step_eval_ms": single_eval_ms,
            "one_view_eval_ms": single_eval_ms+first_view_ms,
            "two_view_eval_ms": single_eval_ms+both_views_ms,
            "view_a_front": {
                "image": "dual-view-front.png",
                "render_ms": render_a_ms,
                "active_surfels": stats_a.active_surfels,
                "diagnostics": va1.diagnostics,
            },
            "view_b_side45": {
                "image": "dual-view-side45.png",
                "render_ms": render_b_ms,
                "active_surfels": stats_b.active_surfels,
                "diagnostics": vb1.diagnostics,
            },
        });
        fs::write(
            &dv_report_path,
            serde_json::to_string_pretty(&dv_report).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        extra_paths_msg.push_str(&format!("\n  - {}", dv_report_path.display()));
    }

    let has_multi_frame_card = bundle
        .cards
        .iter()
        .any(|c| c.is_true_color() && c.frame_count() > 1);
    if sprite_qa || has_multi_frame_card {
        let report = sprite_qa::evaluate_sprite_qa(&bundle);
        let json_path = out.join("sprite-qa.json");
        let json_text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
        fs::write(&json_path, json_text).map_err(|e| e.to_string())?;
        extra_paths_msg.push_str(&format!("\n  - {}", json_path.display()));
        if let Some(strip_img) = sprite_qa::render_sprite_filmstrip(&bundle, &report) {
            let film_path = out.join("sprite-filmstrip.png");
            strip_img.save(&film_path).map_err(|e| e.to_string())?;
            extra_paths_msg.push_str(&format!("\n  - {}", film_path.display()));
        }
    }

    println!(
        "GPU QA Render complete in {:.1} ms (virtual pixel grid {}x{}, visible chunks {}/{}, OBB bricks {}, 2.5D cards {}):\n  - {}\n  - {}\n  - {}{}{}",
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
        if gif_frames > 0 { format!("\n  - {}", gif_path.display()) } else { String::new() },
        extra_paths_msg,
    );
    Ok(())
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}

#[inline]
fn blend_pixel(img: &mut RgbaImage, x: u32, y: u32, color: [u8; 3], alpha: f32) {
    if x >= img.width() || y >= img.height() {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let dst = img.get_pixel(x, y);
    let r = (dst[0] as f32 * inv + color[0] as f32 * a)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = (dst[1] as f32 * inv + color[1] as f32 * a)
        .round()
        .clamp(0.0, 255.0) as u8;
    let b = (dst[2] as f32 * inv + color[2] as f32 * a)
        .round()
        .clamp(0.0, 255.0) as u8;
    img.put_pixel(x, y, Rgba([r, g, b, 255]));
}

pub(super) fn draw_compact_label(
    img: &mut RgbaImage,
    clip: (u32, u32, u32, u32),
    x: i32,
    y: i32,
    text: &str,
    fg: [u8; 3],
) {
    let (ox, oy, max_x, max_y) = clip;
    let char_w = 6i32;
    let pad_x = 3i32;
    let pad_y = 2i32;
    let box_w = (text.len() as i32) * char_w + pad_x * 2 - 1;
    let box_h = 7 + pad_y * 2;

    let min_x = ox as i32 + 2;
    let min_y = oy as i32 + 2;
    let clamp_x = (max_x as i32 - box_w - 2).max(min_x);
    let clamp_y = (max_y as i32 - box_h - 2).max(min_y);
    let bx = x.clamp(min_x, clamp_x);
    let by = y.clamp(min_y, clamp_y);

    for dy in 0..box_h {
        let py = by + dy;
        if py < oy as i32 || py >= max_y as i32 {
            continue;
        }
        for dx in 0..box_w {
            let px = bx + dx;
            if px < ox as i32 || px >= max_x as i32 {
                continue;
            }
            blend_pixel(img, px as u32, py as u32, [16, 20, 28], 0.72);
        }
    }

    for (ci, ch) in text.chars().enumerate() {
        let rows = glyph_5x7(ch);
        for (ry, bits) in rows.iter().enumerate() {
            let py = by + pad_y + ry as i32;
            if py < oy as i32 || py >= max_y as i32 {
                continue;
            }
            for rx in 0..5i32 {
                if (bits & (1 << (4 - rx))) != 0 {
                    let px = bx + pad_x + (ci as i32) * char_w + rx;
                    if px >= ox as i32 && px < max_x as i32 {
                        img.put_pixel(px as u32, py as u32, Rgba([fg[0], fg[1], fg[2], 255]));
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn clip_segment_to_rect(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
) -> Option<(i32, i32, i32, i32)> {
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return None;
    }
    let dx = x1 - x0;
    let dy = y1 - y0;
    let mut t0 = 0.0f32;
    let mut t1 = 1.0f32;
    let checks = [
        (-dx, x0 - min_x),
        (dx, max_x - x0),
        (-dy, y0 - min_y),
        (dy, max_y - y0),
    ];
    for (p, q) in checks {
        if p.abs() < 1e-8 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }
    Some((
        (x0 + t0 * dx).round() as i32,
        (y0 + t0 * dy).round() as i32,
        (x0 + t1 * dx).round() as i32,
        (y0 + t1 * dy).round() as i32,
    ))
}

fn draw_line_clipped(
    img: &mut RgbaImage,
    clip: (u32, u32, u32, u32),
    p0: (f32, f32),
    p1: (f32, f32),
    color: [u8; 3],
    alpha: f32,
) {
    let (ox, oy, max_x, max_y) = clip;
    if max_x <= ox || max_y <= oy {
        return;
    }
    let Some((mut x0, mut y0, x1, y1)) = clip_segment_to_rect(
        p0.0,
        p0.1,
        p1.0,
        p1.1,
        ox as f32,
        oy as f32,
        (max_x - 1) as f32,
        (max_y - 1) as f32,
    ) else {
        return;
    };
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if x0 >= ox as i32 && x0 < max_x as i32 && y0 >= oy as i32 && y0 < max_y as i32 {
            blend_pixel(img, x0 as u32, y0 as u32, color, alpha);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            if x0 == x1 {
                break;
            }
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            if y0 == y1 {
                break;
            }
            err += dx;
            y0 += sy;
        }
    }
}

/// Projects 3D world coordinates using exact orthographic camera projection to draw:
/// - Ground-plane world coordinate grid at `z = bundle.environment.base_ground_z`
/// - Vertical Z-axis height ticks (`0`, `+16`, `+32`, ...) along the left side of the subject box
/// - Projected 12-edge 3D AABB wireframes for actors color-coded from `report.issues`
///   (green = clean, amber = warning, red = error).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_world_overlay_on_view(
    img: &mut RgbaImage,
    ox: u32,
    oy: u32,
    w: u32,
    h: u32,
    bundle: &VoxletWorldBundle,
    cam: &CameraState,
    report: &SpatialInspectReport,
) {
    if w < 2 || h < 2 || ox >= img.width() || oy >= img.height() {
        return;
    }
    let max_x = (ox + w).min(img.width());
    let max_y = (oy + h).min(img.height());
    let clip = (ox, oy, max_x, max_y);

    let aspect = (w as f32) / (h.max(1) as f32);
    let (target_v, right_v, up_v, _fwd_v, half_w, half_h) = cam.ortho_basis(aspect);
    let target = target_v.to_array();
    let right = right_v.to_array();
    let up = up_v.to_array();

    let project = |p: [f32; 3]| -> (f32, f32) {
        let dx = p[0] - target[0];
        let dy = p[1] - target[1];
        let dz = p[2] - target[2];
        let u = dx * right[0] + dy * right[1] + dz * right[2];
        let v = dx * up[0] + dy * up[1] + dz * up[2];
        let sx = ox as f32 + (0.5 + u / (2.0 * half_w)) * (w as f32);
        let sy = oy as f32 + (0.5 - v / (2.0 * half_h)) * (h as f32);
        (sx, sy)
    };

    // 1. Ground-plane world coordinate grid at z = base_ground_z
    let ground_z = bundle.environment.base_ground_z;
    let subject_aabb = target_scene_aabb(bundle);
    let view_span = (half_w * 2.0).max(half_h * 2.0);
    let world_span = (bundle.environment.world_max[0] - bundle.environment.world_min[0])
        .abs()
        .max((bundle.environment.world_max[1] - bundle.environment.world_min[1]).abs())
        .max(16.0);
    let ref_span = view_span.min(world_span).max(8.0);
    let grid_step = if ref_span <= 64.0 {
        8.0f32
    } else if ref_span <= 160.0 {
        16.0f32
    } else if ref_span <= 360.0 {
        32.0f32
    } else {
        64.0f32
    };

    let half_extent = (view_span * 1.25)
        .min(world_span * 0.75)
        .max(grid_step * 4.0);
    let raw_x0 = (target[0] - half_extent)
        .max(bundle.environment.world_min[0].min(subject_aabb.min[0]) - grid_step);
    let raw_x1 = (target[0] + half_extent)
        .min(bundle.environment.world_max[0].max(subject_aabb.max[0]) + grid_step);
    let raw_y0 = (target[1] - half_extent)
        .max(bundle.environment.world_min[1].min(subject_aabb.min[1]) - grid_step);
    let raw_y1 = (target[1] + half_extent)
        .min(bundle.environment.world_max[1].max(subject_aabb.max[1]) + grid_step);

    let ix_min = (raw_x0 / grid_step).floor() as i32;
    let ix_max = (raw_x1 / grid_step).ceil() as i32;
    let iy_min = (raw_y0 / grid_step).floor() as i32;
    let iy_max = (raw_y1 / grid_step).ceil() as i32;
    let gx0 = ix_min as f32 * grid_step;
    let gx1 = ix_max as f32 * grid_step;
    let gy0 = iy_min as f32 * grid_step;
    let gy1 = iy_max as f32 * grid_step;

    for ix in ix_min..=ix_max.min(ix_min + 64) {
        let x = ix as f32 * grid_step;
        let (col, alpha) = if ix == 0 {
            ([110, 210, 145], 0.42)
        } else if ix % 4 == 0 {
            ([172, 200, 228], 0.30)
        } else {
            ([148, 176, 206], 0.20)
        };
        draw_line_clipped(
            img,
            clip,
            project([x, gy0, ground_z]),
            project([x, gy1, ground_z]),
            col,
            alpha,
        );
    }
    for iy in iy_min..=iy_max.min(iy_min + 64) {
        let y = iy as f32 * grid_step;
        let (col, alpha) = if iy == 0 {
            ([225, 118, 118], 0.42)
        } else if iy % 4 == 0 {
            ([172, 200, 228], 0.30)
        } else {
            ([148, 176, 206], 0.20)
        };
        draw_line_clipped(
            img,
            clip,
            project([gx0, y, ground_z]),
            project([gx1, y, ground_z]),
            col,
            alpha,
        );
    }

    // 2. Vertical Z-axis height tick markers along the left side of the subject AABB
    let base_corners = [
        (subject_aabb.min[0], subject_aabb.min[1]),
        (subject_aabb.max[0], subject_aabb.min[1]),
        (subject_aabb.min[0], subject_aabb.max[1]),
        (subject_aabb.max[0], subject_aabb.max[1]),
    ];
    let left_corner = base_corners
        .into_iter()
        .min_by(|a, b| {
            let ua = (a.0 - target[0]) * right[0] + (a.1 - target[1]) * right[1];
            let ub = (b.0 - target[0]) * right[0] + (b.1 - target[1]) * right[1];
            ua.total_cmp(&ub)
        })
        .unwrap_or((subject_aabb.min[0], subject_aabb.min[1]));
    let margin = (half_w * 0.06).clamp(1.5, 12.0);
    let pole_x = left_corner.0 - right[0] * margin;
    let pole_y = left_corner.1 - right[1] * margin;

    let z_height = (subject_aabb.max[2] - ground_z).max(8.0);
    let mut z_step = if z_height <= 24.0 {
        8.0f32
    } else if z_height <= 80.0 {
        16.0f32
    } else if z_height <= 180.0 {
        32.0f32
    } else {
        64.0f32
    };
    let px_per_voxel_z = (up[2].abs() / (2.0 * half_h)) * (h as f32);
    if px_per_voxel_z > 0.08 {
        while z_step * px_per_voxel_z < 13.0 && z_step < 256.0 {
            z_step *= 2.0;
        }
        let k_min =
            (((subject_aabb.min[2].min(ground_z) - ground_z) / z_step).floor() as i32).min(0);
        let k_max = (((subject_aabb.max[2] - ground_z) / z_step).ceil() as i32)
            .max(1)
            .min(k_min + 12);
        let z_lo = ground_z + k_min as f32 * z_step;
        let z_hi = ground_z + k_max as f32 * z_step;

        let p_lo = project([pole_x, pole_y, z_lo]);
        let p_hi = project([pole_x, pole_y, z_hi]);
        draw_line_clipped(img, clip, p_lo, p_hi, [112, 206, 255], 0.80);

        for k in k_min..=k_max {
            let z = ground_z + k as f32 * z_step;
            let (tx, ty) = project([pole_x, pole_y, z]);
            draw_line_clipped(
                img,
                clip,
                (tx - 5.0, ty),
                (tx + 2.0, ty),
                [146, 224, 255],
                0.90,
            );
            let rel = (k as f32 * z_step).round() as i32;
            let label = if rel == 0 {
                "0".to_string()
            } else if rel > 0 {
                format!("+{rel}")
            } else {
                format!("{rel}")
            };
            let label_w = (label.len() as i32) * 6 + 6;
            let lx = if (tx as i32) - label_w - 7 >= ox as i32 + 2 {
                (tx as i32) - label_w - 7
            } else {
                (tx as i32) + 5
            };
            draw_compact_label(img, clip, lx, (ty as i32) - 5, &label, [218, 240, 255]);
        }
        draw_compact_label(
            img,
            clip,
            (p_hi.0 as i32) - 6,
            (p_hi.1 as i32) - 14,
            "Z",
            [146, 224, 255],
        );
    }

    // 3. Projected 3D AABB wireframe boxes for actors, color-coded from report.issues
    let mut actor_severity: HashMap<&str, SpatialIssueSeverity> = HashMap::new();
    for issue in &report.issues {
        if let Some(aid) = issue.actor_id.as_deref() {
            actor_severity
                .entry(aid)
                .and_modify(|cur| {
                    if matches!(issue.severity, SpatialIssueSeverity::Error)
                        || (matches!(issue.severity, SpatialIssueSeverity::Warning)
                            && matches!(cur, SpatialIssueSeverity::Info))
                    {
                        *cur = issue.severity;
                    }
                })
                .or_insert(issue.severity);
        }
    }

    const BOX_EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];

    for node in &report.scene_graph.nodes {
        if node.kind != SceneNodeKind::Actor {
            continue;
        }
        let color = match actor_severity.get(node.id.as_str()) {
            Some(SpatialIssueSeverity::Error) => [244, 88, 88],
            Some(SpatialIssueSeverity::Warning) => [250, 196, 64],
            _ => [72, 224, 136],
        };
        let [x0, y0, z0] = node.aabb.min;
        let [x1, y1, z1] = node.aabb.max;
        let pts = [
            project([x0, y0, z0]),
            project([x1, y0, z0]),
            project([x1, y1, z0]),
            project([x0, y1, z0]),
            project([x0, y0, z1]),
            project([x1, y0, z1]),
            project([x1, y1, z1]),
            project([x0, y1, z1]),
        ];
        for (a, b) in BOX_EDGES {
            draw_line_clipped(img, clip, pts[a], pts[b], color, 0.88);
        }
    }
}

pub(crate) fn draw_badge_label(img: &mut RgbaImage, ox: u32, oy: u32, label: &str) {
    let char_w = 6u32;
    let pad_x = 6u32;
    let pad_y = 4u32;
    let badge_w = (label.len() as u32) * char_w + pad_x * 2;
    let badge_h = 7 + pad_y * 2;
    for y in 0..badge_h {
        for x in 0..badge_w {
            let px = ox + 8 + x;
            let py = oy + 8 + y;
            if px < img.width() && py < img.height() {
                let dst = img.get_pixel(px, py);
                let bg = [
                    ((dst[0] as u16 * 3 + 20 * 7) / 10) as u8,
                    ((dst[1] as u16 * 3 + 24 * 7) / 10) as u8,
                    ((dst[2] as u16 * 3 + 32 * 7) / 10) as u8,
                    255,
                ];
                img.put_pixel(px, py, Rgba(bg));
            }
        }
    }
    let fg = Rgba([244, 240, 224, 255]);
    for (ci, ch) in label.chars().enumerate() {
        let rows = glyph_5x7(ch);
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if (bits & (1 << (4 - rx))) != 0 {
                    let px = ox + 8 + pad_x + (ci as u32) * char_w + rx;
                    let py = oy + 8 + pad_y + (ry as u32);
                    if px < img.width() && py < img.height() {
                        img.put_pixel(px, py, fg);
                    }
                }
            }
        }
    }
}

fn draw_cell_border_and_reticle(img: &mut RgbaImage, ox: u32, oy: u32, w: u32, h: u32) {
    let border = Rgba([28, 32, 40, 255]);
    for x in 0..w {
        img.put_pixel(ox + x, oy, border);
        img.put_pixel(ox + x, oy + h - 1, border);
    }
    for y in 0..h {
        img.put_pixel(ox, oy + y, border);
        img.put_pixel(ox + w - 1, oy + y, border);
    }
    let cx = ox + w / 2;
    let cy = oy + h / 2;
    let ret = Rgba([255, 224, 128, 255]);
    for d in -8i32..=8i32 {
        if d.abs() < 2 {
            continue;
        }
        let px = (cx as i32 + d) as u32;
        let py = (cy as i32 + d) as u32;
        img.put_pixel(px, cy, ret);
        img.put_pixel(cx, py, ret);
    }
}

fn target_scene_aabb(bundle: &VoxletWorldBundle) -> WorldAabb {
    let mut union_box: Option<WorldAabb> = None;
    for actor in &bundle.actors {
        let b = estimate_actor_aabb(bundle, actor);
        union_box = Some(match union_box {
            Some(acc) => acc.union(&b),
            None => b,
        });
    }
    union_box.unwrap_or(WorldAabb {
        min: bundle.environment.world_min,
        max: bundle.environment.world_max,
    })
}

fn ortho_fit_height(aabb: WorldAabb, yaw: f32, pitch: f32, aspect: f32) -> f32 {
    let (sin_y, cos_y) = yaw.sin_cos();
    let (sin_p, cos_p) = pitch.sin_cos();
    let right = [cos_y, sin_y, 0.0f32];
    let fwd = [-sin_y * cos_p, cos_y * cos_p, -sin_p];
    let up = [
        right[1] * fwd[2] - right[2] * fwd[1],
        right[2] * fwd[0] - right[0] * fwd[2],
        right[0] * fwd[1] - right[1] * fwd[0],
    ];
    let center = aabb.center();
    let mut max_u = 0.0f32;
    let mut max_v = 0.0f32;
    for &x in &[aabb.min[0], aabb.max[0]] {
        for &y in &[aabb.min[1], aabb.max[1]] {
            for &z in &[aabb.min[2], aabb.max[2]] {
                let dx = x - center[0];
                let dy = y - center[1];
                let dz = z - center[2];
                let u = (dx * right[0] + dy * right[1] + dz * right[2]).abs();
                let v = (dx * up[0] + dy * up[1] + dz * up[2]).abs();
                max_u = max_u.max(u);
                max_v = max_v.max(v);
            }
        }
    }
    let need_h = (max_v * 2.0) / 0.72;
    let need_w = (max_u * 2.0) / (0.72 * aspect.max(0.25));
    need_h.max(need_w).clamp(16.0, 1600.0)
}

pub(crate) fn render_diag_6views_image(
    bundle: &VoxletWorldBundle,
    renderer: &mut VoxletGpuRenderer,
    sim: &mut VoxletSimulation,
    seek_ms: u64,
) -> Result<RgbaImage, String> {
    let saved_cam = sim.camera;
    let saved_night = sim.night_blend;
    let saved_tour = sim.tour_playing;
    sim.tour_playing = false;
    sim.apply_packet(HostPacket::SetNightBlend { value: 0.0 });
    sim.reset_and_seek(seek_ms);
    let result = diagnostic_sheet(bundle, |camera, size| {
        sim.camera = camera;
        let snap = sim.evaluate_snapshot();
        renderer
            .render_rgba8_frame(bundle, &snap, size[0], size[1])
            .map(|(rgba, _)| rgba)
            .map_err(|e| e.to_string())
    });
    sim.camera = saved_cam;
    sim.night_blend = saved_night;
    sim.tour_playing = saved_tour;
    result
}

/// The caller owns the playback source. The sheet only selects cameras and annotates pixels.
pub(crate) fn diagnostic_sheet(
    bundle: &VoxletWorldBundle,
    mut render: impl FnMut(CameraState, [u32; 2]) -> Result<Vec<u8>, String>,
) -> Result<RgbaImage, String> {
    let cell_w = 420u32;
    let cell_h = 300u32;
    let aspect = (cell_w as f32) / (cell_h as f32);
    let mut sheet = RgbaImage::new(cell_w * 3, cell_h * 2);

    let report = inspect_world_bundle(bundle);
    let aabb = target_scene_aabb(bundle);
    let center = aabb.center();
    let pi = std::f32::consts::PI;
    let half_pi = std::f32::consts::FRAC_PI_2;
    let views: [(&str, f32, f32); 6] = [
        ("FRONT", 0.0, 0.14),
        ("BACK", pi, 0.14),
        ("LEFT", -half_pi, 0.14),
        ("RIGHT", half_pi, 0.14),
        ("TOP", 0.0, 1.50),
        ("HERO 3/4", 0.62, 0.52),
    ];

    for (vi, (label, yaw, pitch)) in views.iter().enumerate() {
        let camera = CameraState {
            target: center.into(),
            yaw_rad: *yaw,
            pitch_rad: *pitch,
            ortho_height_voxels: ortho_fit_height(aabb, *yaw, *pitch, aspect),
        };
        let rgba = render(camera, [cell_w, cell_h])?;
        let cell = RgbaImage::from_raw(cell_w, cell_h, rgba)
            .ok_or("failed to wrap diag view RGBA image")?;
        let ox = ((vi as u32) % 3) * cell_w;
        let oy = ((vi as u32) / 3) * cell_h;
        for y in 0..cell_h {
            for x in 0..cell_w {
                sheet.put_pixel(ox + x, oy + y, *cell.get_pixel(x, y));
            }
        }
        draw_world_overlay_on_view(&mut sheet, ox, oy, cell_w, cell_h, bundle, &camera, &report);
        draw_cell_border_and_reticle(&mut sheet, ox, oy, cell_w, cell_h);
        draw_badge_label(&mut sheet, ox, oy, label);
    }

    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{
        ActorBehavior, BoneVisual, BundleMetadata, EnvironmentSpec, LoopMode, MaterialPalette,
        MotionClip3D, RigBoneSpec, RigTemplate, SceneActorSpec, SurfaceMode, VoxelBrickAsset,
        VoxelBrickFrame,
    };

    #[test]
    fn glyph_5x7_supports_digits_punctuation_and_axis_letters() {
        for ch in [
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '+', '-', '.', ':', 'Z', 'X', 'Y',
            'M', 'S', 'V', 'U', 'W',
        ] {
            let rows = glyph_5x7(ch);
            assert!(
                rows.iter().any(|&b| b != 0),
                "glyph '{ch}' must have non-empty bitmap"
            );
        }
    }

    #[test]
    fn draw_world_overlay_renders_grid_ticks_and_color_coded_aabbs() {
        let brick = VoxelBrickAsset {
            id: "box".into(),
            dims: [6, 6, 12],
            pivot: [0.5, 0.5, 0.0],
            frames: vec![VoxelBrickFrame {
                name: "idle".into(),
                voxels: vec![1; 6 * 6 * 12],
                sparse_surface: None,
            }],
        };
        let rig = RigTemplate {
            id: "box_rig".into(),
            walk_reference_speed: 5.0,
            bones: vec![RigBoneSpec {
                id: "body".into(),
                parent_index: None,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Brick {
                    brick_id: "box".into(),
                    default_frame: 0,
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 1000,
                mode: LoopMode::Loop,
                art_tick_hz: 12,
                tracks: vec![],
            }],
            sockets: Vec::new(),
            extensions: None,
        };
        let bundle = VoxletWorldBundle {
            meta: BundleMetadata {
                id: "overlay-test".into(),
                title: "Overlay Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec {
                world_min: [-20.0, -20.0, 0.0],
                world_max: [20.0, 20.0, 48.0],
                base_ground_z: 0.0,
                ..EnvironmentSpec::default()
            },
            chunks: vec![],
            bricks: vec![brick],
            cards: vec![],
            placed_cards: vec![],
            rigs: vec![rig],
            surfels: vec![],
            surfel_bindings: vec![],
            splines: vec![],
            actors: vec![
                // Clean actor on ground -> green (72, 224, 136)
                SceneActorSpec {
                    id: "clean_actor".into(),
                    role_tag: "test".into(),
                    rig_id: "box_rig".into(),
                    initial_position: [-12.0, 0.0, 0.0],
                    initial_yaw: 0.0,
                    scale: 1.0,
                    surface_mode: SurfaceMode::Ground,
                    outline_group: 1,
                    palette_remap: vec![],
                    visual_overrides: vec![],
                    behavior: ActorBehavior::Stationary {
                        clip_id: "idle".into(),
                        phase_offset_ms: 0,
                    },
                },
                // Floating actor -> warning (amber: 250, 196, 64)
                SceneActorSpec {
                    id: "floating_actor".into(),
                    role_tag: "test".into(),
                    rig_id: "box_rig".into(),
                    initial_position: [0.0, 0.0, 10.0],
                    initial_yaw: 0.0,
                    scale: 1.0,
                    surface_mode: SurfaceMode::Ground,
                    outline_group: 2,
                    palette_remap: vec![],
                    visual_overrides: vec![],
                    behavior: ActorBehavior::Stationary {
                        clip_id: "idle".into(),
                        phase_offset_ms: 0,
                    },
                },
                // Out-of-bounds actor -> error (red: 244, 88, 88)
                SceneActorSpec {
                    id: "oob_actor".into(),
                    role_tag: "test".into(),
                    rig_id: "box_rig".into(),
                    initial_position: [22.0, 0.0, 0.0],
                    initial_yaw: 0.0,
                    scale: 1.0,
                    surface_mode: SurfaceMode::Ground,
                    outline_group: 3,
                    palette_remap: vec![],
                    visual_overrides: vec![],
                    behavior: ActorBehavior::Stationary {
                        clip_id: "idle".into(),
                        phase_offset_ms: 0,
                    },
                },
            ],
            director_cues: vec![],
            camera_presets: vec![],
            scroll_tour: vec![],
        };

        let report = inspect_world_bundle(&bundle);
        let cam = CameraState {
            target: [4.0, 0.0, 10.0].into(),
            yaw_rad: 0.35,
            pitch_rad: 0.38,
            ortho_height_voxels: 56.0,
        };
        let mut img = RgbaImage::from_pixel(360, 240, Rgba([20, 24, 32, 255]));
        draw_world_overlay_on_view(&mut img, 0, 0, 360, 240, &bundle, &cam, &report);

        // Verify green (clean), amber (warning), and red (error) wireframe pixels were rendered
        let has_green = img.pixels().any(|p| p[1] > 180 && p[0] < 110 && p[2] < 160);
        let has_amber = img.pixels().any(|p| p[0] > 200 && p[1] > 150 && p[2] < 100);
        let has_red = img.pixels().any(|p| p[0] > 200 && p[1] < 105 && p[2] < 105);
        assert!(has_green, "expected green AABB wireframe for clean actor");
        assert!(has_amber, "expected amber AABB wireframe for warning actor");
        assert!(has_red, "expected red AABB wireframe for error actor");
    }
}
