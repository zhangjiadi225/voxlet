//! Read-only proposals for an unlabelled RGBA sheet. A proposed cell can be
//! a disconnected part of a larger drawing. Only the caller can confirm that.
mod handoff;
mod mask;

use super::{Group, Options};
use crate::pipelines::sprite::parts::Budget;
use image::RgbaImage;
pub use mask::Silhouette;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlanOptions {
    /// Override the transparent-gutter heuristic, including [1, 1] for a still.
    pub grid: Option<[u16; 2]>,
    pub group: Group,
    /// Track a visible pixel in the first cell over unique translations.
    pub seed: Option<[u16; 2]>,
    /// A sheet contains no clock. Only propose timed editable keys on request.
    pub frame_ms: Option<u32>,
    pub include_runs: bool,
}

#[derive(Debug, Serialize)]
pub struct SpritePlan {
    pub source_id: String,
    pub grid: [u16; 2],
    pub group: Group,
    pub canvas: [u16; 2],
    /// Supported column counts, then row counts. Omitted on an explicit grid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid_candidates: Option<[Vec<u16>; 2]>,
    pub cells: Vec<Cell>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<Track>,
    /// Editable --clips value for dissect-sprite with this explicit grid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clips: Option<String>,
    /// Send as the options of a regions request only after inspecting it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region_options: Option<Options>,
}

#[derive(Debug, Serialize)]
pub struct Cell {
    /// Sheet coordinates. All silhouette and track data is local to this cell.
    pub rect: [u32; 4],
    pub silhouette: Option<Silhouette>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub starts_clip: Option<Boundary>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Boundary {
    First,
    Row,
    AfterBlank,
}

#[derive(Debug, Serialize)]
pub struct Track {
    /// First cell is seeded, subsequent positions require an exact match.
    pub points: Vec<[u16; 2]>,
    pub regions: Vec<u32>,
    /// First cell without an unambiguous translation. No extrapolated points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lost_at: Option<usize>,
}

impl PlanOptions {
    /// File importers call this before decoding. Also bound the two axis masks
    /// when no grid has been specified.
    pub fn dimensions(&self, size: [u32; 2]) -> Result<(), String> {
        if self.frame_ms == Some(0) {
            return Err("frame_ms must be positive".into());
        }
        Options {
            grid: self.grid.unwrap_or([1, 1]),
            ..Default::default()
        }
        .dimensions(size)?;
        Ok(())
    }

    pub fn from_hex(&self, size: [u32; 2], rgba: &str) -> Result<SpritePlan, String> {
        self.dimensions(size)?;
        self.analyze(&crate::pipelines::image::decode_hex(size, rgba)?)
    }

    pub fn analyze(&self, sheet: &RgbaImage) -> Result<SpritePlan, String> {
        self.dimensions([sheet.width(), sheet.height()])?;
        let (grid, grid_candidates) = match self.grid {
            Some(grid) => (grid, None),
            None => {
                let mut x = vec![false; sheet.width() as usize];
                let mut y = vec![false; sheet.height() as usize];
                for (u, v, pixel) in sheet.enumerate_pixels() {
                    if pixel[3] != 0 {
                        x[u as usize] = true;
                        y[v as usize] = true;
                    }
                }
                let candidates = [counts(&x), counts(&y)];
                let grid = candidates.each_ref().map(|axis| *axis.last().unwrap());
                (grid, Some(candidates))
            }
        };
        let scan = Options {
            grid,
            group: self.group,
            confirm: None,
        }
        .analyze(sheet)?;

        // The caller can serialize this as a JSON tree. Charge cell metadata,
        // proposed assignments and optional contours before retaining them.
        let mut budget = Budget::new(scan.canvas, scan.frames.len(), 0)?;
        for frame in &scan.frames {
            budget.charge(2048 + 64 * frame.regions.len())?;
        }
        let track = self.seed.map(|p| handoff::track(&scan, p)).transpose()?;
        let region_options = handoff::draft(&scan, track.as_ref(), self.frame_ms)?;
        let [w, h] = scan.canvas.map(u32::from);
        let cols = u32::from(grid[0]);
        let mut cells = Vec::with_capacity(scan.frames.len());
        let mut clips = Vec::new();
        let mut start = 0;
        for (i, frame) in scan.frames.iter().enumerate() {
            let index = i as u32;
            let x = index % cols;
            let y = index / cols;
            let mut starts_clip = None;
            let silhouette = if frame.regions.is_empty() {
                None
            } else {
                // A single column is a vertical strip. Splitting every row
                // there would turn an animation into a set of stills.
                let row_start = cols > 1 && x == 0;
                let row_end = cols > 1 && x + 1 == cols;
                if i == 0 || row_start || scan.frames[i - 1].regions.is_empty() {
                    start = i;
                    starts_clip = Some(if i == 0 {
                        Boundary::First
                    } else if row_start {
                        Boundary::Row
                    } else {
                        Boundary::AfterBlank
                    });
                }
                if i + 1 == scan.frames.len() || row_end || scan.frames[i + 1].regions.is_empty() {
                    clips.push(format!("clip_{}:{start}-{i}", clips.len()));
                }
                Some(mask::extract(
                    frame,
                    scan.canvas,
                    self.include_runs,
                    &mut budget,
                )?)
            };
            cells.push(Cell {
                rect: [x * w, y * h, w, h],
                silhouette,
                starts_clip,
            });
        }
        Ok(SpritePlan {
            source_id: scan.source_id,
            grid,
            group: self.group,
            canvas: scan.canvas,
            grid_candidates,
            cells,
            track,
            clips: (!clips.is_empty()).then(|| clips.join(",")),
            region_options,
        })
    }
}

// A regular split needs visible ink in every strip, and at least one clear
// scanline at each internal cut. No arbitrary minimum ink size or loss of dots.
fn counts(used: &[bool]) -> Vec<u16> {
    let mut result = vec![1];
    for count in 2..=used.len() {
        if !used.len().is_multiple_of(count) {
            continue;
        }
        let pitch = used.len() / count;
        if (1..count).all(|i| !used[i * pitch - 1] || !used[i * pitch])
            && used.chunks(pitch).all(|band| band.contains(&true))
        {
            result.push(count as u16);
        }
    }
    result
}
