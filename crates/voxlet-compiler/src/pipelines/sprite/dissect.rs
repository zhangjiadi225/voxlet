use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use voxlet_format::VoxletLimits;

use super::chroma::{
    auto_slice_components, normalize_frames_with_pixelize, premultiplied_lanczos_resize,
    remove_background_floodfill, run_matting_sidecar, tight_alpha_bbox,
};
use super::manifest::{slice_manifest_frames, subsample_frames, try_load_manifest_for_source};
use super::normal_map::generate_sprite_normal_map;
use super::pack_writer::{
    build_dissected_world_bundle, load_rgba_file, write_dissected_pack_and_scene, PackWriteParams,
};
use super::types::{
    ActionClipRange, DissectActionsOptions, DissectSpriteOptions, DissectSpriteReport,
};
use crate::importers::slice_rgba_spritesheet;
use crate::media::storage::load_vxasset_rgba_frames;
use crate::pack::CompileError;
use crate::pipelines::pixelize::{extract_oklab_palette, PixelizeConfig};

fn is_vxasset_dir(path: &Path) -> bool {
    path.is_dir() && path.join("asset.json").is_file()
}

fn load_vxasset_frames(path: &Path) -> Result<(Vec<RgbaImage>, Option<f32>), CompileError> {
    let (_asset, frames, fps) = load_vxasset_rgba_frames(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    Ok((frames, fps))
}

pub(crate) fn resolve_pixelize_with_palette_ref(
    pixelize: Option<&PixelizeConfig>,
    palette_ref: Option<&Path>,
    matting_cmd: Option<&str>,
    bg_tolerance: f32,
) -> Result<Option<PixelizeConfig>, CompileError> {
    let Some(ref_path) = palette_ref else {
        return Ok(pixelize.cloned());
    };
    let ref_img = if is_vxasset_dir(ref_path) {
        let (mut frames, _) = load_vxasset_frames(ref_path)?;
        frames.swap_remove(0)
    } else {
        load_and_key_image(ref_path, matting_cmd, bg_tolerance)?.0
    };
    let mut cfg = pixelize.cloned().unwrap_or_else(|| PixelizeConfig {
        target_height: None,
        bg_tolerance,
        ..PixelizeConfig::default()
    });
    let max_colors = cfg.palette_colors.unwrap_or(32).max(2) as usize;
    let palette = extract_oklab_palette(&ref_img, max_colors);
    if !palette.is_empty() {
        cfg.fixed_palette = Some(palette);
    }
    Ok(Some(cfg))
}

/// Normalizes multi-action raw frame groups so separately generated AI actions with mismatched
/// resolutions share the first (reference) action's median subject height without distorting
/// intra-action pose differences.
fn normalize_cross_action_scales(action_frames: &mut [Vec<RgbaImage>]) {
    let median_height = |frames: &[RgbaImage]| -> Option<f32> {
        let mut hs: Vec<u32> = frames
            .iter()
            .filter_map(|f| tight_alpha_bbox(f).map(|(_, y0, _, y1)| y1 - y0 + 1))
            .collect();
        if hs.is_empty() {
            return None;
        }
        hs.sort_unstable();
        Some(hs[hs.len() / 2] as f32)
    };
    let Some(ref_h) = action_frames.first().and_then(|f| median_height(f)) else {
        return;
    };
    if ref_h < 8.0 {
        return;
    }
    for frames in action_frames.iter_mut().skip(1) {
        let Some(act_h) = median_height(frames) else {
            continue;
        };
        let ratio = ref_h / act_h.max(1.0);
        if (ratio - 1.0).abs() <= 0.06 || !(0.25..=4.0).contains(&ratio) {
            continue;
        }
        for fr in frames.iter_mut() {
            let (w, h) = fr.dimensions();
            let nw = ((w as f32 * ratio).round() as u32).max(1);
            let nh = ((h as f32 * ratio).round() as u32).max(1);
            if (nw, nh) != (w, h) {
                *fr = premultiplied_lanczos_resize(fr, nw, nh);
            }
        }
    }
}

pub(crate) fn load_and_key_image(
    path: &Path,
    matting_cmd: Option<&str>,
    bg_tolerance: f32,
) -> Result<(RgbaImage, Option<[u8; 3]>), CompileError> {
    if is_vxasset_dir(path) {
        let (mut frames, _) = load_vxasset_frames(path)?;
        return Ok((frames.swap_remove(0), None));
    }
    if let Some(cmd) = matting_cmd {
        let mut img = run_matting_sidecar(cmd, path)?;
        // Preserve existing alpha produced by an external matting model without risking
        // border flood-fill eroding dark outlines.
        if img.pixels().any(|p| p[3] < 250) {
            return Ok((img, None));
        }
        let bg = if bg_tolerance > 0.0 {
            remove_background_floodfill(&mut img, bg_tolerance)
        } else {
            None
        };
        return Ok((img, bg));
    }
    let mut img = load_rgba_file(path)?;
    let bg = if bg_tolerance > 0.0 {
        remove_background_floodfill(&mut img, bg_tolerance)
    } else {
        None
    };
    Ok((img, bg))
}

pub(crate) fn write_sprite_normal_maps(
    id: &str,
    norm_frames: &[RgbaImage],
    out_pack_dir: &Path,
) -> Result<(), CompileError> {
    let cards_dir = out_pack_dir.join("cards");
    let use_3_digits = norm_frames.len() >= 100;
    for (i, frame) in norm_frames.iter().enumerate() {
        let stem = if use_3_digits {
            format!("{id}_f{i:03}")
        } else {
            format!("{id}_f{i:02}")
        };
        let normal_img = generate_sprite_normal_map(frame, 2.0);
        let out_path = cards_dir.join(format!("{stem}_normal.png"));
        normal_img.save(&out_path).map_err(|e| CompileError::Io {
            path: out_path.display().to_string(),
            message: e.to_string(),
        })?;
    }
    Ok(())
}

/// Dissects a single spritesheet (optionally paired with a sibling/explicit JSON manifest,
/// `--grid`, or `--auto-slice`) into a lossless true-color RGBA8 Asset Pack + optional showcase scene.
pub fn dissect_spritesheet_to_pack(
    image_path: &Path,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &DissectSpriteOptions,
) -> Result<DissectSpriteReport, CompileError> {
    with_spritesheet(image_path, opts, |params| {
        let rep = write_dissected_pack_and_scene(params, out_pack_dir, out_scene_dir)?;
        if opts.export_normal_map {
            write_sprite_normal_maps(&opts.id, params.norm_frames, out_pack_dir)?;
        }
        Ok(rep)
    })
}

/// Compile the same frames and clips directly, without exporting a source pack
/// or pulling the general-purpose scene and asset-pack importers into mobile SDKs.
pub fn dissect_spritesheet_to_vxc(
    image_path: &Path,
    opts: &DissectSpriteOptions,
    limits: &VoxletLimits,
) -> Result<(Vec<u8>, DissectSpriteReport), CompileError> {
    let (bundle, report) = with_spritesheet(image_path, opts, |params| {
        Ok(build_dissected_world_bundle(params))
    })?;
    bundle.validate_limits(limits)?;
    Ok((bundle.encode_vxc()?, report))
}

fn with_spritesheet<T>(
    image_path: &Path,
    opts: &DissectSpriteOptions,
    finish: impl FnOnce(&PackWriteParams<'_>) -> Result<T, CompileError>,
) -> Result<T, CompileError> {
    let (raw_frames, base_fps, detected_bg, used_manifest) = if is_vxasset_dir(image_path) {
        let (frames, fps) = load_vxasset_frames(image_path)?;
        let sliced = if frames.len() == 1 {
            let sheet = frames.into_iter().next().unwrap();
            if opts.auto_slice {
                auto_slice_components(&sheet)
            } else if let Some((cols, rows)) = opts.grid {
                slice_rgba_spritesheet(&sheet, cols, rows)
            } else {
                vec![sheet]
            }
        } else {
            frames
        };
        (sliced, fps.unwrap_or(opts.fps), None, false)
    } else {
        let (sheet, detected_bg) = load_and_key_image(
            image_path,
            opts.matting_cmd.as_deref(),
            opts.bg_tolerance,
        )?;

        let preferred_state = opts.clips.first().map(|c| c.id.as_str());
        let manifest = if opts.auto_slice || opts.grid.is_some() {
            None
        } else {
            try_load_manifest_for_source(image_path, opts.manifest_path.as_deref(), preferred_state)?
        };
        let used_manifest = manifest.is_some();

        let (raw_frames, base_fps) = if let Some(m) = manifest {
            let frs = slice_manifest_frames(&sheet, &m);
            (frs, m.fps.unwrap_or(opts.fps))
        } else if opts.auto_slice {
            (auto_slice_components(&sheet), opts.fps)
        } else if let Some((cols, rows)) = opts.grid {
            (slice_rgba_spritesheet(&sheet, cols, rows), opts.fps)
        } else {
            (vec![sheet], opts.fps)
        };
        (raw_frames, base_fps, detected_bg, used_manifest)
    };

    let (subsampled, eff_fps) = if opts.clips.is_empty() {
        subsample_frames(raw_frames, base_fps, opts.stride, opts.max_frames_per_action)
    } else {
        (raw_frames, base_fps)
    };
    let final_fps = opts
        .output_fps
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(eff_fps);

    let effective_pixelize = resolve_pixelize_with_palette_ref(
        opts.pixelize.as_ref(),
        opts.palette_ref.as_deref(),
        opts.matting_cmd.as_deref(),
        opts.bg_tolerance,
    )?;

    let (norm_frames, frame_size) = normalize_frames_with_pixelize(
        &subsampled,
        opts.target_height,
        opts.align,
        used_manifest,
        effective_pixelize.as_ref(),
    );
    drop(subsampled);

    let clip_ranges: Vec<ActionClipRange> = if opts.clips.is_empty() {
        vec![ActionClipRange {
            looped: true,
            id: "idle".into(),
            start_frame: 0,
            end_frame_incl: norm_frames.len().saturating_sub(1),
            fps: final_fps,
        }]
    } else {
        opts.clips
            .iter()
            .map(|c| ActionClipRange {
                looped: true,
                id: c.id.clone(),
                start_frame: c.start_frame,
                end_frame_incl: c.end_frame_incl,
                fps: final_fps,
            })
            .collect()
    };

    finish(&PackWriteParams {
        id: &opts.id,
        norm_frames: &norm_frames,
        frame_size,
        clip_ranges: &clip_ranges,
        world_height_voxels: opts.world_height_voxels,
        detected_bg_rgb: detected_bg,
        indexed_delta: opts.indexed_delta,
    })
}

/// Dissects multiple named actions (each a spritesheet + optional manifest OR a list of frame images)
/// into ONE unified true-color Asset Pack where every clip shares identical canvas dimensions and scale.
pub fn dissect_actions_to_pack(
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &DissectActionsOptions,
) -> Result<DissectSpriteReport, CompileError> {
    if opts.actions.is_empty() {
        return Err(CompileError::Json {
            path: opts.id.clone(),
            message: "at least one action is required".into(),
        });
    }

    let mut action_frame_groups: Vec<Vec<RgbaImage>> = Vec::with_capacity(opts.actions.len());
    let mut action_fps_list: Vec<f32> = Vec::with_capacity(opts.actions.len());
    let mut detected_bg: Option<[u8; 3]> = None;
    let mut all_used_manifest = true;

    for action in &opts.actions {
        if action.sources.is_empty() {
            return Err(CompileError::Json {
                path: action.clip_id.clone(),
                message: "action has no source images".into(),
            });
        }

        let (raw_frames, base_fps, used_manifest) = if action.sources.len() == 1 {
            let src = &action.sources[0];
            if is_vxasset_dir(src) {
                let (frs, asset_fps) = load_vxasset_frames(src)?;
                let fps = action.fps.or(asset_fps).unwrap_or(opts.default_fps);
                (frs, fps, false)
            } else {
                let (sheet, bg) =
                    load_and_key_image(src, opts.matting_cmd.as_deref(), opts.bg_tolerance)?;
                if detected_bg.is_none() {
                    detected_bg = bg;
                }
                let manifest = try_load_manifest_for_source(
                    src,
                    action.manifest_path.as_deref(),
                    Some(&action.clip_id),
                )?;
                if let Some(m) = manifest {
                    let frs = slice_manifest_frames(&sheet, &m);
                    let fps = action.fps.or(m.fps).unwrap_or(opts.default_fps);
                    (frs, fps, true)
                } else if let Some((cols, rows)) = action.grid {
                    let frs = slice_rgba_spritesheet(&sheet, cols, rows);
                    (frs, action.fps.unwrap_or(opts.default_fps), false)
                } else {
                    (vec![sheet], action.fps.unwrap_or(opts.default_fps), false)
                }
            }
        } else {
            let mut frs = Vec::with_capacity(action.sources.len());
            for src in &action.sources {
                let (im, bg) =
                    load_and_key_image(src, opts.matting_cmd.as_deref(), opts.bg_tolerance)?;
                if detected_bg.is_none() {
                    detected_bg = bg;
                }
                frs.push(im);
            }
            (frs, action.fps.unwrap_or(opts.default_fps), false)
        };

        if !used_manifest {
            all_used_manifest = false;
        }

        let (subsampled, eff_fps) =
            subsample_frames(raw_frames, base_fps, opts.stride, opts.max_frames_per_action);
        let final_fps = opts
            .output_fps
            .filter(|f| f.is_finite() && *f > 0.0)
            .unwrap_or(eff_fps);
        action_frame_groups.push(subsampled);
        action_fps_list.push(final_fps);
    }

    if !all_used_manifest && action_frame_groups.len() > 1 {
        normalize_cross_action_scales(&mut action_frame_groups);
    }

    let mut all_raw_frames: Vec<RgbaImage> = Vec::new();
    let mut clip_ranges: Vec<ActionClipRange> = Vec::with_capacity(opts.actions.len());
    for ((action, group), final_fps) in opts
        .actions
        .iter()
        .zip(action_frame_groups)
        .zip(action_fps_list)
    {
        let start_frame = all_raw_frames.len();
        all_raw_frames.extend(group);
        let end_frame_incl = all_raw_frames.len().saturating_sub(1);
        clip_ranges.push(ActionClipRange {
            looped: true,
            id: action.clip_id.clone(),
            start_frame,
            end_frame_incl,
            fps: final_fps,
        });
    }

    let effective_pixelize = resolve_pixelize_with_palette_ref(
        opts.pixelize.as_ref(),
        opts.palette_ref.as_deref(),
        opts.matting_cmd.as_deref(),
        opts.bg_tolerance,
    )?;

    let (norm_frames, frame_size) = normalize_frames_with_pixelize(
        &all_raw_frames,
        opts.target_height,
        opts.align,
        all_used_manifest,
        effective_pixelize.as_ref(),
    );

    write_dissected_pack_and_scene(
        &PackWriteParams {
            id: &opts.id,
            norm_frames: &norm_frames,
            frame_size,
            clip_ranges: &clip_ranges,
            world_height_voxels: opts.world_height_voxels,
            detected_bg_rgb: detected_bg,
            indexed_delta: opts.indexed_delta,
        },
        out_pack_dir,
        out_scene_dir,
    )
}

/// Dissects a directory of individual state frames (such as `crosspet/characters/deepseek/*.webp`)
/// into one clip per file stem plus a `"tour"` clip cycling through every loaded state.
pub fn dissect_dir_to_pack(
    dir: &Path,
    states_filter: Option<&[String]>,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &DissectSpriteOptions,
) -> Result<DissectSpriteReport, CompileError> {
    let mut by_stem: HashMap<String, PathBuf> = HashMap::new();
    let entries = fs::read_dir(dir).map_err(|e| CompileError::Io {
        path: dir.display().to_string(),
        message: e.to_string(),
    })?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "webp" && ext != "png" {
            continue;
        }
        if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
            by_stem.insert(stem.to_string(), p);
        }
    }

    let selected: Vec<(String, PathBuf)> = if let Some(filter) = states_filter {
        let mut list = Vec::new();
        for state in filter {
            let key = state.trim();
            if key.is_empty() {
                continue;
            }
            if let Some(p) = by_stem.get(key) {
                list.push((key.to_string(), p.clone()));
            }
        }
        list
    } else {
        let mut list: Vec<(String, PathBuf)> = by_stem.into_iter().collect();
        list.sort_by(|a, b| a.0.cmp(&b.0));
        list
    };

    if selected.is_empty() {
        return Err(CompileError::Io {
            path: dir.display().to_string(),
            message: "no matching .webp/.png state images found in directory".into(),
        });
    }

    let mut raw_frames = Vec::with_capacity(selected.len());
    let mut clip_ranges = Vec::with_capacity(selected.len() + 1);
    let mut detected_bg: Option<[u8; 3]> = None;

    let dir_fps = opts
        .output_fps
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(opts.fps);
    for (idx, (stem, path)) in selected.into_iter().enumerate() {
        let (im, bg) =
            load_and_key_image(&path, opts.matting_cmd.as_deref(), opts.bg_tolerance)?;
        if detected_bg.is_none() {
            detected_bg = bg;
        }
        raw_frames.push(im);
        clip_ranges.push(ActionClipRange {
            looped: true,
            id: stem,
            start_frame: idx,
            end_frame_incl: idx,
            fps: dir_fps,
        });
    }

    if raw_frames.len() > 1 {
        clip_ranges.push(ActionClipRange {
            looped: true,
            id: "tour".into(),
            start_frame: 0,
            end_frame_incl: raw_frames.len() - 1,
            fps: dir_fps,
        });
    }

    let effective_pixelize = resolve_pixelize_with_palette_ref(
        opts.pixelize.as_ref(),
        opts.palette_ref.as_deref(),
        opts.matting_cmd.as_deref(),
        opts.bg_tolerance,
    )?;

    let (norm_frames, frame_size) = normalize_frames_with_pixelize(
        &raw_frames,
        opts.target_height,
        opts.align,
        false,
        effective_pixelize.as_ref(),
    );

    let rep = write_dissected_pack_and_scene(
        &PackWriteParams {
            id: &opts.id,
            norm_frames: &norm_frames,
            frame_size,
            clip_ranges: &clip_ranges,
            world_height_voxels: opts.world_height_voxels,
            detected_bg_rgb: detected_bg,
            indexed_delta: opts.indexed_delta,
        },
        out_pack_dir,
        out_scene_dir,
    )?;
    if opts.export_normal_map {
        write_sprite_normal_maps(&opts.id, &norm_frames, out_pack_dir)?;
    }
    Ok(rep)
}
