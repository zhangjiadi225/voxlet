//! Query one output pixel of the submitted live drawing pass. The scene,
//! particle replacements and later speech overlays are not interactive layers.
use super::{Batch, Control, Quad, Source};
use crate::{GpuError, VoxletGpuRenderer};
use glam::{Mat2, Vec2};
use voxlet_format::{grid::GridAddress, VoxletWorldBundle};

mod regions;
#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveLayerHit<'a> {
    pub actor_id: &'a str,
    pub part: &'a str,
    pub frame: u16,
    /// Pointer in the untransformed source canvas, including the crop origin.
    pub local: [f32; 2],
}

#[derive(Debug, PartialEq, serde::Serialize)]
pub struct LiveParticleHit<'a> {
    #[serde(flatten)]
    pub layer: LiveLayerHit<'a>,
    /// A real contributing source, even on a filtered edge or reduced hole.
    pub particle: GridAddress,
}

impl VoxletGpuRenderer {
    /// Identity of the retained playback draw. A host rendering to multiple
    /// targets can reject queries after a different target replaced its draw.
    pub fn live_layer_submission(&self) -> Option<u64> {
        self.submitted_layers.as_ref().map(|(id, _)| *id)
    }

    /// Discard a canvas that was cleared by the host. A resize back to the
    /// same dimensions cannot make its old pixels visible again.
    pub fn invalidate_live_layer_frame(&mut self) {
        self.submitted_layers = None;
    }

    /// Use the bundle and frame from the latest playback submission. The
    /// renderer retains its exact projection, visibility and painter's order.
    /// Pick the frontmost layer contributing at least half an alpha byte on
    /// its own, mirroring the zero-alpha cutoff of the final resolve.
    pub fn pick_live_layer_at<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
        frame_id: u64,
        output: [u32; 2],
        ndc: [f32; 2],
    ) -> Result<Option<LiveLayerHit<'a>>, GpuError> {
        self.live_batch(frame_id, output)?
            .pick(bundle, Vec2::from_array(ndc))
    }

    /// Like pick_live_layer_at, with an editable source address. The drawing
    /// belongs to the rig. The hit's actor ID identifies its displayed use.
    pub fn pick_live_particle_at<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
        frame_id: u64,
        output: [u32; 2],
        ndc: [f32; 2],
    ) -> Result<Option<LiveParticleHit<'a>>, GpuError> {
        self.live_batch(frame_id, output)?.pick_with(
            bundle,
            Vec2::from_array(ndc),
            |layer, address| {
                Ok(LiveParticleHit {
                    layer,
                    particle: address()?,
                })
            },
        )
    }

    fn live_batch(&self, frame_id: u64, output: [u32; 2]) -> Result<&Batch, GpuError> {
        self.submitted_layers
            .as_ref()
            .map(|(_, batch)| batch)
            .filter(|b| b.frame_id == frame_id && b.output == output)
            .ok_or(GpuError::Inspection("stale live layer frame"))
    }
}

impl Batch {
    fn sample<'a>(
        &'a self,
        bundle: &'a VoxletWorldBundle,
        quad: &'a Quad,
        src: &Source,
        size: Vec2,
    ) -> Result<Option<LayerSample<'a>>, GpuError> {
        let stale = || GpuError::Inspection("live layer source changed");
        let card = bundle.cards.get(src.card).ok_or_else(stale)?;
        let rgba = card.rgba_frames.first().ok_or_else(stale)?;
        let control = if let Some(index) = (quad.tile[3] >> 1).checked_sub(1) {
            let c = self.controls.get(index as usize).ok_or_else(stale)?;
            Some((c, c.mask_pixels(bundle).ok_or_else(stale)?))
        } else {
            None
        };
        Ok(LayerSample::new(quad, rgba, control, size))
    }

    fn pick<'a>(
        &self,
        bundle: &'a VoxletWorldBundle,
        ndc: Vec2,
    ) -> Result<Option<LiveLayerHit<'a>>, GpuError> {
        self.pick_with(bundle, ndc, |layer, _| Ok(layer))
    }

    // Old layer-only probes never allocate IDs or resample large footprints.
    fn pick_with<'a, T>(
        &self,
        bundle: &'a VoxletWorldBundle,
        ndc: Vec2,
        hit: impl FnOnce(
            LiveLayerHit<'a>,
            &dyn Fn() -> Result<GridAddress, GpuError>,
        ) -> Result<T, GpuError>,
    ) -> Result<Option<T>, GpuError> {
        if !ndc.is_finite() || ndc.abs().max_element() > 1. {
            return Err(GpuError::Inspection("invalid live layer coordinates"));
        }
        let output = Vec2::from_array(self.output.map(|v| v as f32));
        let size = Vec2::from_array(self.size.map(|v| v as f32));
        let pixel = ((ndc * Vec2::new(0.5, -0.5) + 0.5) * output)
            .floor()
            .min(output - Vec2::ONE);
        let step = size / output;
        let stale = || GpuError::Inspection("live layer source changed");
        for (quad, src) in self.quads.iter().zip(&self.sources).rev() {
            let Some(layer) = self.sample(bundle, quad, src, size)? else {
                continue;
            };
            if !layer.covers(pixel, step) {
                continue;
            }
            let local = layer.unbend(layer.inverse * (ndc - quad.origin()));
            if !local.is_finite() {
                continue;
            }
            let card = &bundle.cards[src.card];
            let actor = bundle.actors.get(src.actor).ok_or_else(stale)?;
            let rig = bundle
                .rigs
                .iter()
                .find(|r| r.id == actor.rig_id)
                .ok_or_else(stale)?;
            let part = &rig.bones.get(src.bone).ok_or_else(stale)?.id;
            let live = rig
                .extensions
                .as_ref()
                .and_then(|ext| ext.live_layers.as_ref())
                .ok_or_else(stale)?;
            let tile = live
                .layers
                .iter()
                .find(|l| usize::from(l.bone_index) == src.bone)
                .and_then(|layer| layer.frames.get(usize::from(src.frame)))
                .filter(|tile| tile.card_id == card.id)
                .ok_or_else(stale)?;
            let drawing = LiveLayerHit {
                actor_id: &actor.id,
                part,
                frame: src.frame,
                local: (local + Vec2::from_array(tile.origin.map(f32::from))).to_array(),
            };
            return hit(drawing, &|| {
                let [x, y] = layer.contributor(pixel, step).ok_or_else(stale)?;
                let [ox, oy] = tile.origin.map(u32::from);
                Ok(GridAddress::Part {
                    rig_id: rig.id.clone(),
                    part: part.clone(),
                    frame: src.frame,
                    id: (y + oy) * u32::from(live.canvas[0]) + x + ox,
                })
            })
            .map(Some);
        }
        Ok(None)
    }
}

