//! Automated 2D Spritesheet & 2.5D Layered Image Dissector (`sprite_dissector.rs`).
//!
//! Converts real anime/illustration/pixel-art spritesheets and layered cutouts into
//! standalone Voxlet Asset Packs (`pack.json` + lossless RGBA8 `cards/*.png` + `rigs/*.rig.json`)
//! and playable showcase scenes (`scene.json`) with zero manual JSON authoring:
//! 1. Border-seeded BFS chroma-key / background removal + 1px anti-halo edge defringing;
//! 2. Uniform `cols x rows` grid slicing OR connected-component `--auto-slice`;
//! 3. Shared baseline pivot alignment (zero frame-to-frame foot jitter);
//! 4. Automatic stepped-frame `MotionClip3D` rig generation.

use std::collections::VecDeque;
use std::fs;
use std::path::Path;

use image::{imageops::FilterType, Rgba, RgbaImage};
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
    pub fps: u8,
    pub bg_tolerance: f32,
    pub world_height_voxels: f32,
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

fn color_dist(a: [u8; 3], b: [u8; 3]) -> f32 {
    let dr = a[0] as f32 - b[0] as f32;
    let dg = a[1] as f32 - b[1] as f32;
    let db = a[2] as f32 - b[2] as f32;
    (dr * dr + dg * dg + db * db).sqrt()
}

/// Removes uniform outer backgrounds using border-seeded 4-connected BFS flood-fill
/// (preserving interior whites/eyes/highlights) plus 1-pixel anti-halo defringing.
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
    let is_strong_chroma = (bg[1] > 180 && bg[0] < 90 && bg[2] < 90)
        || (bg[0] > 180 && bg[2] > 180 && bg[1] < 90);
    if is_strong_chroma {
        let tight_tol = (tolerance * 1.15).max(48.0);
        for p in img.pixels_mut() {
            if p[3] > 0 && color_dist([p[0], p[1], p[2]], bg) <= tight_tol {
                *p = Rgba([0, 0, 0, 0]);
            }
        }
        // Defringe green/magenta chroma spill across a 2-pixel rim around transparent pixels
        // AND eliminate JPEG-bled dark-green halo artifacts along silhouette edges.
        let snapshot = img.clone();
        let is_green = bg[1] > 180 && bg[0] < 90;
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
                if p[3] == 0 {
                    continue;
                }
                if is_near_air(x, y) {
                    let mut rgb = [p[0], p[1], p[2]];
                    if is_green {
                        // Drop pure neon-green JPEG fringe pixels cleanly to transparent
                        if rgb[1] as i32 > rgb[0] as i32 + 45 && rgb[1] as i32 > rgb[2] as i32 + 35 {
                            img.put_pixel(x, y, Rgba([0, 0, 0, 0]));
                            continue;
                        }
                        let max_rb = rgb[0].max(rgb[2]);
                        if rgb[1] > max_rb.saturating_add(4) {
                            rgb[1] = max_rb.saturating_add(2);
                        }
                    } else {
                        let min_rb = rgb[0].min(rgb[2]);
                        if min_rb > rgb[1].saturating_add(28) {
                            rgb[0] = rgb[0].saturating_sub(28);
                            rgb[2] = rgb[2].saturating_sub(28);
                        }
                    }
                    img.put_pixel(x, y, Rgba([rgb[0], rgb[1], rgb[2], 255]));
                }
            }
        }
    }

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
    let avg_h = main_boxes
        .iter()
        .map(|b| b.3 - b.1 + 1)
        .sum::<u32>() as f32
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

