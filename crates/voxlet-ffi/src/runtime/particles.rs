use std::collections::HashMap;

use serde_json::{json, Value};
use voxlet_format::SurfelAsset;

pub(super) const MAX_SURFACE_SAMPLES: usize = 120;

pub(crate) fn compute_surfel_particles(asset: &SurfelAsset) -> Value {
    let active_count = asset.point_count();
    if active_count == 0 {
        return json!({
            "kind": "surfel",
            "width": 0,
            "height": 0,
            "totalCells": 0,
            "activeCount": 0,
            "coveragePct": 0.0,
            "bbox": [0, 0, 0, 0],
            "centroid": [0.0, 0.0],
            "deltaFromPrev": 0,
            "dominantColors": [],
            "sampleParticles": [],
            "vramBytes": 0,
            "skinned": false,
            "lodTiers": asset.lod_levels.len(),
            "outlineEnabled": asset.outline_enabled,
        });
    }

    let mut buckets: HashMap<u16, (u32, u64, u64, u64)> = HashMap::new();
    let mut sum_x = 0.0f64;
    let mut sum_z = 0.0f64;
    let span_x = (asset.bounds_max[0] - asset.bounds_min[0]).max(1e-4);
    let span_z = (asset.bounds_max[2] - asset.bounds_min[2]).max(1e-4);
    let width = span_x.ceil().max(1.0) as usize;
    let height = span_z.ceil().max(1.0) as usize;

    let max_samples = MAX_SURFACE_SAMPLES;
    let sample_n = active_count.min(max_samples);
    let stride = if active_count > max_samples {
        active_count as f64 / max_samples as f64
    } else {
        1.0
    };
    let mut sample_particles = Vec::with_capacity(sample_n);
    let mut next_sample = 0usize;
    let mut next_sample_idx = 0usize;

    for (idx, &word) in asset.points.iter().enumerate() {
        let pt = asset.unpack_point(word);
        let [r, g, b] = pt.rgb;
        let lx = (pt.pos[0] - asset.bounds_min[0]).max(0.0);
        let lz = (pt.pos[2] - asset.bounds_min[2]).max(0.0);
        sum_x += lx as f64;
        sum_z += lz as f64;

        let key = (((r >> 4) as u16) << 8) | (((g >> 4) as u16) << 4) | ((b >> 4) as u16);
        let entry = buckets.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        entry.1 += r as u64;
        entry.2 += g as u64;
        entry.3 += b as u64;

        if next_sample < sample_n && idx == next_sample_idx {
            sample_particles.push(json!({
                "idx": idx,
                "x": lx.round() as usize,
                "y": lz.round() as usize,
                "r": r,
                "g": g,
                "b": b,
                "a": 255u8,
                "hex": format!("#{r:02x}{g:02x}{b:02x}"),
            }));
            next_sample += 1;
            next_sample_idx = (((next_sample as f64) * stride).floor() as usize)
                .min(active_count.saturating_sub(1));
        }
    }

    let mut color_list: Vec<(u32, u8, u8, u8)> = buckets
        .into_values()
        .map(|(cnt, sr, sg, sb)| {
            let c = cnt.max(1) as u64;
            (cnt, (sr / c) as u8, (sg / c) as u8, (sb / c) as u8)
        })
        .collect();
    color_list.sort_by_key(|a| std::cmp::Reverse(a.0));
    let dominant_colors: Vec<Value> = color_list
        .into_iter()
        .take(6)
        .map(|(cnt, r, g, b)| {
            let pct = ((cnt as f64 / active_count as f64) * 1000.0).round() / 10.0;
            json!({
                "hex": format!("#{r:02x}{g:02x}{b:02x}"),
                "r": r,
                "g": g,
                "b": b,
                "count": cnt,
                "pct": pct,
            })
        })
        .collect();

    let centroid = [
        ((sum_x / active_count as f64) * 10.0).round() / 10.0,
        ((sum_z / active_count as f64) * 10.0).round() / 10.0,
    ];

    json!({
        "kind": "surfel",
        "width": width,
        "height": height,
        "totalCells": active_count,
        "activeCount": active_count,
        "coveragePct": 100.0,
        "bbox": [0, 0, width, height],
        "centroid": centroid,
        "deltaFromPrev": 0,
        "dominantColors": dominant_colors,
        "sampleParticles": sample_particles,
        "vramBytes": asset.estimated_vram_bytes(),
        "skinned": asset.is_skinned(),
        "lodTiers": asset.lod_levels.len(),
        "outlineEnabled": asset.outline_enabled,
        "bounds3d": [asset.bounds_min, asset.bounds_max],
    })
}