/// Precompute the inverse and filter bounds once for a point or a run of pixels.
struct LayerSample<'a> {
    quad: &'a Quad,
    rgba: &'a [u8],
    control: Option<(&'a Control, &'a [u8])>,
    size: Vec2,
    inverse: Mat2,
    start: Vec2,
    end: Vec2,
}

impl<'a> LayerSample<'a> {
    fn new(
        quad: &'a Quad,
        rgba: &'a [u8],
        control: Option<(&'a Control, &'a [u8])>,
        size: Vec2,
    ) -> Option<Self> {
        let linear = quad.basis();
        let inverse = quad.inverse()?;
        let half = quad.size() * 0.5;
        let center = ((linear * half + quad.origin()) * Vec2::new(0.5, -0.5) + 0.5) * size;
        let radius = (linear.x_axis.abs() * (half.x + 1.) + linear.y_axis.abs() * (half.y + 1.))
            * size
            * 0.5;
        let start = (center - radius).floor().max(Vec2::ZERO);
        let end = (center + radius).ceil().min(size);
        if start.cmpge(end).any() {
            return None;
        }
        Some(Self {
            quad,
            rgba,
            control,
            size,
            inverse,
            start,
            end,
        })
    }

    fn unbend(&self, p: Vec2) -> Vec2 {
        self.control
            .map_or(p, |(c, _)| c.unbend(p, self.quad.size()))
    }

    fn source(&self, at: Vec2) -> (Vec2, f32) {
        let sample = ((at + 0.5) / self.size - 0.5) * Vec2::new(2., -2.);
        let p = self.inverse * (sample - self.quad.origin());
        let opacity = self.control.map_or(1., |(c, mask)| c.opacity(mask, p));
        (self.unbend(p), opacity)
    }

    fn alpha(&self, at: Vec2) -> f32 {
        let (p, opacity) = self.source(at);
        self.quad.alpha(self.rgba, p) * opacity
    }

    /// The strongest individual tap of the visible filter footprint. A
    /// linear fringe can cover the cursor from outside a cropped drawing.
    fn contributor(&self, pixel: Vec2, step: Vec2) -> Option<[u32; 2]> {
        let lo = pixel * step;
        let hi = (pixel + Vec2::ONE) * step;
        let start = lo.max(self.start).floor().as_uvec2();
        let end = hi.min(self.end).ceil().max(Vec2::ZERO).as_uvec2();
        let mut best = None;
        let mut score = 0.;
        for y in start.y..end.y {
            for x in start.x..end.x {
                let at = Vec2::new(x as f32, y as f32);
                let (p, opacity) = self.source(at);
                let size = (at + Vec2::ONE).min(hi) - at.max(lo);
                self.quad.taps(p, |xy, weight| {
                    let slot = xy[1] * self.quad.tile[1] + xy[0];
                    if let Some(&alpha) = self.rgba.get(slot as usize * 4 + 3) {
                        let coverage = weight * f32::from(alpha) * opacity * size.x * size.y;
                        if coverage > score {
                            best = Some(xy);
                            score = coverage;
                        }
                    }
                });
            }
        }
        best
    }

    fn covers(&self, pixel: Vec2, step: Vec2) -> bool {
        if step == Vec2::ONE {
            return pixel.cmpge(self.start).all()
                && pixel.cmplt(self.end).all()
                && self.alpha(pixel) >= 0.5;
        }
        // Match reduce() in layers.wgsl. A downsampled pixel can include a
        // visible part even when its centre falls in a transparent hole.
        let lo = pixel * step;
        let hi = (pixel + Vec2::ONE) * step;
        let start = lo.max(self.start).floor().as_uvec2();
        let end = hi.min(self.end).ceil().max(Vec2::ZERO).as_uvec2();
        if start.cmpge(end).any() {
            return false;
        }
        let mut alpha = 0.;
        let threshold = 0.5 * step.x * step.y;
        for y in start.y..end.y {
            for x in start.x..end.x {
                let at = Vec2::new(x as f32, y as f32);
                let weight = (at + Vec2::ONE).min(hi) - at.max(lo);
                alpha += self.alpha(at) * weight.x * weight.y;
                if alpha >= threshold {
                    return true;
                }
            }
        }
        false
    }
}
