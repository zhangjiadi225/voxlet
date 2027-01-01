//! Local drawing addresses are independent of pose, clipping and canvas occlusion.
use super::{
    parse_hex_rgba, BTreeMap, BTreeSet, Document, DrawingChange, DrawingEdit, Representation, REST,
};
use crate::pipelines::sprite::parts::{PixelArt, PngTile};
use voxlet_format::VoxletLimits;

/// Decoded tile-local RGBA8 pixels for one authored drawing, including transparent cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDrawing {
    pub frame: usize,
    pub tile: Option<String>,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}

struct SourceCells {
    frame: usize,
    colors: Vec<[u8; 4]>,
    live: Option<LivePixels>,
}

struct LivePixels {
    tile: String,
    origin: [u16; 2],
    image: image::RgbaImage,
}

fn checked_pixel_count(width: usize, height: usize) -> Result<usize, String> {
    if width == 0 || height == 0 {
        return Err("empty source drawing".into());
    }
    if width > usize::from(u16::MAX) || height > usize::from(u16::MAX) {
        return Err("source drawing dimensions exceed limits".into());
    }
    let count = width
        .checked_mul(height)
        .ok_or("source drawing dimensions overflow")?;
    let bytes = count
        .checked_mul(4)
        .ok_or("source drawing exceeds byte limits")?;
    if bytes > VoxletLimits::default().max_uncompressed_bytes {
        return Err("source drawing exceeds byte limits".into());
    }
    Ok(count)
}

impl Document {
    /// Decode one authored drawing into row-major tile-local straight RGBA8 pixels,
    /// with fully transparent pixels canonicalized to `[0, 0, 0, 0]`.
    pub fn source_drawing(
        &self,
        rep: &str,
        part: &str,
        action: &str,
        beat: usize,
    ) -> Result<SourceDrawing, String> {
        let (frame, _) = self.source_cells(rep, part, action, beat, &[])?;
        let Some(Representation::Pixels(art)) = self.representations.get(rep) else {
            return Err("expected pixel art".into());
        };
        if let Some(live) = &art.live {
            let layer = live
                .layers
                .iter()
                .find(|l| l.part == part)
                .ok_or("missing live layer")?;
            let tile = layer.frames.get(frame).ok_or("missing drawing frame")?;
            let drawing = live.tiles.get(tile).ok_or("missing drawing tile")?;
            let image = drawing.image(art.canvas)?;
            let width =
                usize::try_from(image.width()).map_err(|_| "source drawing dimensions overflow")?;
            let height = usize::try_from(image.height())
                .map_err(|_| "source drawing dimensions overflow")?;
            let count = checked_pixel_count(width, height)?;
            let mut pixels = Vec::with_capacity(count);
            pixels.extend(
                image
                    .pixels()
                    .map(|p| if p.0[3] == 0 { [0; 4] } else { p.0 }),
            );
            return Ok(SourceDrawing {
                frame,
                tile: Some(tile.clone()),
                width,
                height,
                pixels,
            });
        }
        let mut layers = art.layers.iter().filter(|l| l.part == part);
        let layer = layers.next().ok_or("missing layer")?;
        if layers.next().is_some() {
            return Err("ambiguous pixel layer".into());
        }
        let rows = layer.frames.get(frame).ok_or("missing source frame")?;
        let palette = art.palette_colors()?;
        let glyph_width = art.glyph_width();
        let height = rows.len();
        let row_bytes = rows.first().map_or(0, String::len);
        if height == 0
            || row_bytes == 0
            || !row_bytes.is_multiple_of(glyph_width)
            || rows.iter().any(|row| row.len() != row_bytes)
        {
            return Err("ragged or empty source drawing".into());
        }
        let width = row_bytes / glyph_width;
        let count = checked_pixel_count(width, height)?;
        let mut pixels = Vec::with_capacity(count);
        for row in rows {
            for glyph in row.as_bytes().chunks_exact(glyph_width) {
                let &rgba = palette
                    .get(glyph)
                    .ok_or("unknown glyph in source drawing")?;
                pixels.push(if rgba[3] == 0 { [0; 4] } else { rgba });
            }
        }
        Ok(SourceDrawing {
            frame,
            tile: None,
            width,
            height,
            pixels,
        })
    }

