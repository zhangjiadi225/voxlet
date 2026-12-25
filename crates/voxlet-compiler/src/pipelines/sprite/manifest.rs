use std::fs;
use std::path::Path;

use image::RgbaImage;
use serde_json::Value;

use super::types::{DissectClipSpec, FrameRect, ParsedSpriteManifest, SpriteManifestLayout};
use crate::importers::slice_rgba_spritesheet;
use crate::pack::CompileError;

/// Parses `--clips "idle:0-3,think:4-7,eat:8-11,pout:12-15"` into structured clip ranges.
pub fn parse_clip_specs(spec: &str) -> Result<Vec<DissectClipSpec>, String> {
    let mut out = Vec::new();
    for raw in spec.split(',') {
        let item = raw.trim();
        if item.is_empty() {
            continue;
        }
        let (id, range) = item
            .split_once(':')
            .ok_or_else(|| format!("invalid clip spec '{item}', expected name:start-end"))?;
        let (s_str, e_str) = range.split_once('-').unwrap_or((range, range));
        let start_frame: usize = s_str
            .trim()
            .parse()
            .map_err(|_| format!("invalid start frame in '{item}'"))?;
        let end_frame_incl: usize = e_str
            .trim()
            .parse()
            .map_err(|_| format!("invalid end frame in '{item}'"))?;
        if end_frame_incl < start_frame {
            return Err(format!("clip '{id}' end frame < start frame"));
        }
        out.push(DissectClipSpec {
            id: id.trim().to_string(),
            start_frame,
            end_frame_incl,
        });
    }
    Ok(out)
}

fn json_u32(val: &Value, keys: &[&str]) -> Option<u32> {
    for k in keys {
        if let Some(n) = val.get(*k).and_then(Value::as_u64) {
            return Some(n as u32);
        }
    }
    None
}

fn json_f32(val: &Value, keys: &[&str]) -> Option<f32> {
    for k in keys {
        if let Some(n) = val.get(*k).and_then(Value::as_f64) {
            if n.is_finite() && n > 0.0 {
                return Some(n as f32);
            }
        }
    }
    None
}

fn parse_rect_value(v: &Value) -> Option<FrameRect> {
    let x = json_u32(v, &["x", "X"])?;
    let y = json_u32(v, &["y", "Y"])?;
    let w = json_u32(v, &["w", "W", "width", "Width"])?;
    let h = json_u32(v, &["h", "H", "height", "Height"])?;
    if w == 0 || h == 0 {
        return None;
    }
    Some(FrameRect { x, y, w, h })
}

/// Parses community spritesheet metadata JSON:
/// - `aboutme-pets` / `dsh-pet` PascalCase or camelCase grid metadata
/// - `aldegad/sprite-gen` `frame_layout.states.<clip_id>` or top-level `frames` rect lists
pub fn parse_sprite_manifest(
    json_bytes: &[u8],
    preferred_state: Option<&str>,
) -> Result<ParsedSpriteManifest, String> {
    let root: Value = serde_json::from_slice(json_bytes)
        .map_err(|e| format!("invalid sprite manifest JSON: {e}"))?;

    // 1. Check `sprite-gen` style `frame_layout.states.<clip>` rect lists.
    if let Some(states) = root
        .get("frame_layout")
        .and_then(|fl| fl.get("states"))
        .and_then(Value::as_object)
    {
        let chosen_entry = preferred_state
            .and_then(|s| states.get(s))
            .or_else(|| states.values().next());
        if let Some(state_val) = chosen_entry {
            let rects_arr = state_val
                .as_array()
                .or_else(|| state_val.get("frames").and_then(Value::as_array));
            if let Some(arr) = rects_arr {
                let rects: Vec<FrameRect> = arr.iter().filter_map(parse_rect_value).collect();
                if !rects.is_empty() {
                    let fps = json_f32(state_val, &["fps", "SampleFps", "sampleFps"])
                        .or_else(|| json_f32(&root, &["fps", "SampleFps", "sampleFps"]));
                    return Ok(ParsedSpriteManifest {
                        layout: SpriteManifestLayout::Rects(rects),
                        fps,
                    });
                }
            }
        }
    }

    // 2. Check top-level `frames` array of explicit pixel rects.
    if let Some(arr) = root.get("frames").and_then(Value::as_array) {
        let rects: Vec<FrameRect> = arr.iter().filter_map(parse_rect_value).collect();
        if !rects.is_empty() {
            let fps = json_f32(&root, &["fps", "SampleFps", "sampleFps"]);
            return Ok(ParsedSpriteManifest {
                layout: SpriteManifestLayout::Rects(rects),
                fps,
            });
        }
    }

    // 3. Check `aboutme-pets` / `dsh-pet` grid schema (PascalCase or camelCase).
    let grid_obj = root.get("spritesheet").unwrap_or(&root);
    let cols = json_u32(grid_obj, &["Columns", "columns"]);
    let rows = json_u32(grid_obj, &["Rows", "rows"]);
    if let (Some(columns), Some(rows)) = (cols, rows) {
        if columns == 0 || rows == 0 {
            return Err("manifest grid columns/rows must be >= 1".into());
        }
        let max_cells = (columns as usize).saturating_mul(rows as usize);
        let frame_count = json_u32(grid_obj, &["FrameCount", "frameCount"])
            .map(|c| (c as usize).clamp(1, max_cells))
            .unwrap_or(max_cells);
        let frame_width = json_u32(grid_obj, &["FrameWidth", "frameWidth"]);
        let frame_height = json_u32(grid_obj, &["FrameHeight", "frameHeight"]);
        let fps = json_f32(grid_obj, &["SampleFps", "sampleFps", "fps"])
            .or_else(|| json_f32(&root, &["SampleFps", "sampleFps", "fps"]));
        return Ok(ParsedSpriteManifest {
            layout: SpriteManifestLayout::Grid {
                columns,
                rows,
                frame_count,
                frame_width,
                frame_height,
            },
            fps,
        });
    }

    Err("unrecognized sprite manifest schema (expected Columns/Rows or frame_layout/frames rects)".into())
}

