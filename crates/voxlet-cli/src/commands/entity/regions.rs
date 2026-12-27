//! Optional numbered overlay for the same region runs consumed by confirmation.
//! A side-by-side view keeps the original colors available for visual reasoning.
use super::review::save;
use crate::commands::render_qa::draw_compact_label;
use image::{Rgba, RgbaImage};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};
use voxlet_compiler::{
    media::storage,
    pipelines::sprite::regions::{plan::PlanOptions, Analysis, Options},
};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Scan {
    Regions {
        #[serde(default)]
        options: Options,
        map: Option<Map>,
    },
    SpritePlan {
        #[serde(default)]
        options: PlanOptions,
    },
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Map {
    frame: usize,
    ids: BTreeSet<u32>,
}

pub(super) fn inspect(path: &Path, request: Value) -> Result<Value, String> {
    let scan: Scan = serde_json::from_value(request).map_err(|e| e.to_string())?;
    let (w, h) = image::image_dimensions(path).map_err(|e| e.to_string())?;
    let load = || storage::load_rgba8(path).map_err(|e| e.to_string());
    let (options, map) = match scan {
        Scan::SpritePlan { options } => {
            options.dimensions([w, h])?;
            return Ok(json!(options.analyze(&load()?)?));
        }
        Scan::Regions { options, map } => (options, map),
    };
    options.dimensions([w, h])?;
    let image = load()?;
    let analysis = options.analyze(&image)?;
    let mut result = json!(analysis);
    if let Some(map) = map {
        let (preview, unlabeled) = map.draw(&image, &analysis)?;
        let root = path.parent().unwrap_or(Path::new("."));
        let name = format!("regions-{}-{}", analysis.source_id, map.frame);
        result["image"] = json!(save(
            root,
            &name,
            preview.width(),
            preview.height(),
            preview.as_raw(),
            None,
        )?);
        result["unlabeled"] = json!(unlabeled);
    }
    Ok(result)
}

impl Map {
    fn draw(&self, sheet: &RgbaImage, report: &Analysis) -> Result<(RgbaImage, Vec<u32>), String> {
        let frame = report.frames.get(self.frame).ok_or("unknown map frame")?;
        if self
            .ids
            .iter()
            .any(|&id| id == 0 || id as usize > frame.regions.len())
        {
            return Err("unknown map region".into());
        }
        let [w, h] = report.canvas.map(u32::from);
        let cols = u32::from(report.grid[0]);
        let ox = self.frame as u32 % cols * w;
        let oy = self.frame as u32 / cols * h;
        let scale = (720 / w.max(h)).clamp(1, 48);
        let (pw, ph) = (w * scale, h * scale);
        if pw > 2048 || ph > 4096 {
            return Err("region preview exceeds 4096 pixels".into());
        }
        let mut out = RgbaImage::from_fn(pw * 2, ph, |x, y| {
            let c = if (x / 12 + y / 12) % 2 == 0 { 34 } else { 42 };
            let p = sheet.get_pixel(ox + (x % pw) / scale, oy + y / scale);
            let mut dst = [0, 0, 0, 255];
            for i in 0..3 {
                let a = u32::from(p[3]);
                let v = (u32::from(p[i]) * a + c * (255 - a) + 127) / 255;
                dst[i] = if x < pw { v as u8 } else { (v / 3) as u8 };
            }
            Rgba(dst)
        });
        let mut labels = Vec::new();
        for region in &frame.regions {
            if !self.ids.is_empty() && !self.ids.contains(&region.id) {
                continue;
            }
            let hash = region.id.wrapping_mul(0x9e3779b9).to_le_bytes();
            let color = Rgba([100 + hash[0] / 2, 100 + hash[1] / 2, 100 + hash[2] / 2, 255]);
            let [left, top, width, height] = region.bounds.map(u32::from);
            let (cx, cy) = (2 * left + width, 2 * top + height);
            let mut closest = u32::MAX;
            let mut anchor = (0, 0);
            for &[row, start, end] in &region.runs {
                let y = u32::from(row);
                for x in u32::from(start)..u32::from(end) {
                    let d = (2 * x + 1).abs_diff(cx) + (2 * y + 1).abs_diff(cy);
                    if d < closest {
                        closest = d;
                        anchor = (x * scale + scale / 2, y * scale + scale / 2);
                    }
                    for v in y * scale..(y + 1) * scale {
                        for u in x * scale..(x + 1) * scale {
                            out.put_pixel(pw + u, v, color);
                        }
                    }
                }
            }
            labels.push((region.id, anchor));
        }
        let mut occupied = vec![false; (pw * ph) as usize];
        let mut unlabeled = Vec::new();
        for (id, (x, y)) in labels {
            let label = id.to_string();
            let width = 6 * label.len() as u32 + 5;
            if pw < width + 4 || ph < 15 {
                unlabeled.push(id);
                continue;
            }
            let x = x.saturating_sub(width / 2).clamp(2, pw - width - 2);
            let y = y.saturating_sub(5).clamp(2, ph - 13);
            let footprint = || {
                (y - 1..y + 12)
                    .flat_map(|v| (x - 1..x + width + 1).map(move |u| (v * pw + u) as usize))
            };
            if footprint().any(|i| occupied[i]) {
                unlabeled.push(id);
                continue;
            }
            for i in footprint() {
                occupied[i] = true;
            }
            draw_compact_label(
                &mut out,
                (pw, 0, 2 * pw, ph),
                (pw + x) as i32,
                y as i32,
                &label,
                [255, 255, 255],
            );
        }
        Ok((out, unlabeled))
    }
}

/// A diagnostic crop, kept separate from rendered evidence. No unselected
/// pixels or GPU colors are used to infer membership.
pub(super) fn particle_map(root: &Path, mut result: Value) -> Result<Value, String> {
    let revision = result["revision"]
        .as_str()
        .ok_or("missing selection revision")?
        .to_owned();
    let evidence = &mut result["evidence"];
    let [x, y, width, height]: [u32; 4] =
        serde_json::from_value(evidence["rect"].clone()).map_err(|e| e.to_string())?;
    // The region raster has already bounded the allocation and viewport.
    let mut image = RgbaImage::new(width, height);
    let mut paint = |runs: &Value, rgb: [u8; 3]| -> Result<(), String> {
        for row in runs.as_array().ok_or("missing coverage runs")? {
            let [py, start, end]: [u32; 3] =
                serde_json::from_value(row.clone()).map_err(|e| e.to_string())?;
            if py < y || py >= y + height || start < x || end > x + width || start >= end {
                return Err("invalid region preview bounds".into());
            }
            for px in start..end {
                image.put_pixel(px - x, py - y, Rgba([rgb[0], rgb[1], rgb[2], 255]));
            }
        }
        Ok(())
    };
    let missed = [33, 38, 48];
    let ambiguous = [255, 185, 36];
    paint(&evidence["missed_runs"], missed)?;
    paint(&evidence["ambiguous_runs"], ambiguous)?;
    for (i, group) in evidence["groups"]
        .as_array_mut()
        .ok_or("missing groups")?
        .iter_mut()
        .enumerate()
    {
        // Distinct, stable colors in draw order. The legend lives with each group.
        let [r, g, b, _] = (i as u32 + 1).wrapping_mul(0x9e3779).to_le_bytes();
        let rgb = [r, g, b];
        paint(&group["runs"], rgb)?;
        group["map_rgb"] = json!(rgb);
    }
    evidence["map"] = json!({"missed_rgb":missed, "ambiguous_rgb":ambiguous, "origin":[x,y]});
    result["image"] = json!(save(
        root,
        &format!("region-{revision}"),
        width,
        height,
        image.as_raw(),
        None
    )?);
    Ok(result)
}