    /// Resolve the source frame and return straight RGBA in the supplied cell order.
    /// An empty selection validates the drawing alone for implicit grid bindings.
    pub fn source_cells(
        &self,
        rep: &str,
        part: &str,
        action: &str,
        beat: usize,
        cells: &[[u16; 2]],
    ) -> Result<(usize, Vec<[u8; 4]>), String> {
        let source = self.resolve_cells(rep, part, action, beat, cells)?;
        Ok((source.frame, source.colors))
    }

    fn resolve_cells(
        &self,
        rep: &str,
        part: &str,
        action: &str,
        beat: usize,
        cells: &[[u16; 2]],
    ) -> Result<SourceCells, String> {
        let Some(Representation::Pixels(art)) = self.representations.get(rep) else {
            return Err("expected pixel art".into());
        };
        if !self.parts.contains_key(part) {
            return Err("unbound pixel part".into());
        }
        if cells.iter().collect::<BTreeSet<_>>().len() != cells.len() {
            return Err("expected distinct source cells".into());
        }
        let mut colors = Vec::with_capacity(cells.len());
        let (frame, live) = if let Some(live) = &art.live {
            let layer = live
                .layers
                .iter()
                .find(|l| l.part == part)
                .ok_or("missing live layer")?;
            let (frame, _) = layer.editable_frame(&self.actions, action, beat)?;
            let tile = layer.frames.get(frame).ok_or("missing drawing frame")?;
            let drawing = live.tiles.get(tile).ok_or("missing drawing tile")?;
            if cells.is_empty() {
                return Ok(SourceCells {
                    frame,
                    colors,
                    live: None,
                });
            }
            let image = drawing.image(art.canvas)?;
            for &[x, y] in cells {
                colors.push(
                    image
                        .get_pixel_checked(x.into(), y.into())
                        .ok_or("source cell outside drawing")?
                        .0,
                );
            }
            (
                frame,
                Some(LivePixels {
                    tile: tile.clone(),
                    origin: drawing.origin,
                    image,
                }),
            )
        } else {
            let count = if action == REST {
                1
            } else {
                self.actions
                    .get(action)
                    .ok_or("missing action")?
                    .beats_ms
                    .len()
            };
            if beat >= count {
                return Err("invalid action beat".into());
            }
            let mut layers = art.layers.iter().filter(|l| l.part == part);
            let layer = layers.next().ok_or("missing layer")?;
            if layers.next().is_some() {
                return Err("ambiguous pixel layer".into());
            }
            let key = match layer.keys.get(action) {
                None => Default::default(),
                Some(keys) => *keys.get(beat).ok_or("missing layer key")?,
            };
            if key.hidden {
                return Err("hidden layer key".into());
            }
            let rows = layer.frames.get(key.frame).ok_or("missing source frame")?;
            let width = art.glyph_width();
            for &[x, y] in cells {
                let end = (usize::from(x) + 1)
                    .checked_mul(width)
                    .ok_or("invalid source cell width")?;
                let glyph = rows
                    .get(y as usize)
                    .and_then(|row| row.get(end - width..end))
                    .ok_or("source cell outside drawing")?;
                colors.push(parse_hex_rgba(
                    art.palette.get(glyph).ok_or("empty source cell")?,
                )?);
            }
            (key.frame, None)
        };
        if colors.iter().any(|c| c[3] == 0) {
            return Err("transparent source cell".into());
        }
        Ok(SourceCells {
            frame,
            colors,
            live,
        })
    }

