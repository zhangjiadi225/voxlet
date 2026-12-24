//! Automated 2D Spritesheet & 2.5D Layered Image Dissector (`sprite_dissector.rs`).
//!
//! Converts real anime/illustration/pixel-art spritesheets, community multi-state
//! character folders (`crosspet`), manifest-driven sheets (`aboutme-pets` / `dsh-pet`,
//! `aldegad/sprite-gen`), and layered cutouts into standalone Voxlet Asset Packs
//! (`pack.json` + lossless RGBA8 `cards/*.png` + `rigs/*.rig.json`) and playable
//! showcase scenes (`scene.json`) with zero manual JSON authoring:
//! 1. Border-seeded BFS chroma-key / background removal + soft-alpha linear color unmixing
//!    + isolated stray-dot cleanup;
//! 2. Manifest-driven slicing (`aboutme-pets` PascalCase/camelCase grids & `sprite-gen`
//!    `frame_layout` rects), uniform `cols x rows` grid slicing, multi-file actions, OR
//!    connected-component `--auto-slice`;
//! 3. `Union` bounding-box alignment (preserves vertical jump/bounce motion on fixed-canvas
//!    sheets) OR `PerFrame` head-band COM + shared bottom baseline alignment, downsampled
//!    with premultiplied-alpha Lanczos3 resampling (zero dark edge fringes);
//! 4. Automatic stepped-frame `MotionClip3D` rig generation with `--stride` / `--max-frames`
//!    real-time FPS compensation.

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use image::{imageops::FilterType, Rgba, RgbaImage};
use serde_json::Value;
use voxlet_format::{
    ActorBehavior, AssetPackMeta, BoneKeyframe, BoneTrack, BoneVisual, BundleMetadata,
    CameraKeyframe, CameraPreset, CardFacing, EasingKind, EnvironmentSpec, LoopMode, MotionClip3D,
    RigBoneSpec, RigTemplate, SceneActorSpec, SurfaceMode,
};

