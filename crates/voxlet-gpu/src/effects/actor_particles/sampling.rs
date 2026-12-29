use super::Replaced;
use crate::{
    morph::{self, WorldMorphPoint},
    types::{BrickFramePoolMeta, CardPoolMeta, IDENTITY_UV},
};
use glam::Vec3;
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::{ActorParticleFrame, SimFrameSnapshot};

// Retain the source address through alpha rejection. Otherwise a blink at
// the top of a sprite would change every subsequent particle's trajectory.
pub(super) struct Sample {
    pub pos: Vec3,
    pub size: f32,
    pub rgba: [u8; 4],
    pub address: usize,
}

impl Sample {
    fn from_surface((address, point): (usize, WorldMorphPoint)) -> Self {
        Self {
            pos: Vec3::from_array(point.pos),
            size: point.size,
            rgba: point.rgba,
            address,
        }
    }
}

pub(crate) struct Sources<'a> {
    pub bundle: &'a VoxletWorldBundle,
    pub snapshot: &'a SimFrameSnapshot,
    pub bricks: &'a [Vec<BrickFramePoolMeta>],
    pub cards: &'a mut [CardPoolMeta],
    pub live: bool,
    pub frustum: &'a crate::camera_uniform::FrustumBasis,
}

impl Sources<'_> {
    pub(super) fn collect(
        &mut self,
        cue: &ActorParticleFrame,
        (right, up, forward): (Vec3, Vec3, Vec3),
        budget: usize,
        replaced: &mut Replaced,
        out: &mut Vec<Sample>,
    ) {
        let frame = self.snapshot;
        let bundle = self.bundle;
        let parts = cue.cards.len() + cue.layers.len() + cue.surfels.len() + cue.bricks.len();
        // Reassign unused slots from small parts. Source geometry is suppressed
        // only if its own samples made it into this view's buffer.
        let mut remaining = parts;
        let mut share = |used: usize| {
            let count = (budget - used).div_ceil(remaining);
            remaining -= 1;
            count
        };
        for i in cue.cards.clone() {
            let cap = share(out.len());
            let Some(ci) = frame.card_instances.get(i) else {
                continue;
            };
            if cap == 0 || ci.backdrop.is_some() {
                continue;
            }
            let id = ci.card_index as usize;
            let Some(card) = bundle.cards.get(id) else {
                continue;
            };
            if self.live
                && self
                    .cards
                    .get(id)
                    .is_some_and(|m| m.uv_projection != IDENTITY_UV)
            {
                continue;
            }
            let (r, u, _) = morph::card_basis_vectors(ci, right, up, forward);
            let index = if ci.frame_blend < 0.5 {
                ci.prev_frame_index
            } else {
                ci.frame_index
            };
            let before = out.len();
            self.pixels(
                id,
                index as usize,
                cap,
                |x, y| {
                    ci.anchor_world
                        + r * ((x / card.width as f32 - card.pivot_uv[0]) * ci.size_voxels.x)
                        + u * ((1. - y / card.height as f32 - card.pivot_uv[1]) * ci.size_voxels.y)
                },
                out,
            );
            replaced.cards[i] = out.len() > before;
        }
        for i in cue.layers.clone() {
            let cap = share(out.len());
            let Some(layer) = frame.layer_instances.get(i) else {
                continue;
            };
            // Layer projections use the authored unsnapped camera, even below
            // the world navigation minimum. Keep the same screen footprint.
            let origin = self.frustum.snapped_target;
            let scale = self.frustum.half_h * 2. / frame.camera.ortho_height_voxels.max(0.0001);
            let before = out.len();
            self.pixels(
                layer.card_index,
                0,
                cap,
                |x, y| {
                    let offset = layer.tile_to_world.transform_point3(Vec3::new(x, y, 0.))
                        - frame.camera.target;
                    origin + (right * offset.dot(right) + up * offset.dot(up)) * scale
                },
                out,
            );
            replaced.layers[i] = out.len() > before;
        }
        for i in cue.surfels.clone() {
            let cap = share(out.len());
            let Some(inst) = frame.surfel_instances.get(i) else {
                continue;
            };
            if cap == 0
                || frame
                    .staging
                    .as_ref()
                    .and_then(|s| s.surfaces.get(&(inst.actor_index, inst.binding_index)))
                    .is_some_and(|(_, key)| key.progress < 1.)
            {
                continue;
            }
            let points = morph::sample_surfaces(
                self.bundle,
                std::slice::from_ref(inst),
                &frame.surfel_skin_matrices,
                &frame.surfel_morph_weights,
                cap,
                0.,
            );
            replaced.surfels[i] = !points.is_empty();
            out.extend(points.into_iter().enumerate().map(Sample::from_surface));
        }
        for i in cue.bricks.clone() {
            let cap = share(out.len());
            let Some(inst) = frame.brick_instances.get(i) else {
                continue;
            };
            if cap == 0 {
                continue;
            }
            let points = morph::extract_indexed_brick_points(
                self.bundle,
                std::slice::from_ref(inst),
                cap,
                self.bricks,
            );
            replaced.bricks[i] = !points.is_empty();
            out.extend(points.into_iter().enumerate().map(Sample::from_surface));
        }
    }

    fn pixels(
        &mut self,
        id: usize,
        frame: usize,
        cap: usize,
        world: impl Fn(f32, f32) -> Vec3,
        out: &mut Vec<Sample>,
    ) {
        let Some(card) = self.bundle.cards.get(id) else {
            return;
        };
        let (w, h) = (card.width as usize, card.height as usize);
        if cap == 0 || w == 0 || h == 0 || card.frame_count() == 0 {
            return;
        }
        let frame = frame.min(card.frame_count() - 1);
        let mut decoder = self
            .cards
            .get_mut(id)
            .and_then(|pool| pool.accessor.as_mut())
            .map(|state| state.frames(card));
        let indices = decoder.as_mut().and_then(|d| d.decode_indices(frame));
        let rgba = card.rgba_frames.get(frame).map(|v| v.as_chunks::<4>().0);
        let color = |i: usize| {
            if card.is_indexed_palette() {
                card.card_palette.get(*indices?.get(i)? as usize).copied()
            } else if let Some(pixels) = rgba {
                pixels.get(i).copied()
            } else {
                let mat = *card.frames.get(frame)?.get(i)?;
                (mat != 0).then(|| self.bundle.palette.slot(mat).albedo_rgba)
            }
        };
        // A regular, centered grid avoids scanning or allocating a full HD
        // point cloud for one frame of a card sequence.
        let cols = ((cap as f64 * w as f64 / h as f64).sqrt() as usize).clamp(1, w.min(cap));
        let rows = h.min(cap / cols);
        let dx = w as f32 / cols as f32;
        let dy = h as f32 / rows as f32;
        let origin = world(0., 0.);
        let size = (world(dx, 0.) - origin)
            .length()
            .max((world(0., dy) - origin).length());
        for row in 0..rows {
            let y = (row as f32 + 0.5) * dy;
            for col in 0..cols {
                let x = (col as f32 + 0.5) * dx;
                let Some(rgba) = color(y as usize * w + x as usize) else {
                    continue;
                };
                if rgba[3] == 0 {
                    continue;
                }
                out.push(Sample {
                    pos: world(x, y),
                    size,
                    rgba,
                    address: row * cols + col,
                });
            }
        }
    }
}
