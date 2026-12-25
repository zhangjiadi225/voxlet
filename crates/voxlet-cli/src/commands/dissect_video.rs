use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;
use voxlet_compiler::{
    dissect_single_video_to_pack, dissect_video_to_pack, parse_align_mode,
    parse_video_action_spec, DissectVideoOptions, PixelDownscaleMode, PixelizeConfig,
    SpriteAlignMode, VideoActionInput,
};

use super::{compile_scene_dir_to_vxc, TempWorkDir};

fn parse_downscale_mode(s: &str) -> Result<Option<PixelDownscaleMode>, String> {
    match s.to_ascii_lowercase().as_str() {
        "contrast" => Ok(Some(PixelDownscaleMode::Contrast)),
        "lanczos" => Ok(Some(PixelDownscaleMode::Lanczos)),
        "nearest" => Ok(Some(PixelDownscaleMode::Nearest)),
        "center" => Ok(Some(PixelDownscaleMode::Center)),
        "none" | "off" => Ok(None),
        other => Err(format!(
            "invalid --pixelize-mode '{other}', expected contrast, lanczos, nearest, center, or none"
        )),
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut video_path: Option<PathBuf> = None;
    let mut actions: Vec<VideoActionInput> = Vec::new();
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut out_vxc: Option<PathBuf> = None;
    let mut as_json = false;
    let mut id: String = "video_sprite".into();
    let mut fps: f32 = 24.0;
    let mut max_frames: Option<usize> = Some(240);
    let mut target_height: u32 = 160;
    let mut world_height_voxels: f32 = 28.0;
    let mut bg_tolerance: f32 = 38.0;
    let mut align: SpriteAlignMode = SpriteAlignMode::Auto;
    let mut pixelize_mode: Option<PixelDownscaleMode> = Some(PixelDownscaleMode::Contrast);
    let mut outline_expand: f32 = 0.55;
    let mut palette_colors: Option<u16> = None;
    let mut palette_ref: Option<PathBuf> = None;
    let mut auto_loop = false;
    let mut min_loop_frames: Option<usize> = None;
    let mut max_loop_frames: Option<usize> = None;
    let mut dither_strength: Option<f32> = None;
    let mut matting_cmd: Option<String> = None;
    let mut export_normal_map = false;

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
            "--out-vxc" | "-o" => {
                i += 1;
                out_vxc = Some(PathBuf::from(
                    args.get(i).ok_or("missing --out-vxc <bundle.vxc>")?,
                ));
            }
            "--json" => {
                as_json = true;
            }
            "--id" => {
                i += 1;
                id = args.get(i).ok_or("missing --id")?.to_string();
            }
            "--action" => {
                i += 1;
                let spec = args
                    .get(i)
                    .ok_or("missing --action clip_id:video.mp4")?;
                actions.push(parse_video_action_spec(spec)?);
            }
            "--fps" => {
                i += 1;
                fps = args
                    .get(i)
                    .ok_or("missing --fps")?
                    .parse()
                    .map_err(|_| "invalid --fps")?;
                if !fps.is_finite() || fps <= 0.0 {
                    return Err("--fps must be > 0".into());
                }
            }
            "--max-frames" => {
                i += 1;
                let n: usize = args
                    .get(i)
                    .ok_or("missing --max-frames")?
                    .parse()
                    .map_err(|_| "invalid --max-frames")?;
                max_frames = if n == 0 { None } else { Some(n) };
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
            "--pixelize-mode" => {
                i += 1;
                pixelize_mode = parse_downscale_mode(
                    args.get(i).ok_or("missing --pixelize-mode")?,
                )?;
            }
            "--outline-expand" => {
                i += 1;
                let v: f32 = args
                    .get(i)
                    .ok_or("missing --outline-expand")?
                    .parse()
                    .map_err(|_| "invalid --outline-expand")?;
                if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                    return Err("--outline-expand must be within 0.0..=1.0".into());
                }
                outline_expand = v;
            }
            "--palette-colors" => {
                i += 1;
                let k: u16 = args
                    .get(i)
                    .ok_or("missing --palette-colors")?
                    .parse()
                    .map_err(|_| "invalid --palette-colors")?;
                if k < 2 {
                    return Err("--palette-colors must be >= 2".into());
                }
                palette_colors = Some(k);
            }
            "--palette-ref" => {
                i += 1;
                palette_ref = Some(PathBuf::from(
                    args.get(i).ok_or("missing --palette-ref <anchor.png|dir.vxasset>")?,
                ));
            }
            "--auto-loop" => {
                auto_loop = true;
            }
            "--min-loop-frames" => {
                i += 1;
                let n: usize = args
                    .get(i)
                    .ok_or("missing --min-loop-frames")?
                    .parse()
                    .map_err(|_| "invalid --min-loop-frames")?;
                min_loop_frames = Some(n);
            }
            "--max-loop-frames" => {
                i += 1;
                let n: usize = args
                    .get(i)
                    .ok_or("missing --max-loop-frames")?
                    .parse()
                    .map_err(|_| "invalid --max-loop-frames")?;
                max_loop_frames = Some(n);
            }
            "--dither" => {
                i += 1;
                let v: f32 = args
                    .get(i)
                    .ok_or("missing --dither")?
                    .parse()
                    .map_err(|_| "invalid --dither")?;
                if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                    return Err("--dither must be within 0.0..=1.0".into());
                }
                dither_strength = Some(v);
            }
            "--bg-tolerance" => {
                i += 1;
                bg_tolerance = args
                    .get(i)
                    .ok_or("missing --bg-tolerance")?
                    .parse()
                    .map_err(|_| "invalid --bg-tolerance")?;
            }
            "--matting-cmd" => {
                i += 1;
                matting_cmd = Some(
                    args.get(i)
                        .ok_or("missing --matting-cmd <cmd>")?
                        .to_string(),
                );
            }
            "--align" => {
                i += 1;
                align = parse_align_mode(args.get(i).ok_or("missing --align")?)?;
            }
            "--export-normal-map" => {
                export_normal_map = true;
            }
            other if !other.starts_with('-') => {
                video_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    if out_pack.is_none() && out_vxc.is_none() {
        return Err("at least one of --out-vxc <bundle.vxc> or --out-pack <dir> is required".into());
    }
    let _temp_work = if out_pack.is_none() || (out_vxc.is_some() && out_scene.is_none()) {
        Some(TempWorkDir::new("dissect-video")?)
    } else {
        None
    };
    let pack_dir = out_pack
        .clone()
        .unwrap_or_else(|| _temp_work.as_ref().unwrap().0.join("pack"));
    let effective_scene = out_scene.clone().or_else(|| {
        out_vxc
            .as_ref()
            .map(|_| _temp_work.as_ref().unwrap().0.join("scene"))
    });
    let out_scene = effective_scene;
    let pixelize = pixelize_mode.map(|mode| {
        let defaults = PixelizeConfig::default();
        PixelizeConfig {
            mode,
            outline_expand,
            palette_colors,
            dither_strength: dither_strength.unwrap_or(defaults.dither_strength),
            bg_tolerance,
            ..defaults
        }
    });

    let opts = DissectVideoOptions {
        id: id.clone(),
        actions,
        fps,
        max_frames_per_action: max_frames,
        target_height,
        world_height_voxels,
        bg_tolerance,
        align,
        pixelize,
        palette_ref,
        auto_loop,
        min_loop_frames,
        max_loop_frames,
        matting_cmd,
        export_normal_map,
        ffmpeg_bin: None,
    };

    let t0 = Instant::now();
    let rep = match (video_path, opts.actions.is_empty()) {
        (Some(_), false) => {
            return Err("pass either a positional <video> or --action clip:video, not both".into());
        }
        (None, true) => {
            return Err("missing <video.mp4|webm|gif> path (or --action clip:video)".into());
        }
        (Some(vp), true) => {
            dissect_single_video_to_pack(&vp, &pack_dir, out_scene.as_deref(), &opts)
                .map_err(|e| e.to_string())?
        }
        (None, false) => dissect_video_to_pack(&pack_dir, out_scene.as_deref(), &opts)
            .map_err(|e| e.to_string())?,
    };

    let vxc_bytes = if let Some(vxc_path) = out_vxc.as_deref() {
        let scene_dir = out_scene
            .as_deref()
            .ok_or("internal error: missing scene dir for --out-vxc")?;
        let (_, len) = compile_scene_dir_to_vxc(scene_dir, vxc_path)?;
        Some(len)
    } else {
        None
    };

    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "id": id,
                "out_pack": out_pack.as_ref().map(|p| p.display().to_string()),
                "out_scene": out_scene.as_ref().filter(|_| out_pack.is_some()).map(|p| p.display().to_string()),
                "out_vxc": out_vxc.as_ref().map(|p| p.display().to_string()),
                "vxc_bytes": vxc_bytes,
                "frame_count": rep.frame_count,
                "frame_size": rep.frame_size,
                "detected_bg_rgb": rep.detected_bg_rgb,
                "clip_ids": rep.clip_ids,
                "elapsed_ms": elapsed_ms,
            }))
            .map_err(|e| e.to_string())?
        );
    } else if let Some(vxc_path) = out_vxc.as_deref() {
        println!(
            "Dissected '{id}' video -> {} ({:.1} KB .vxc) in {:.1} ms\n  frames: {} ({}x{}, indexed-delta-256 enabled), bg_key: {:?}, clips: [{}]",
            vxc_path.display(),
            vxc_bytes.unwrap_or(0) as f64 / 1024.0,
            elapsed_ms,
            rep.frame_count,
            rep.frame_size[0],
            rep.frame_size[1],
            rep.detected_bg_rgb,
            rep.clip_ids.join(", ")
        );
    } else {
        println!(
            "Dissected '{id}' video -> {} in {:.1} ms\n  frames: {} ({}x{}, indexed-delta-256 enabled), bg_key: {:?}, clips: [{}]",
            pack_dir.display(),
            elapsed_ms,
            rep.frame_count,
            rep.frame_size[0],
            rep.frame_size[1],
            rep.detected_bg_rgb,
            rep.clip_ids.join(", ")
        );
    }
    Ok(())
}
