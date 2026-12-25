use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use image::{imageops::FilterType, Rgba, RgbaImage};

use super::pack_writer::load_rgba_file;
use super::types::SpriteAlignMode;
use crate::pack::CompileError;
use crate::pipelines::pixelize::{pixelize_rgba_image, PixelDownscaleMode, PixelizeConfig};

static SIDECAR_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Runs an external CLI image sidecar of the form
/// `<program> <extra_args...> <input_path> <temp_out.png>`, verifies exit status 0
/// and output file existence, loads the resulting RGBA8 image, and cleans up the temp file.
pub(crate) fn run_image_sidecar(
    kind: &str,
    cmd_str: &str,
    input_path: &Path,
) -> Result<RgbaImage, CompileError> {
    let mut parts = cmd_str.split_whitespace();
    let Some(program) = parts.next() else {
        return Err(CompileError::Io {
            path: input_path.display().to_string(),
            message: format!("{kind} sidecar command is empty"),
        });
    };
    let extra_args: Vec<&str> = parts.collect();

    let seq = SIDECAR_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_out = std::env::temp_dir().join(format!(
        "voxlet-{kind}-sidecar-{}-{seq}.png",
        std::process::id()
    ));
    let _guard = TempFileGuard(temp_out.clone());

    let output = Command::new(program)
        .args(&extra_args)
        .arg(input_path)
        .arg(&temp_out)
        .output()
        .map_err(|e| CompileError::Io {
            path: input_path.display().to_string(),
            message: format!("failed to spawn {kind} sidecar '{program}': {e}"),
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = if stderr.trim().is_empty() {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        return Err(CompileError::Io {
            path: input_path.display().to_string(),
            message: if detail.is_empty() {
                format!("{kind} sidecar '{program}' failed with {}", output.status)
            } else {
                format!(
                    "{kind} sidecar '{program}' failed with {}: {detail}",
                    output.status
                )
            },
        });
    }

    if !temp_out.is_file() {
        return Err(CompileError::Io {
            path: input_path.display().to_string(),
            message: format!(
                "{kind} sidecar '{program}' exited 0 but did not produce output file '{}'",
                temp_out.display()
            ),
        });
    }

    load_rgba_file(&temp_out)
}

/// Runs an external background-matting CLI sidecar (e.g. `rembg i`, `birefnet-cli`)
/// as `<program> <extra_args...> <input_path> <temp_out_rgba.png>` and returns the
/// loaded RGBA8 foreground cutout.
pub fn run_matting_sidecar(cmd_str: &str, input_path: &Path) -> Result<RgbaImage, CompileError> {
    run_image_sidecar("matting", cmd_str, input_path)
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
pub(crate) fn premultiplied_lanczos_resize(src: &RgbaImage, out_w: u32, out_h: u32) -> RgbaImage {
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
pub(crate) fn auto_slice_components(sheet: &RgbaImage) -> Vec<RgbaImage> {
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

fn resize_normalized_frame(
    canvas: &RgbaImage,
    out_w: u32,
    out_h: u32,
    pixelize: Option<&PixelizeConfig>,
) -> RgbaImage {
    let Some(cfg) = pixelize else {
        return premultiplied_lanczos_resize(canvas, out_w, out_h);
    };
    let (cw, ch) = canvas.dimensions();
    if out_h < ch {
        let mut frame_cfg = cfg.clone();
        frame_cfg.target_height = Some(out_h);
        let mut out = pixelize_rgba_image(canvas, &frame_cfg);
        if out.dimensions() != (out_w, out_h) {
            out = match frame_cfg.mode {
                PixelDownscaleMode::Nearest | PixelDownscaleMode::Center => {
                    image::imageops::resize(&out, out_w, out_h, FilterType::Nearest)
                }
                PixelDownscaleMode::Contrast | PixelDownscaleMode::Lanczos => {
                    premultiplied_lanczos_resize(&out, out_w, out_h)
                }
            };
        }
        out
    } else {
        let base = if (cw, ch) != (out_w, out_h) {
            match cfg.mode {
                PixelDownscaleMode::Nearest | PixelDownscaleMode::Center => {
                    image::imageops::resize(canvas, out_w, out_h, FilterType::Nearest)
                }
                PixelDownscaleMode::Contrast | PixelDownscaleMode::Lanczos => {
                    premultiplied_lanczos_resize(canvas, out_w, out_h)
                }
            }
        } else {
            canvas.clone()
        };
        let mut quant_cfg = cfg.clone();
        quant_cfg.target_height = None;
        pixelize_rgba_image(&base, &quant_cfg)
    }
}

/// Normalizes frames onto a unified canvas using either `Union` bbox cropping
/// (preserving vertical jumps/bounces) or `PerFrame` head-band COM + bottom baseline.
#[cfg(test)]
pub(crate) fn normalize_frames_with_mode(
    raw_frames: &[RgbaImage],
    target_height: u32,
    align: SpriteAlignMode,
    used_manifest: bool,
) -> (Vec<RgbaImage>, [u32; 2]) {
    normalize_frames_with_pixelize(raw_frames, target_height, align, used_manifest, None)
}

/// Normalizes frames onto a unified canvas with optional contrast-aware pixelization and Oklab quantization.
pub(crate) fn normalize_frames_with_pixelize(
    raw_frames: &[RgbaImage],
    target_height: u32,
    align: SpriteAlignMode,
    used_manifest: bool,
    pixelize: Option<&PixelizeConfig>,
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
            return (vec![RgbaImage::new(sz, sz); raw_frames.len()], [sz, sz]);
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
            out_frames.push(resize_normalized_frame(&canvas, out_w, out_h, pixelize));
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
        out_frames.push(resize_normalized_frame(&aligned, out_w, out_h, pixelize));
    }

    (out_frames, [out_w, out_h])
}

