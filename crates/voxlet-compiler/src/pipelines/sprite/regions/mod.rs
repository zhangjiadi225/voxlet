//! Recover visible regions from an unlabelled sheet. Region numbers belong
//! to one decoded image, grouping mode and grid. Meaning requires confirmation.
mod bind;
mod scan;

pub use bind::{Assignment, Clip, Confirmation};
pub use scan::{Candidate, Frame, Match};

use crate::entity::Document;
use crate::media::storage::content_hash;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use voxlet_format::VoxletLimits;

#[derive(Debug, Default, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// Any four-connected non-transparent pixels.
    #[default]
    Alpha,
    /// Split adjacent regions when their exact RGBA values differ.
    Rgba,
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub grid: [u16; 2],
    pub group: Group,
    pub confirm: Option<Confirmation>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            grid: [1, 1],
            group: Group::Alpha,
            confirm: None,
        }
    }
}

/// Historical attribution for an imported drawing. An absent region provides
/// no evidence of the colors or geometry behind an occluder.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    pub source_id: String,
    pub grid: [u16; 2],
    pub group: Group,
    pub regions: std::collections::BTreeMap<String, Vec<Vec<u32>>>,
}

#[derive(Debug, Serialize)]
pub struct Analysis {
    pub source_id: String,
    pub grid: [u16; 2],
    pub group: Group,
    pub canvas: [u16; 2],
    pub frames: Vec<Frame>,
    /// Absent until the caller supplies explicit assignments for this source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate: Option<Document>,
}

impl Options {
    /// Also called by file importers before they allocate a decoded image.
    pub fn dimensions(&self, [w, h]: [u32; 2]) -> Result<[u16; 2], String> {
        let [cols, rows] = self.grid.map(u32::from);
        if w == 0
            || h == 0
            || cols == 0
            || rows == 0
            || !w.is_multiple_of(cols)
            || !h.is_multiple_of(rows)
        {
            return Err("the grid must exactly divide a nonempty sheet".into());
        }
        let (width, height) = (u16::try_from(w / cols), u16::try_from(h / rows));
        if u64::from(w) * u64::from(h)
            > (VoxletLimits::default().max_uncompressed_bytes / 32) as u64
            || cols * rows >= u16::MAX as u32 - 1
        {
            return Err("sheet exceeds the pixel or frame budget".into());
        }
        Ok([
            width.map_err(|_| "frame too wide")?,
            height.map_err(|_| "frame too tall")?,
        ])
    }

    /// In-memory apps supply row-major RRGGBBAA without a path or image decoder.
    pub fn from_hex(&self, size: [u32; 2], rgba: &str) -> Result<Analysis, String> {
        self.dimensions(size)?;
        let [w, h] = size;
        if rgba.len() != w as usize * h as usize * 8 || !rgba.bytes().all(|v| v.is_ascii_hexdigit())
        {
            return Err("expected eight hexadecimal RGBA digits per pixel".into());
        }
        let mut image = RgbaImage::new(w, h);
        for (i, px) in image.pixels_mut().enumerate() {
            px.0 = super::parse_hex_rgba(&rgba[8 * i..8 * i + 8])?;
        }
        self.analyze(&image)
    }

    pub fn analyze(&self, sheet: &RgbaImage) -> Result<Analysis, String> {
        let [w, h] = self.dimensions([sheet.width(), sheet.height()])?;
        let [cols, rows] = self.grid;
        let source_id = format!(
            "{:016x}",
            content_hash(
                &serde_json::to_vec(&(self.grid, self.group, w, h, content_hash(sheet.as_raw())))
                    .map_err(|e| e.to_string())?
            )
        );
        if self
            .confirm
            .as_ref()
            .is_some_and(|c| c.source_id != source_id)
        {
            return Err("stale region assignments: sheet, grid or grouping changed".into());
        }
        let images = crate::slice_rgba_spritesheet(sheet, cols.into(), rows.into());
        let frames = scan::analyze(&images, self.group)?;
        let mut result = Analysis {
            source_id,
            grid: self.grid,
            group: self.group,
            canvas: [w, h],
            frames,
            candidate: None,
        };
        if let Some(confirmation) = &self.confirm {
            result.candidate = Some(confirmation.bind(&result, &images)?);
        }
        Ok(result)
    }
}