/// Aligns all frames onto a unified canvas with horizontal centering and shared bottom baseline,
/// then resamples crisply to `target_height` pixels (preserving hard binary alpha edges).
fn normalize_frames_baseline(raw_frames: &[RgbaImage], target_height: u32) -> (Vec<RgbaImage>, [u32; 2]) {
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
        }
    }
    if crops.is_empty() {
        let empty = RgbaImage::new(target_height.max(16), target_height.max(16));
        return (vec![empty], [target_height.max(16), target_height.max(16)]);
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
        // Align horizontally on the dense upper-body/head band (ignoring swinging tails/props)
        // so the face stays rock-solid dead-center across asymmetric frame poses.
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

        let mut resized = image::imageops::resize(&aligned, out_w, out_h, FilterType::Triangle);
        for p in resized.pixels_mut() {
            if p[3] < 128 {
                *p = Rgba([0, 0, 0, 0]);
            } else {
                p[3] = 255;
            }
        }
        out_frames.push(resized);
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

/// Dissects a spritesheet image into a lossless true-color RGBA8 Asset Pack + optional showcase scene.
pub fn dissect_spritesheet_to_pack(
    image_path: &Path,
    out_pack_dir: &Path,
    out_scene_dir: Option<&Path>,
    opts: &DissectSpriteOptions,
) -> Result<DissectSpriteReport, CompileError> {
    let bytes = fs::read(image_path).map_err(|e| CompileError::Io {
        path: image_path.display().to_string(),
        message: e.to_string(),
    })?;
    let mut sheet = image::load_from_memory(&bytes)
        .map_err(|e| CompileError::Import {
            path: image_path.display().to_string(),
            source: crate::importers::ImportError::Image(e.to_string()),
        })?
        .to_rgba8();

    let detected_bg = remove_background_floodfill(&mut sheet, opts.bg_tolerance);

    let raw_frames = if opts.auto_slice {
        auto_slice_components(&sheet)
    } else if let Some((cols, rows)) = opts.grid {
        slice_rgba_spritesheet(&sheet, cols, rows)
    } else {
        vec![sheet]
    };

    let (norm_frames, frame_size) = normalize_frames_baseline(&raw_frames, opts.target_height);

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

    let mut frame_rels = Vec::with_capacity(norm_frames.len());
    for (i, fr) in norm_frames.iter().enumerate() {
        let fname = format!("{}_f{:02}.png", opts.id, i);
        let fpath = cards_dir.join(&fname);
        fr.save(&fpath).map_err(|e| CompileError::Io {
            path: fpath.display().to_string(),
            message: e.to_string(),
        })?;
        frame_rels.push(format!("cards/{fname}"));
    }

    let aspect = frame_size[0] as f32 / frame_size[1].max(1) as f32;
    let card_h = opts.world_height_voxels.max(12.0);
    let card_w = card_h * aspect;
    let card_id = format!("{}_card", opts.id);
    let rig_id = format!("{}_rig", opts.id);

    let clips_input = if opts.clips.is_empty() {
        vec![DissectClipSpec {
            id: "idle".into(),
            start_frame: 0,
            end_frame_incl: norm_frames.len().saturating_sub(1),
        }]
    } else {
        opts.clips.clone()
    };

    let fps = opts.fps.max(1) as u32;
    let mut rig_clips = Vec::with_capacity(clips_input.len());
    let mut clip_ids = Vec::with_capacity(clips_input.len());
    for cspec in &clips_input {
        let s = cspec.start_frame.min(norm_frames.len().saturating_sub(1));
        let e = cspec.end_frame_incl.min(norm_frames.len().saturating_sub(1));
        let count = (e - s + 1).max(1);
        let dur_ms = ((count as u32) * 1000) / fps;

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
        // Seamless loop closing keyframe holding final frame -> wrapping to start frame cleanly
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
            id: opts.id.clone(),
            name: format!("{} True-Color Sprite Pack", opts.id),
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
        palette: Some(default_stage_palette(&format!("{}-stage", opts.id))),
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
        let rel_pack = format!(
            "../../packs/{}/pack.json",
            out_pack_dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&opts.id)
        );
        let default_clip = clip_ids
            .first()
            .cloned()
            .unwrap_or_else(|| "idle".to_string());
        let target_z = 2.5 + card_h * 0.48;
        let ortho_h = card_h * 1.28;
        let half_pad = (card_w * 0.58).round() as i32;

        let scene = SceneRecipeSpec {
            meta: BundleMetadata {
                id: format!("{}-stage", opts.id),
                title: format!("{} — True-Color Animated Sprite Stage", opts.id),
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
        detected_bg_rgb: detected_bg,
        clip_ids,
    })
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
        let raw = fs::read(&layer.image_path).map_err(|e| CompileError::Io {
            path: layer.image_path.clone(),
            message: e.to_string(),
        })?;
        let mut img = image::load_from_memory(&raw)
            .map_err(|e| CompileError::Import {
                path: layer.image_path.clone(),
                source: crate::importers::ImportError::Image(e.to_string()),
            })?
            .to_rgba8();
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

    let rel_pack = format!(
        "../../packs/{}/pack.json",
        out_pack_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(id)
    );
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
