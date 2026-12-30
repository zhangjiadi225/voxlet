//! Optional live drawing controls. The ordinary shader still consumes only
//! 48 bytes per quad. Controlled draws index a second, sparse buffer.
use super::{CardPoolMeta, Quad};
use glam::{Mat2, Vec2, Vec3};
use std::collections::HashMap;
use voxlet_format::{LayerSampling, VoxletWorldBundle};
use voxlet_sim::{layers::EvaluatedLayer, CameraState};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Control {
    // Consumer tile -> mask tile. Zero width indicates a bend without a mask.
    mask: Quad,
    bend: [f32; 2],
    mask_card: u32,
    _pad: u32,
}

pub(crate) struct Projection<'a> {
    target: Vec3,
    right: Vec3,
    up: Vec3,
    layers: &'a [EvaluatedLayer],
    hidden: &'a [bool],
    // Resolve by identity, never by drawing order. Only built for a masked draw.
    masks: Option<HashMap<(usize, usize), &'a EvaluatedLayer>>,
}

impl<'a> Projection<'a> {
    pub(crate) fn new(
        camera: CameraState,
        aspect: f32,
        layers: &'a [EvaluatedLayer],
        hidden: &'a [bool],
    ) -> Self {
        let (target, right, up, _, _, _) = camera.ortho_basis(aspect);
        // The authored drawing may be smaller than the navigation minimum.
        let half_h = camera.ortho_height_voxels * 0.5;
        Self {
            target,
            right: right / (half_h * aspect),
            up: up / half_h,
            layers,
            hidden,
            masks: None,
        }
    }

    fn quad(&self, draw: &EvaluatedLayer, cards: &[CardPoolMeta]) -> Option<Quad> {
        let card = cards.get(draw.card_index)?;
        let mat = draw.tile_to_world;
        let row = |axis: Vec3| {
            [
                mat.x_axis.truncate().dot(axis),
                mat.y_axis.truncate().dot(axis),
                (mat.w_axis.truncate() - self.target).dot(axis),
                0.,
            ]
        };
        Some(Quad {
            x: row(self.right),
            y: row(self.up),
            tile: [
                *card.frame_offsets.first()?
                    | (card.palette_word_offset & crate::upload::grid::SPARSE),
                card.width,
                card.height,
                u32::from(draw.sampling == LayerSampling::Linear),
            ],
        })
    }

    pub(crate) fn project(
        &mut self,
        draw: &EvaluatedLayer,
        cards: &[CardPoolMeta],
    ) -> Option<(Quad, Option<Control>)> {
        if draw.mask_only {
            return None;
        }
        let quad = self.quad(draw, cards)?;
        let bend = Vec2::from_array(draw.bend.unwrap_or_default());
        if draw.mask_bone.is_none() && bend == Vec2::ZERO {
            return Some((quad, None));
        }
        quad.inverse()?;
        let size = quad.size();
        let center = size * 0.5 + bend;
        // Recheck after f32 addition: a centre rounded onto a rim folds a cell.
        if !center.cmpgt(Vec2::ZERO).all() || !center.cmplt(size).all() {
            return None;
        }
        let mut control = Control {
            mask: bytemuck::Zeroable::zeroed(),
            bend: bend.to_array(),
            mask_card: 0,
            _pad: 0,
        };
        if let Some(bone) = draw.mask_bone {
            let by_bone = self.masks.get_or_insert_with(|| {
                self.layers
                    .iter()
                    .enumerate()
                    .filter(|(i, layer)| {
                        self.hidden.get(*i) != Some(&true)
                            && layer.mask_bone.is_none()
                            && layer.bend.is_none()
                    })
                    .map(|(_, layer)| ((layer.actor_index, layer.bone_index), layer))
                    .collect()
            });
            let mask = *by_bone.get(&(draw.actor_index, usize::from(bone)))?;
            let source = self.quad(mask, cards)?;
            let inverse = source.inverse()?;
            let basis = inverse * quad.basis();
            let origin = inverse * (quad.origin() - source.origin());
            if !basis.is_finite() || !origin.is_finite() {
                return None;
            }
            control.mask = Quad {
                x: [basis.x_axis.x, basis.y_axis.x, origin.x, 0.],
                y: [basis.x_axis.y, basis.y_axis.y, origin.y, 0.],
                tile: source.tile,
            };
            control.mask_card = u32::try_from(mask.card_index).ok()?;
        }
        Some((quad, Some(control)))
    }
}

