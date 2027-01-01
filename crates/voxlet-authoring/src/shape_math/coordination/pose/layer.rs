//! Evaluate the selected drawing in screen coordinates. Only a single
//! unambiguous, unmasked layer can be inverted to a new drawing.
use super::{Document, Prepared, SourceMap, Worlds};
use crate::shape_math::warp;
use glam::{DMat2, DVec2};
use serde::Serialize;
use voxlet_compiler::entity::Representation;

/// Screen columns per source canvas pixel. The origin here is the layer
/// pivot, independent of tile cropping, deduplication or replacement bounds.
#[derive(Clone, Debug, Serialize)]
pub(in crate::shape_math::coordination) struct LayerMap {
    time_ms: u32,
    sampled_ms: f64,
    sampled_beat: usize,
    frame: u16,
    pivot_px: [f64; 2],
    projected_pivot_px: [f64; 2],
    x_axis_px: [f64; 2],
    y_axis_px: [f64; 2],
    gain: f64,
    inverse_gain: f64,
    inverse_limit: f64,
}

impl LayerMap {
    fn basis(&self) -> DMat2 {
        DMat2::from_cols(self.x_axis_px.into(), self.y_axis_px.into())
    }

    pub(in crate::shape_math::coordination) fn project(&self, p: DVec2) -> DVec2 {
        DVec2::from(self.projected_pivot_px) + self.basis() * (p - DVec2::from(self.pivot_px))
    }

    pub(in crate::shape_math::coordination) fn unproject(&self, p: DVec2) -> DVec2 {
        DVec2::from(self.pivot_px)
            + self.basis().inverse() * (p - DVec2::from(self.projected_pivot_px))
    }

    fn checked(mut self) -> Result<Self, String> {
        let basis = self.basis();
        let det = basis.determinant();
        if !basis.is_finite()
            || !det.is_finite()
            || det <= 0.
            || !DVec2::from(self.projected_pivot_px).is_finite()
        {
            return Err("drawing projection is singular, reversed or nonfinite".into());
        }
        let (x, y) = (basis.x_axis, basis.y_axis);
        self.gain = 0.5 * ((x.x + y.y).hypot(x.y - y.x) + (x.x - y.y).hypot(x.y + y.x));
        self.inverse_gain = self.gain / det;
        if !self.inverse_limit.is_finite()
            || !self.inverse_gain.is_finite()
            || self.inverse_gain > self.inverse_limit
            || self.inverse_gain * self.gain >= 1. / (8. * f64::from(f32::EPSILON))
        {
            return Err(
                "drawing projection is ill-conditioned or exceeds the inverse gain limit".into(),
            );
        }
        Ok(self)
    }

    #[cfg(test)]
    pub(in crate::shape_math::coordination) fn test_affine(
        origin: [f64; 2],
        x: [f64; 2],
        y: [f64; 2],
    ) -> Self {
        Self {
            time_ms: 0,
            sampled_ms: 0.,
            sampled_beat: 0,
            frame: 0,
            pivot_px: [0.; 2],
            projected_pivot_px: origin,
            x_axis_px: x,
            y_axis_px: y,
            gain: 1.,
            inverse_gain: 1.,
            inverse_limit: 4.,
        }
    }
}

