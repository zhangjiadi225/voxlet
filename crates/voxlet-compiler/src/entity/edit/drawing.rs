//! Change one held drawing without changing the original tile, global frame
//! numbers, or the independent transform clock of the animated part.
use super::{Document, Lock, Representation};
use crate::media::storage::check_id;
use crate::pipelines::sprite::parts::PngTile;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingEdit {
    pub action: String,
    pub beat: usize,
    pub expected_tile: String,
    pub tile: String,
    pub change: DrawingChange,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum DrawingChange {
    /// Exact source RGB. Preserve alpha and skip fully transparent pixels.
    Recolor {
        from: [u8; 3],
        to: [u8; 3],
    },
    Replace {
        drawing: PngTile,
    },
}

impl DrawingChange {
    fn apply(
        &self,
        old: &PngTile,
        canvas: [u16; 2],
        shape_locked: bool,
    ) -> Result<PngTile, String> {
        let mut pixels = old.image(canvas)?;
        match self {
            Self::Recolor { from, to } => {
                let mut changed = false;
                for pixel in pixels.pixels_mut() {
                    if pixel[3] != 0 && pixel.0[..3] == *from {
                        pixel.0[..3].copy_from_slice(to);
                        changed = true;
                    }
                }
                if !changed || from == to {
                    return Err("no matching drawing pixels changed".into());
                }
                let mut png = Cursor::new(Vec::new());
                pixels
                    .write_to(&mut png, image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                Ok(PngTile {
                    png: STANDARD.encode(png.into_inner()),
                    origin: old.origin,
                })
            }
            Self::Replace { drawing } => {
                let replacement = drawing.image(canvas)?;
                if old.origin == drawing.origin && replacement == pixels {
                    return Err("unchanged drawing".into());
                }
                if shape_locked
                    && (old.origin != drawing.origin
                        || pixels.dimensions() != replacement.dimensions()
                        || pixels
                            .pixels()
                            .zip(replacement.pixels())
                            .any(|(a, b)| a[3] != b[3]))
                {
                    return Err("shape lock forbids changing drawing bounds or alpha".into());
                }
                Ok(drawing.clone())
            }
        }
    }
}

impl DrawingEdit {
    pub(super) fn apply(&self, doc: &mut Document, rep: &str, part: &str) -> Result<(), String> {
        let Some(Representation::Pixels(art)) = doc.representations.get_mut(rep) else {
            return Err("expected a pixel representation".into());
        };
        let live = art
            .live
            .as_mut()
            .ok_or("edit_drawing requires live layers")?;
        let action = doc
            .actions
            .get(&self.action)
            .ok_or("expected a named action")?;
        if self.beat >= action.beats_ms.len() {
            return Err("unknown beat".into());
        }
        check_id(&self.tile).map_err(|e| e.to_string())?;
        let layer = live
            .layers
            .iter_mut()
            .find(|l| l.part == part)
            .ok_or("missing live layer")?;
        // A layer without a drawing track holds its rest tile throughout.
        let keys = layer
            .keys
            .entry(self.action.clone())
            .or_insert_with(|| vec![Default::default(); action.beats_ms.len()]);
        let key = keys.get(self.beat).ok_or("missing drawing key")?;
        if key.hidden {
            return Err("hidden drawing key".into());
        }
        let original = layer
            .frames
            .get(usize::from(key.frame))
            .ok_or("missing drawing frame")?;
        if original != &self.expected_tile {
            return Err(format!("expected_tile mismatch, found {original}"));
        }
        let old = live.tiles.get(original).ok_or("missing drawing tile")?;
        let next = self.change.apply(
            old,
            art.canvas,
            doc.parts[part].locked.contains(&Lock::Shape),
        )?;
        // A batch may share an identical repair across multiple explicit beats.
        if let Some(existing) = live.tiles.get(&self.tile) {
            if existing.origin != next.origin || existing.png != next.png {
                return Err("cannot redefine an existing drawing tile".into());
            }
        } else {
            live.tiles.insert(self.tile.clone(), next);
        }
        let frame = layer
            .frames
            .iter()
            .position(|name| name == &self.tile)
            .unwrap_or_else(|| {
                layer.frames.push(self.tile.clone());
                layer.frames.len() - 1
            });
        let frame = u16::try_from(frame).map_err(|_| "too many local drawings")?;
        keys[self.beat].frame = frame;
        if let Some(peer) = action.seam_peer(self.beat) {
            keys[peer].frame = frame;
        }
        Ok(())
    }
}