impl Quad {
    pub(crate) fn size(&self) -> Vec2 {
        Vec2::new(self.tile[1] as f32, self.tile[2] as f32)
    }

    pub(super) fn basis(&self) -> Mat2 {
        Mat2::from_cols(
            Vec2::new(self.x[0], self.y[0]),
            Vec2::new(self.x[1], self.y[1]),
        )
    }

    pub(super) fn origin(&self) -> Vec2 {
        Vec2::new(self.x[2], self.y[2])
    }

    pub(super) fn inverse(&self) -> Option<Mat2> {
        let basis = self.basis();
        let det = basis.determinant();
        if !det.is_finite() || det == 0. || !self.origin().is_finite() {
            return None;
        }
        let inverse = basis.inverse();
        inverse.is_finite().then_some(inverse)
    }
}

impl Control {
    pub(super) fn linear_mask(&self) -> bool {
        self.mask.tile[3] != 0
    }

    pub(crate) fn mask_pixels<'a>(&self, bundle: &'a VoxletWorldBundle) -> Option<&'a [u8]> {
        if self.mask.tile[1] == 0 {
            Some(&[])
        } else {
            Some(
                bundle
                    .cards
                    .get(self.mask_card as usize)?
                    .rgba_frames
                    .first()?,
            )
        }
    }

    pub(crate) fn opacity(&self, rgba: &[u8], p: Vec2) -> f32 {
        if self.mask.tile[1] == 0 {
            return 1.;
        }
        self.mask
            .alpha(rgba, self.mask.basis() * p + self.mask.origin())
            / 255.
    }

    // A 3x3 grid with eight fixed rim vertices forms a triangle fan. The
    // barycentric weight of its common centre is zero on the rim (and outside
    // in the transparent filter border). Shared edges have one exact mapping.
    fn weight(p: Vec2, size: Vec2, center: Vec2) -> f32 {
        (p / center)
            .min((size - p) / (size - center))
            .min_element()
            .clamp(0., 1.)
    }

    pub(crate) fn deform(&self, p: Vec2, size: Vec2) -> Vec2 {
        p + Vec2::from_array(self.bend) * Self::weight(p, size, size * 0.5)
    }

    pub(super) fn unbend(&self, p: Vec2, size: Vec2) -> Vec2 {
        let bend = Vec2::from_array(self.bend);
        p - bend * Self::weight(p, size, size * 0.5 + bend)
    }
}

impl Quad {
    pub(super) fn taps(&self, p: Vec2, mut emit: impl FnMut([u32; 2], f32)) {
        let [_, width, height, linear] = self.tile;
        if !p.is_finite()
            || p.min_element() <= -0.5
            || p.x >= width as f32 + 0.5
            || p.y >= height as f32 + 0.5
        {
            return;
        }
        let mut tap = |x: i32, y: i32, weight| {
            if x >= 0 && y >= 0 && (x as u32) < width && (y as u32) < height {
                emit([x as u32, y as u32], weight);
            }
        };
        let uv = p - 0.5;
        if linear & 1 == 0 || (uv - uv.round()).abs().max_element() < 0.001 {
            let xy = p.floor().as_ivec2();
            tap(xy.x, xy.y, 1.);
        } else {
            let base = uv.floor();
            let a = base.as_ivec2();
            let f = uv - base;
            tap(a.x, a.y, (1. - f.x) * (1. - f.y));
            tap(a.x + 1, a.y, f.x * (1. - f.y));
            tap(a.x, a.y + 1, (1. - f.x) * f.y);
            tap(a.x + 1, a.y + 1, f.x * f.y);
        }
    }

    /// Equivalent to paint() in layers.wgsl, in byte alpha units.
    pub(super) fn alpha(&self, rgba: &[u8], p: Vec2) -> f32 {
        let mut alpha = 0.;
        self.taps(p, |[x, y], weight| {
            let i = y as usize * self.tile[1] as usize + x as usize;
            alpha += f32::from(rgba.get(i * 4 + 3).copied().unwrap_or_default()) * weight;
        });
        alpha
    }
}
