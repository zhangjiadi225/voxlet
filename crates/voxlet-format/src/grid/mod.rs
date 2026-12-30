//! Implicit particles on an immutable lattice. A local particle ID is always
//! `y * width + x` from the top left, including empty positions. Animation,
//! cropping, palette reordering and GPU compaction must not renumber a point.
//! Files keep their existing index/XOR, RGBA or material columns.
use crate::{IndexedDeltaAccessor, PixelCardAsset};
use serde::{Deserialize, Serialize};

mod address;
mod edit;
pub use address::{GridAddress, GridEdit, GridFlight};
#[cfg(test)]
mod tests;

/// Material references retain day/night, lighting and emissive properties.
/// RGBA is straight sRGB with the exact source alpha, even below the cutout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridColor {
    Rgba([u8; 4]),
    Material(u8),
}

impl GridColor {
    pub fn occupied(self) -> bool {
        !matches!(self, Self::Rgba([_, _, _, 0]) | Self::Material(0))
    }
}

enum Column<'a> {
    Material(&'a [u8]),
    Rgba(&'a [[u8; 4]]),
    Indexed(&'a [u8], &'a [[u8; 4]]),
}

/// Borrow a drawing without copying its attributes into a list of points.
/// A cached accessor is needed only for animated indexed drawings.
pub struct GridFrame<'a> {
    column: Column<'a>,
    width: u32,
    height: u32,
}

impl<'a> GridFrame<'a> {
    pub fn new(
        card: &'a PixelCardAsset,
        frame: usize,
        accessor: Option<&'a mut IndexedDeltaAccessor>,
    ) -> Option<Self> {
        let column = if card.is_indexed_palette() {
            let indices = match accessor {
                Some(state) => state.frames(card).into_indices(frame)?,
                None if frame == 0 => card.indexed_delta_frames.first()?,
                None => return None,
            };
            Column::Indexed(indices, &card.card_palette)
        } else if card.is_true_color() {
            Column::Rgba(card.rgba_frames.get(frame)?.as_chunks::<4>().0)
        } else {
            Column::Material(card.frames.get(frame)?)
        };
        Some(Self {
            column,
            width: u32::from(card.width),
            height: u32::from(card.height),
        })
    }

    pub fn id(&self, [x, y]: [u32; 2]) -> Option<u32> {
        (x < self.width && y < self.height).then(|| y * self.width + x)
    }

    pub fn xy(&self, id: u32) -> Option<[u32; 2]> {
        (id < self.width * self.height).then(|| [id % self.width, id / self.width])
    }

    /// Empty cells remain addressable for insertion or restoration.
    pub fn color(&self, id: u32) -> Option<GridColor> {
        if id >= self.width * self.height {
            return None;
        }
        let i = id as usize;
        Some(match self.column {
            Column::Rgba(rgba) => GridColor::Rgba(*rgba.get(i)?),
            Column::Material(slots) => GridColor::Material(*slots.get(i)?),
            Column::Indexed(slots, palette) => {
                GridColor::Rgba(*palette.get(*slots.get(i)? as usize)?)
            }
        })
    }

    /// Occupancy follows source alpha. A particular draw pass may have a
    /// higher visibility cutoff, but that never removes a source particle.
    pub fn particles(&self) -> impl Iterator<Item = (u32, GridColor)> + '_ {
        (0..self.width * self.height).filter_map(|id| {
            let color = self.color(id)?;
            color.occupied().then_some((id, color))
        })
    }
}
