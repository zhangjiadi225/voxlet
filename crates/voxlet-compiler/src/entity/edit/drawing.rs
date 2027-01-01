//! Change one held drawing without changing the original tile, global frame
//! numbers, or the independent transform clock of the animated part.
use super::{Action, Document, Lock, Representation, REST};
use crate::media::storage::check_id;
use crate::pipelines::sprite::parts::{DrawingKey, LayerSource, PngTile};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingEdit {
    /// A named action beat, or __rest at beat zero for the static source.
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
                PngTile::from_rgba(pixels.width(), pixels.height(), &pixels, old.origin)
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

impl LayerSource {
    /// Resolve the original drawing and any paired loop beat for both
    /// proposals and replay. An unassigned drawing uses local frame zero.
    pub fn editable_tile(
        &self,
        actions: &BTreeMap<String, Action>,
        action: &str,
        beat: usize,
    ) -> Result<(&str, Option<usize>), String> {
        let (frame, peer) = self.editable_frame(actions, action, beat)?;
        let name = self.frames.get(frame).ok_or("missing drawing frame")?;
        Ok((name, peer))
    }

    /// Cell bindings use the actual frame slot, including repeated tile names.
    pub(super) fn editable_frame(
        &self,
        actions: &BTreeMap<String, Action>,
        action: &str,
        beat: usize,
    ) -> Result<(usize, Option<usize>), String> {
        if action == REST {
            if beat != 0 {
                return Err("rest drawing only has beat zero".into());
            }
            return Ok((usize::from(self.rest_frame()?), None));
        }
        let clip = actions.get(action).ok_or("expected a named action")?;
        if beat >= clip.beats_ms.len() {
            return Err("unknown beat".into());
        }
        let key = match self.keys.get(action) {
            Some(keys) => *keys.get(beat).ok_or("missing drawing key")?,
            None => Default::default(),
        };
        if key.hidden {
            return Err("hidden drawing key".into());
        }
        Ok((usize::from(key.frame), clip.seam_peer(beat)))
    }

    fn frame_for_tile(&mut self, tile: &str) -> Result<u16, String> {
        if let Some(index) = self.frames.iter().position(|name| name == tile) {
            return u16::try_from(index).map_err(|_| "too many local drawings".into());
        }
        // u16::MAX is reserved for hidden drawings during playback.
        let index = self.frames.len();
        if index >= u16::MAX as usize {
            return Err("too many local drawings".into());
        }
        self.frames.push(tile.to_owned());
        Ok(index as u16)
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
        check_id(&self.tile).map_err(|e| e.to_string())?;
        let layer = live
            .layers
            .iter_mut()
            .find(|l| l.part == part)
            .ok_or("missing live layer")?;
        let (original, peer) = layer.editable_tile(&doc.actions, &self.action, self.beat)?;
        if original != self.expected_tile {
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
        let frame = layer.frame_for_tile(&self.tile)?;
        if self.action == REST {
            // Filling implicit holds on other actions would add a bone track
            // to each of them and override inherited transforms on pose layers.
            if frame == 0 {
                layer.keys.remove(REST);
            } else {
                layer.keys.insert(
                    REST.into(),
                    vec![DrawingKey {
                        frame,
                        hidden: false,
                    }],
                );
            }
            return Ok(());
        }
        let keys = layer
            .keys
            .entry(self.action.clone())
            .or_insert_with(|| vec![Default::default(); doc.actions[&self.action].beats_ms.len()]);
        keys[self.beat].frame = frame;
        if let Some(peer) = peer {
            keys[peer].frame = frame;
        }
        Ok(())
    }
}
