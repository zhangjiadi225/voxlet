//! Quantitative 2D sprite animation QA gate (`sprite-qa.json` + annotated `sprite-filmstrip.png`).
//!
//! Designed for closed-loop AI asset verification: detects edge clipping, height/scale jumps,
//! horizontal foot drift, white halo bleed, non-`StepHold` ghosting, high color counts, and
//! loop-seam discontinuity directly on compiled `PixelCardAsset` frames (RGBA8 or Indexed-Delta).

use std::collections::{HashMap, HashSet};

use image::{Rgba, RgbaImage};
use serde::Serialize;
use voxlet_format::{BoneVisual, EasingKind, PixelCardAsset, VoxletWorldBundle};

use super::draw_compact_label;

#[derive(Debug, Clone, Serialize)]
pub struct SpriteQaIssue {
    pub code: &'static str,
    pub severity: &'static str,
    pub frame: Option<usize>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpriteFrameQa {
    pub frame_index: usize,
    pub bbox: Option<[u32; 4]>,
    pub height_px: u32,
    pub foot_cx: f32,
    pub foot_y: u32,
    pub opaque_pixels: usize,
    pub semi_alpha_pixels: usize,
    pub white_halo_pixels: usize,
    pub boundary_pixels: usize,
    pub clipped_edges: Vec<&'static str>,
    pub unique_colors: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpriteClipQa {
    pub clip_id: String,
    pub frame_count: usize,
    pub step_hold_ok: bool,
    pub loop_seam_mae: Option<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpriteCardQa {
    pub card_id: String,
    pub width: u16,
    pub height: u16,
    pub frame_count: usize,
    pub encoding: &'static str,
    pub height_min_px: u32,
    pub height_max_px: u32,
    pub height_delta_pct: f32,
    pub max_foot_drift_px: f32,
    pub max_white_halo_ratio: f32,
    pub total_unique_colors: usize,
    pub frames: Vec<SpriteFrameQa>,
    pub clips: Vec<SpriteClipQa>,
    pub issues: Vec<SpriteQaIssue>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SpriteQaReport {
    pub bundle_id: String,
    pub passed: bool,
    pub cards: Vec<SpriteCardQa>,
}

fn decode_card_frames(card: &PixelCardAsset) -> Vec<RgbaImage> {
    let w = card.width as u32;
    let h = card.height as u32;
    if w == 0 || h == 0 {
        return Vec::new();
    }
    card.decode_all_true_color_frames_rgba()
        .into_iter()
        .filter_map(|raw| RgbaImage::from_raw(w, h, raw))
        .collect()
}

fn frame_mae(a: &RgbaImage, b: &RgbaImage) -> Option<f32> {
    if a.dimensions() != b.dimensions() || a.is_empty() {
        return None;
    }
    let mut sum = 0u64;
    let mut active = 0u64;
    for (pa, pb) in a.pixels().zip(b.pixels()) {
        if pa[3] < 16 && pb[3] < 16 {
            continue;
        }
        active += 1;
        for c in 0..4 {
            sum += (pa[c] as i32 - pb[c] as i32).unsigned_abs() as u64;
        }
    }
    if active == 0 {
        return Some(0.0);
    }
    Some((sum as f64 / (active as f64 * 4.0 * 255.0)) as f32)
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn round3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

pub(crate) fn evaluate_sprite_qa(bundle: &VoxletWorldBundle) -> SpriteQaReport {
    let mut card_rigs: HashMap<&str, Vec<&voxlet_format::RigTemplate>> = HashMap::new();
    for rig in &bundle.rigs {
        for bone in &rig.bones {
            if let BoneVisual::PixelCard { card_id, .. } = &bone.visual {
                card_rigs.entry(card_id.as_str()).or_default().push(rig);
            }
        }
    }

    let mut cards_qa = Vec::new();
    let mut any_error = false;

    for card in &bundle.cards {
        if !card.is_true_color() {
            continue;
        }
        let encoding = if !card.indexed_delta_frames.is_empty() {
            "indexed_delta_256c"
        } else {
            "rgba8_lossless"
        };
        let frames_img = decode_card_frames(card);
        let w = card.width as u32;
        let h = card.height as u32;

        let mut frames_qa = Vec::with_capacity(frames_img.len());
        let mut all_colors: HashSet<[u8; 3]> = HashSet::new();
        let mut issues = Vec::new();

        for (fi, img) in frames_img.iter().enumerate() {
            let mut min_x = w;
            let mut min_y = h;
            let mut max_x = 0u32;
            let mut max_y = 0u32;
            let mut opaque_pixels = 0usize;
            let mut semi_alpha_pixels = 0usize;
            let mut frame_colors: HashSet<[u8; 3]> = HashSet::new();

            for (x, y, p) in img.enumerate_pixels() {
                let a = p[3];
                if a > 16 {
                    opaque_pixels += 1;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                    let rgb = [p[0], p[1], p[2]];
                    frame_colors.insert(rgb);
                    all_colors.insert(rgb);
                    if a < 245 {
                        semi_alpha_pixels += 1;
                    }
                }
            }

            if opaque_pixels == 0 {
                issues.push(SpriteQaIssue {
                    code: "EMPTY_FRAME",
                    severity: "error",
                    frame: Some(fi),
                    detail: format!("frame {fi} contains zero visible pixels"),
                });
                frames_qa.push(SpriteFrameQa {
                    frame_index: fi,
                    bbox: None,
                    height_px: 0,
                    foot_cx: 0.0,
                    foot_y: 0,
                    opaque_pixels: 0,
                    semi_alpha_pixels: 0,
                    white_halo_pixels: 0,
                    boundary_pixels: 0,
                    clipped_edges: Vec::new(),
                    unique_colors: 0,
                });
                continue;
            }

            let height_px = max_y - min_y + 1;
            let foot_band_top = max_y.saturating_sub(4);
            let mut foot_x_sum = 0.0f64;
            let mut foot_x_cnt = 0.0f64;
            let mut boundary_pixels = 0usize;
            let mut white_halo_pixels = 0usize;

            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let p = img.get_pixel(x, y);
                    if p[3] <= 16 {
                        continue;
                    }
                    if y >= foot_band_top {
                        foot_x_sum += x as f64;
                        foot_x_cnt += 1.0;
                    }
                    let is_boundary = x == 0
                        || y == 0
                        || x + 1 == w
                        || y + 1 == h
                        || img.get_pixel(x - 1, y)[3] <= 16
                        || img.get_pixel(x + 1, y)[3] <= 16
                        || img.get_pixel(x, y - 1)[3] <= 16
                        || img.get_pixel(x, y + 1)[3] <= 16;
                    if is_boundary {
                        boundary_pixels += 1;
                        if p[0] > 215 && p[1] > 215 && p[2] > 215 {
                            white_halo_pixels += 1;
                        }
                    }
                }
            }

            let foot_cx = if foot_x_cnt > 0.0 {
                (foot_x_sum / foot_x_cnt) as f32
            } else {
                (min_x + max_x) as f32 * 0.5
            };

            let mut clipped_edges = Vec::new();
            if min_x == 0 {
                clipped_edges.push("left");
            }
            if max_x + 1 == w {
                clipped_edges.push("right");
            }
            if min_y == 0 {
                clipped_edges.push("top");
            }
            if max_y + 1 == h {
                clipped_edges.push("bottom");
            }
            if !clipped_edges.is_empty() {
                issues.push(SpriteQaIssue {
                    code: "FRAME_CLIPPED",
                    severity: "warning",
                    frame: Some(fi),
                    detail: format!(
                        "frame {fi} touches canvas border on [{}]",
                        clipped_edges.join(",")
                    ),
                });
            }

            let halo_ratio = if boundary_pixels > 0 {
                white_halo_pixels as f32 / boundary_pixels as f32
            } else {
                0.0
            };
            if halo_ratio > 0.12 {
                issues.push(SpriteQaIssue {
                    code: "WHITE_HALO_HIGH",
                    severity: "warning",
                    frame: Some(fi),
                    detail: format!(
                        "frame {fi} has {:.1}% near-white silhouette pixels ({white_halo_pixels}/{boundary_pixels})",
                        halo_ratio * 100.0
                    ),
                });
            }

            frames_qa.push(SpriteFrameQa {
                frame_index: fi,
                bbox: Some([min_x, min_y, max_x, max_y]),
                height_px,
                foot_cx: round1(foot_cx),
                foot_y: max_y,
                opaque_pixels,
                semi_alpha_pixels,
                white_halo_pixels,
                boundary_pixels,
                clipped_edges,
                unique_colors: frame_colors.len(),
            });
        }

        let valid_frames: Vec<&SpriteFrameQa> =
            frames_qa.iter().filter(|f| f.opaque_pixels > 0).collect();
        let height_min_px = valid_frames.iter().map(|f| f.height_px).min().unwrap_or(0);
        let height_max_px = valid_frames.iter().map(|f| f.height_px).max().unwrap_or(0);
        let height_delta_pct = if height_min_px > 0 {
            round1((height_max_px - height_min_px) as f32 * 100.0 / height_min_px as f32)
        } else {
            0.0
        };
        let min_cx = valid_frames
            .iter()
            .map(|f| f.foot_cx)
            .fold(f32::INFINITY, f32::min);
        let max_cx = valid_frames
            .iter()
            .map(|f| f.foot_cx)
            .fold(f32::NEG_INFINITY, f32::max);
        let max_foot_drift_px = if min_cx.is_finite() && max_cx.is_finite() {
            round1(max_cx - min_cx)
        } else {
            0.0
        };
        let max_white_halo_ratio = round3(
            valid_frames
                .iter()
                .map(|f| {
                    if f.boundary_pixels > 0 {
                        f.white_halo_pixels as f32 / f.boundary_pixels as f32
                    } else {
                        0.0
                    }
                })
                .fold(0.0f32, f32::max),
        );

        if frames_qa.len() > 1 && height_delta_pct > 15.0 {
            issues.push(SpriteQaIssue {
                code: "SCALE_JUMP",
                severity: "warning",
                frame: None,
                detail: format!(
                    "subject height varies by {height_delta_pct:.1}% across frames ({height_min_px}..{height_max_px}px)"
                ),
            });
        }
        let foot_drift_limit = (w as f32 * 0.08).max(4.0);
        if frames_qa.len() > 1 && max_foot_drift_px > foot_drift_limit {
            issues.push(SpriteQaIssue {
                code: "FOOT_DRIFT_HIGH",
                severity: "warning",
                frame: None,
                detail: format!(
                    "horizontal foot drift {max_foot_drift_px:.1}px exceeds {foot_drift_limit:.1}px budget"
                ),
            });
        }

        let mut clips_qa = Vec::new();
        if let Some(rigs) = card_rigs.get(card.id.as_str()) {
            for rig in rigs {
                for clip in &rig.clips {
                    let mut frame_seq: Vec<usize> = Vec::new();
                    let mut step_hold_ok = true;
                    for track in &clip.tracks {
                        for pair in track.keyframes.windows(2) {
                            let f0 = pair[0].frame_index as usize;
                            let f1 = pair[1].frame_index as usize;
                            if frame_seq.last().copied() != Some(f0) {
                                frame_seq.push(f0);
                            }
                            if f0 != f1
                                && pair[1].easing != EasingKind::StepHold
                                && clip.art_tick_hz == 0
                            {
                                step_hold_ok = false;
                            }
                        }
                    }
                    if !step_hold_ok {
                        issues.push(SpriteQaIssue {
                            code: "NON_STEPHOLD_GHOSTING",
                            severity: "error",
                            frame: None,
                            detail: format!(
                                "clip '{}' changes sprite frame_index without StepHold easing or art_tick_hz",
                                clip.id
                            ),
                        });
                    }
                    let loop_seam_mae = if frame_seq.len() >= 2 {
                        let first = frame_seq[0];
                        let last = *frame_seq.last().unwrap();
                        if first < frames_img.len() && last < frames_img.len() {
                            frame_mae(&frames_img[first], &frames_img[last]).map(round3)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    clips_qa.push(SpriteClipQa {
                        clip_id: clip.id.clone(),
                        frame_count: frame_seq.len(),
                        step_hold_ok,
                        loop_seam_mae,
                    });
                }
            }
        }

        if issues.iter().any(|i| i.severity == "error") {
            any_error = true;
        }

        cards_qa.push(SpriteCardQa {
            card_id: card.id.clone(),
            width: card.width,
            height: card.height,
            frame_count: frames_qa.len(),
            encoding,
            height_min_px,
            height_max_px,
            height_delta_pct,
            max_foot_drift_px,
            max_white_halo_ratio,
            total_unique_colors: all_colors.len(),
            frames: frames_qa,
            clips: clips_qa,
            issues,
        });
    }

    SpriteQaReport {
        bundle_id: bundle.meta.id.clone(),
        passed: !any_error,
        cards: cards_qa,
    }
}

/// Renders a compact annotated filmstrip contact sheet for the first true-color card in `bundle`,
/// overlaid with frame labels, shared median foot baseline (red), median center tick (cyan),
/// and per-frame foot anchor dot (amber) so AI VLMs and humans spot drift/clipping immediately.
pub(crate) fn render_sprite_filmstrip(
    bundle: &VoxletWorldBundle,
    report: &SpriteQaReport,
) -> Option<RgbaImage> {
    let card_qa = report.cards.first()?;
    let card = bundle.cards.iter().find(|c| c.id == card_qa.card_id)?;
    let frames = decode_card_frames(card);
    if frames.is_empty() {
        return None;
    }

    let max_cells = 16usize;
    let indices: Vec<usize> = if frames.len() <= max_cells {
        (0..frames.len()).collect()
    } else {
        (0..max_cells)
            .map(|i| (i * (frames.len() - 1)) / (max_cells - 1))
            .collect()
    };

    let fw = card.width.max(1) as u32;
    let fh = card.height.max(1) as u32;
    let scale = (192 / fh).clamp(1, 4);
    let cell_w = fw * scale + 16;
    let cell_h = fh * scale + 28;
    let cols = indices.len().min(4) as u32;
    let rows = indices.len().div_ceil(cols as usize) as u32;
    let mut sheet = RgbaImage::from_pixel(cols * cell_w, rows * cell_h, Rgba([22, 26, 34, 255]));

    let mut valid_ys: Vec<u32> = card_qa
        .frames
        .iter()
        .filter(|f| f.opaque_pixels > 0)
        .map(|f| f.foot_y)
        .collect();
    valid_ys.sort_unstable();
    let median_foot_y = valid_ys.get(valid_ys.len() / 2).copied().unwrap_or(fh - 1);

    let mut valid_cxs: Vec<f32> = card_qa
        .frames
        .iter()
        .filter(|f| f.opaque_pixels > 0)
        .map(|f| f.foot_cx)
        .collect();
    valid_cxs.sort_by(f32::total_cmp);
    let median_foot_cx = valid_cxs
        .get(valid_cxs.len() / 2)
        .copied()
        .unwrap_or(fw as f32 * 0.5);

    let flagged: HashSet<usize> = card_qa
        .issues
        .iter()
        .filter_map(|iss| iss.frame)
        .collect();

    for (slot, &fi) in indices.iter().enumerate() {
        let col = (slot as u32) % cols;
        let row = (slot as u32) / cols;
        let ox = col * cell_w;
        let oy = row * cell_h;
        let draw_x = ox + 8;
        let draw_y = oy + 20;

        // Subtle checkerboard backdrop inside sprite viewport.
        for sy in 0..(fh * scale) {
            for sx in 0..(fw * scale) {
                let checker = ((sx / 8) + (sy / 8)) % 2 == 0;
                let bg = if checker {
                    Rgba([34, 39, 50, 255])
                } else {
                    Rgba([28, 33, 43, 255])
                };
                sheet.put_pixel(draw_x + sx, draw_y + sy, bg);
            }
        }

        let fr = &frames[fi];
        for y in 0..fh {
            for x in 0..fw {
                let p = *fr.get_pixel(x, y);
                if p[3] < 16 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        sheet.put_pixel(draw_x + x * scale + dx, draw_y + y * scale + dy, p);
                    }
                }
            }
        }

        // Median foot baseline guide (coral-red horizontal line).
        let base_y = (draw_y + median_foot_y * scale + scale.saturating_sub(1))
            .min(oy + cell_h - 2);
        for sx in 0..(fw * scale) {
            sheet.put_pixel(draw_x + sx, base_y, Rgba([244, 92, 92, 255]));
        }

        // Median center tick (cyan) + actual frame foot center dot (amber).
        let med_x = (draw_x + (median_foot_cx * scale as f32).round() as u32)
            .min(draw_x + fw * scale - 1);
        for dy in 0..6u32 {
            let py = base_y.saturating_sub(dy);
            sheet.put_pixel(med_x, py, Rgba([72, 224, 232, 255]));
        }
        if let Some(fqa) = card_qa.frames.get(fi) {
            if fqa.opaque_pixels > 0 {
                let fx = (draw_x + (fqa.foot_cx * scale as f32).round() as u32)
                    .min(draw_x + fw * scale - 1);
                for dy in 0..3u32 {
                    for dx in 0..3u32 {
                        let px = (fx + dx).saturating_sub(1).min(sheet.width() - 1);
                        let py = (base_y + dy).saturating_sub(1).min(sheet.height() - 1);
                        sheet.put_pixel(px, py, Rgba([250, 204, 72, 255]));
                    }
                }
            }
        }

        // Cell border (red if frame triggered QA issue, muted slate otherwise).
        let border = if flagged.contains(&fi) {
            Rgba([244, 88, 88, 255])
        } else {
            Rgba([58, 66, 82, 255])
        };
        for x in ox..(ox + cell_w) {
            sheet.put_pixel(x, oy, border);
            sheet.put_pixel(x, oy + cell_h - 1, border);
        }
        for y in oy..(oy + cell_h) {
            sheet.put_pixel(ox, y, border);
            sheet.put_pixel(ox + cell_w - 1, y, border);
        }

        let label = format!("F{fi:02}");
        draw_compact_label(
            &mut sheet,
            (ox, oy, ox + cell_w, oy + cell_h),
            ox as i32 + 4,
            oy as i32 + 4,
            &label,
            if flagged.contains(&fi) {
                [255, 128, 128]
            } else {
                [220, 232, 248]
            },
        );
    }

    Some(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxlet_format::{
        BoneKeyframe, BoneTrack, BundleMetadata, CardFacing, EnvironmentSpec, LoopMode,
        MaterialPalette, MotionClip3D, RigBoneSpec, RigTemplate,
    };

    fn make_bundle(frames: Vec<RgbaImage>, easing: EasingKind) -> VoxletWorldBundle {
        let (w, h) = frames[0].dimensions();
        let card = PixelCardAsset {
            id: "hero_card".into(),
            width: w as u16,
            height: h as u16,
            pivot_uv: [0.5, 0.0],
            facing: CardFacing::CameraBillboardYaw,
            frames: Vec::new(),
            rgba_frames: frames.into_iter().map(|im| im.into_raw()).collect(),
            card_palette: Vec::new(),
            indexed_delta_frames: Vec::new(),
        };
        let rig = RigTemplate {
            id: "hero_rig".into(),
            walk_reference_speed: 10.0,
            bones: vec![RigBoneSpec {
                id: "sprite_body".into(),
                parent_index: None,
                rest_offset: [0.0, 0.0, 0.0],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0, 1.0, 1.0],
                visual: BoneVisual::PixelCard {
                    card_id: "hero_card".into(),
                    size_voxels: [16.0, 16.0],
                },
            }],
            clips: vec![MotionClip3D {
                id: "idle".into(),
                duration_ms: 400,
                mode: LoopMode::Loop,
                art_tick_hz: 0,
                tracks: vec![BoneTrack {
                    bone_id: "sprite_body".into(),
                    keyframes: vec![
                        BoneKeyframe {
                            t: 0.0,
                            frame_index: 0,
                            easing,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 0.5,
                            frame_index: 1,
                            easing,
                            ..BoneKeyframe::default()
                        },
                        BoneKeyframe {
                            t: 1.0,
                            frame_index: 0,
                            easing,
                            ..BoneKeyframe::default()
                        },
                    ],
                }],
            }],
            sockets: Vec::new(),
        };
        VoxletWorldBundle {
            meta: BundleMetadata {
                id: "sprite-qa-test".into(),
                title: "Sprite QA Test".into(),
                author: "test".into(),
                description: String::new(),
            },
            palette: MaterialPalette::default(),
            environment: EnvironmentSpec::default(),
            chunks: vec![],
            bricks: vec![],
            cards: vec![card],
            placed_cards: vec![],
            rigs: vec![rig],
            surfels: vec![],
            surfel_bindings: vec![],
            splines: vec![],
            actors: vec![],
            director_cues: vec![],
            camera_presets: vec![],
            scroll_tour: vec![],
        }
    }

    #[test]
    fn clean_stephold_sprite_passes_qa_and_renders_filmstrip() {
        let mut f0 = RgbaImage::from_pixel(24, 24, Rgba([0, 0, 0, 0]));
        let mut f1 = RgbaImage::from_pixel(24, 24, Rgba([0, 0, 0, 0]));
        for y in 4..20 {
            for x in 6..18 {
                f0.put_pixel(x, y, Rgba([60, 120, 150, 255]));
                f1.put_pixel(x, y, Rgba([60, 125, 155, 255]));
            }
        }
        let bundle = make_bundle(vec![f0, f1], EasingKind::StepHold);
        let report = evaluate_sprite_qa(&bundle);
        assert!(report.passed);
        assert_eq!(report.cards.len(), 1);
        assert!(report.cards[0].issues.is_empty());
        assert!(report.cards[0].clips[0].step_hold_ok);
        let strip = render_sprite_filmstrip(&bundle, &report).expect("filmstrip rendered");
        assert!(strip.width() > 48 && strip.height() > 48);
    }

    #[test]
    fn sprite_qa_detects_clipping_scale_jump_and_non_stephold_ghosting() {
        let mut f0 = RgbaImage::from_pixel(24, 24, Rgba([0, 0, 0, 0]));
        for y in 8..22 {
            for x in 6..18 {
                f0.put_pixel(x, y, Rgba([80, 90, 100, 255]));
            }
        }
        // Frame 1 touches top/left borders and jumps height from 14px -> 22px (+57%).
        let mut f1 = RgbaImage::from_pixel(24, 24, Rgba([0, 0, 0, 0]));
        for y in 0..22 {
            for x in 0..16 {
                f1.put_pixel(x, y, Rgba([80, 90, 100, 255]));
            }
        }
        let bundle = make_bundle(vec![f0, f1], EasingKind::Linear);
        let report = evaluate_sprite_qa(&bundle);
        assert!(!report.passed, "non-StepHold ghosting should fail QA gate");
        let codes: Vec<&str> = report.cards[0].issues.iter().map(|i| i.code).collect();
        assert!(codes.contains(&"FRAME_CLIPPED"), "codes={codes:?}");
        assert!(codes.contains(&"SCALE_JUMP"), "codes={codes:?}");
        assert!(codes.contains(&"NON_STEPHOLD_GHOSTING"), "codes={codes:?}");
    }
}