pub(crate) fn count_frame_pixel_delta(a: &[u8], b: &[u8]) -> u32 {
    let n = a.len().min(b.len()) / 4;
    let mut diff = 0u32;
    for i in 0..n {
        let o = i * 4;
        let aa = a[o + 3] >= 128;
        let ba = b[o + 3] >= 128;
        let rgb_diff = (a[o] as i32 - b[o] as i32).abs()
            + (a[o + 1] as i32 - b[o + 1] as i32).abs()
            + (a[o + 2] as i32 - b[o + 2] as i32).abs();
        if aa != ba || (aa && rgb_diff > 36) {
            diff += 1;
        }
    }
    diff
}

pub(crate) fn compute_frame_particles(
    width: usize,
    height: usize,
    frame: &[u8],
    delta_from_prev: u32,
) -> Value {
    let total_cells = width.saturating_mul(height);
    if total_cells == 0 || frame.len() < total_cells * 4 {
        return json!({
            "width": width,
            "height": height,
            "totalCells": total_cells,
            "activeCount": 0,
            "coveragePct": 0.0,
            "bbox": [0, 0, 0, 0],
            "centroid": [0.0, 0.0],
            "deltaFromPrev": delta_from_prev,
            "dominantColors": [],
            "sampleParticles": [],
        });
    }

    let mut active_count = 0u32;
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut buckets: HashMap<u16, (u32, u64, u64, u64)> = HashMap::new();
    let mut active_coords: Vec<(usize, usize, [u8; 4])> = Vec::with_capacity(total_cells / 2);

    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let o = (row + x) * 4;
            let a = frame[o + 3];
            if a < 128 {
                continue;
            }
            let r = frame[o];
            let g = frame[o + 1];
            let b = frame[o + 2];
            active_count += 1;
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if x > max_x {
                max_x = x;
            }
            if y > max_y {
                max_y = y;
            }
            sum_x += x as f64;
            sum_y += y as f64;
            let key = (((r >> 4) as u16) << 8) | (((g >> 4) as u16) << 4) | ((b >> 4) as u16);
            let entry = buckets.entry(key).or_insert((0, 0, 0, 0));
            entry.0 += 1;
            entry.1 += r as u64;
            entry.2 += g as u64;
            entry.3 += b as u64;
            active_coords.push((x, y, [r, g, b, a]));
        }
    }

    let (bbox, centroid, coverage_pct) = if active_count == 0 {
        ([0usize, 0, 0, 0], [0.0f64, 0.0], 0.0f64)
    } else {
        (
            [min_x, min_y, max_x, max_y],
            [
                ((sum_x / active_count as f64) * 10.0).round() / 10.0,
                ((sum_y / active_count as f64) * 10.0).round() / 10.0,
            ],
            ((active_count as f64 / total_cells as f64) * 1000.0).round() / 10.0,
        )
    };

    let mut color_list: Vec<(u32, u8, u8, u8)> = buckets
        .into_values()
        .map(|(cnt, sr, sg, sb)| {
            let c = cnt.max(1) as u64;
            (cnt, (sr / c) as u8, (sg / c) as u8, (sb / c) as u8)
        })
        .collect();
    color_list.sort_by_key(|a| std::cmp::Reverse(a.0));
    let dominant_colors: Vec<Value> = color_list
        .into_iter()
        .take(6)
        .map(|(cnt, r, g, b)| {
            let pct = if active_count > 0 {
                ((cnt as f64 / active_count as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            json!({
                "hex": format!("#{r:02x}{g:02x}{b:02x}"),
                "r": r,
                "g": g,
                "b": b,
                "count": cnt,
                "pct": pct,
            })
        })
        .collect();

    let max_samples = 120usize;
    let stride = if active_coords.len() > max_samples {
        active_coords.len() as f64 / max_samples as f64
    } else {
        1.0
    };
    let mut sample_particles = Vec::with_capacity(active_coords.len().min(max_samples));
    let sample_n = active_coords.len().min(max_samples);
    for s in 0..sample_n {
        let idx = ((s as f64) * stride).floor() as usize;
        let idx = idx.min(active_coords.len() - 1);
        let (x, y, [r, g, b, a]) = active_coords[idx];
        sample_particles.push(json!({
            "idx": idx,
            "x": x,
            "y": y,
            "r": r,
            "g": g,
            "b": b,
            "a": a,
            "hex": format!("#{r:02x}{g:02x}{b:02x}"),
        }));
    }

    json!({
        "width": width,
        "height": height,
        "totalCells": total_cells,
        "activeCount": active_count,
        "coveragePct": coverage_pct,
        "bbox": bbox,
        "centroid": centroid,
        "deltaFromPrev": delta_from_prev,
        "dominantColors": dominant_colors,
        "sampleParticles": sample_particles,
    })
}