pub(crate) fn slice_manifest_frames(sheet: &RgbaImage, manifest: &ParsedSpriteManifest) -> Vec<RgbaImage> {
    let (sw, sh) = sheet.dimensions();
    match &manifest.layout {
        SpriteManifestLayout::Grid {
            columns,
            rows,
            frame_count,
            frame_width,
            frame_height,
        } => {
            let max_cells = (*columns as usize).saturating_mul(*rows as usize);
            let count = (*frame_count).clamp(1, max_cells);
            let use_explicit_dims = match (frame_width, frame_height) {
                (Some(fw), Some(fh)) => {
                    *fw > 0
                        && *fh > 0
                        && fw.saturating_mul(*columns) <= sw
                        && fh.saturating_mul(*rows) <= sh
                }
                _ => false,
            };
            if use_explicit_dims {
                let fw = frame_width.unwrap();
                let fh = frame_height.unwrap();
                let mut out = Vec::with_capacity(count);
                for idx in 0..count {
                    let col = (idx as u32) % *columns;
                    let row = (idx as u32) / *columns;
                    out.push(image::imageops::crop_imm(sheet, col * fw, row * fh, fw, fh).to_image());
                }
                out
            } else {
                let mut frames = slice_rgba_spritesheet(sheet, *columns, *rows);
                frames.truncate(count);
                frames
            }
        }
        SpriteManifestLayout::Rects(rects) => {
            let mut out = Vec::with_capacity(rects.len());
            for r in rects {
                if r.x >= sw || r.y >= sh {
                    continue;
                }
                let cw = r.w.min(sw - r.x);
                let ch = r.h.min(sh - r.y);
                if cw > 0 && ch > 0 {
                    out.push(image::imageops::crop_imm(sheet, r.x, r.y, cw, ch).to_image());
                }
            }
            if out.is_empty() {
                vec![sheet.clone()]
            } else {
                out
            }
        }
    }
}

/// Applies stride decimation and uniform `max_frames` subsampling while adjusting FPS
/// so the resulting loop preserves the source clip's real-time playback duration.
pub fn subsample_frames(
    mut frames: Vec<RgbaImage>,
    source_fps: f32,
    stride: usize,
    max_frames: Option<usize>,
) -> (Vec<RgbaImage>, f32) {
    let mut fps = if source_fps.is_finite() && source_fps > 0.0 {
        source_fps
    } else {
        6.0
    };
    let step = stride.max(1);
    if step > 1 && frames.len() > 1 {
        frames = frames.into_iter().step_by(step).collect();
        fps = (fps / step as f32).max(1.0);
    }
    if let Some(cap) = max_frames {
        if cap > 0 && frames.len() > cap {
            let len = frames.len();
            let mut sampled = Vec::with_capacity(cap);
            for i in 0..cap {
                let idx = ((i * len) / cap).min(len - 1);
                sampled.push(frames[idx].clone());
            }
            fps = (fps * cap as f32 / len as f32).max(1.0);
            frames = sampled;
        }
    }
    (frames, fps)
}


pub(crate) fn try_load_manifest_for_source(
    source_path: &Path,
    explicit: Option<&Path>,
    preferred_state: Option<&str>,
) -> Result<Option<ParsedSpriteManifest>, CompileError> {
    let candidate = if let Some(mp) = explicit {
        Some(mp.to_path_buf())
    } else {
        let sibling = source_path.with_extension("json");
        if sibling.is_file() {
            Some(sibling)
        } else {
            None
        }
    };
    let Some(mpath) = candidate else {
        return Ok(None);
    };
    let raw = fs::read(&mpath).map_err(|e| CompileError::Io {
        path: mpath.display().to_string(),
        message: e.to_string(),
    })?;
    let parsed = parse_sprite_manifest(&raw, preferred_state).map_err(|e| CompileError::Json {
        path: mpath.display().to_string(),
        message: e,
    })?;
    Ok(Some(parsed))
}
