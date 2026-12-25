use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::fs;
use std::path::{Path, PathBuf};

use image::{imageops::FilterType, Rgba, RgbaImage};
use voxlet_format::{
    ActorBehavior, AssetPackMeta, BoneKeyframe, BoneTrack, BoneVisual, BundleMetadata,
    CameraPreset, CardFacing, EasingKind, EnvironmentSpec, LoopMode, MotionClip3D, RigBoneSpec,
    RigTemplate, SceneActorSpec, SurfaceMode,
};

use super::chroma::{remove_background_floodfill, run_image_sidecar, tight_alpha_bbox};
use super::normal_map::generate_sprite_normal_map;
use super::pack_writer::{load_rgba_file, relative_path_between};
use super::types::LayerSpec;
use crate::pack::{AssetPackManifest, CardManifestEntry, CompileError};
use crate::recipe::SceneRecipeSpec;

#[inline]
fn depth_layer_name(idx: usize, total: usize) -> String {
    if idx == 0 {
        "back".into()
    } else if idx + 1 == total {
        "front".into()
    } else if total == 3 {
        "mid".into()
    } else {
        format!("mid_{idx}")
    }
}

/// Runs an external monocular depth-estimation CLI sidecar (e.g. Depth Anything V2 / MiDaS)
/// as `<program> <extra_args...> <input_path> <temp_depth.png>` and returns the loaded RGBA8 depth image.
pub fn run_depth_sidecar(cmd_str: &str, input_path: &Path) -> Result<RgbaImage, CompileError> {
    run_image_sidecar("depth", cmd_str, input_path)
}