impl Prepared<'_> {
    /// The query already pinned its document revision before fetching products.
    /// Confirm the sampled key against that same document and its checked source
    /// map. Two beats can share a tile, and two tiles can share a card.
    pub(in crate::shape_math::coordination) fn layer_map(
        &self,
        index: usize,
        values: Option<&[f32]>,
        worlds: &mut Worlds,
        doc: &Document,
        d: &warp::Drawing,
    ) -> Result<LayerMap, String> {
        if self.rep != d.rep || self.action != d.action {
            return Err("drawing pose must match the representation and action".into());
        }
        let camera = self
            .camera
            .as_ref()
            .ok_or("drawing pose requires a camera")?;
        if camera.requested_snap {
            return Err("a live drawing pose requires explicit pixel_snap=false".into());
        }
        let SourceMap::LiveLayers { canvas, tiles } = self.locations else {
            return Err("drawing pose requires live layer source addresses".into());
        };
        let Some(Representation::Pixels(art)) = doc.representations.get(&d.rep) else {
            return Err("drawing pose requires a pixel representation".into());
        };
        let source = art.live.as_ref().ok_or("missing live drawing")?;
        let layer = source
            .layers
            .iter()
            .find(|l| l.part == d.part)
            .ok_or("missing drawing layer")?;
        if layer.mask.is_some()
            || layer.mask_only
            || source
                .layers
                .iter()
                .any(|other| other.mask.as_ref() == Some(&d.part))
        {
            return Err("a mask or masked layer has no verified drawing inverse".into());
        }
        let action = doc.actions.get(&d.action).ok_or("missing drawing action")?;
        let evaluation = self.evaluate(index, values, worlds)?;
        let at = &evaluation.observation;
        let pose = evaluation.frame.actor(&self.actor)?;
        if at.has_uncovered()
            || at.resolved_clip != d.action
            || pose.variant_clip.is_some()
            || pose.variant_basis.is_some()
        {
            return Err("uncovered or variant drawing pose".into());
        }
        let beat = action
            .beats_ms
            .partition_point(|&ms| f64::from(ms) <= at.sampled_ms)
            .checked_sub(1)
            .ok_or("drawing pose precedes the source beats")?;
        if d.beat >= action.beats_ms.len()
            || (values.is_some()
                && (beat != action.sampled_beat(d.beat)
                    || at.sampled_ms != f64::from(action.beats_ms[beat])))
        {
            return Err("proposal must sample the requested drawing beat exactly".into());
        }
        let key = match layer.keys.get(&d.action) {
            Some(keys) => *keys.get(beat).ok_or("missing sampled drawing key")?,
            None => Default::default(),
        };
        if key.hidden
            || layer.frames.get(usize::from(key.frame)) != Some(&d.expected_tile)
            || !source.tiles.contains_key(&d.expected_tile)
        {
            return Err("source and target need the same visible drawing tile".into());
        }
        let rig = evaluation
            .bundle
            .rigs
            .iter()
            .find(|r| r.id == pose.rig_id)
            .ok_or("missing layer rig")?;
        let bone = rig
            .bones
            .iter()
            .position(|b| b.id == d.part)
            .ok_or("missing drawing bone")?;
        let live = rig
            .extensions
            .as_ref()
            .and_then(|ext| ext.live_layers.as_ref())
            .ok_or("missing live drawing rig")?;
        let compiled = live
            .layers
            .iter()
            .find(|l| usize::from(l.bone_index) == bone)
            .ok_or("missing compiled drawing layer")?;
        let tile = tiles
            .get(&d.expected_tile)
            .ok_or("missing source drawing address")?;
        let draw = evaluation
            .frame
            .frame
            .layer_instances
            .get(pose.layers.clone())
            .ok_or("invalid live layer range")?
            .iter()
            .find(|l| l.actor_index == pose.actor_index && l.bone_index == bone)
            .ok_or("drawing is not present at this time")?;
        if draw.mask_bone.is_some()
            || draw.mask_only
            || draw.bend.is_some()
            || pose.hidden_bones.contains(&bone)
        {
            return Err("cannot invert a hidden, masked or bent drawing".into());
        }
        if *canvas != art.canvas
            || live.canvas != art.canvas
            || compiled.pivot != layer.pivot
            || draw.frame != key.frame
            || draw.sampling != layer.sampling
            || compiled.frames.get(usize::from(draw.frame)) != Some(tile)
            || evaluation
                .bundle
                .cards
                .get(draw.card_index)
                .is_none_or(|card| card.id != tile.card_id)
        {
            return Err("evaluated drawing does not match the source layer and frame".into());
        }
        // tile_to_world = evaluated bone * T(cropped tile origin - pivot).
        // Reading the same bone gives the inverse for the whole canvas even
        // if the new drawing's nontransparent bounds change.
        let matrix = pose
            .bones
            .get(bone)
            .ok_or("missing evaluated drawing joint")?;
        let projection = &camera.projection;
        let projected_pivot = projection.project(matrix.w_axis.truncate().as_dvec3());
        let x = projection.project_vector(matrix.x_axis.truncate().as_dvec3());
        let y = projection.project_vector(matrix.y_axis.truncate().as_dvec3());
        // A front-facing layer at 1/8 screen density legitimately pulls back
        // 8 pixels. Limit additional inverse amplification from tilt or squash.
        let density = f64::from(draw.pixels_per_voxel)
            * f64::from(camera.state.ortho_height_voxels)
            / f64::from(camera.size[1]);
        let map = LayerMap {
            time_ms: at.time_ms,
            sampled_ms: at.sampled_ms,
            sampled_beat: beat,
            frame: draw.frame,
            pivot_px: compiled.pivot.map(f64::from),
            projected_pivot_px: projected_pivot.to_array(),
            x_axis_px: x.to_array(),
            y_axis_px: y.to_array(),
            gain: 0.,
            inverse_gain: 0.,
            inverse_limit: 4. * density,
        }
        .checked()?;
        // The renderer places the cropped card with an f32 matrix. A distant
        // joint can lose a short pivot-to-origin translation during composition.
        let actual = projection.project(draw.tile_to_world.w_axis.truncate().as_dvec3());
        let expected = map.project(DVec2::from(tile.origin.map(f64::from)));
        let extent = camera.size[0].max(camera.size[1]);
        let tolerance = (8. * f64::from(f32::EPSILON) * f64::from(extent)).min(1. / 64.);
        if !actual.is_finite() || expected.distance(actual) > tolerance {
            return Err("drawing projection disagrees with the evaluated tile origin".into());
        }
        Ok(map)
    }
}
