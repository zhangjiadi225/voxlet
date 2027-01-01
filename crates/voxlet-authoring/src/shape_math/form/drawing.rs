//! Re-register the original rest tile only. A mask is never baked into
//! the drawing, and naming one part never selects its siblings or children.
mod raster;
pub(crate) use raster::NearestRows;

use super::{one, Axis, FormTrace};
use crate::{guard::Mutation, shape_math::source};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use voxlet_compiler::{
    entity::{Change, Document, DrawingChange, DrawingEdit, Edit, Lock, Representation, REST},
    pipelines::sprite::parts::PngTile,
};
use voxlet_format::LayerSampling;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    pub rep: String,
    pub part: String,
    pub expected_tile: String,
    pub tile: String,
    /// Design origin in the original, uncropped pixel canvas.
    pub origin: [f64; 2],
    /// Pixels per design unit.
    #[serde(default = "one")]
    pub unit: f64,
}

fn has_surface_node(doc: &Document, part: &str) -> bool {
    doc.representations
        .values()
        .any(|rep| matches!(rep, Representation::Surface(model) if model.nodes.contains_key(part)))
}

impl Drawing {
    pub(super) fn propose(
        &self,
        doc: &Document,
        revision: &str,
        axis: &Axis,
        trace: Option<(usize, &mut Option<FormTrace>)>,
    ) -> Result<(Value, Option<Mutation>), String> {
        self.propose_inner(doc, revision, axis, trace, false)
    }

    pub(super) fn propose_coverage(
        &self,
        doc: &Document,
        revision: &str,
        axis: &Axis,
        trace: Option<(usize, &mut Option<FormTrace>)>,
    ) -> Result<(Value, Option<Mutation>), String> {
        self.propose_inner(doc, revision, axis, trace, true)
    }

    fn propose_inner(
        &self,
        doc: &Document,
        revision: &str,
        axis: &Axis,
        trace: Option<(usize, &mut Option<FormTrace>)>,
        coverage: bool,
    ) -> Result<(Value, Option<Mutation>), String> {
        let label = if coverage {
            "form coverage"
        } else {
            "form drawing"
        };
        if !self.unit.is_finite() || self.unit <= 0. || !self.origin.iter().all(|v| v.is_finite()) {
            return Err(format!(
                "{label} needs a finite canvas origin and positive unit"
            ));
        }
        let Some(Representation::Pixels(art)) = doc.representations.get(&self.rep) else {
            return Err(format!("{label} needs a pixel representation"));
        };
        let live = art
            .live
            .as_ref()
            .ok_or_else(|| format!("{label} needs live layers"))?;
        let layer = live
            .layers
            .iter()
            .find(|l| l.part == self.part)
            .ok_or("missing form layer")?;
        if coverage {
            if layer.sampling != LayerSampling::Linear {
                return Err("form coverage requires a linear live layer".into());
            }
            if !has_surface_node(doc, &self.part) {
                return Err("form coverage requires a matching surface node".into());
            }
        }
        let (tile, _) = layer.editable_tile(&doc.actions, REST, 0)?;
        if tile != self.expected_tile {
            return Err(format!("form expected_tile mismatch, found {tile}"));
        }
        let old = live.tiles.get(tile).ok_or("missing form tile")?;
        let (w, h, bytes) = old.rgba(art.canvas)?;
        let original = raster::Tile {
            origin: old.origin,
            size: [w, h],
            bytes,
        };
        let mut rows: Option<NearestRows> = None;
        let result = if coverage {
            raster::render_coverage(
                axis,
                self,
                &original,
                layer.sampling,
                art.canvas,
                trace.is_some().then_some(&mut rows),
            )?
        } else {
            // Capture nearest row lineage only when a 3D surface node can bind this part.
            let capture = trace.is_some()
                && layer.sampling == LayerSampling::Nearest
                && has_surface_node(doc, &self.part);
            raster::render_traced(
                axis,
                self,
                &original,
                layer.sampling,
                art.canvas,
                capture.then_some(&mut rows),
            )?
        };
        let kind = if coverage { "coverage" } else { "drawing" };
        let report = json!({"kind":kind,"space":"rest_canvas_px",
            "rep":self.rep,"part":self.part,"expected_tile":tile,"tile":self.tile,
            "origin":result.origin,"size":result.size,"sampling":layer.sampling,
            "mask":layer.mask,"mask_only":layer.mask_only,
            "mask_consumers":crate::shape_math::layer_profile::mask_consumers(live,&self.part),
            "unchanged_layer_anchors":layer.anchors.len(),
            "preserved_actions":doc.actions.len(),
            "source_pixels":original.count(),"result_pixels":result.count()
        });
        if result == original {
            return Ok((report, None));
        }
        source::unlocked(doc, &self.part, Lock::Color)?;
        if result.origin != original.origin
            || result.size != original.size
            || result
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
            return Err("invalid destination tile id".into());
        }
        let drawing =
            PngTile::from_rgba(result.size[0], result.size[1], &result.bytes, result.origin)?;
        if live.tiles.get(&self.tile).is_some_and(|existing| {
            existing.png != drawing.png || existing.origin != drawing.origin
        }) {
            return Err("form cannot redefine an existing tile".into());
        }
        let mutation = Mutation {
            rep: self.rep.clone(),
            ops: vec![Edit {
                part: self.part.clone(),
                change: Change::EditDrawing(DrawingEdit {
                    action: REST.into(),
                    beat: 0,
                    expected_tile: tile.into(),
                    tile: self.tile.clone(),
                    change: DrawingChange::Replace { drawing },
                }),
            }],
        };
        if let (Some((ordinal, out)), Some(rows)) = (trace, rows) {
            *out = Some(FormTrace::new(ordinal, revision, old, &mutation, rows)?);
        }
        Ok((report, Some(mutation)))
    }
}