/// Splits a single artwork image into `num_layers.clamp(2, 6)` depth-ordered layers guided
/// by an external monocular depth map (`depth_img`, brighter luminance = closer to camera).
///
/// Resizes/crops `depth_img` to match the tightly cropped artwork, partitions opaque pixels
/// into quantile depth buckets ordered back-to-front, and applies a 1-pixel morphological
/// dilation overlap behind closer foreground layers to eliminate parallax cracks.
///
/// Returned tuples are ordered back-to-front: `(name, rgba_layer, y_depth, z_base)`.
pub fn depth_map_layers_from_image(
    image_path: &Path,
    depth_img: &RgbaImage,
    num_layers: usize,
    bg_tolerance: f32,
) -> Result<Vec<(String, RgbaImage, f32, f32)>, CompileError> {
    let mut img = load_rgba_file(image_path)?;
    if bg_tolerance > 0.0 {
        let _ = remove_background_floodfill(&mut img, bg_tolerance);
    }
    let (orig_w, orig_h) = img.dimensions();
    if orig_w == 0 || orig_h == 0 {
        return Err(CompileError::Import {
            path: image_path.display().to_string(),
            source: crate::importers::ImportError::Image("image has zero dimensions".into()),
        });
    }
    if depth_img.width() == 0 || depth_img.height() == 0 {
        return Err(CompileError::Import {
            path: image_path.display().to_string(),
            source: crate::importers::ImportError::Image("depth map has zero dimensions".into()),
        });
    }

    let (cropped, depth_aligned) = if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(&img) {
        let cw = x1 - x0 + 1;
        let ch = y1 - y0 + 1;
        let art_crop = image::imageops::crop_imm(&img, x0, y0, cw, ch).to_image();
        let depth_crop = if depth_img.dimensions() == (cw, ch) {
            depth_img.clone()
        } else if depth_img.dimensions() == (orig_w, orig_h) {
            image::imageops::crop_imm(depth_img, x0, y0, cw, ch).to_image()
        } else {
            let resized =
                image::imageops::resize(depth_img, orig_w, orig_h, FilterType::Triangle);
            image::imageops::crop_imm(&resized, x0, y0, cw, ch).to_image()
        };
        (art_crop, depth_crop)
    } else {
        let depth_resized = if depth_img.dimensions() == (orig_w, orig_h) {
            depth_img.clone()
        } else {
            image::imageops::resize(depth_img, orig_w, orig_h, FilterType::Triangle)
        };
        (img, depth_resized)
    };

    let (w, h) = cropped.dimensions();
    let n = num_layers.clamp(2, 6);
    let total = (w as usize) * (h as usize);

    let mut depth_luma = vec![0.0f32; total];
    let mut opaque_depths = Vec::with_capacity(total);
    for y in 0..h {
        let row = (y as usize) * (w as usize);
        for x in 0..w {
            if cropped.get_pixel(x, y)[3] >= 16 {
                let dp = depth_aligned.get_pixel(x, y);
                let lum =
                    (0.299 * dp[0] as f32 + 0.587 * dp[1] as f32 + 0.114 * dp[2] as f32) / 255.0;
                depth_luma[row + x as usize] = lum;
                opaque_depths.push(lum);
            }
        }
    }

    let mut bucket_map = vec![-1i8; total];
    if !opaque_depths.is_empty() {
        opaque_depths.sort_by(|a, b| a.total_cmp(b));
        let min_d = opaque_depths[0];
        let max_d = *opaque_depths.last().unwrap_or(&min_d);
        let flat_depth = (max_d - min_d).abs() < 1e-6;

        let mut thresholds = Vec::with_capacity(n - 1);
        for k in 1..n {
            let idx = ((k * opaque_depths.len()).saturating_sub(1) / n)
                .min(opaque_depths.len() - 1);
            thresholds.push(opaque_depths[idx]);
        }

        for y in 0..h {
            let row = (y as usize) * (w as usize);
            for x in 0..w {
                if cropped.get_pixel(x, y)[3] < 16 {
                    continue;
                }
                let idx = row + x as usize;
                let bucket = if flat_depth {
                    ((y as usize * n) / h as usize).min(n - 1)
                } else {
                    let d = depth_luma[idx];
                    let mut b = n - 1;
                    for (bi, &thr) in thresholds.iter().enumerate() {
                        if d <= thr {
                            b = bi;
                            break;
                        }
                    }
                    b
                };
                bucket_map[idx] = bucket as i8;
            }
        }
    }

    let base_world_h = 24.0f32;
    let depth_span = 12.0f32;
    let mut result = Vec::with_capacity(n);

    for i in 0..n {
        let mut canvas = RgbaImage::new(w, h);
        let bi = i as i8;

        for y in 0..h {
            let row = (y as usize) * (w as usize);
            for x in 0..w {
                if bucket_map[row + x as usize] == bi {
                    canvas.put_pixel(x, y, *cropped.get_pixel(x, y));
                }
            }
        }

        // 1-pixel 8-connected morphological dilation behind closer foreground layers (bucket > i)
        // so camera parallax never exposes transparent seam cracks between depth planes.
        if i + 1 < n {
            for y in 0..h {
                let row = (y as usize) * (w as usize);
                for x in 0..w {
                    if bucket_map[row + x as usize] <= bi {
                        continue;
                    }
                    let x0 = x.saturating_sub(1);
                    let y0 = y.saturating_sub(1);
                    let x1 = (x + 1).min(w - 1);
                    let y1 = (y + 1).min(h - 1);

                    let mut r_sum = 0u32;
                    let mut g_sum = 0u32;
                    let mut b_sum = 0u32;
                    let mut a_max = 0u8;
                    let mut cnt = 0u32;
                    for ny in y0..=y1 {
                        let nrow = (ny as usize) * (w as usize);
                        for nx in x0..=x1 {
                            if bucket_map[nrow + nx as usize] == bi {
                                let p = cropped.get_pixel(nx, ny);
                                r_sum += p[0] as u32;
                                g_sum += p[1] as u32;
                                b_sum += p[2] as u32;
                                a_max = a_max.max(p[3]);
                                cnt += 1;
                            }
                        }
                    }
                    if let (Some(r), Some(g), Some(b)) = (
                        r_sum.checked_div(cnt),
                        g_sum.checked_div(cnt),
                        b_sum.checked_div(cnt),
                    ) {
                        canvas.put_pixel(x, y, Rgba([r as u8, g as u8, b as u8, a_max]));
                    }
                }
            }
        }

        let mut min_y = h;
        let mut max_y = 0u32;
        let mut has_opaque = false;
        for y in 0..h {
            for x in 0..w {
                if canvas.get_pixel(x, y)[3] >= 16 {
                    has_opaque = true;
                    min_y = min_y.min(y);
                    max_y = max_y.max(y);
                }
            }
        }

        let (band_img, z_base) = if has_opaque {
            let band_y1 = max_y + 1;
            let bh = band_y1 - min_y;
            let img_crop = image::imageops::crop_imm(&canvas, 0, min_y, w, bh).to_image();
            let zb = (1.0 - band_y1 as f32 / h as f32) * base_world_h;
            (img_crop, zb)
        } else {
            (RgbaImage::new(w, 1), 0.0)
        };

        let t = i as f32 / (n - 1) as f32;
        let y_depth = (0.5 - t) * depth_span;
        result.push((depth_layer_name(i, n), band_img, y_depth, z_base));
    }

    Ok(result)
}