use crate::importers::slice_rgba_spritesheet;
use crate::pack::{
    AssetPackManifest, CardManifestEntry, CompileError, PaletteManifestSpec, PaletteSlotEntry,
};
use crate::recipe::{CsgRecipeOp, SceneRecipeSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpriteAlignMode {
    /// Picks `Union` when frames came from a manifest and share identical dimensions, else `PerFrame`.
    #[default]
    Auto,
    /// Head-band horizontal COM + shared bottom baseline per frame (ideal for unaligned sheets / `--auto-slice`).
    PerFrame,
    /// Single union bbox across all frames (preserves vertical jumping/floating/bouncing motion).
    Union,
}

#[derive(Debug, Clone)]
pub struct DissectClipSpec {
    pub id: String,
    pub start_frame: usize,
    pub end_frame_incl: usize,
}

#[derive(Debug, Clone)]
pub struct DissectSpriteOptions {
    pub id: String,
    pub grid: Option<(u32, u32)>,
    pub auto_slice: bool,
    pub target_height: u32,
    pub clips: Vec<DissectClipSpec>,
    pub fps: f32,
    pub bg_tolerance: f32,
    pub world_height_voxels: f32,
    pub max_frames_per_action: Option<usize>,
    pub stride: usize,
    pub align: SpriteAlignMode,
    pub manifest_path: Option<PathBuf>,
}

impl Default for DissectSpriteOptions {
    fn default() -> Self {
        Self {
            id: "sprite".into(),
            grid: None,
            auto_slice: false,
            target_height: 128,
            clips: Vec::new(),
            fps: 6.0,
            bg_tolerance: 38.0,
            world_height_voxels: 24.0,
            max_frames_per_action: None,
            stride: 1,
            align: SpriteAlignMode::Auto,
            manifest_path: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SpriteActionInput {
    pub clip_id: String,
    /// Single spritesheet path OR N individual frame image paths.
    pub sources: Vec<PathBuf>,
    /// Optional explicit JSON manifest. When `None` and `sources.len() == 1`, auto-checks sibling `<stem>.json`.
    pub manifest_path: Option<PathBuf>,
    pub grid: Option<(u32, u32)>,
    pub fps: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct DissectActionsOptions {
    pub id: String,
    pub actions: Vec<SpriteActionInput>,
    pub target_height: u32,
    pub world_height_voxels: f32,
    pub default_fps: f32,
    pub output_fps: Option<f32>,
    pub max_frames_per_action: Option<usize>,
    pub stride: usize,
    pub bg_tolerance: f32,
    pub align: SpriteAlignMode,
}

#[derive(Debug, Clone)]
pub struct DissectSpriteReport {
    pub frame_count: usize,
    pub frame_size: [u32; 2],
    pub detected_bg_rgb: Option<[u8; 3]>,
    pub clip_ids: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LayerSpec {
    pub name: String,
    pub image_path: String,
    pub y_depth: f32,
    pub z_base: f32,
    pub height_voxels: f32,
    pub roll_sway_rad: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SpriteManifestLayout {
    Grid {
        columns: u32,
        rows: u32,
        frame_count: usize,
        frame_width: Option<u32>,
        frame_height: Option<u32>,
    },
    Rects(Vec<FrameRect>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSpriteManifest {
    pub layout: SpriteManifestLayout,
    pub fps: Option<f32>,
}

#[derive(Debug, Clone)]
struct ActionClipRange {
    id: String,
    start_frame: usize,
    end_frame_incl: usize,
    fps: f32,
}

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

fn slice_manifest_frames(sheet: &RgbaImage, manifest: &ParsedSpriteManifest) -> Vec<RgbaImage> {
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

fn color_dist(a: [u8; 3], b: [u8; 3]) -> f32 {
    let dr = a[0] as f32 - b[0] as f32;
    let dg = a[1] as f32 - b[1] as f32;
    let db = a[2] as f32 - b[2] as f32;
    (dr * dr + dg * dg + db * db).sqrt()
}

/// Removes isolated lone opaque pixels that have zero opaque 8-connected neighbors.
fn remove_isolated_dots(img: &mut RgbaImage) {
    let (w, h) = img.dimensions();
    if w < 3 || h < 3 {
        return;
    }
    let snapshot = img.clone();
    for y in 0..h {
        for x in 0..w {
            if snapshot.get_pixel(x, y)[3] < 128 {
                continue;
            }
            let x0 = x.saturating_sub(1);
            let y0 = y.saturating_sub(1);
            let x1 = (x + 1).min(w - 1);
            let y1 = (y + 1).min(h - 1);
            let mut has_neighbor = false;
            'outer: for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if (nx != x || ny != y) && snapshot.get_pixel(nx, ny)[3] >= 128 {
                        has_neighbor = true;
                        break 'outer;
                    }
                }
            }
            if !has_neighbor {
                img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
            }
        }
    }
}

/// Removes uniform outer backgrounds using border-seeded 4-connected BFS flood-fill
/// (preserving interior whites/eyes/highlights) plus principled linear soft-alpha chroma
/// unmixing (`observed = alpha * fg + (1 - alpha) * bg`) and isolated stray-dot cleanup.
/// If the image already contains >5% transparent pixels, preserves existing alpha.
pub fn remove_background_floodfill(img: &mut RgbaImage, tolerance: f32) -> Option<[u8; 3]> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }

    let total = (w * h) as usize;
    let transparent_cnt = img.pixels().filter(|p| p[3] < 16).count();
    if transparent_cnt * 20 > total {
        for p in img.pixels_mut() {
            if p[3] < 128 {
                *p = Rgba([0, 0, 0, 0]);
            } else {
                p[3] = 255;
            }
        }
        remove_isolated_dots(img);
        return None;
    }

    // Sample median RGB along image border pixels.
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    for x in 0..w {
        let top = img.get_pixel(x, 0);
        let bot = img.get_pixel(x, h - 1);
        for p in [top, bot] {
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }
    for y in 0..h {
        let left = img.get_pixel(0, y);
        let right = img.get_pixel(w - 1, y);
        for p in [left, right] {
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let bg = [rs[rs.len() / 2], gs[gs.len() / 2], bs[bs.len() / 2]];

    let mut visited = vec![false; total];
    let mut queue = VecDeque::new();
    let try_push = |x: u32, y: u32, img: &RgbaImage, vis: &mut [bool], q: &mut VecDeque<(u32, u32)>| {
        let idx = (y * w + x) as usize;
        if vis[idx] {
            return;
        }
        let p = img.get_pixel(x, y);
        if color_dist([p[0], p[1], p[2]], bg) <= tolerance {
            vis[idx] = true;
            q.push_back((x, y));
        }
    };

    for x in 0..w {
        try_push(x, 0, img, &mut visited, &mut queue);
        try_push(x, h - 1, img, &mut visited, &mut queue);
    }
    for y in 0..h {
        try_push(0, y, img, &mut visited, &mut queue);
        try_push(w - 1, y, img, &mut visited, &mut queue);
    }

    while let Some((x, y)) = queue.pop_front() {
        img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
        if x > 0 {
            try_push(x - 1, y, img, &mut visited, &mut queue);
        }
        if x + 1 < w {
            try_push(x + 1, y, img, &mut visited, &mut queue);
        }
        if y > 0 {
            try_push(x, y - 1, img, &mut visited, &mut queue);
        }
        if y + 1 < h {
            try_push(x, y + 1, img, &mut visited, &mut queue);
        }
    }

    // Remove isolated interior background chroma leaks (e.g. between arm & waist or hair loops)
    // when strongly matching a saturated chroma-key backdrop (e.g. #00FF00 / #FF00FF).
    let is_green_key = bg[1] > 180 && bg[0] < 90 && bg[2] < 90;
    let is_magenta_key = bg[0] > 180 && bg[2] > 180 && bg[1] < 90;
    if is_green_key || is_magenta_key {
        let tight_tol = (tolerance * 1.15).max(48.0);
        for p in img.pixels_mut() {
            if p[3] > 0 && color_dist([p[0], p[1], p[2]], bg) <= tight_tol {
                *p = Rgba([0, 0, 0, 0]);
            }
        }

        // Principled soft-alpha linear color unmixing within a 2-pixel rim around transparent air:
        //   observed = alpha * fg + (1 - alpha) * bg
        // solves fg cleanly without clamping away saturated hair/outline colors.
        let snapshot = img.clone();
        let bg_f = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
        let bg_excess = if is_green_key {
            (bg_f[1] - bg_f[0].max(bg_f[2])).max(1.0)
        } else {
            (bg_f[0].min(bg_f[2]) - bg_f[1]).max(1.0)
        };
        let is_near_air = |cx: u32, cy: u32| -> bool {
            let x0 = cx.saturating_sub(2);
            let y0 = cy.saturating_sub(2);
            let x1 = (cx + 2).min(w - 1);
            let y1 = (cy + 2).min(h - 1);
            for ny in y0..=y1 {
                for nx in x0..=x1 {
                    if snapshot.get_pixel(nx, ny)[3] == 0 {
                        return true;
                    }
                }
            }
            false
        };

        for y in 0..h {
            for x in 0..w {
                let p = *snapshot.get_pixel(x, y);
                if p[3] == 0 || !is_near_air(x, y) {
                    continue;
                }
                let obs = [p[0] as f32, p[1] as f32, p[2] as f32];
                let excess = if is_green_key {
                    (obs[1] - obs[0].max(obs[2])).max(0.0)
                } else {
                    (obs[0].min(obs[2]) - obs[1]).max(0.0)
                };
                if excess <= 2.0 {
                    continue;
                }
                let k = (excess / bg_excess).clamp(0.0, 0.95);
                let alpha = 1.0 - k;
                if alpha < 0.48 {
                    img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                    continue;
                }
                let mut fg = [0u8; 3];
                for c in 0..3 {
                    let solved = ((obs[c] - (1.0 - alpha) * bg_f[c]) / alpha).clamp(0.0, 255.0);
                    fg[c] = solved.round() as u8;
                }
                img.put_pixel(x, y, Rgba([fg[0], fg[1], fg[2], 255]));
            }
        }
    }

    remove_isolated_dots(img);
    Some(bg)
}

/// Computes tight non-transparent bounding box `(min_x, min_y, max_x_incl, max_y_incl)`.
pub fn tight_alpha_bbox(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = img.dimensions();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    let mut found = false;
    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y)[3] >= 128 {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if found {
        Some((min_x, min_y, max_x, max_y))
    } else {
        None
    }
}

/// Resizes an RGBA image in premultiplied-alpha space with Lanczos3 filtering,
/// then binarizes alpha at 128 and un-premultiplies surviving RGB pixels so downsampled
/// outlines remain sharp with zero dark halos.
fn premultiplied_lanczos_resize(src: &RgbaImage, out_w: u32, out_h: u32) -> RgbaImage {
    let (sw, sh) = src.dimensions();
    let mut premul = RgbaImage::new(sw, sh);
    for (dst, p) in premul.pixels_mut().zip(src.pixels()) {
        let a = p[3] as f32 / 255.0;
        *dst = Rgba([
            (p[0] as f32 * a).round().clamp(0.0, 255.0) as u8,
            (p[1] as f32 * a).round().clamp(0.0, 255.0) as u8,
            (p[2] as f32 * a).round().clamp(0.0, 255.0) as u8,
            p[3],
        ]);
    }
    let mut resized = image::imageops::resize(&premul, out_w, out_h, FilterType::Lanczos3);
    for p in resized.pixels_mut() {
        if p[3] < 128 {
            *p = Rgba([0, 0, 0, 0]);
        } else {
            let a = p[3] as f32 / 255.0;
            *p = Rgba([
                (p[0] as f32 / a).round().clamp(0.0, 255.0) as u8,
                (p[1] as f32 / a).round().clamp(0.0, 255.0) as u8,
                (p[2] as f32 / a).round().clamp(0.0, 255.0) as u8,
                255,
            ]);
        }
    }
    resized
}

/// Extracts connected opaque sprite components grouped into reading-order rows.
fn auto_slice_components(sheet: &RgbaImage) -> Vec<RgbaImage> {
    let (w, h) = sheet.dimensions();
    let mut vis = vec![false; (w * h) as usize];
    let mut boxes: Vec<(u32, u32, u32, u32)> = Vec::new();
    let min_area = ((w * h) / 2500).max(24) as usize;

    for sy in 0..h {
        for sx in 0..w {
            let sidx = (sy * w + sx) as usize;
            if vis[sidx] || sheet.get_pixel(sx, sy)[3] < 128 {
                continue;
            }
            let mut q = VecDeque::new();
            vis[sidx] = true;
            q.push_back((sx, sy));
            let (mut x0, mut y0, mut x1, mut y1) = (sx, sy, sx, sy);
            let mut area = 0usize;
            while let Some((x, y)) = q.pop_front() {
                area += 1;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                let neighbors = [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ];
                for (nx, ny) in neighbors {
                    if nx < w && ny < h {
                        let ni = (ny * w + nx) as usize;
                        if !vis[ni] && sheet.get_pixel(nx, ny)[3] >= 128 {
                            vis[ni] = true;
                            q.push_back((nx, ny));
                        }
                    }
                }
            }
            if area >= min_area {
                boxes.push((x0, y0, x1, y1));
            }
        }
    }

    // Merge tiny detached parts (sparkles, ahoge, floating icons) into their nearest main sprite box.
    let mut main_boxes: Vec<(u32, u32, u32, u32)> = Vec::new();
    let mut small_boxes: Vec<(u32, u32, u32, u32)> = Vec::new();
    let max_area = boxes
        .iter()
        .map(|&(x0, y0, x1, y1)| (x1 - x0 + 1) * (y1 - y0 + 1))
        .max()
        .unwrap_or(1);
    for b in boxes {
        let a = (b.2 - b.0 + 1) * (b.3 - b.1 + 1);
        if a * 6 >= max_area {
            main_boxes.push(b);
        } else {
            small_boxes.push(b);
        }
    }
    for sb in small_boxes {
        let scx = (sb.0 + sb.2) as f32 * 0.5;
        let scy = (sb.1 + sb.3) as f32 * 0.5;
        if let Some(best) = main_boxes.iter_mut().min_by(|a, b| {
            let da = ((a.0 + a.2) as f32 * 0.5 - scx).powi(2)
                + ((a.1 + a.3) as f32 * 0.5 - scy).powi(2);
            let db = ((b.0 + b.2) as f32 * 0.5 - scx).powi(2)
                + ((b.1 + b.3) as f32 * 0.5 - scy).powi(2);
            da.partial_cmp(&db).unwrap()
        }) {
            best.0 = best.0.min(sb.0);
            best.1 = best.1.min(sb.1);
            best.2 = best.2.max(sb.2);
            best.3 = best.3.max(sb.3);
        }
    }

    if main_boxes.is_empty() {
        return vec![sheet.clone()];
    }

    // Group into rows by vertical center proximity, then sort left-to-right.
    let avg_h = main_boxes.iter().map(|b| b.3 - b.1 + 1).sum::<u32>() as f32
        / main_boxes.len() as f32;
    main_boxes.sort_by_key(|b| {
        let cy = (b.1 + b.3) as f32 * 0.5;
        let row = (cy / (avg_h * 0.65).max(1.0)) as u32;
        (row, b.0)
    });

    main_boxes
        .into_iter()
        .map(|(x0, y0, x1, y1)| {
            image::imageops::crop_imm(sheet, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
        })
        .collect()
}

/// Normalizes frames onto a unified canvas using either `Union` bbox cropping
/// (preserving vertical jumps/bounces) or `PerFrame` head-band COM + bottom baseline.
fn normalize_frames_with_mode(
    raw_frames: &[RgbaImage],
    target_height: u32,
    align: SpriteAlignMode,
    used_manifest: bool,
) -> (Vec<RgbaImage>, [u32; 2]) {
    if raw_frames.is_empty() {
        let sz = target_height.max(16);
        return (vec![RgbaImage::new(sz, sz)], [sz, sz]);
    }

    let first_dims = raw_frames[0].dimensions();
    let all_same_dims = raw_frames.iter().all(|f| f.dimensions() == first_dims);
    let effective_mode = match align {
        SpriteAlignMode::Auto => {
            if used_manifest && all_same_dims {
                SpriteAlignMode::Union
            } else {
                SpriteAlignMode::PerFrame
            }
        }
        SpriteAlignMode::Union if all_same_dims => SpriteAlignMode::Union,
        _ => SpriteAlignMode::PerFrame,
    };

    if effective_mode == SpriteAlignMode::Union {
        let (fw, fh) = first_dims;
        let mut union: Option<(u32, u32, u32, u32)> = None;
        for fr in raw_frames {
            if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(fr) {
                union = Some(match union {
                    Some((ux0, uy0, ux1, uy1)) => {
                        (ux0.min(x0), uy0.min(y0), ux1.max(x1), uy1.max(y1))
                    }
                    None => (x0, y0, x1, y1),
                });
            }
        }
        let Some((ux0, uy0, ux1, uy1)) = union else {
            let sz = target_height.max(16);
            return (vec![RgbaImage::new(sz, sz)], [sz, sz]);
        };
        let uw = ux1 - ux0 + 1;
        let uh = uy1 - uy0 + 1;
        let pad = (uh / 25).max(2);
        let canvas_w = uw + pad * 2;
        let canvas_h = uh + pad * 2;
        let out_h = target_height.max(16);
        let out_w = ((canvas_w as f32 * out_h as f32) / canvas_h as f32)
            .round()
            .max(16.0) as u32;

        let crop_w = uw.min(fw.saturating_sub(ux0));
        let crop_h = uh.min(fh.saturating_sub(uy0));
        let mut out_frames = Vec::with_capacity(raw_frames.len());
        for fr in raw_frames {
            let mut canvas = RgbaImage::new(canvas_w, canvas_h);
            let sub = image::imageops::crop_imm(fr, ux0, uy0, crop_w, crop_h).to_image();
            image::imageops::overlay(&mut canvas, &sub, pad as i64, pad as i64);
            out_frames.push(premultiplied_lanczos_resize(&canvas, out_w, out_h));
        }
        return (out_frames, [out_w, out_h]);
    }

    // Per-frame alignment: head-band horizontal COM + shared bottom baseline.
    let mut crops: Vec<(RgbaImage, u32, u32)> = Vec::new();
    let mut max_w = 1u32;
    let mut max_h = 1u32;
    for fr in raw_frames {
        if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(fr) {
            let cw = x1 - x0 + 1;
            let ch = y1 - y0 + 1;
            max_w = max_w.max(cw);
            max_h = max_h.max(ch);
            let sub = image::imageops::crop_imm(fr, x0, y0, cw, ch).to_image();
            crops.push((sub, cw, ch));
        } else {
            crops.push((RgbaImage::new(1, 1), 1, 1));
        }
    }

    // Add 4% breathing padding so pixels never touch card edge.
    let pad = (max_h / 25).max(2);
    let canvas_w = max_w + pad * 2;
    let canvas_h = max_h + pad * 2;

    let out_h = target_height.max(16);
    let out_w = ((canvas_w as f32 * out_h as f32) / canvas_h as f32)
        .round()
        .max(16.0) as u32;

    let mut out_frames = Vec::with_capacity(crops.len());
    for (crop, cw, ch) in crops {
        let mut aligned = RgbaImage::new(canvas_w, canvas_h);
        let mut sum_x = 0f64;
        let mut cnt_x = 0f64;
        let y_start = (ch as f32 * 0.16) as u32;
        let y_end = ((ch as f32 * 0.62) as u32).max(y_start + 1).min(ch);
        let mut row_xs: Vec<u32> = Vec::new();
        for y in y_start..y_end {
            row_xs.clear();
            for x in 0..cw {
                if crop.get_pixel(x, y)[3] >= 128 {
                    row_xs.push(x);
                }
            }
            // Ignore detached floating icons (e.g. thought sparkles) far from the head center
            if row_xs.len() as u32 >= cw / 4 {
                for &x in &row_xs {
                    sum_x += x as f64;
                    cnt_x += 1.0;
                }
            }
        }
        let com_x = if cnt_x > 0.0 {
            sum_x / cnt_x
        } else {
            cw as f64 * 0.5
        };
        let dst_x = ((canvas_w as f64 * 0.5 - com_x).round() as i64)
            .clamp(0, (canvas_w - cw) as i64) as u32;
        let dst_y = canvas_h - pad - ch; // Shared ground baseline!

        image::imageops::overlay(&mut aligned, &crop, dst_x as i64, dst_y as i64);
        out_frames.push(premultiplied_lanczos_resize(&aligned, out_w, out_h));
    }

    (out_frames, [out_w, out_h])
}

fn default_stage_palette(name: &str) -> PaletteManifestSpec {
    PaletteManifestSpec {
        name: name.to_string(),
        slots: vec![
            PaletteSlotEntry {
                index: 1,
                name: "stage_dark".into(),
                albedo_rgba: [38, 46, 68, 255],
                night_rgba: Some([22, 28, 44, 255]),
                emissive: 0,
                roughness: 205,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
            PaletteSlotEntry {
                index: 2,
                name: "stage_accent".into(),
                albedo_rgba: [77, 107, 254, 255],
                night_rgba: Some([92, 134, 255, 255]),
                emissive: 90,
                roughness: 160,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::Solid,
            },
            PaletteSlotEntry {
                index: 3,
                name: "stage_tile".into(),
                albedo_rgba: [52, 64, 92, 255],
                night_rgba: Some([30, 38, 58, 255]),
                emissive: 0,
                roughness: 195,
                wind_weight: 0,
                kind: voxlet_format::MaterialKind::SilkGround,
            },
        ],
    }
}

fn load_rgba_file(path: &Path) -> Result<RgbaImage, CompileError> {
    let bytes = fs::read(path).map_err(|e| CompileError::Io {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    image::load_from_memory(&bytes)
        .map_err(|e| CompileError::Import {
            path: path.display().to_string(),
            source: crate::importers::ImportError::Image(e.to_string()),
        })
        .map(|im| im.to_rgba8())
}

struct PackWriteParams<'a> {
    id: &'a str,
    norm_frames: &'a [RgbaImage],
    frame_size: [u32; 2],
    clip_ranges: &'a [ActionClipRange],
    world_height_voxels: f32,
    detected_bg_rgb: Option<[u8; 3]>,
}

fn write_dissected_pack_and_scene(
    params: &PackWriteParams<'_>,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
) -> Result<DissectSpriteReport, CompileError> {
    let PackWriteParams {
        id,
        norm_frames,
        frame_size,
        clip_ranges,
        world_height_voxels,
        detected_bg_rgb,
    } = params;
    let id = *id;
    let norm_frames = *norm_frames;
    let frame_size = *frame_size;
    let clip_ranges = *clip_ranges;
    let world_height_voxels = *world_height_voxels;
    let detected_bg_rgb = *detected_bg_rgb;
    let cards_dir = out_pack_dir.join("cards");
    let rigs_dir = out_pack_dir.join("rigs");
    fs::create_dir_all(&cards_dir).map_err(|e| CompileError::Io {
        path: cards_dir.display().to_string(),
        message: e.to_string(),
    })?;
    fs::create_dir_all(&rigs_dir).map_err(|e| CompileError::Io {
        path: rigs_dir.display().to_string(),
        message: e.to_string(),
    })?;

    let use_3_digits = norm_frames.len() >= 100;
    let mut frame_rels = Vec::with_capacity(norm_frames.len());
    for (i, fr) in norm_frames.iter().enumerate() {
        let fname = if use_3_digits {
            format!("{id}_f{i:03}.png")
        } else {
            format!("{id}_f{i:02}.png")
        };
        let fpath = cards_dir.join(&fname);
        fr.save(&fpath).map_err(|e| CompileError::Io {
            path: fpath.display().to_string(),
            message: e.to_string(),
        })?;
        frame_rels.push(format!("cards/{fname}"));
    }

    let aspect = frame_size[0] as f32 / frame_size[1].max(1) as f32;
    let card_h = world_height_voxels.max(12.0);
    let card_w = card_h * aspect;
    let card_id = format!("{id}_card");
    let rig_id = format!("{id}_rig");

    let mut rig_clips = Vec::with_capacity(clip_ranges.len());
    let mut clip_ids = Vec::with_capacity(clip_ranges.len());
    for cspec in clip_ranges {
        let s = cspec.start_frame.min(norm_frames.len().saturating_sub(1));
        let e = cspec.end_frame_incl.min(norm_frames.len().saturating_sub(1));
        let count = (e - s + 1).max(1);
        let eff_fps = if cspec.fps.is_finite() && cspec.fps > 0.0 {
            cspec.fps
        } else {
            6.0
        };
        let dur_ms = ((count as f32 * 1000.0) / eff_fps).round() as u32;

        let mut kfs = Vec::with_capacity(count + 1);
        for step in 0..count {
            let fi = (s + step) as u16;
            let t = step as f32 / count as f32;
            kfs.push(BoneKeyframe {
                t,
                frame_index: fi,
                easing: EasingKind::StepHold,
                ..BoneKeyframe::default()
            });
        }
        kfs.push(BoneKeyframe {
            t: 1.0,
            frame_index: s as u16,
            easing: EasingKind::StepHold,
            ..BoneKeyframe::default()
        });

        clip_ids.push(cspec.id.clone());
        rig_clips.push(MotionClip3D {
            id: cspec.id.clone(),
            duration_ms: dur_ms.max(120),
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "sprite_body".into(),
                keyframes: kfs,
            }],
        });
    }

    let rig = RigTemplate {
        id: rig_id.clone(),
        walk_reference_speed: 10.0,
        bones: vec![RigBoneSpec {
            id: "sprite_body".into(),
            parent_index: None,
            rest_offset: [0.0, 0.0, 0.0],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::PixelCard {
                card_id: card_id.clone(),
                size_voxels: [card_w, card_h],
            },
        }],
        clips: rig_clips,
    };

    let rig_rel = format!("rigs/{rig_id}.rig.json");
    let rig_path = out_pack_dir.join(&rig_rel);
    fs::write(
        &rig_path,
        serde_json::to_string_pretty(&rig).map_err(|e| CompileError::Json {
            path: rig_path.display().to_string(),
            message: e.to_string(),
        })?,
    )
    .map_err(|e| CompileError::Io {
        path: rig_path.display().to_string(),
        message: e.to_string(),
    })?;

    let manifest = AssetPackManifest {
        meta: AssetPackMeta {
            id: id.to_string(),
            name: format!("{id} True-Color Sprite Pack"),
            version: "1.0.0".into(),
            author: "voxlet dissect-sprite".into(),
            license: "MIT".into(),
            description: format!(
                "Dissected lossless RGBA8 {}x{} spritesheet ({} frames, {} clips).",
                frame_size[0],
                frame_size[1],
                norm_frames.len(),
                clip_ids.len()
            ),
            tags: vec!["2d-sprite".into(), "true-color".into(), "dissected".into()],
        },
        palette: Some(default_stage_palette(&format!("{id}-stage"))),
        bricks: Vec::new(),
        cards: vec![CardManifestEntry {
            id: card_id,
            file: frame_rels[0].clone(),
            frames: frame_rels,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            true_color: true,
        }],
        rigs: vec![rig_rel],
    };

    let pack_path = out_pack_dir.join("pack.json");
    fs::write(
        &pack_path,
        serde_json::to_string_pretty(&manifest).map_err(|e| CompileError::Json {
            path: pack_path.display().to_string(),
            message: e.to_string(),
        })?,
    )
    .map_err(|e| CompileError::Io {
        path: pack_path.display().to_string(),
        message: e.to_string(),
    })?;

    if let Some(scene_dir) = out_scene_dir {
        fs::create_dir_all(scene_dir).map_err(|e| CompileError::Io {
            path: scene_dir.display().to_string(),
            message: e.to_string(),
        })?;
        // Compute a clean relative path from `scene_dir` to `pack.json`.
        let rel_pack = match (fs::canonicalize(scene_dir), fs::canonicalize(&pack_path)) {
            (Ok(sc), Ok(pk)) => relative_path_between(&sc, &pk)
                .unwrap_or_else(|| pk.display().to_string()),
            _ => format!(
                "../../packs/{}/pack.json",
                out_pack_dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(id)
            ),
        };
        let default_clip = clip_ids
            .first()
            .cloned()
            .unwrap_or_else(|| "idle".to_string());
        let target_z = 2.5 + card_h * 0.48;
        let ortho_h = card_h * 1.28;
        let half_pad = (card_w * 0.58).round() as i32;

        let scene = SceneRecipeSpec {
            meta: BundleMetadata {
                id: format!("{id}-stage"),
                title: format!("{id} — True-Color Animated Sprite Stage"),
                author: "voxlet dissect-sprite".into(),
                description: "Lossless RGBA8 sprite stage generated by `voxlet dissect-sprite`."
                    .into(),
            },
            packs: vec![rel_pack],
            palette: None,
            environment: EnvironmentSpec {
                world_min: [-48.0, -48.0, 0.0],
                world_max: [48.0, 48.0, card_h + 24.0],
                base_ground_z: 2.0,
                lights: vec![voxlet_format::PointLightSpec {
                    position: [6.0, -18.0, card_h * 0.7],
                    color_rgb: [0.55, 0.78, 1.0],
                    radius: card_h * 1.8,
                    intensity: 1.15,
                    flicker_phase: 0.0,
                }],
                silk_bg_day_rgba: [232, 240, 250, 255],
                silk_bg_night_rgba: [14, 20, 36, 255],
                ..EnvironmentSpec::default()
            },
            world_ops: vec![
                CsgRecipeOp::DitheredBox {
                    min: [-half_pad, -half_pad / 2 - 4, 0],
                    max: [half_pad, half_pad / 2 + 4, 1],
                    material_primary: 1,
                    material_alt: 3,
                    period: 3,
                },
                CsgRecipeOp::FillBox {
                    min: [-half_pad, -half_pad / 2 - 4, 1],
                    max: [half_pad, -half_pad / 2 - 4, 1],
                    material: 2,
                },
            ],
            extra_bricks: vec![],
            extra_cards: vec![],
            placed_cards: vec![],
            extra_rigs: vec![],
            splines: vec![],
            actors: vec![SceneActorSpec {
                id: "hero_sprite".into(),
                role_tag: "sprite_avatar".into(),
                rig_id,
                initial_position: [0.0, 0.0, 2.0],
                initial_yaw: 0.0,
                scale: 1.0,
                surface_mode: SurfaceMode::Ground,
                outline_group: 100,
                palette_remap: vec![],
                visual_overrides: vec![],
                behavior: ActorBehavior::Stationary {
                    clip_id: default_clip,
                    phase_offset_ms: 0,
                },
            }],
            director_cues: vec![],
            camera_presets: vec![CameraPreset {
                id: "sprite_overview".into(),
                name: "Front Sprite View".into(),
                target: [0.0, 0.0, target_z],
                yaw_rad: 0.0,
                pitch_rad: 0.14,
                ortho_height_voxels: ortho_h,
            }],
            scroll_tour: vec![
                CameraKeyframe {
                    time_ms: 0,
                    target: [0.0, 0.0, target_z],
                    yaw_rad: -0.06,
                    pitch_rad: 0.14,
                    ortho_height_voxels: ortho_h,
                    easing: EasingKind::EaseInOutSine,
                },
                CameraKeyframe {
                    time_ms: 1500,
                    target: [0.0, 0.0, target_z],
                    yaw_rad: 0.06,
                    pitch_rad: 0.14,
                    ortho_height_voxels: ortho_h,
                    easing: EasingKind::EaseInOutSine,
                },
                CameraKeyframe {
                    time_ms: 3000,
                    target: [0.0, 0.0, target_z],
                    yaw_rad: -0.06,
                    pitch_rad: 0.14,
                    ortho_height_voxels: ortho_h,
                    easing: EasingKind::EaseInOutSine,
                },
            ],
        };

        let scene_path = scene_dir.join("scene.json");
        fs::write(
            &scene_path,
            serde_json::to_string_pretty(&scene).map_err(|e| CompileError::Json {
                path: scene_path.display().to_string(),
                message: e.to_string(),
            })?,
        )
        .map_err(|e| CompileError::Io {
            path: scene_path.display().to_string(),
            message: e.to_string(),
        })?;
    }

    Ok(DissectSpriteReport {
        frame_count: norm_frames.len(),
        frame_size,
        detected_bg_rgb,
        clip_ids,
    })
}

fn relative_path_between(from_dir: &Path, to_file: &Path) -> Option<String> {
    let from_parts: Vec<_> = from_dir.components().collect();
    let to_parts: Vec<_> = to_file.components().collect();
    let common = from_parts
        .iter()
        .zip(to_parts.iter())
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..from_parts.len() {
        out.push("..");
    }
    for comp in &to_parts[common..] {
        out.push(comp.as_os_str());
    }
    Some(out.to_string_lossy().replace('\\', "/"))
}

fn try_load_manifest_for_source(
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

/// Dissects multiple 2D cutout layers into a 2.5D depth-ordered true-color Asset Pack & articulated sway scene.
pub fn dissect_layers_to_pack(
    id: &str,
    layers: &[LayerSpec],
    out_pack_dir: &Path,
    out_scene_dir: &Path,
    bg_tolerance: f32,
) -> Result<(), CompileError> {
    let cards_dir = out_pack_dir.join("cards");
    let rigs_dir = out_pack_dir.join("rigs");
    fs::create_dir_all(&cards_dir).map_err(|e| CompileError::Io {
        path: cards_dir.display().to_string(),
        message: e.to_string(),
    })?;
    fs::create_dir_all(&rigs_dir).map_err(|e| CompileError::Io {
        path: rigs_dir.display().to_string(),
        message: e.to_string(),
    })?;
    fs::create_dir_all(out_scene_dir).map_err(|e| CompileError::Io {
        path: out_scene_dir.display().to_string(),
        message: e.to_string(),
    })?;

    let mut card_entries = Vec::with_capacity(layers.len());
    let mut actors = Vec::with_capacity(layers.len());
    let mut rig_rels = Vec::with_capacity(layers.len());

    for (idx, layer) in layers.iter().enumerate() {
        let mut img = load_rgba_file(Path::new(&layer.image_path))?;
        let _ = remove_background_floodfill(&mut img, bg_tolerance);
        let cropped = if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(&img) {
            image::imageops::crop_imm(&img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
        } else {
            img
        };

        let fname = format!("{}.png", layer.name);
        let fpath = cards_dir.join(&fname);
        cropped.save(&fpath).map_err(|e| CompileError::Io {
            path: fpath.display().to_string(),
            message: e.to_string(),
        })?;
        let aspect = cropped.width() as f32 / cropped.height().max(1) as f32;
        let card_h = layer.height_voxels.max(4.0);
        let card_w = card_h * aspect;
        let card_id = format!("{}_{}", id, layer.name);
        let rig_id = format!("{}_{}_rig", id, layer.name);

        card_entries.push(CardManifestEntry {
            id: card_id.clone(),
            file: format!("cards/{fname}"),
            frames: Vec::new(),
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            true_color: true,
        });

        let sway = layer.roll_sway_rad;
        let q_pos = glam::Quat::from_rotation_x(sway).to_array();
        let q_neg = glam::Quat::from_rotation_x(-sway).to_array();
        let rig = RigTemplate {
            id: rig_id.clone(),
            walk_reference_speed: 1.0,
            bones: vec![RigBoneSpec {
                id: "layer_card".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::PixelCard {
                    card_id,
                    size_voxels: [card_w, card_h],
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle_sway".into(),
                duration_ms: 2400,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "layer_card".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            rotation_quat: q_neg,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 0.5,
                            rotation_quat: q_pos,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 1.0,
                            rotation_quat: q_neg,
                            ..BoneKeyframe::default()
                        },
                    ],
                }],
            }],
        };
        let rig_rel = format!("rigs/{rig_id}.rig.json");
        let rig_path = out_pack_dir.join(&rig_rel);
        fs::write(
            &rig_path,
            serde_json::to_string_pretty(&rig).map_err(|e| CompileError::Json {
                path: rig_path.display().to_string(),
                message: e.to_string(),
            })?,
        )
        .map_err(|e| CompileError::Io {
            path: rig_path.display().to_string(),
            message: e.to_string(),
        })?;
        rig_rels.push(rig_rel);

        actors.push(SceneActorSpec {
            id: format!("layer_{}", layer.name),
            role_tag: "layer_2_5d".into(),
            rig_id,
            initial_position: [0.0, layer.y_depth, layer.z_base],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 100 + idx as u16,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: "idle_sway".into(),
                phase_offset_ms: (idx as u32) * 280,
            },
        });
    }

    let manifest = AssetPackManifest {
        meta: AssetPackMeta {
            id: id.into(),
            name: format!("{id} 2.5D Layered Cutout Pack"),
            version: "1.0.0".into(),
            author: "voxlet dissect-layers".into(),
            license: "MIT".into(),
            description: format!("{} depth-ordered RGBA8 2.5D cutout layers.", layers.len()),
            tags: vec!["2.5d-layers".into(), "true-color".into(), "dissected".into()],
        },
        palette: Some(default_stage_palette(&format!("{id}-stage"))),
        bricks: vec![],
        cards: card_entries,
        rigs: rig_rels,
    };
    let pack_path = out_pack_dir.join("pack.json");
    fs::write(
        &pack_path,
        serde_json::to_string_pretty(&manifest).map_err(|e| CompileError::Json {
            path: pack_path.display().to_string(),
            message: e.to_string(),
        })?,
    )
    .map_err(|e| CompileError::Io {
        path: pack_path.display().to_string(),
        message: e.to_string(),
    })?;

    let rel_pack = match (fs::canonicalize(out_scene_dir), fs::canonicalize(&pack_path)) {
        (Ok(sc), Ok(pk)) => {
            relative_path_between(&sc, &pk).unwrap_or_else(|| pk.display().to_string())
        }
        _ => format!(
            "../../packs/{}/pack.json",
            out_pack_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(id)
        ),
    };
    let max_h = layers
        .iter()
        .map(|l| l.z_base + l.height_voxels)
        .fold(32.0f32, f32::max);
    let scene = SceneRecipeSpec {
        meta: BundleMetadata {
            id: format!("{id}-layered"),
            title: format!("{id} — 2.5D Layered Stage"),
            author: "voxlet dissect-layers".into(),
            description: "2.5D depth-ordered cutout stage generated by `voxlet dissect-layers`."
                .into(),
        },
        packs: vec![rel_pack],
        palette: None,
        environment: EnvironmentSpec {
            world_min: [-96.0, -96.0, 0.0],
            world_max: [96.0, 96.0, max_h + 24.0],
            base_ground_z: 0.0,
            ..EnvironmentSpec::default()
        },
        world_ops: vec![],
        extra_bricks: vec![],
        extra_cards: vec![],
        placed_cards: vec![],
        extra_rigs: vec![],
        splines: vec![],
        actors,
        director_cues: vec![],
        camera_presets: vec![CameraPreset {
            id: "layers_overview".into(),
            name: "2.5D Front Layered View".into(),
            target: [0.0, 0.0, max_h * 0.45],
            yaw_rad: 0.0,
            pitch_rad: 0.14,
            ortho_height_voxels: max_h * 1.25,
        }],
        scroll_tour: vec![],
    };
    let scene_path = out_scene_dir.join("scene.json");
    fs::write(
        &scene_path,
        serde_json::to_string_pretty(&scene).map_err(|e| CompileError::Json {
            path: scene_path.display().to_string(),
            message: e.to_string(),
        })?,
    )
    .map_err(|e| CompileError::Io {
        path: scene_path.display().to_string(),
        message: e.to_string(),
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_aboutme_pets_manifest_and_preserves_jump_in_union_mode() {
        let json = br#"{
            "FrameWidth": 32,
            "FrameHeight": 32,
            "Columns": 4,
            "Rows": 1,
            "FrameCount": 4,
            "SampleFps": 12
        }"#;
        let parsed = parse_sprite_manifest(json, Some("jump")).unwrap();
        assert_eq!(parsed.fps, Some(12.0));
        assert_eq!(
            parsed.layout,
            SpriteManifestLayout::Grid {
                columns: 4,
                rows: 1,
                frame_count: 4,
                frame_width: Some(32),
                frame_height: Some(32),
            }
        );

        // Build 4-frame transparent sheet where frames 1 & 2 jump upward by 8 px.
        let mut sheet = RgbaImage::new(128, 32);
        let y_offsets = [18u32, 10, 10, 18];
        for (i, &yo) in y_offsets.iter().enumerate() {
            let x0 = i as u32 * 32 + 10;
            for y in yo..(yo + 10) {
                for x in x0..(x0 + 12) {
                    sheet.put_pixel(x, y, Rgba([40, 110, 220, 255]));
                }
            }
        }
        let frames = slice_manifest_frames(&sheet, &parsed);
        assert_eq!(frames.len(), 4);

        let (sub, sub_fps) = subsample_frames(frames.clone(), 12.0, 1, Some(2));
        assert_eq!(sub.len(), 2);
        assert!((sub_fps - 6.0).abs() < 1e-3);

        let (norm_union, _) =
            normalize_frames_with_mode(&frames, 32, SpriteAlignMode::Auto, true);
        let b0 = tight_alpha_bbox(&norm_union[0]).unwrap();
        let b1 = tight_alpha_bbox(&norm_union[1]).unwrap();
        assert!(
            b1.1 < b0.1,
            "Union mode must preserve upward jump offset (frame1 top {} < frame0 top {})",
            b1.1,
            b0.1
        );
    }

    #[test]
    fn parses_sprite_gen_frame_layout_rects() {
        let json = br#"{
            "fps": 8,
            "frame_layout": {
                "states": {
                    "idle": [
                        {"x": 0, "y": 0, "w": 16, "h": 16},
                        {"x": 16, "y": 0, "w": 16, "h": 16}
                    ]
                }
            }
        }"#;
        let parsed = parse_sprite_manifest(json, Some("idle")).unwrap();
        assert_eq!(parsed.fps, Some(8.0));
        assert_eq!(
            parsed.layout,
            SpriteManifestLayout::Rects(vec![
                FrameRect {
                    x: 0,
                    y: 0,
                    w: 16,
                    h: 16
                },
                FrameRect {
                    x: 16,
                    y: 0,
                    w: 16,
                    h: 16
                },
            ])
        );
    }

    #[test]
    fn dissects_from_dir_with_per_state_and_tour_clips() {
        let tmp = std::env::temp_dir().join("voxlet-dissect-dir-test");
        let _ = fs::remove_dir_all(&tmp);
        let in_dir = tmp.join("raw");
        let out_pack = tmp.join("pack");
        let out_scene = tmp.join("scene");
        fs::create_dir_all(&in_dir).unwrap();

        for (name, color) in [
            ("idle", Rgba([50, 90, 200, 255])),
            ("writing", Rgba([220, 120, 60, 255])),
        ] {
            let mut img = RgbaImage::new(32, 32);
            for y in 6..26 {
                for x in 8..24 {
                    img.put_pixel(x, y, color);
                }
            }
            img.save(in_dir.join(format!("{name}.png"))).unwrap();
        }

        let rep = dissect_dir_to_pack(
            &in_dir,
            Some(&["idle".to_string(), "writing".to_string()]),
            &out_pack,
            Some(&out_scene),
            &DissectSpriteOptions {
                id: "mini_pet".into(),
                target_height: 32,
                world_height_voxels: 24.0,
                fps: 2.0,
                ..DissectSpriteOptions::default()
            },
        )
        .unwrap();

        assert_eq!(rep.frame_count, 2);
        assert_eq!(rep.clip_ids, vec!["idle", "writing", "tour"]);
        assert!(out_pack.join("pack.json").is_file());
        assert!(out_scene.join("scene.json").is_file());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn chroma_unmix_restores_green_blended_edge_and_removes_stray_dot() {
        let mut img = RgbaImage::from_pixel(24, 24, Rgba([0, 255, 0, 255]));
        // Solid blue subject rectangle in center
        for y in 6..18 {
            for x in 6..18 {
                img.put_pixel(x, y, Rgba([40, 80, 200, 255]));
            }
        }
        // 1px soft-alpha green blend on dark anime outline [30, 30, 45] at alpha = 0.70 over [0, 255, 0]
        let obs_r = (0.70 * 30.0f32).round() as u8;
        let obs_g = (0.70 * 30.0f32 + 0.30 * 255.0f32).round() as u8;
        let obs_b = (0.70 * 45.0f32).round() as u8;
        img.put_pixel(5, 10, Rgba([obs_r, obs_g, obs_b, 255]));
        // Single isolated stray opaque dot far from subject
        img.put_pixel(2, 2, Rgba([40, 80, 200, 255]));

        let bg = remove_background_floodfill(&mut img, 40.0);
        assert_eq!(bg, Some([0, 255, 0]));
        assert_eq!(img.get_pixel(2, 2)[3], 0, "isolated dot must be removed");
        let edge = *img.get_pixel(5, 10);
        assert_eq!(edge[3], 255, "70% opaque blended outline edge must survive");
        assert!(
            edge[1] < 50 && edge[2] >= edge[1].saturating_sub(4),
            "unmixed edge must remove olive-green fringe and restore dark outline (got {:?})",
            edge
        );
    }
}
