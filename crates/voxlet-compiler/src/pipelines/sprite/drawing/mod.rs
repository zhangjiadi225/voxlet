//! Work on a reviewed sheet without rendering, resampling or modifying the source.
mod share;
#[cfg(test)]
mod tests;

use super::{
    hand_drawn::read_png,
    regions::{Group, Options},
};
use crate::media::storage::{self, ScratchDir};
use image::{GenericImageView, RgbaImage};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs::File, io, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    sheet: String,
    grid: [u16; 2],
    #[serde(default)]
    group: Group,
    source_id: String,
    output: String,
    task: Task,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Task {
    Guide {
        cells: Vec<Option<u16>>,
        #[serde(default)]
        marks: Vec<Mark>,
    },
    Repair {
        cell: u16,
        patch: String,
        mask: String,
    },
    Share {
        clips: Vec<share::Clip>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mark {
    slot: u16,
    mask: String,
    rgb: [u8; 3],
}

impl Drawing {
    pub fn run(self, root: &Path) -> Result<Value, String> {
        let local = |rel| storage::local_path(root, rel).map_err(|e| e.to_string());
        let input = local(&self.sheet)?;
        let dest = local(&self.output)?;
        let options = Options {
            grid: self.grid,
            group: self.group,
            confirm: None,
        };
        let size = image::image_dimensions(&input).map_err(|e| e.to_string())?;
        options.dimensions(size.into())?;
        let sheet = read_png(
            File::open(input).map_err(|e| e.to_string())?,
            self.grid.map(u32::from).into(),
            size.into(),
        )?;
        let (source_id, canvas) = options.identity(&sheet)?;
        if self.source_id != source_id {
            return Err("stale drawing source_id, review sprite_plan again".into());
        }
        let source = Sheet {
            pixels: sheet,
            canvas: canvas.map(u32::from),
            options,
        };
        let tmp = ScratchDir::new(dest.parent().unwrap_or(root)).map_err(|e| e.to_string())?;
        let mut report = match self.task {
            Task::Guide { cells, marks } => source.guide(root, tmp.path(), &cells, &marks)?,
            Task::Repair { cell, patch, mask } => {
                source.repair(root, tmp.path(), cell, &patch, &mask)?
            }
            Task::Share { clips } => source.share(tmp.path(), clips)?,
        };
        tmp.publish(&dest).map_err(|e| e.to_string())?;
        report["output"] = json!(self.output);
        report["source_id"] = json!(self.source_id);
        Ok(report)
    }
}

struct Sheet {
    pixels: RgbaImage,
    canvas: [u32; 2],
    options: Options,
}

impl Sheet {
    fn origin(&self, cell: u16) -> Result<[u32; 2], String> {
        let [cols, rows] = self.options.grid;
        if cell / cols >= rows {
            return Err(format!("unknown source cell {cell}"));
        }
        Ok([
            u32::from(cell % cols) * self.canvas[0],
            u32::from(cell / cols) * self.canvas[1],
        ])
    }

    fn layout(&self, grid: [u16; 2]) -> Result<RgbaImage, String> {
        let [w, h] = [
            u32::from(grid[0]) * self.canvas[0],
            u32::from(grid[1]) * self.canvas[1],
        ];
        Options {
            grid,
            ..Default::default()
        }
        .dimensions([w, h])?;
        Ok(RgbaImage::new(w, h))
    }

    fn copy(&self, cell: u16, dest: &mut RgbaImage, x: u32, y: u32) -> Result<(), String> {
        let [u, v] = self.origin(cell)?;
        let [w, h] = self.canvas;
        image::imageops::replace(dest, &*self.pixels.view(u, v, w, h), x.into(), y.into());
        Ok(())
    }

    fn guide(
        &self,
        root: &Path,
        out: &Path,
        cells: &[Option<u16>],
        marks: &[Mark],
    ) -> Result<Value, String> {
        let grid = [
            u16::try_from(cells.len()).map_err(|_| "too many guide slots")?,
            1,
        ];
        let mut guide = self.layout(grid)?;
        let [w, h] = self.canvas;
        for (slot, cell) in cells.iter().enumerate() {
            if let Some(cell) = cell {
                self.copy(*cell, &mut guide, slot as u32 * w, 0)?;
            }
        }
        let mut painted = if marks.is_empty() {
            Vec::new()
        } else {
            vec![false; guide.as_raw().len() / 4]
        };
        for mark in marks {
            if cells.get(mark.slot as usize).is_none_or(Option::is_none) {
                return Err("mark requires a populated guide slot".into());
            }
            let offset = u32::from(mark.slot) * w;
            let mask = load_mask(root, &mark.mask, [w, h]).map_err(|e| e.to_string())?;
            for (x, y, p) in mask.enumerate_pixels() {
                if p[0] == 0 {
                    continue;
                }
                let i = (y * guide.width() + offset + x) as usize;
                let pixel = guide.get_pixel_mut(offset + x, y);
                if painted[i] || pixel[3] == 0 {
                    return Err("guide marks overlap or include transparent pixels".into());
                }
                painted[i] = true;
                pixel.0[..3].copy_from_slice(&mark.rgb);
            }
        }
        storage::save_rgba8(&out.join("guide.png"), &guide).map_err(|e| e.to_string())?;
        Ok(
            json!({"kind":"guide","image":"guide.png","grid":grid,"canvas":self.canvas,"cells":cells}),
        )
    }

    fn repair(
        mut self,
        root: &Path,
        out: &Path,
        cell: u16,
        patch: &str,
        mask: &str,
    ) -> Result<Value, String> {
        let [u, v] = self.origin(cell)?;
        let file = storage::local_path(root, patch)
            .and_then(File::open)
            .map_err(|e| e.to_string())?;
        let patch = read_png(file, (1, 1), self.canvas)?;
        if patch.dimensions() != self.canvas.into() {
            return Err("patch must match one source cell".into());
        }
        let mask = load_mask(root, mask, self.canvas).map_err(|e| e.to_string())?;
        let (mut changed, mut ignored) = (0, 0);
        for (x, y, pixel) in patch.enumerate_pixels() {
            let original = self.pixels.get_pixel_mut(u + x, v + y);
            if original == pixel {
                continue;
            }
            if mask.get_pixel(x, y)[0] == 0 {
                ignored += 1;
            } else {
                *original = *pixel;
                changed += 1;
            }
        }
        if changed == 0 {
            return Err("no changes inside the repair mask".into());
        }
        storage::save_rgba8(&out.join("sheet.png"), &self.pixels).map_err(|e| e.to_string())?;
        Ok(
            json!({"kind":"repair","image":"sheet.png","cell":cell,"changed_pixels":changed,
            "ignored_outside_mask":ignored,"candidate_source_id":self.options.identity(&self.pixels)?.0}),
        )
    }
}

fn load_mask(root: &Path, name: &str, canvas: [u32; 2]) -> io::Result<RgbaImage> {
    let path = storage::local_path(root, name)?;
    if image::image_dimensions(&path).map_err(io::Error::other)? != canvas.into() {
        return Err(storage::invalid("mask must match one source cell"));
    }
    let mask = storage::load_rgba8(&path)?;
    if mask.dimensions() != canvas.into()
        || mask
            .pixels()
            .any(|p| !matches!(p.0, [0, 0, 0, 255] | [255, 255, 255, 255]))
    {
        return Err(storage::invalid(
            "use an opaque binary mask, white selects, black protects",
        ));
    }
    Ok(mask)
}