/// Splits a single artwork image into `num_layers.clamp(2, 6)` depth-ordered horizontal bands
/// with luminance-salience guidance and soft top-edge overlap so parallax reads cohesively.
///
/// Returned tuples are ordered back-to-front: `(name, rgba_band, y_depth, z_base)`.
/// Upper/background bands sit further back (`y_depth > 0`) and lower/foreground bands sit
/// closer to the camera (`y_depth < 0`).
pub fn auto_depth_layers_from_image(
    image_path: &Path,
    num_layers: usize,
    bg_tolerance: f32,
) -> Result<Vec<(String, RgbaImage, f32, f32)>, CompileError> {
    let mut img = load_rgba_file(image_path)?;
    let (orig_w, orig_h) = img.dimensions();
    let keyed_bg = if bg_tolerance > 0.0 {
        remove_background_floodfill(&mut img, bg_tolerance)
    } else {
        None
    };
    let mut border_total = 0usize;
    let mut border_transparent = 0usize;
    if orig_w > 0 && orig_h > 0 {
        for x in 0..orig_w {
            border_total += 2;
            if img.get_pixel(x, 0)[3] < 16 {
                border_transparent += 1;
            }
            if img.get_pixel(x, orig_h - 1)[3] < 16 {
                border_transparent += 1;
            }
        }
        for y in 0..orig_h {
            border_total += 2;
            if img.get_pixel(0, y)[3] < 16 {
                border_transparent += 1;
            }
            if img.get_pixel(orig_w - 1, y)[3] < 16 {
                border_transparent += 1;
            }
        }
    }
    let isolated_subject =
        keyed_bg.is_some() || (border_total > 0 && border_transparent * 2 >= border_total);

    let cropped = if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(&img) {
        image::imageops::crop_imm(&img, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
    } else {
        img
    };

    let (w, h) = cropped.dimensions();
    let n = num_layers.clamp(2, 6);
    if w == 0 || h == 0 {
        return Err(CompileError::Import {
            path: image_path.display().to_string(),
            source: crate::importers::ImportError::Image("image has zero dimensions".into()),
        });
    }

    let base_world_h = 24.0f32;
    // Isolated character cutouts tear horizontally under angled cameras if bands are separated
    // by 12 world units; keep a gentle cohesive relief while full-bleed landscapes keep wide parallax.
    let depth_span = if isolated_subject { 1.8f32 } else { 12.0f32 };
    let core_step = (h as f32 / n as f32).max(1.0);
    let overlap = ((core_step * if isolated_subject { 0.24 } else { 0.18 }).round() as u32)
        .max(u32::from(h >= 4));

    // Compute per-band mean luminance salience to gently modulate depth separation
    // while strictly preserving back-to-front order.
    let mut band_salience = Vec::with_capacity(n);
    for i in 0..n {
        let cy0 = ((i as f32 * core_step).floor() as u32).min(h - 1);
        let cy1 = if i + 1 == n {
            h
        } else {
            (((i + 1) as f32 * core_step).round() as u32)
                .max(cy0 + 1)
                .min(h)
        };
        let mut lum_sum = 0.0f32;
        let mut count = 0.0f32;
        for y in cy0..cy1 {
            for x in 0..w {
                let p = cropped.get_pixel(x, y);
                if p[3] >= 16 {
                    lum_sum += (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32)
                        / 255.0;
                    count += 1.0;
                }
            }
        }
        band_salience.push(if count > 0.0 { lum_sum / count } else { 0.5 });
    }

    let mut result = Vec::with_capacity(n);
    let slot_step = depth_span / (n - 1) as f32;
    for (i, &salience) in band_salience.iter().enumerate() {
        let core_y0 = ((i as f32 * core_step).floor() as u32).min(h - 1);
        let core_y1 = if i + 1 == n {
            h
        } else {
            (((i + 1) as f32 * core_step).round() as u32)
                .max(core_y0 + 1)
                .min(h)
        };
        let band_y0 = if i == 0 {
            0
        } else {
            core_y0.saturating_sub(overlap)
        };
        let band_y1 = if i + 1 == n {
            h
        } else {
            (core_y1 + overlap).min(h)
        };
        let bh = (band_y1 - band_y0).max(1);
        let mut band_img = image::imageops::crop_imm(&cropped, 0, band_y0, w, bh).to_image();

        // Feather top overlap only on full-bleed multi-plane scenes; on isolated cutouts, alpha-tested
        // card shaders turn soft feathering into a visible binary horizontal cut across the torso.
        if !isolated_subject && i > 0 && core_y0 > band_y0 {
            let feather_h = (core_y0 - band_y0) as f32;
            for local_y in 0..(core_y0 - band_y0) {
                let ramp = (local_y as f32 + 0.5) / feather_h;
                for x in 0..w {
                    let p = *band_img.get_pixel(x, local_y);
                    if p[3] == 0 {
                        continue;
                    }
                    let lum = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32)
                        / 255.0;
                    let alpha_f = ramp * (0.65 + 0.35 * lum);
                    let a = (p[3] as f32 * alpha_f).round().clamp(0.0, 255.0) as u8;
                    band_img.put_pixel(x, local_y, Rgba([p[0], p[1], p[2], a]));
                }
            }
        }

        let name = depth_layer_name(i, n);

        let t = i as f32 / (n - 1) as f32;
        let base_y = (0.5 - t) * depth_span;
        // Slight salience nudge bounded within 20% of the slot spacing so order never flips.
        let nudge = (salience - 0.5) * slot_step * 0.2;
        let y_depth = base_y + nudge;
        let z_base = (1.0 - band_y1 as f32 / h as f32) * base_world_h;

        result.push((name, band_img, y_depth, z_base));
    }

    Ok(result)
}

