//! Point reads and writes never require decoding neighbouring particles.
//! An index edit changes the deltas entering and leaving just that drawing.
use super::{GridColor, GridFrame};
use crate::{FormatError, PixelCardAsset, VoxletLimits};
use std::collections::HashMap;

impl PixelCardAsset {
    /// Read one local particle in an arbitrary drawing, including empty slots.
    pub fn grid_color(&self, frame: usize, id: u32) -> Option<GridColor> {
        if self.is_indexed_palette() {
            let slot = self.grid_slot(frame, id)?;
            Some(GridColor::Rgba(*self.card_palette.get(slot as usize)?))
        } else {
            GridFrame::new(self, frame, None)?.color(id)
        }
    }

    pub(super) fn grid_slot(&self, frame: usize, id: u32) -> Option<u8> {
        if frame >= self.frame_count() || id >= u32::from(self.width) * u32::from(self.height) {
            return None;
        }
        self.indexed_delta_frames[..=frame]
            .iter()
            .try_fold(0, |index, delta| Some(index ^ delta.get(id as usize)?))
    }

    /// Edit this shared asset, returning the exact previous value. A full
    /// palette promotes to lossless RGBA rather than quantizing old drawings.
    /// Rebuild any playback accessor before sampling the modified asset.
    pub fn set_grid_color(
        &mut self,
        frame: usize,
        id: u32,
        color: GridColor,
        limits: &VoxletLimits,
    ) -> Result<GridColor, FormatError> {
        let invalid = || FormatError::Codec("invalid grid particle address or color".into());
        let old = self.grid_color(frame, id).ok_or_else(invalid)?;
        if color == old {
            return Ok(old);
        }
        let i = id as usize;
        match (old, color) {
            (GridColor::Material(_), GridColor::Material(slot)) => self.frames[frame][i] = slot,
            (GridColor::Rgba(_), GridColor::Rgba(rgba)) => {
                if self.is_indexed_palette() {
                    let index = self.grid_slot(frame, id).ok_or_else(invalid)?;
                    let slots = &mut self.card_palette;
                    let next = slots
                        .iter()
                        .position(|&entry| entry == rgba)
                        .unwrap_or(slots.len());
                    if let Ok(next) = u8::try_from(next) {
                        let deltas = &mut self.indexed_delta_frames;
                        let end = (frame + 2).min(deltas.len());
                        let affected = &mut deltas[frame..end];
                        if affected.iter().any(|plane| plane.len() <= i) {
                            return Err(invalid());
                        }
                        if next as usize == slots.len() {
                            slots.push(rgba);
                        }
                        for delta in affected {
                            delta[i] ^= index ^ next;
                        }
                        return Ok(old);
                    }
                    let pixels = usize::from(self.width) * usize::from(self.height);
                    if pixels.saturating_mul(self.frame_count()).saturating_mul(4)
                        > limits.max_uncompressed_bytes
                    {
                        return Err(FormatError::LimitExceeded("grid RGBA expansion".into()));
                    }
                    self.rgba_frames = self.decode_all_true_color_frames_rgba();
                    self.indexed_delta_frames.clear();
                    self.card_palette.clear();
                }
                self.rgba_frames[frame].as_chunks_mut::<4>().0[i] = rgba;
            }
            _ => return Err(invalid()),
        }
        Ok(old)
    }

    /// Repack a straight-RGBA drawing sequence without altering a single
    /// color, including hidden RGB. On overflow leave the original intact.
    pub fn try_encode_grid_palette(&mut self) -> bool {
        let count = usize::from(self.width) * usize::from(self.height);
        if count == 0
            || self.rgba_frames.is_empty()
            || self.is_indexed_palette()
            || self
                .rgba_frames
                .iter()
                .any(|frame| frame.len() != count.saturating_mul(4))
        {
            return false;
        }
        let mut slots = HashMap::from([([0; 4], 0u8)]);
        let mut palette = vec![[0; 4]];
        let mut deltas = Vec::with_capacity(self.rgba_frames.len());
        let mut previous = vec![0; count];
        for plane in &self.rgba_frames {
            let mut delta = Vec::with_capacity(count);
            for (&rgba, last) in plane.as_chunks::<4>().0.iter().zip(&mut previous) {
                let slot = if let Some(&slot) = slots.get(&rgba) {
                    slot
                } else {
                    let Ok(slot) = u8::try_from(palette.len()) else {
                        return false;
                    };
                    slots.insert(rgba, slot);
                    palette.push(rgba);
                    slot
                };
                delta.push(*last ^ slot);
                *last = slot;
            }
            deltas.push(delta);
        }
        self.card_palette = palette;
        self.indexed_delta_frames = deltas;
        self.rgba_frames.clear();
        true
    }
}
