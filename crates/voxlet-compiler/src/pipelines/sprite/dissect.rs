use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use image::RgbaImage;

use super::chroma::{
    auto_slice_components, normalize_frames_with_mode, remove_background_floodfill,
};
use super::manifest::{slice_manifest_frames, subsample_frames, try_load_manifest_for_source};
use super::pack_writer::{load_rgba_file, write_dissected_pack_and_scene, PackWriteParams};
use super::types::{
    ActionClipRange, DissectActionsOptions, DissectSpriteOptions, DissectSpriteReport,
};
use crate::importers::slice_rgba_spritesheet;
use crate::pack::CompileError;

/// Dissects a single spritesheet (optionally paired with a sibling/explicit JSON manifest,
/// `--grid`, or `--auto-slice`) into a lossless true-color RGBA8 Asset Pack + optional showcase scene.
pub fn dissect_spritesheet_to_pack(
    image_path: &Path,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &DissectSpriteOptions,
) -> Result<DissectSpriteReport, CompileError> {
    let mut sheet = load_rgba_file(image_path)?;
    let detected_bg = remove_background_floodfill(&mut sheet, opts.bg_tolerance);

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

    let (subsampled, eff_fps) = if opts.clips.is_empty() {
        subsample_frames(raw_frames, base_fps, opts.stride, opts.max_frames_per_action)
    } else {
        (raw_frames, base_fps)
    };

    let (norm_frames, frame_size) =
        normalize_frames_with_mode(&subsampled, opts.target_height, opts.align, used_manifest);

    let clip_ranges: Vec<ActionClipRange> = if opts.clips.is_empty() {
        vec![ActionClipRange {
            id: "idle".into(),
            start_frame: 0,
            end_frame_incl: norm_frames.len().saturating_sub(1),
            fps: eff_fps,
        }]
    } else {
        opts.clips
            .iter()
            .map(|c| ActionClipRange {
                id: c.id.clone(),
                start_frame: c.start_frame,
                end_frame_incl: c.end_frame_incl,
                fps: eff_fps,
            })
            .collect()
    };

    write_dissected_pack_and_scene(
        &PackWriteParams {
            id: &opts.id,
            norm_frames: &norm_frames,
            frame_size,
            clip_ranges: &clip_ranges,
            world_height_voxels: opts.world_height_voxels,
            detected_bg_rgb: detected_bg,
        },
        out_pack_dir,
        out_scene_dir,
    )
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

    let mut all_raw_frames: Vec<RgbaImage> = Vec::new();
    let mut clip_ranges: Vec<ActionClipRange> = Vec::with_capacity(opts.actions.len());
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
            let mut sheet = load_rgba_file(src)?;
            let bg = remove_background_floodfill(&mut sheet, opts.bg_tolerance);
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
        } else {
            let mut frs = Vec::with_capacity(action.sources.len());
            for src in &action.sources {
                let mut im = load_rgba_file(src)?;
                let bg = remove_background_floodfill(&mut im, opts.bg_tolerance);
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
        let final_fps = opts.output_fps.unwrap_or(eff_fps);
        let start_frame = all_raw_frames.len();
        all_raw_frames.extend(subsampled);
        let end_frame_incl = all_raw_frames.len().saturating_sub(1);
        clip_ranges.push(ActionClipRange {
            id: action.clip_id.clone(),
            start_frame,
            end_frame_incl,
            fps: final_fps,
        });
    }

    let (norm_frames, frame_size) = normalize_frames_with_mode(
        &all_raw_frames,
        opts.target_height,
        opts.align,
        all_used_manifest,
    );

    write_dissected_pack_and_scene(
        &PackWriteParams {
            id: &opts.id,
            norm_frames: &norm_frames,
            frame_size,
            clip_ranges: &clip_ranges,
            world_height_voxels: opts.world_height_voxels,
            detected_bg_rgb: detected_bg,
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

    for (idx, (stem, path)) in selected.into_iter().enumerate() {
        let mut im = load_rgba_file(&path)?;
        let bg = remove_background_floodfill(&mut im, opts.bg_tolerance);
        if detected_bg.is_none() {
            detected_bg = bg;
        }
        raw_frames.push(im);
        clip_ranges.push(ActionClipRange {
            id: stem,
            start_frame: idx,
            end_frame_incl: idx,
            fps: opts.fps,
        });
    }

    if raw_frames.len() > 1 {
        clip_ranges.push(ActionClipRange {
            id: "tour".into(),
            start_frame: 0,
            end_frame_incl: raw_frames.len() - 1,
            fps: opts.fps,
        });
    }

    let (norm_frames, frame_size) =
        normalize_frames_with_mode(&raw_frames, opts.target_height, opts.align, false);

    write_dissected_pack_and_scene(
        &PackWriteParams {
            id: &opts.id,
            norm_frames: &norm_frames,
            frame_size,
            clip_ranges: &clip_ranges,
            world_height_voxels: opts.world_height_voxels,
            detected_bg_rgb: detected_bg,
        },
        out_pack_dir,
        out_scene_dir,
    )
}