/// Dissects multiple 2D cutout layers into a 2.5D depth-ordered true-color Asset Pack
/// with one unified multi-bone `RigTemplate` and one cohesive `SceneActorSpec`.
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

    let rig_id = format!("{id}_rig");
    let mut card_entries = Vec::with_capacity(layers.len());
    let mut bones = Vec::with_capacity(layers.len() + 1);
    let mut sway_tracks = Vec::with_capacity(layers.len());

    // Bone 0: shared root pivot so the whole layered cutout moves/scales/morphs together.
    bones.push(RigBoneSpec {
        id: "layers_root".into(),
        parent_index: None,
        rest_offset: [0.0, 0.0, 0.0],
        rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
        rest_scale: [1.0, 1.0, 1.0],
        visual: BoneVisual::Empty,
    });

    let mut loaded_imgs = Vec::with_capacity(layers.len());
    for layer in layers {
        let mut img = load_rgba_file(Path::new(&layer.image_path))?;
        if bg_tolerance > 0.0 {
            let _ = remove_background_floodfill(&mut img, bg_tolerance);
        }
        loaded_imgs.push(img);
    }
    let pre_aligned_canvas = bg_tolerance <= 0.0
        && loaded_imgs.len() > 1
        && loaded_imgs
            .iter()
            .all(|im| im.width() == loaded_imgs[0].width());

    for (idx, (layer, img)) in layers.iter().zip(loaded_imgs).enumerate() {
        let cropped = if pre_aligned_canvas {
            img
        } else if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(&img) {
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
        let bone_id = format!("layer_{}", layer.name);

        card_entries.push(CardManifestEntry {
            id: card_id.clone(),
            file: format!("cards/{fname}"),
            frames: Vec::new(),
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            true_color: true,
            indexed_delta: None,
        });

        bones.push(RigBoneSpec {
            id: bone_id.clone(),
            parent_index: Some(0),
            rest_offset: [0.0, layer.y_depth, layer.z_base],
            rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::PixelCard {
                card_id,
                size_voxels: [card_w, card_h],
            },
        });

        let sway = layer.roll_sway_rad;
        let phase = idx as f32 * 0.75;
        let q0 = glam::Quat::from_rotation_x(sway * phase.sin()).to_array();
        let mut keyframes = Vec::with_capacity(5);
        for step in 0..5 {
            let t = step as f32 * 0.25;
            let rotation_quat = if step == 0 || step == 4 {
                q0
            } else {
                glam::Quat::from_rotation_x(sway * (TAU * t + phase).sin()).to_array()
            };
            keyframes.push(BoneKeyframe {
                t,
                rotation_quat,
                easing: EasingKind::EaseInOutSine,
                ..BoneKeyframe::default()
            });
        }
        sway_tracks.push(BoneTrack { bone_id, keyframes });
    }

    let max_h = layers
        .iter()
        .map(|l| l.z_base + l.height_voxels)
        .fold(32.0f32, f32::max);
    let bob = (max_h * 0.025).clamp(0.25, 1.2);

    let rig = RigTemplate {
        id: rig_id.clone(),
        walk_reference_speed: 1.0,
        bones,
        clips: vec![
            MotionClip3D {
                id: "idle_sway".into(),
                duration_ms: 2400,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: sway_tracks,
            },
            MotionClip3D {
                id: "breathe_active".into(),
                duration_ms: 1800,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "layers_root".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            translation: [0.0, 0.0, 0.0],
                            scale: [1.0, 1.0, 1.0],
                            easing: EasingKind::EaseInOutSine,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 0.5,
                            translation: [0.0, 0.0, bob],
                            scale: [0.98, 1.0, 1.03],
                            easing: EasingKind::EaseInOutSine,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 1.0,
                            translation: [0.0, 0.0, 0.0],
                            scale: [1.0, 1.0, 1.0],
                            easing: EasingKind::EaseInOutSine,
                            ..BoneKeyframe::default()
                        },
                    ],
                }],
            },
        ],
        sockets: Vec::new(),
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

    let actors = vec![SceneActorSpec {
        id: "hero_layered".into(),
        role_tag: "layer_2_5d".into(),
        rig_id,
        initial_position: [0.0, 0.0, 0.0],
        initial_yaw: 0.0,
        scale: 1.0,
        surface_mode: SurfaceMode::Free3D,
        outline_group: 100,
        palette_remap: vec![],
        visual_overrides: vec![],
        behavior: ActorBehavior::Stationary {
            clip_id: "idle_sway".into(),
            phase_offset_ms: 0,
        },
    }];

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
        palette: None,
        bricks: vec![],
        cards: card_entries,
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
        extra_surfels: vec![],
        extra_surfel_bindings: vec![],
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
        spatial_placements: vec![],
        auto_frame_cameras: vec![],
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

