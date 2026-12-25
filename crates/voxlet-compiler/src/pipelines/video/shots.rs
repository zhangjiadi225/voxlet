use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io;
use std::ops::Range;
use std::path::Path;
use voxlet_format::media::{PixelRect, ShotSpec, VideoProject};

use crate::media::storage::*;
use crate::media::validate::check_project;

/// Total variation distance of consecutive luma histograms, in [0, 1].
pub fn detect_shots_from_frames(
    frames_dir: &Path,
    frame_count: u32,
    threshold: f32,
) -> io::Result<Vec<ShotSpec>> {
    if frame_count == 0 || !(0.0..=1.0).contains(&threshold) {
        return Err(invalid("invalid frame count or shot threshold"));
    }
    let mut cuts = vec![0];
    let mut previous = [0u64; 64];
    let mut size = None;
    for i in 0..frame_count {
        let image = load_rgba8(&frames_dir.join(format!("f_{i:05}.png")))?;
        if size
            .replace(image.dimensions())
            .is_some_and(|dims| dims != image.dimensions())
        {
            return Err(invalid("source frame dimensions changed"));
        }
        let mut hist = [0u64; 64];
        // Bound histogram work for HD sources without resampling the stored frames.
        let step = (image.width().min(image.height()) / 256).max(1) as usize;
        for y in (0..image.height()).step_by(step) {
            for x in (0..image.width()).step_by(step) {
                let p = image.get_pixel(x, y);
                let luma = (54 * p[0] as usize + 183 * p[1] as usize + 19 * p[2] as usize) >> 10;
                hist[luma] += 1;
            }
        }
        let diff: u64 = hist.iter().zip(previous).map(|(a, b)| a.abs_diff(b)).sum();
        if i > 0
            && diff > 0
            && diff as f64 >= threshold as f64 * 2.0 * hist.iter().sum::<u64>() as f64
        {
            cuts.push(i);
        }
        previous = hist;
    }
    cuts.push(frame_count);
    Ok(cuts
        .windows(2)
        .enumerate()
        .map(|(i, w)| ShotSpec {
            id: format!("shot_{i:04}"),
            start_frame: w[0],
            end_frame: w[1],
            keyframe_id: w[0] + (w[1] - w[0]) / 2,
        })
        .collect())
}

pub enum ShotOrRange<'a> {
    Shot(&'a str),
    Range(Range<u32>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewCell {
    pub cell: u32,
    pub frame_id: u32,
    /// The actual thumbnail in sheet pixels, excluding the label and gutters.
    pub sheet_rect: PixelRect,
    pub canvas_rect: PixelRect,
}

impl ReviewCell {
    pub fn canvas_point(&self, [x, y]: [u32; 2]) -> Option<[u32; 2]> {
        let r = self.sheet_rect;
        let c = self.canvas_rect;
        let dx = x.checked_sub(r.x as u32)?;
        let dy = y.checked_sub(r.y as u32)?;
        if dx >= r.width || dy >= r.height {
            return None;
        }
        Some([
            c.x as u32 + (dx as u64 * c.width as u64 / r.width as u64) as u32,
            c.y as u32 + (dy as u64 * c.height as u64 / r.height as u64) as u32,
        ])
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewSheet {
    pub columns: u32,
    pub rows: u32,
    pub cells: Vec<ReviewCell>,
}

fn label(out: &mut RgbaImage, x: u32, y: u32, id: u32) {
    // Five rows of three bits per digit, drawn at 2x without a font dependency.
    const DIGITS: [[u8; 5]; 10] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 2, 2, 2],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
    ];
    for (n, d) in format!("{id:05}").bytes().enumerate() {
        for (row, bits) in DIGITS[(d - b'0') as usize].iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    for sy in 0..2 {
                        for sx in 0..2 {
                            out.put_pixel(
                                x + 8 * n as u32 + 2 * col + sx,
                                y + 2 * row as u32 + sy,
                                Rgba([255; 4]),
                            );
                        }
                    }
                }
            }
        }
    }
}

/// One labeled cell per frame. The adjacent .json maps sheet pixel edges to canvas edges.
pub fn render_review_contact_sheet(
    project_dir: &Path,
    shot_or_range: ShotOrRange<'_>,
    out_png: &Path,
) -> io::Result<ReviewSheet> {
    let project: VideoProject = read_json(&project_dir.join("project.json"))?;
    check_project(&project)?;
    let range = match shot_or_range {
        ShotOrRange::Shot(id) => {
            let shot = project
                .shots
                .iter()
                .find(|s| s.id == id)
                .ok_or_else(|| invalid("unknown shot"))?;
            shot.start_frame..shot.end_frame
        }
        ShotOrRange::Range(range) => range,
    };
    if range.is_empty() || range.end > project.source.frame_count {
        return Err(invalid("invalid review range"));
    }
    let count = range.end - range.start;
    let columns = (count as f64).sqrt().ceil() as u32;
    let rows = count.div_ceil(columns);
    let [w, h] = project.canvas;
    let scale = 240.0 / w.max(h) as f64;
    let tw = ((w as f64 * scale).round() as u32).max(1);
    let th = ((h as f64 * scale).round() as u32).max(1);
    let (cw, ch) = (tw.max(80) + 8, th + 24);
    let (sw, sh) = (columns * cw, rows * ch);
    let mut bytes = Vec::new();
    let len = usize::try_from(u64::from(sw) * u64::from(sh) * 4)
        .map_err(|_| invalid("sheet too large"))?;
    bytes.try_reserve_exact(len).map_err(io::Error::other)?;
    bytes.resize(len, 0);
    let mut out = RgbaImage::from_raw(sw, sh, bytes).unwrap();
    let mut cells = Vec::new();
    for (index, frame_id) in range.enumerate() {
        let cell = index as u32;
        let x = (cell % columns) * cw;
        let y = (cell / columns) * ch;
        let image = load_rgba8(&local_path(
            project_dir,
            &format!("source/frames/f_{frame_id:05}.png"),
        )?)?;
        if image.dimensions() != (w, h) {
            return Err(invalid("source size mismatch"));
        }
        let thumb = imageops::resize(&image, tw, th, imageops::FilterType::Triangle);
        let left = x + (cw - tw) / 2;
        imageops::replace(&mut out, &thumb, left.into(), (y + 4).into());
        for j in y + th + 4..y + ch {
            for i in x..x + cw {
                out.put_pixel(i, j, Rgba([24, 25, 28, 255]));
            }
        }
        label(&mut out, x + 4, y + th + 9, frame_id);
        cells.push(ReviewCell {
            cell,
            frame_id,
            sheet_rect: PixelRect {
                x: left as i32,
                y: (y + 4) as i32,
                width: tw,
                height: th,
            },
            canvas_rect: PixelRect {
                x: 0,
                y: 0,
                width: w,
                height: h,
            },
        });
    }
    let sheet = ReviewSheet {
        columns,
        rows,
        cells,
    };
    save_rgba8(out_png, &out)?;
    write_json(&out_png.with_extension("json"), &sheet)?;
    Ok(sheet)
}
