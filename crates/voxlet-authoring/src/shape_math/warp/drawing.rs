//! One rest drawing or visible action key. Never add a beat, mutate a shared tile
//! in place, or bypass the normal trial/accept flow.
use super::{
    raster::{self, Image, Rect},
    Output, Request,
};
use crate::{guard::Mutation, shape_math::source};
use serde::{Deserialize, Serialize};
use voxlet_compiler::{
    entity::{Change, Document, DrawingChange, DrawingEdit, Edit, Lock, Representation},
    pipelines::sprite::parts::PngTile,
};
use voxlet_format::LayerSampling;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    pub rep: String,
    pub part: String,
    pub action: String,
    pub beat: usize,
    pub expected_tile: String,
    pub tile: String,
}

#[derive(Debug, Serialize)]
pub struct DrawingProposal {
    pub dependency: Drawing,
    pub source_digest: String,
    pub sampling: LayerSampling,
    pub origin: [u16; 2],
    pub size: [u32; 2],
    pub beats: Vec<usize>,
    /// None for an unchanged source. The caller still owns staging and review.
    pub mutation: Option<Mutation>,
}

impl Drawing {
    pub(super) fn propose(
        &self,
        doc: &Document,
        input: &Request,
        result: &Output,
    ) -> Result<DrawingProposal, String> {
        let Some(Representation::Pixels(art)) = doc.representations.get(&self.rep) else {
            return Err("warp drawing expects a pixel representation".into());
        };
        let canvas = art.canvas.map(u32::from);
        if input.registered_canvas.is_some_and(|size| size != canvas) {
            return Err("warp registration differs from the original drawing canvas".into());
        }
        if input
            .positions
            .iter()
            .chain(&result.positions)
            .any(|&p| !super::inside(super::point(p), canvas))
        {
            return Err("warp mesh exceeds the original canvas".into());
        }
        let live = art
            .live
            .as_ref()
            .ok_or("warp drawing requires live layers")?;
        let layer = live
            .layers
            .iter()
            .find(|l| l.part == self.part)
            .ok_or("missing warp live layer")?;
        let (tile, peer) = layer.editable_tile(&doc.actions, &self.action, self.beat)?;
        source::unlocked(doc, &self.part, Lock::Color)?;
        if tile != self.expected_tile {
            return Err("warp expected_tile mismatch".into());
        }
        let old = live
            .tiles
            .get(&self.expected_tile)
            .ok_or("missing warp tile")?;
        let beats = match peer {
            Some(other) => vec![self.beat.min(other), self.beat.max(other)],
            None => vec![self.beat],
        };
        let (w, h, bytes) = old.rgba(art.canvas)?;
        if !bytes.as_chunks::<4>().0.iter().any(|p| p[3] != 0) {
            return Err("warp source drawing is empty".into());
        }
        let original = Image {
            bounds: Rect {
                origin: old.origin,
                size: [w, h],
            },
            bytes,
        };
        let mut proposal = DrawingProposal {
            dependency: self.clone(),
            source_digest: crate::digest(old)?,
            sampling: layer.sampling,
            origin: old.origin,
            size: [w, h],
            beats,
            mutation: None,
        };
        if input.positions == result.positions {
            return Ok(proposal);
        }
        let warped = raster::warp(input, result, &original, layer.sampling, canvas)?;
        if warped.bounds == original.bounds && warped.bytes == original.bytes {
            return Ok(proposal);
        }
        if warped.bounds != original.bounds
            || warped
                .bytes
                .iter()
                .skip(3)
                .step_by(4)
                .ne(original.bytes.iter().skip(3).step_by(4))
        {
            source::unlocked(doc, &self.part, Lock::Shape)?;
        }
        if self.tile.trim().is_empty()
            || matches!(self.tile.as_str(), "." | "..")
            || self.tile.contains(['/', '\\', ':', '\0'])
        {
            return Err("invalid warp destination tile ID".into());
        }
        let [width, height] = warped.bounds.size;
        let drawing = PngTile::from_rgba(width, height, &warped.bytes, warped.bounds.origin)?;
        if let Some(existing) = live.tiles.get(&self.tile) {
            if existing.origin != drawing.origin || existing.png != drawing.png {
                return Err("warp cannot redefine an existing tile".into());
            }
        }
        proposal.origin = warped.bounds.origin;
        proposal.size = warped.bounds.size;
        proposal.mutation = Some(Mutation {
            rep: self.rep.clone(),
            ops: vec![Edit {
                part: self.part.clone(),
                change: Change::EditDrawing(DrawingEdit {
                    action: self.action.clone(),
                    beat: self.beat,
                    expected_tile: self.expected_tile.clone(),
                    tile: self.tile.clone(),
                    change: DrawingChange::Replace { drawing },
                }),
            }],
        });
        Ok(proposal)
    }
}
