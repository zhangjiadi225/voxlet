use super::Replaced;
use crate::{
    layers::{Control, Projection},
    morph::{self, WorldMorphPoint},
    types::{BrickFramePoolMeta, CardPoolMeta, IDENTITY_UV},
};
use glam::{Vec2, Vec3};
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
        let layers = frame
            .layer_instances
            .get(cue.layers.clone())
            .unwrap_or_default();
        let painted = layers.iter().filter(|layer| !layer.mask_only).count();
        let parts = cue.cards.len() + painted + cue.surfels.len() + cue.bricks.len();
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
                None,
                |x, y| {
                    ci.anchor_world
                        + r * ((x / card.width as f32 - card.pivot_uv[0]) * ci.size_voxels.x)
                        + u * ((1. - y / card.height as f32 - card.pivot_uv[1]) * ci.size_voxels.y)
                },
                out,
            );
            replaced.cards[i] = out.len() > before;
        }
        let mut projection = None;
        for (index, layer) in layers.iter().enumerate() {
            if layer.mask_only {
                continue;
            }
            let i = cue.layers.start + index;
            let cap = share(out.len());
            // Sample the complete source pose before any particle replacements.
            let control = if layer.mask_bone.is_some() || layer.bend.is_some() {
                let projection = projection.get_or_insert_with(|| {
                    Projection::new(
                        frame.camera,
                        self.frustum.half_w / self.frustum.half_h,
                        layers,
                        &[],
                    )
                });
                let Some((_, control)) = projection.project(layer, self.cards) else {
                    continue;
                };
                control
            } else {
                None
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
                control.as_ref(),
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
        control: Option<&Control>,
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
        let mask = if let Some(control) = control {
            let Some(rgba) = control.mask_pixels(self.bundle) else {
                return;
            };
            rgba
        } else {
            &[]
        };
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
                let Some(mut rgba) = color(y as usize * w + x as usize) else {
                    continue;
                };
                let (x, y) = if let Some(control) = control {
                    let p = control.deform(Vec2::new(x, y), Vec2::new(w as f32, h as f32));
                    rgba[3] = (rgba[3] as f32 * control.opacity(mask, p)).round() as u8;
                    (p.x, p.y)
                } else {
                    (x, y)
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

#[cfg(test)]
#[test]
fn particle_sources_follow_bent_layer_opacity_without_emitting_mask_only_art() {
    use crate::{
        camera_uniform::compute_camera_frustum, tests::make_card_test_bundle, VoxletGpuRenderer,
    };
    use glam::Mat4;
    use voxlet_format::{LayerSampling, ParticleMotion};
    use voxlet_sim::{layers::EvaluatedLayer, VoxletSimulation};

    let mut bundle = make_card_test_bundle();
    let mut mask = bundle.cards[0].clone();
    mask.id = "mask".into();
    for (i, pixel) in mask.rgba_frames[0]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        pixel.copy_from_slice(&[0, 0, 255, if i % 16 < 8 { 128 } else { 0 }]);
    }
    bundle.cards.push(mask);
    for pixel in bundle.cards[0].rgba_frames[0]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
    {
        pixel.copy_from_slice(&[255, 0, 0, 128]);
    }
    let mut frame = VoxletSimulation::new(bundle.clone()).step(0.);
    frame.camera.target = Vec3::ZERO;
    frame.camera.pitch_rad = 0.;
    frame.camera.yaw_rad = 0.;
    frame.camera.ortho_height_voxels = 16.;
    let paint = EvaluatedLayer {
        actor_index: 0,
        bone_index: 0,
        card_index: 0,
        pixels_per_voxel: 1.,
        frame: 0,
        sampling: LayerSampling::Nearest,
        mask_bone: Some(1),
        mask_only: false,
        bend: Some([2., 0.]),
        tile_to_world: Mat4::from_cols(
            Vec3::X.extend(0.),
            (-Vec3::Z).extend(0.),
            Vec3::Y.extend(0.),
            Vec3::new(-8., 0., 8.).extend(1.),
        ),
    };
    frame.layer_instances = vec![
        paint,
        EvaluatedLayer {
            bone_index: 1,
            card_index: 1,
            mask_bone: None,
            mask_only: true,
            bend: None,
            ..paint
        },
    ];
    let cue = ActorParticleFrame {
        actor_index: 0,
        motion: ParticleMotion::Ripple,
        progress: 0.5,
        cards: 0..0,
        bricks: 0..0,
        surfels: 0..0,
        layers: 0..2,
    };
    let mut pool =
        VoxletGpuRenderer::prepare_voxel_pool(&bundle, &wgpu::Limits::default(), 0).unwrap();
    let frustum = compute_camera_frustum(&bundle, &frame, 16, 16, 0);
    let mut replaced = Replaced::new(&frame);
    let mut samples = vec![];
    Sources {
        bundle: &bundle,
        snapshot: &frame,
        bricks: &[],
        cards: &mut pool.card_frame_offsets,
        live: true,
        frustum: &frustum,
    }
    .collect(
        &cue,
        morph::camera_basis_from_state(frame.camera),
        256,
        &mut replaced,
        &mut samples,
    );
    assert_eq!(replaced.layers, [true, false]);
    assert!(samples.iter().all(|s| s.rgba == [255, 0, 0, 64]));
    let moved = samples.iter().find(|s| s.address == 7 * 16 + 5).unwrap();
    assert_eq!(moved.pos, Vec3::new(-1.125, 0., 0.5));
    // A point originally in the window moved beyond its right edge.
    assert!(!samples.iter().any(|s| s.address == 7 * 16 + 7));
}