/// Dissects a sequence of 2D horizontal slice PNGs into a 2.5D volumetric sprite-stack Asset Pack
/// with one unified multi-bone `RigTemplate` (`stack_root` + one `CardFacing::FixedPlane` slice
/// bone per layer stacked along `+Z`) and an `idle_turntable` 360° Z-rotation clip.
pub fn dissect_sprite_stack_to_pack(
    id: &str,
    slice_paths: &[PathBuf],
    slice_spacing_voxels: f32,
    world_width_voxels: f32,
    out_pack_dir: &Path,
    out_scene_dir: &Path,
    bg_tolerance: f32,
) -> Result<(), CompileError> {
    if slice_paths.is_empty() {
        return Err(CompileError::Json {
            path: id.to_string(),
            message: "at least one slice image is required for sprite stacking".into(),
        });
    }

    let spacing = if slice_spacing_voxels.is_finite() && slice_spacing_voxels > 0.0 {
        slice_spacing_voxels
    } else {
        1.0
    };
    let card_w = if world_width_voxels.is_finite() && world_width_voxels > 0.0 {
        world_width_voxels
    } else {
        16.0
    };

    let mut raw_slices = Vec::with_capacity(slice_paths.len());
    for path in slice_paths {
        let mut img = load_rgba_file(path)?;
        if bg_tolerance > 0.0 {
            let _ = remove_background_floodfill(&mut img, bg_tolerance);
        }
        raw_slices.push(img);
    }

    // Normalize all horizontal slices onto a shared bounding box so cross-slice registration stays exact.
    let first_dims = raw_slices[0].dimensions();
    let all_same_dims = raw_slices.iter().all(|s| s.dimensions() == first_dims);
    let normalized_slices: Vec<RgbaImage> = if all_same_dims {
        let mut union: Option<(u32, u32, u32, u32)> = None;
        for slice in &raw_slices {
            if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(slice) {
                union = Some(match union {
                    Some((ux0, uy0, ux1, uy1)) => {
                        (ux0.min(x0), uy0.min(y0), ux1.max(x1), uy1.max(y1))
                    }
                    None => (x0, y0, x1, y1),
                });
            }
        }
        if let Some((ux0, uy0, ux1, uy1)) = union {
            let uw = ux1 - ux0 + 1;
            let uh = uy1 - uy0 + 1;
            raw_slices
                .iter()
                .map(|s| image::imageops::crop_imm(s, ux0, uy0, uw, uh).to_image())
                .collect()
        } else {
            raw_slices
        }
    } else {
        let mut crops = Vec::with_capacity(raw_slices.len());
        let mut max_w = 1u32;
        let mut max_h = 1u32;
        for slice in &raw_slices {
            let sub = if let Some((x0, y0, x1, y1)) = tight_alpha_bbox(slice) {
                image::imageops::crop_imm(slice, x0, y0, x1 - x0 + 1, y1 - y0 + 1).to_image()
            } else {
                slice.clone()
            };
            max_w = max_w.max(sub.width().max(1));
            max_h = max_h.max(sub.height().max(1));
            crops.push(sub);
        }
        crops
            .into_iter()
            .map(|sub| {
                let mut canvas = RgbaImage::new(max_w, max_h);
                let dx = ((max_w - sub.width()) / 2) as i64;
                let dy = ((max_h - sub.height()) / 2) as i64;
                image::imageops::overlay(&mut canvas, &sub, dx, dy);
                canvas
            })
            .collect()
    };

    let norm_w = normalized_slices[0].width().max(1);
    let norm_h = normalized_slices[0].height().max(1);
    let card_d = (card_w * (norm_h as f32 / norm_w as f32)).max(1.0);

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

    let rig_id = format!("{id}_stack_rig");
    let mut card_entries = Vec::with_capacity(normalized_slices.len());
    let mut bones = Vec::with_capacity(normalized_slices.len() + 1);

    // Bone 0: shared stack root rotated by `idle_turntable` around +Z.
    bones.push(RigBoneSpec {
        id: "stack_root".into(),
        parent_index: None,
        rest_offset: [0.0, 0.0, 0.0],
        rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
        rest_scale: [1.0, 1.0, 1.0],
        visual: BoneVisual::Empty,
    });

    // Rotating -FRAC_PI_2 around X maps a FixedPlane card (+X right, +Z up, -Y normal)
    // onto the horizontal XY plane (+X right, +Y up, +Z normal).
    let horizontal_quat = glam::Quat::from_rotation_x(-FRAC_PI_2).to_array();

    for (idx, slice_img) in normalized_slices.iter().enumerate() {
        let fname = format!("slice_{idx:02}.png");
        let fpath = cards_dir.join(&fname);
        slice_img.save(&fpath).map_err(|e| CompileError::Io {
            path: fpath.display().to_string(),
            message: e.to_string(),
        })?;

        let card_id = format!("{id}_slice_{idx:02}");
        card_entries.push(CardManifestEntry {
            id: card_id.clone(),
            file: format!("cards/{fname}"),
            frames: Vec::new(),
            pivot_uv: [0.5, 0.5],
            facing: CardFacing::FixedPlane,
            true_color: true,
            indexed_delta: None,
        });

        bones.push(RigBoneSpec {
            id: format!("slice_{idx:02}"),
            parent_index: Some(0),
            rest_offset: [0.0, 0.0, idx as f32 * spacing],
            rest_rotation_quat: horizontal_quat,
            rest_scale: [1.0, 1.0, 1.0],
            visual: BoneVisual::PixelCard {
                card_id,
                size_voxels: [card_w, card_d],
            },
        });
    }

    let turntable_angles = [0.0f32, FRAC_PI_2, PI, 3.0 * FRAC_PI_2, TAU];
    let turntable_keyframes: Vec<BoneKeyframe> = turntable_angles
        .iter()
        .enumerate()
        .map(|(step, &angle)| BoneKeyframe {
            t: step as f32 * 0.25,
            rotation_quat: glam::Quat::from_rotation_z(angle).to_array(),
            easing: EasingKind::Linear,
            ..BoneKeyframe::default()
        })
        .collect();

    let rig = RigTemplate {
        id: rig_id.clone(),
        walk_reference_speed: 1.0,
        bones,
        clips: vec![MotionClip3D {
            id: "idle_turntable".into(),
            duration_ms: 4800,
            mode: LoopMode::Loop,
            art_tick_hz: 0,
            tracks: vec![BoneTrack {
                bone_id: "stack_root".into(),
                keyframes: turntable_keyframes,
            }],
        }],
        sockets: Vec::new(),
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
            id: id.into(),
            name: format!("{id} 2.5D Sprite Stack Pack"),
            version: "1.0.0".into(),
            author: "voxlet dissect-layers".into(),
            license: "MIT".into(),
            description: format!(
                "{} horizontal RGBA8 sprite-stack slices spaced by {:.2} voxels.",
                normalized_slices.len(),
                spacing
            ),
            tags: vec![
                "2.5d-sprite-stack".into(),
                "true-color".into(),
                "dissected".into(),
            ],
        },
        palette: None,
        bricks: vec![],
        cards: card_entries,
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

    let stack_h = ((normalized_slices.len().saturating_sub(1)) as f32 * spacing).max(spacing);
    let extent = stack_h.max(card_w).max(card_d);
    let scene = SceneRecipeSpec {
        meta: BundleMetadata {
            id: format!("{id}-stack"),
            title: format!("{id} — 2.5D Sprite Stack Stage"),
            author: "voxlet dissect-layers".into(),
            description: "2.5D horizontal sprite-stack stage generated by `voxlet dissect-layers`."
                .into(),
        },
        packs: vec![rel_pack],
        palette: None,
        environment: EnvironmentSpec {
            world_min: [-96.0, -96.0, 0.0],
            world_max: [96.0, 96.0, stack_h + extent + 24.0],
            base_ground_z: 0.0,
            ..EnvironmentSpec::default()
        },
        world_ops: vec![],
        extra_bricks: vec![],
        extra_cards: vec![],
        placed_cards: vec![],
        extra_rigs: vec![],
        extra_surfels: vec![],
        extra_surfel_bindings: vec![],
        splines: vec![],
        actors: vec![SceneActorSpec {
            id: format!("{id}_stack"),
            role_tag: "sprite_stack_2_5d".into(),
            rig_id,
            initial_position: [0.0, 0.0, 0.0],
            initial_yaw: 0.0,
            scale: 1.0,
            surface_mode: SurfaceMode::Free3D,
            outline_group: 100,
            palette_remap: vec![],
            visual_overrides: vec![],
            behavior: ActorBehavior::Stationary {
                clip_id: "idle_turntable".into(),
                phase_offset_ms: 0,
            },
        }],
        director_cues: vec![],
        camera_presets: vec![CameraPreset {
            id: "stack_overview".into(),
            name: "2.5D Isometric Stack View".into(),
            target: [0.0, 0.0, stack_h * 0.5],
            yaw_rad: 0.65,
            pitch_rad: 0.55,
            ortho_height_voxels: (stack_h + card_w.max(card_d)).max(16.0) * 1.35,
        }],
        scroll_tour: vec![],
        spatial_placements: vec![],
        auto_frame_cameras: vec![],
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

/// Generates and writes tangent-space `<stem>_normal.png` maps for every non-normal `.png`
/// cutout card inside `cards_dir`. Returns the number of normal maps written.
pub fn export_layer_normal_maps(cards_dir: &Path, strength: f32) -> Result<usize, CompileError> {
    let entries = fs::read_dir(cards_dir).map_err(|e| CompileError::Io {
        path: cards_dir.display().to_string(),
        message: e.to_string(),
    })?;

    let mut png_paths: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let is_png = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
        if !is_png {
            continue;
        }
        let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.ends_with("_normal") {
            continue;
        }
        png_paths.push(p);
    }
    png_paths.sort();

    let mut count = 0usize;
    for path in png_paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let img = load_rgba_file(&path)?;
        let normal_img = generate_sprite_normal_map(&img, strength);
        let out_path = cards_dir.join(format!("{stem}_normal.png"));
        normal_img.save(&out_path).map_err(|e| CompileError::Io {
            path: out_path.display().to_string(),
            message: e.to_string(),
        })?;
        count += 1;
    }

    Ok(count)
}

