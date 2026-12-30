//! An asset address intentionally edits every use. A part address follows a
//! rig binding and isolates one drawing when several bindings share storage.
mod flight;
pub use flight::GridFlight;

use super::GridColor;
use crate::{BoneVisual, FormatError, PixelCardAsset, VoxletLimits, VoxletWorldBundle};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum GridAddress {
    /// A layer ID is on the original canvas, independent of a cropped drawing.
    /// A regular card bone uses the local grid. Frame is the drawing index.
    Part {
        rig_id: String,
        part: String,
        frame: u16,
        id: u32,
    },
    /// Direct access to a reusable asset. Frame is the asset frame index.
    Asset {
        card_id: String,
        frame: u16,
        id: u32,
    },
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridEdit {
    pub at: GridAddress,
    pub color: GridColor,
    /// Optional guard against changing a different revision of the drawing.
    pub expected: Option<GridColor>,
}

struct Location {
    card: usize,
    frame: usize,
    id: u32,
    binding: Option<Binding>,
}

#[derive(Clone, Copy)]
enum Binding {
    Layer(usize, usize, usize),
    Bone(usize, usize),
}

fn invalid() -> FormatError {
    FormatError::Codec("unknown grid particle, drawing or part".into())
}

impl GridAddress {
    fn resolve(&self, world: &VoxletWorldBundle) -> Result<Location, FormatError> {
        let lookup = |key: &str| {
            world
                .cards
                .iter()
                .position(|card| card.id == key)
                .ok_or_else(invalid)
        };
        match self {
            Self::Asset { card_id, frame, id } => Ok(Location {
                card: lookup(card_id)?,
                frame: usize::from(*frame),
                id: *id,
                binding: None,
            }),
            Self::Part {
                rig_id,
                part,
                frame,
                id,
            } => {
                let rig = world
                    .rigs
                    .iter()
                    .position(|r| r.id == *rig_id)
                    .ok_or_else(invalid)?;
                let template = &world.rigs[rig];
                let bone = template
                    .bones
                    .iter()
                    .position(|b| b.id == *part)
                    .ok_or_else(invalid)?;
                let frame = usize::from(*frame);
                if let BoneVisual::PixelCard { card_id, .. } = &template.bones[bone].visual {
                    return Ok(Location {
                        card: lookup(card_id)?,
                        frame,
                        id: *id,
                        binding: Some(Binding::Bone(rig, bone)),
                    });
                }
                let live = template
                    .extensions
                    .as_ref()
                    .and_then(|ext| ext.live_layers.as_ref())
                    .ok_or_else(invalid)?;
                let index = live
                    .layers
                    .iter()
                    .position(|l| usize::from(l.bone_index) == bone)
                    .ok_or_else(invalid)?;
                let tile = live.layers[index].frames.get(frame).ok_or_else(invalid)?;
                let card = lookup(&tile.card_id)?;
                let drawing = &world.cards[card];
                let [w, h] = live.canvas.map(u32::from);
                if *id >= w * h {
                    return Err(invalid());
                }
                let [x, y] = tile.origin.map(u32::from);
                let x = (*id % w).checked_sub(x).ok_or_else(invalid)?;
                let y = (*id / w).checked_sub(y).ok_or_else(invalid)?;
                if x >= u32::from(drawing.width) || y >= u32::from(drawing.height) {
                    return Err(invalid());
                }
                Ok(Location {
                    card,
                    frame: 0,
                    id: y * u32::from(drawing.width) + x,
                    binding: Some(Binding::Layer(rig, index, frame)),
                })
            }
        }
    }

    pub fn read(&self, world: &VoxletWorldBundle) -> Result<GridColor, FormatError> {
        let loc = self.resolve(world)?;
        world.cards[loc.card]
            .grid_color(loc.frame, loc.id)
            .ok_or_else(invalid)
    }
}

fn shared(world: &VoxletWorldBundle, key: &str) -> bool {
    if world.placed_cards.iter().any(|p| p.card_id == key) {
        return true;
    }
    let uses = |v: &BoneVisual| matches!(v, BoneVisual::PixelCard{card_id,..} if card_id == key);
    let mut count = 0;
    for rig in &world.rigs {
        if rig
            .sockets
            .iter()
            .flat_map(|s| &s.allowed_parts)
            .any(|p| uses(&p.visual))
        {
            return true;
        }
        count += rig.bones.iter().filter(|b| uses(&b.visual)).count();
        if let Some(live) = rig
            .extensions
            .as_ref()
            .and_then(|ext| ext.live_layers.as_ref())
        {
            count += live
                .layers
                .iter()
                .flat_map(|layer| &layer.frames)
                .filter(|tile| tile.card_id == key)
                .count();
        }
        if count > 1 {
            return true;
        }
    }
    false
}

impl GridEdit {
    /// The host decides when to persist or upload the resulting bundle.
    /// A failed edit leaves the source and its sharing relationships intact.
    pub fn apply(
        &self,
        world: &mut VoxletWorldBundle,
        limits: &VoxletLimits,
    ) -> Result<GridColor, FormatError> {
        let loc = self.at.resolve(world)?;
        let card = &world.cards[loc.card];
        let old = card.grid_color(loc.frame, loc.id).ok_or_else(invalid)?;
        if self.expected.is_some_and(|expected| expected != old) {
            return Err(FormatError::Codec("grid particle color changed".into()));
        }
        if old == self.color {
            return Ok(old);
        }
        if matches!(self.color, GridColor::Material(slot) if slot != 0 && usize::from(slot) >= world.palette.slots.len())
        {
            return Err(FormatError::Codec("invalid material slot".into()));
        }
        loc.edit(world, |card| {
            card.set_grid_color(loc.frame, loc.id, self.color, limits)
        })
    }
}

impl Location {
    fn edit<T>(
        &self,
        world: &mut VoxletWorldBundle,
        edit: impl FnOnce(&mut PixelCardAsset) -> Result<T, FormatError>,
    ) -> Result<T, FormatError> {
        let card = &world.cards[self.card];
        let Some(binding) = self.binding.filter(|_| shared(world, &card.id)) else {
            return edit(&mut world.cards[self.card]);
        };
        let mut copy = card.clone();
        let result = edit(&mut copy)?;
        let mut index = world.cards.len();
        loop {
            // Preserve directional suffixes used by the legacy hold resolver.
            copy.id = format!("grid_{index}_{}", card.id);
            if !world.cards.iter().any(|c| c.id == copy.id) {
                break;
            }
            index += 1;
        }
        match binding {
            Binding::Layer(rig, layer, frame) => {
                let live = world.rigs[rig]
                    .extensions
                    .as_mut()
                    .and_then(|e| e.live_layers.as_mut())
                    .ok_or_else(invalid)?;
                live.layers[layer].frames[frame]
                    .card_id
                    .clone_from(&copy.id);
            }
            Binding::Bone(rig, bone) => {
                let BoneVisual::PixelCard { card_id, .. } = &mut world.rigs[rig].bones[bone].visual
                else {
                    return Err(invalid());
                };
                card_id.clone_from(&copy.id);
            }
        }
        world.cards.push(copy);
        Ok(result)
    }
}
