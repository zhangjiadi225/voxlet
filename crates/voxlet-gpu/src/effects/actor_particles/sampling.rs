//! Resolve source addresses before suppressing any draws. Surface points remain
//! in their original buffers. Cards and bricks cache a local grid / shell, never
//! a posed snapshot. A second actor can reuse the same prototype in this draw.
use super::Replaced;
use crate::{
    layers::{Control, Projection},
    morph,
    surfel_rt::{Sampling, SurfelRendererState},
    types::{BrickFramePoolMeta, CardPoolMeta, SurfelDrawUniformGpu, IDENTITY_UV},
    CardBufferCache, CARD_CACHE_BYTES,
};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3, Vec4};
use voxlet_format::{
    grid::{GridColor, GridFrame},
    VoxletWorldBundle,
};
use voxlet_sim::{ActorParticleFrame, SimFrameSnapshot};

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Prototype {
    Grid {
        card: usize,
        frame: usize,
        cells: [usize; 2],
        control: Option<[u32; 16]>,
    },
    Shell {
        brick: u32,
        frame: u32,
        dims: [u16; 3],
        pivot: [u32; 3],
        remap: [[u8; 4]; 2],
        cap: usize,
    },
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LocalSample {
    pos: [f32; 3],
    size: f32,
    color: u32,
    address: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Placement {
    world: [[f32; 4]; 4],
    size_pivot: [f32; 4],
    target_scale: [f32; 4],
    origin_size: [f32; 4],
    // Geometry (0 brick, 1 card, 2 layer), pool mode, frame and palette offsets.
    pool: [u32; 4],
    // First output lane, count, image width and height.
    pub(super) range: [u32; 4],
}

pub(super) enum Input {
    Surface(usize, SurfelDrawUniformGpu),
    Rigid(wgpu::Buffer, Placement),
}

pub(super) struct Inputs {
    cache: CardBufferCache<Prototype>,
    pub parts: Vec<Input>,
    pub count: usize,
}

impl Inputs {
    pub fn new() -> Self {
        Self {
            cache: CardBufferCache::new(CARD_CACHE_BYTES),
            parts: Vec::new(),
            count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.parts.clear();
        self.count = 0;
    }

    pub fn clear_sources(&mut self) {
        self.clear();
        self.cache.clear();
    }

    fn rigid(
        &mut self,
        device: &wgpu::Device,
        key: Prototype,
        mut placement: Placement,
        build: impl FnOnce() -> Option<Vec<LocalSample>>,
    ) -> bool {
        let Some(samples) =
            self.cache
                .get_or_upload_with(device, key, wgpu::BufferUsages::STORAGE, build)
        else {
            return false;
        };
        placement.range[0] = self.count as u32;
        placement.range[1] = samples.pair_count;
        self.count += samples.pair_count as usize;
        self.parts.push(Input::Rigid(samples.buffer, placement));
        true
    }
}

pub(crate) struct Sources<'a> {
    pub cues: &'a [ActorParticleFrame],
    pub bundle: &'a VoxletWorldBundle,
    pub snapshot: &'a SimFrameSnapshot,
    pub surfaces: &'a SurfelRendererState,
    pub bricks: &'a [Vec<BrickFramePoolMeta>],
    pub cards: &'a mut [CardPoolMeta],
    pub live: bool,
    pub frustum: &'a crate::camera_uniform::FrustumBasis,
}

impl Sources<'_> {
    pub(super) fn collect(
        &mut self,
        device: &wgpu::Device,
        cue: &ActorParticleFrame,
        (right, up, forward): (Vec3, Vec3, Vec3),
        budget: usize,
        replaced: &mut Replaced,
        out: &mut Inputs,
    ) {
        let frame = self.snapshot;
        let bundle = self.bundle;
        let layers = frame
            .layer_instances
            .get(cue.layers.clone())
            .unwrap_or_default();
        let painted = layers.iter().filter(|layer| !layer.mask_only).count();
        // Reassign unused slots from small parts. Suppress source geometry only
        // when its own samples made it into this view's buffer.
        let mut remaining = cue.cards.len() + painted + cue.surfels.len() + cue.bricks.len();
        let end = out.count + budget;
        let mut share = |used: usize| {
            let count = (end - used).div_ceil(remaining);
            remaining -= 1;
            count
        };
        for i in cue.cards.clone() {
            let cap = share(out.count);
            let Some(ci) = frame.card_instances.get(i) else {
                continue;
            };
            let id = ci.card_index as usize;
            let Some(card) = bundle.cards.get(id) else {
                continue;
            };
            if cap == 0
                || ci.backdrop.is_some()
                || (self.live
                    && self
                        .cards
                        .get(id)
                        .is_some_and(|m| m.uv_projection != IDENTITY_UV))
            {
                continue;
            }
            let (r, u, _) = morph::card_basis_vectors(ci, right, up, forward);
            let index = if ci.frame_blend < 0.5 {
                ci.prev_frame_index
            } else {
                ci.frame_index
            };
            let mut placement = Placement {
                world: Mat4::from_cols(
                    r.extend(0.),
                    u.extend(0.),
                    Vec4::ZERO,
                    ci.anchor_world.extend(1.),
                )
                .to_cols_array_2d(),
                size_pivot: [
                    ci.size_voxels.x,
                    ci.size_voxels.y,
                    card.pivot_uv[0],
                    card.pivot_uv[1],
                ],
                ..Placement::zeroed()
            };
            placement.pool[0] = 1;
            replaced.cards[i] = self.grid(
                device,
                out,
                id,
                index as usize,
                cap,
                None,
                placement,
                |x, y| {
                    ci.anchor_world
                        + r * ((x / card.width as f32 - card.pivot_uv[0]) * ci.size_voxels.x)
                        + u * ((1. - y / card.height as f32 - card.pivot_uv[1]) * ci.size_voxels.y)
                },
            );
        }
        let mut projection = None;
        for (index, layer) in layers.iter().enumerate() {
            if layer.mask_only {
                continue;
            }
            let i = cue.layers.start + index;
            let cap = share(out.count);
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
            // Project from the authored unsnapped camera even below its navigation minimum.
            let origin = self.frustum.snapped_target;
            let scale = self.frustum.half_h * 2. / frame.camera.ortho_height_voxels.max(0.0001);
            let placement = Placement {
                world: layer.tile_to_world.to_cols_array_2d(),
                target_scale: frame.camera.target.extend(scale).to_array(),
                origin_size: origin.extend(0.).to_array(),
                pool: [2, 0, 0, 0],
                ..Placement::zeroed()
            };
            replaced.layers[i] = self.grid(
                device,
                out,
                layer.card_index,
                0,
                cap,
                control.as_ref(),
                placement,
                |x, y| {
                    let offset = layer.tile_to_world.transform_point3(Vec3::new(x, y, 0.))
                        - frame.camera.target;
                    origin + (right * offset.dot(right) + up * offset.dot(up)) * scale
                },
            );
        }
        for i in cue.surfels.clone() {
            let cap = share(out.count);
            let Some(inst) = frame.surfel_instances.get(i) else {
                continue;
            };
            let index = inst.surfel_index as usize;
            let Some(asset) = self.surfaces.assets.get(index) else {
                continue;
            };
            if cap == 0
                || asset.point_count == 0
                || inst.matrix_count == 0
                || (inst.is_skinned && !asset.is_skinned)
                || inst.matrix_offset.saturating_add(inst.matrix_count) as usize
                    > frame.surfel_skin_matrices.len()
                || inst
                    .morph_weight_offset
                    .saturating_add(inst.morph_weight_count) as usize
                    > frame.surfel_morph_weights.len()
                || frame
                    .staging
                    .as_ref()
                    .and_then(|s| s.surfaces.get(&(inst.actor_index, inst.binding_index)))
                    .is_some_and(|(_, key)| key.progress < 1.)
            {
                continue;
            }
            let plan = Sampling::new(&asset.lod_levels, asset.point_count, cap as u32);
            let uniform = asset.source_uniform(
                inst,
                plan,
                out.count as u32,
                &frame.surfel_morph_weights,
                self.surfaces.weight_prefix(),
            );
            out.parts.push(Input::Surface(index, uniform));
            out.count += plan.count as usize;
            replaced.surfels[i] = true;
        }
        for i in cue.bricks.clone() {
            let cap = share(out.count);
            let Some(inst) = frame.brick_instances.get(i) else {
                continue;
            };
            if cap == 0 {
                continue;
            }
            let key = Prototype::Shell {
                brick: inst.brick_index,
                frame: inst.frame_index,
                dims: inst.dims,
                pivot: inst.pivot.map(f32::to_bits),
                remap: [inst.remap_pair0, inst.remap_pair1],
                cap,
            };
            let mut placement = Placement {
                world: inst.world_from_local.to_cols_array_2d(),
                ..Placement::zeroed()
            };
            placement.origin_size[3] = inst.world_from_local.x_axis.truncate().length().max(0.05);
            replaced.bricks[i] = out.rigid(device, key, placement, || {
                let mut local = *inst;
                local.world_from_local = Mat4::IDENTITY;
                let points =
                    morph::extract_indexed_brick_points(bundle, &[local], cap, self.bricks);
                Some(
                    points
                        .into_iter()
                        .enumerate()
                        .map(|(i, point)| LocalSample {
                            pos: point.pos,
                            size: point.size,
                            color: u32::from_le_bytes(point.rgba),
                            address: i as u32,
                        })
                        .collect(),
                )
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn grid(
        &mut self,
        device: &wgpu::Device,
        out: &mut Inputs,
        id: usize,
        frame: usize,
        cap: usize,
        control: Option<&Control>,
        mut placement: Placement,
        world: impl Fn(f32, f32) -> Vec3,
    ) -> bool {
        let Some(card) = self.bundle.cards.get(id) else {
            return false;
        };
        let Some(meta) = self.cards.get_mut(id) else {
            return false;
        };
        let (w, h) = (card.width as usize, card.height as usize);
        if cap == 0 || w == 0 || h == 0 || card.frame_count() == 0 {
            return false;
        }
        let frame = frame.min(card.frame_count() - 1);
        let cols = ((cap as f64 * w as f64 / h as f64).sqrt() as usize).clamp(1, w.min(cap));
        let rows = h.min(cap / cols);
        let key = Prototype::Grid {
            card: id,
            frame,
            cells: [cols, rows],
            control: control.copied().map(bytemuck::cast),
        };
        // Resident cards reuse their pool words directly. A paged frame may
        // be evicted by a normal draw, and masks change source alpha.
        let resident = meta.pages.is_none() && control.is_none();
        if resident {
            placement.pool[1] = if card.is_indexed_palette() {
                2
            } else if card.is_true_color() {
                1
            } else {
                3
            };
            placement.pool[2] = meta.frame_offsets[frame];
            placement.pool[3] = meta.palette_word_offset;
        }
        let dx = w as f32 / cols as f32;
        let dy = h as f32 / rows as f32;
        let origin = world(0., 0.);
        placement.origin_size[3] = (world(dx, 0.) - origin)
            .length()
            .max((world(0., dy) - origin).length());
        placement.range[2..].copy_from_slice(&[w as u32, h as u32]);
        out.rigid(device, key, placement, || {
            let grid = GridFrame::new(card, frame, meta.accessor.as_mut())?;
            let mask = if let Some(control) = control {
                control.mask_pixels(self.bundle)?
            } else {
                &[]
            };
            let mut samples = Vec::new();
            for row in 0..rows {
                let y = (row as f32 + 0.5) * dy;
                for col in 0..cols {
                    let x = (col as f32 + 0.5) * dx;
                    let Some(id) = grid.id([x as u32, y as u32]) else {
                        continue;
                    };
                    let mut rgba = match grid.color(id) {
                        Some(GridColor::Rgba(rgba)) => rgba,
                        Some(GridColor::Material(slot)) if slot != 0 => {
                            self.bundle.palette.slot(slot).albedo_rgba
                        }
                        _ => continue,
                    };
                    let mut p = Vec2::new(x, y);
                    if let Some(control) = control {
                        p = control.deform(p, Vec2::new(w as f32, h as f32));
                        rgba[3] = (rgba[3] as f32 * control.opacity(mask, p)).round() as u8;
                    }
                    if rgba[3] == 0 {
                        continue;
                    }
                    samples.push(LocalSample {
                        pos: [p.x, p.y, 0.],
                        size: 1.,
                        color: if resident {
                            id
                        } else {
                            u32::from_le_bytes(rgba)
                        },
                        // Preserve the original sampled-grid seed through alpha rejection.
                        address: (row * cols + col) as u32,
                    });
                }
            }
            Some(samples)
        })
    }
}