    pub(super) fn paint_cells(
        &mut self,
        rep: &str,
        part: &str,
        action: &str,
        beat: usize,
        cells: &[[u16; 2]],
        rgb: [u8; 3],
    ) -> Result<(), String> {
        if cells.is_empty() {
            return Err("expected nonempty source cells".into());
        }
        let SourceCells {
            frame,
            colors,
            live,
        } = self.resolve_cells(rep, part, action, beat, cells)?;
        if colors.iter().all(|c| c[..3] == rgb) {
            return Err("unchanged source cells".into());
        }
        if let Some(LivePixels {
            tile: expected_tile,
            origin,
            mut image,
        }) = live
        {
            for &[x, y] in cells {
                image.get_pixel_mut(x.into(), y.into()).0[..3].copy_from_slice(&rgb);
            }
            let drawing = PngTile::from_rgba(image.width(), image.height(), &image, origin)?;
            let digest = crate::media::storage::content_hash(drawing.png.as_bytes());
            return DrawingEdit {
                action: action.into(),
                beat,
                expected_tile,
                tile: format!("cells_{}_{}_{digest:016x}", origin[0], origin[1]),
                change: DrawingChange::Replace { drawing },
            }
            .apply(self, rep, part);
        }
        let mut rows = self.pixel_layer(rep, part)?.frames[frame].clone();
        let Some(Representation::Pixels(art)) = self.representations.get_mut(rep) else {
            unreachable!()
        };
        let width = art.glyph_width();
        let mut swatches = BTreeMap::new();
        for (glyph, hex) in &art.palette {
            let rgba = parse_hex_rgba(hex)?;
            if rgba[..3] == rgb {
                swatches.entry(rgba[3]).or_insert_with(|| glyph.clone());
            }
        }
        for (&[x, y], rgba) in cells.iter().zip(colors) {
            if rgba[..3] == rgb {
                continue;
            }
            let glyph = match swatches.entry(rgba[3]) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(add_swatch(art, rgb, rgba[3])?)
                }
            };
            let start = x as usize * width;
            rows[y as usize].replace_range(start..start + width, glyph);
        }
        self.store_pixel_frame(rep, part, action, beat, rows)
    }

    pub(super) fn store_pixel_frame(
        &mut self,
        rep: &str,
        part: &str,
        action: &str,
        beat: usize,
        rows: Vec<String>,
    ) -> Result<(), String> {
        let Some(Representation::Pixels(art)) = self.representations.get_mut(rep) else {
            return Err("expected pixel art".into());
        };
        let layer = art
            .layers
            .iter_mut()
            .find(|l| l.part == part)
            .ok_or("missing layer")?;
        if action == REST {
            layer.replace_rest(rows, &self.actions);
        } else {
            let index = layer
                .frames
                .iter()
                .position(|v| v == &rows)
                .unwrap_or_else(|| {
                    layer.frames.push(rows);
                    layer.frames.len() - 1
                });
            self.edit_layer_key(rep, part, action, beat, |key| key.frame = index)?;
        }
        Ok(())
    }
}

// Never redefine a shared swatch or widen existing rows. Skip the transparent dot key.
fn add_swatch(art: &mut PixelArt, [r, g, b]: [u8; 3], a: u8) -> Result<String, String> {
    let width = art.glyph_width();
    for mut index in 0..=art.palette.len() + 1 {
        let mut bytes = vec![b'!'; width];
        for byte in bytes.iter_mut().rev() {
            *byte += (index % 94) as u8;
            index /= 94;
        }
        if index != 0 {
            break;
        }
        if bytes.iter().all(|&b| b == b'.') {
            continue;
        }
        let glyph = String::from_utf8(bytes).expect("printable ASCII");
        if !art.palette.contains_key(&glyph) {
            art.palette
                .insert(glyph.clone(), format!("#{r:02x}{g:02x}{b:02x}{a:02x}"));
            return Ok(glyph);
        }
    }
    Err("palette has no free printable glyph at this width".into())
}
