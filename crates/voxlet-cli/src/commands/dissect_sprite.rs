use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;
use voxlet_compiler::pack::use_indexed_delta;
use voxlet_compiler::pipelines::sprite::{import_hand_drawn_to_pack, HandDrawnOptions};
use voxlet_compiler::{
    dissect_actions_to_pack, dissect_dir_to_pack, dissect_spritesheet_to_pack,
    export_layer_normal_maps, parse_align_mode, parse_clip_specs, DissectActionsOptions,
    DissectSpriteOptions, PixelDownscaleMode, PixelizeConfig, SpriteActionInput, SpriteAlignMode,
};

use super::{compile_scene_dir_to_vxc, TempWorkDir};

fn parse_downscale_mode(s: &str) -> Result<PixelDownscaleMode, String> {
    match s.to_ascii_lowercase().as_str() {
        "contrast" => Ok(PixelDownscaleMode::Contrast),
        "lanczos" => Ok(PixelDownscaleMode::Lanczos),
        "nearest" => Ok(PixelDownscaleMode::Nearest),
        "center" => Ok(PixelDownscaleMode::Center),
        other => Err(format!(
            "invalid --pixelize-mode '{other}', expected contrast, lanczos, nearest, or center"
        )),
    }
}

fn parse_action_spec(spec: &str) -> Result<SpriteActionInput, String> {
    let (clip_id, rest) = spec.split_once(':').ok_or_else(|| {
        format!("invalid --action '{spec}', expected clip_id:src1[,src2...][:manifest.json]")
    })?;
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

pub fn run(args: &[String]) -> Result<(), String> {
    let mut hand_drawn = false;
    let mut incompatible = None;
    let mut image_path: Option<PathBuf> = None;
    let mut from_dir: Option<PathBuf> = None;
    let mut states_str: Option<String> = None;
    let mut actions: Vec<SpriteActionInput> = Vec::new();
    let mut manifest_path: Option<PathBuf> = None;
    let mut out_pack: Option<PathBuf> = None;
    let mut out_scene: Option<PathBuf> = None;
    let mut out_vxc: Option<PathBuf> = None;
    let mut as_json = false;
    let mut id: Option<String> = None;
    let mut grid: Option<(u32, u32)> = None;
    let mut auto_slice = false;
    let mut target_height: u32 = 128;
    let mut world_height_voxels: f32 = 24.0;
    let mut clips_str: Option<String> = None;
    let mut fps: f32 = 6.0;
    let mut output_fps: Option<f32> = None;
    let mut stride: usize = 1;
    let mut max_frames: Option<usize> = None;
    let mut align: SpriteAlignMode = SpriteAlignMode::Auto;
    let mut bg_tolerance: f32 = 38.0;
    let mut pixelize_mode: Option<PixelDownscaleMode> = None;
    let mut outline_expand: Option<f32> = None;
    let mut palette_colors: Option<u16> = None;
    let mut palette_ref: Option<PathBuf> = None;
    let mut indexed_delta: Option<bool> = None;
    let mut dither_strength: Option<f32> = None;
    let mut matting_cmd: Option<String> = None;
    let mut export_normal_map = false;

    let mut i = 0;
    while i < args.len() {
        // A hand-drawn canvas is immutable. Reject conflicting options rather
        // than silently skipping a requested transform or applying a default.
        let arg = args[i].as_str();
        if arg.starts_with('-')
            && !matches!(
                arg,
                "--hand-drawn"
                    | "--out-pack"
                    | "--out-scene"
                    | "--out-vxc"
                    | "-o"
                    | "--json"
                    | "--id"
                    | "--grid"
                    | "--fps"
                    | "--world-height"
            )
        {
            incompatible = Some(arg);
        }
        match arg {
            "--hand-drawn" => hand_drawn = true,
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
                id = Some(args.get(i).ok_or("missing --id")?.to_string());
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
                from_dir = Some(PathBuf::from(
                    args.get(i).ok_or("missing --from-dir <dir>")?,
                ));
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
            "--output-fps" => {
                i += 1;
                let v: f32 = args
                    .get(i)
                    .ok_or("missing --output-fps")?
                    .parse()
                    .map_err(|_| "invalid --output-fps")?;
                if !v.is_finite() || v <= 0.0 {
                    return Err("--output-fps must be > 0".into());
                }
                output_fps = Some(v);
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
            "--pixelize-mode" => {
                i += 1;
                pixelize_mode = Some(parse_downscale_mode(
                    args.get(i).ok_or("missing --pixelize-mode")?,
                )?);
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
                outline_expand = Some(v);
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
                    args.get(i)
                        .ok_or("missing --palette-ref <anchor.png|dir.vxasset>")?,
                ));
            }
            "--indexed-delta" => {
                indexed_delta = Some(true);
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
            "--matting-cmd" => {
                i += 1;
                matting_cmd = Some(
                    args.get(i)
                        .ok_or("missing --matting-cmd <cmd>")?
                        .to_string(),
                );
            }
            "--export-normal-map" => {
                export_normal_map = true;
            }
            other if !other.starts_with('-') => {
                if image_path.is_some() {
                    incompatible = Some("multiple input images");
                }
                image_path = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown option '{other}'")),
        }
        i += 1;
    }

    if hand_drawn {
        if let Some(arg) = incompatible {
            return Err(format!("{arg} cannot be combined with --hand-drawn"));
        }
        if out_scene.is_some() && out_pack.is_none() {
            return Err("--hand-drawn --out-scene needs a persistent --out-pack directory".into());
        }
    }

    let id = id.unwrap_or_else(|| {
        image_path
            .as_deref()
            .or(from_dir.as_deref())
            .and_then(|p| p.file_stem().and_then(|s| s.to_str()))
            .map(|stem| {
                let cleaned: String = stem
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                            c.to_ascii_lowercase()
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let trimmed = cleaned.trim_matches('_');
                if trimmed.is_empty() {
                    "sprite".to_string()
                } else {
                    trimmed.to_string()
                }
            })
            .unwrap_or_else(|| "sprite".to_string())
    });

    if out_pack.is_none() && out_vxc.is_none() {
        return Err(
            "at least one of --out-vxc <bundle.vxc> or --out-pack <dir> is required".into(),
        );
    }
    let _temp_work = if out_pack.is_none() || (out_vxc.is_some() && out_scene.is_none()) {
        Some(TempWorkDir::new("dissect-sprite")?)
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
    let pixelize = if pixelize_mode.is_some()
        || outline_expand.is_some()
        || palette_colors.is_some()
        || dither_strength.is_some()
    {
        let defaults = PixelizeConfig::default();
        Some(PixelizeConfig {
            mode: pixelize_mode.unwrap_or(defaults.mode),
            outline_expand: outline_expand.unwrap_or(defaults.outline_expand),
            palette_colors: palette_colors.or(defaults.palette_colors),
            dither_strength: dither_strength.unwrap_or(defaults.dither_strength),
            bg_tolerance,
            ..defaults
        })
    } else {
        None
    };
    let t0 = Instant::now();

    let rep = if hand_drawn {
        import_hand_drawn_to_pack(
            image_path
                .as_deref()
                .ok_or("--hand-drawn requires an RGBA8 PNG")?,
            &pack_dir,
            effective_scene.as_deref(),
            &HandDrawnOptions {
                id: &id,
                grid,
                fps,
                world_height_voxels,
            },
        )
        .map_err(|e| e.to_string())?
    } else if !actions.is_empty() {
        let rep = dissect_actions_to_pack(
            &pack_dir,
            effective_scene.as_deref(),
            &DissectActionsOptions {
                id: id.clone(),
                actions,
                target_height,
                world_height_voxels,
                default_fps: fps,
                output_fps,
                max_frames_per_action: max_frames,
                stride,
                bg_tolerance,
                align,
                pixelize,
                palette_ref,
                indexed_delta,
                matting_cmd: matting_cmd.clone(),
            },
        )
        .map_err(|e| e.to_string())?;
        if export_normal_map {
            export_layer_normal_maps(&pack_dir.join("cards"), 2.0).map_err(|e| e.to_string())?;
        }
        rep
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
            effective_scene.as_deref(),
            &DissectSpriteOptions {
                id: id.clone(),
                target_height,
                world_height_voxels,
                fps,
                output_fps,
                bg_tolerance,
                align,
                pixelize,
                palette_ref,
                indexed_delta,
                matting_cmd: matting_cmd.clone(),
                export_normal_map,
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
            effective_scene.as_deref(),
            &DissectSpriteOptions {
                id: id.clone(),
                grid,
                auto_slice,
                target_height,
                clips,
                fps,
                output_fps,
                bg_tolerance,
                world_height_voxels,
                max_frames_per_action: max_frames,
                stride,
                align,
                manifest_path,
                pixelize,
                palette_ref,
                indexed_delta,
                matting_cmd,
                export_normal_map,
            },
        )
        .map_err(|e| e.to_string())?
    };

    let vxc_bytes = if let Some(vxc_path) = out_vxc.as_deref() {
        let scene_dir = effective_scene
            .as_deref()
            .ok_or("internal error: missing scene dir for --out-vxc")?;
        let (_, len) = compile_scene_dir_to_vxc(scene_dir, vxc_path)?;
        Some(len)
    } else {
        None
    };

    let codec_label = if !hand_drawn && use_indexed_delta(indexed_delta, rep.frame_count) {
        "indexed-delta 256c"
    } else {
        "RGBA8 lossless"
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
                "codec": codec_label,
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
            "Dissected '{id}' spritesheet -> {} ({:.1} KB .vxc) in {:.1} ms\n  frames: {} ({}x{} {codec_label}), bg_key: {:?}, clips: [{}]",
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
            "Dissected '{id}' spritesheet -> {} in {:.1} ms\n  frames: {} ({}x{} {codec_label}), bg_key: {:?}, clips: [{}]",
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

#[cfg(test)]
mod tests {
    #[test]
    fn hand_drawn_rejects_pixel_processing_regardless_of_option_order() {
        for (arguments, conflict) in [
            ("art.png --hand-drawn --indexed-delta", "--indexed-delta"),
            (
                "art.png --target-height 128 --hand-drawn",
                "--target-height",
            ),
            ("--hand-drawn art.png --bg-tolerance 0", "--bg-tolerance"),
            ("--hand-drawn art.png other.png", "multiple input images"),
        ] {
            let args: Vec<_> = arguments.split_whitespace().map(str::to_owned).collect();
            let error = super::run(&args).unwrap_err();
            assert!(error.contains(conflict) && error.contains("--hand-drawn"));
        }
    }
}
