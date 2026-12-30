//! Validate storage limits and stage the whole bundle before replacing live GPU bindings.

pub(crate) mod grid;
use crate::surfel_rt::SurfaceUpload;
use bytemuck::Zeroable;
use std::collections::HashMap;
use voxlet_format::{
    CardFacing, IndexedDeltaAccessor, PixelCardAsset, VoxletWorldBundle, CHUNK_SIDE,
};
use wgpu::util::DeviceExt;

use crate::types::{
    rgba8_to_f32, BrickFramePoolMeta, CardPoolMeta, GpuChunkMesh, GpuMaterialSlot, GpuPointLight,
    SurfaceMask, INDEXED_CARD_PAGE_SLOTS,
};
use crate::{effects, mesher::greedy_mesh_chunk, types, GpuError, VoxletGpuRenderer};

fn paged_stride(card: &PixelCardAsset, threshold: u64) -> Option<u64> {
    let pixels = u64::from(card.width) * u64::from(card.height);
    let count = card.frame_count();
    (card.is_indexed_palette()
        && count > INDEXED_CARD_PAGE_SLOTS
        && pixels.saturating_mul(count as u64) > threshold)
        .then(|| pixels.next_multiple_of(4))
}

/// CPU staging data. A failed preparation leaves all live offsets, caches and GPU bindings intact.
pub(super) struct VoxelPoolUpload {
    pub(super) pool_bytes: Vec<u8>,
    pub(super) brick_frame_offsets: Vec<Vec<BrickFramePoolMeta>>,
    pub(super) card_frame_offsets: Vec<CardPoolMeta>,
}

impl VoxletGpuRenderer {
    pub(super) fn prepare_voxel_pool(
        bundle: &VoxletWorldBundle,
        limits: &wgpu::Limits,
        indexed_card_resident_threshold: u64,
    ) -> Result<VoxelPoolUpload, GpuError> {
        let limit = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        let check_size = |bytes: u64| {
            if bytes > limit {
                Err(GpuError::PoolTooLarge { bytes, limit })
            } else {
                Ok(())
            }
        };

        // Size the padded pool in u64 before allocating, including on 32-bit WebAssembly.
        // This also avoids reallocating an entire animation to append alignment bytes.
        let mut bytes = 0u64;
        let mut sparse_masks = Vec::new();
        for brick in &bundle.bricks {
            let dense_bytes = brick.dims.map(u64::from).into_iter().product::<u64>();
            for frame in &brick.frames {
                if let Some(sparse) = &frame.sparse_surface {
                    bytes = bytes.next_multiple_of(4) + sparse.macro_cells.len() as u64 * 4;
                    check_size(bytes)?;
                    let mut masks = Vec::with_capacity(sparse.blocks.len());
                    for block in &sparse.blocks {
                        let mask = SurfaceMask::new(block);
                        bytes += u64::from(mask.word_len()) * 4;
                        check_size(bytes)?;
                        masks.push(mask);
                    }
                    sparse_masks.push(masks);
                } else {
                    bytes += dense_bytes;
                }
                check_size(bytes)?;
            }
        }
        let mut grids = Vec::with_capacity(bundle.cards.len());
        for card in &bundle.cards {
            let aligned = bytes.next_multiple_of(4);
            let grid = grid::SparseGrid::plan(card, aligned, limit);
            let sparse = grid.as_ref().map(grid::SparseGrid::bytes);
            grids.push(grid);
            if let Some(size) = sparse {
                bytes = aligned + size;
                check_size(bytes)?;
                continue;
            }
            let mut stride = u64::from(card.width) * u64::from(card.height);
            if card.is_true_color() {
                bytes = bytes.next_multiple_of(4);
                if card.is_indexed_palette() {
                    bytes += 256 * 4;
                } else {
                    stride *= 4;
                }
            }
            let frames_size = match paged_stride(card, indexed_card_resident_threshold) {
                Some(slot) => slot * INDEXED_CARD_PAGE_SLOTS as u64,
                None => stride.saturating_mul(card.frame_count() as u64),
            };
            bytes = bytes.saturating_add(frames_size);
            check_size(bytes)?;
        }
        let padded = if bytes == 0 {
            16
        } else {
            bytes.next_multiple_of(4)
        };
        check_size(padded)?;
        let pool_size = padded as usize;
        let mut pool_bytes = Vec::with_capacity(pool_size);
        let align_pool_u32 = |buf: &mut Vec<u8>| -> u32 {
            let rem = buf.len() & 3;
            if rem != 0 {
                buf.resize(buf.len() + (4 - rem), 0);
            }
            (buf.len() >> 2) as u32
        };

        let mut sparse_masks = sparse_masks.into_iter();
        let mut brick_frame_offsets = Vec::with_capacity(bundle.bricks.len());
        for brick in &bundle.bricks {
            let mut metas = Vec::with_capacity(brick.frames.len());
            for frame in &brick.frames {
                if let Some(sparse) = &frame.sparse_surface {
                    let word_off = align_pool_u32(&mut pool_bytes);
                    let masks = sparse_masks.next().unwrap();
                    let mut offset = 0;
                    let entries: Vec<_> = masks
                        .iter()
                        .map(|mask| {
                            let len = mask.word_len();
                            let entry = if len == 1024 {
                                offset | 0x8000_0000
                            } else {
                                offset
                            };
                            offset += len;
                            entry
                        })
                        .collect();
                    for &cell in &sparse.macro_cells {
                        let entry = entries.get(cell as usize).copied().unwrap_or(u32::MAX);
                        pool_bytes.extend_from_slice(&entry.to_le_bytes());
                    }
                    for (block, mask) in sparse.blocks.iter().zip(&masks) {
                        mask.append(block, &mut pool_bytes);
                    }
                    metas.push(BrickFramePoolMeta {
                        masks,
                        offset_or_word: word_off,
                        is_sparse_surface: true,
                        grid_dims: sparse.grid_dims,
                    });
                } else {
                    let expected = brick.voxel_len();
                    let off = pool_bytes.len() as u32;
                    if frame.voxels.len() >= expected {
                        pool_bytes.extend_from_slice(&frame.voxels[..expected]);
                    } else {
                        pool_bytes.extend_from_slice(&frame.voxels);
                        pool_bytes.resize(off as usize + expected, 0);
                    }
                    metas.push(BrickFramePoolMeta {
                        masks: Vec::new(),
                        offset_or_word: off,
                        is_sparse_surface: false,
                        grid_dims: [0, 0, 0],
                    });
                }
            }
            brick_frame_offsets.push(metas);
        }

        let mut card_frame_offsets = Vec::with_capacity(bundle.cards.len());
        for (card, grid) in bundle.cards.iter().zip(grids) {
            let mut accessor = None;
            let mut pages = None;
            let facing_base = match card.facing {
                CardFacing::CameraBillboardYaw => 0u32,
                CardFacing::FixedPlane => 1u32,
                CardFacing::HangingBanner => 2u32,
            };
            let (facing_code, palette_word_offset, offsets) = if let Some(grid) = grid {
                align_pool_u32(&mut pool_bytes);
                let encoding = if card.is_true_color() { 128 } else { 0 };
                (
                    facing_base | encoding,
                    grid::SPARSE,
                    grid.append(card, &mut pool_bytes),
                )
            } else if card.is_indexed_palette() {
                let palette_word_off = align_pool_u32(&mut pool_bytes);
                for i in 0..256usize {
                    let rgba = card.card_palette.get(i).copied().unwrap_or([0, 0, 0, 0]);
                    pool_bytes.extend_from_slice(&rgba);
                }
                let mut offsets = Vec::new();
                if let Some(slot) = paged_stride(card, indexed_card_resident_threshold) {
                    for _ in 0..INDEXED_CARD_PAGE_SLOTS {
                        offsets.push(pool_bytes.len() as u32);
                        pool_bytes.resize(pool_bytes.len() + slot as usize, 0);
                    }
                    pages = Some(Default::default());
                    accessor = IndexedDeltaAccessor::new(card);
                } else {
                    offsets.reserve(card.frame_count());
                    accessor = IndexedDeltaAccessor::with_frame_sink(card, |plane| {
                        offsets.push(pool_bytes.len() as u32);
                        pool_bytes.extend_from_slice(plane);
                    });
                }
                (facing_base | 64u32, palette_word_off, offsets)
            } else if !card.rgba_frames.is_empty() {
                let expected_bytes = (card.width as usize) * (card.height as usize) * 4;
                let mut offsets = Vec::with_capacity(card.rgba_frames.len());
                for frame in &card.rgba_frames {
                    let word_off = align_pool_u32(&mut pool_bytes);
                    offsets.push(word_off);
                    if frame.len() >= expected_bytes {
                        pool_bytes.extend_from_slice(&frame[..expected_bytes]);
                    } else {
                        pool_bytes.extend_from_slice(frame);
                        pool_bytes.resize((word_off as usize * 4) + expected_bytes, 0);
                    }
                }
                (facing_base | 128u32, 0u32, offsets)
            } else {
                let expected = (card.width as usize) * (card.height as usize);
                let mut offsets = Vec::with_capacity(card.frames.len());
                for frame in &card.frames {
                    let off = pool_bytes.len() as u32;
                    offsets.push(off);
                    if frame.len() >= expected {
                        pool_bytes.extend_from_slice(&frame[..expected]);
                    } else {
                        pool_bytes.extend_from_slice(frame);
                        pool_bytes.resize(off as usize + expected, 0);
                    }
                }
                (facing_base, 0u32, offsets)
            };
            card_frame_offsets.push(CardPoolMeta {
                card_id: card.id.clone(),
                uv_projection: types::IDENTITY_UV,
                pages,
                accessor,
                width: card.width as u32,
                height: card.height as u32,
                pivot_uv: card.pivot_uv,
                facing_code,
                palette_word_offset,
                frame_offsets: offsets,
            });
        }

        if pool_bytes.is_empty() {
            pool_bytes.resize(16, 0);
        } else {
            align_pool_u32(&mut pool_bytes);
        }
        check_size(pool_bytes.len() as u64)?;
        debug_assert_eq!(pool_bytes.len(), pool_size);

        Ok(VoxelPoolUpload {
            pool_bytes,
            brick_frame_offsets,
            card_frame_offsets,
        })
    }

    /// Legacy logging-only API. On rejection the renderer still holds the previous world.
    #[deprecated(note = "Use try_upload_bundle and switch the simulation only on success")]
    pub fn upload_bundle(&mut self, bundle: &VoxletWorldBundle) {
        if let Err(err) = self.try_upload_bundle(bundle) {
            log::error!("failed to upload Voxlet bundle: {err}");
        }
    }

    /// Validate the padded storage binding before publishing offsets or touching GPU state.
    pub fn try_upload_bundle(&mut self, bundle: &VoxletWorldBundle) -> Result<(), GpuError> {
        self.upload(bundle, false).map(|_| ())
    }

    /// Return the number of unchanged particle assets whose GPU buffers survived.
    pub fn try_upload_editable(&mut self, bundle: &VoxletWorldBundle) -> Result<usize, GpuError> {
        self.try_upload_editable_report(bundle).map(|s| s.unchanged)
    }

    /// Includes incremental writes to changed point buffers, excluding other resource classes.
    pub fn try_upload_editable_report(
        &mut self,
        bundle: &VoxletWorldBundle,
    ) -> Result<SurfaceUpload, GpuError> {
        self.upload(bundle, true)
    }

    fn upload(
        &mut self,
        bundle: &VoxletWorldBundle,
        editable: bool,
    ) -> Result<SurfaceUpload, GpuError> {
        let limits = self.device.limits();
        let limit = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        for asset in &bundle.surfels {
            let points = asset.points.len() as u64;
            let morph = asset.morph_table.as_ref().map_or(0, |table| {
                points * 8
                    + table
                        .targets
                        .iter()
                        .map(|t| t.deltas.len() as u64 * 32)
                        .sum::<u64>()
            });
            let bytes = (points * 16).max(morph);
            if bytes > limit {
                return Err(GpuError::SurfaceTooLarge { bytes, limit });
            }
        }
        let VoxelPoolUpload {
            pool_bytes,
            brick_frame_offsets,
            card_frame_offsets,
        } = Self::prepare_voxel_pool(
            bundle,
            &self.device.limits(),
            self.indexed_card_resident_threshold,
        )?;
        self.brick_frame_offsets = brick_frame_offsets;
        self.card_frame_offsets = card_frame_offsets;
        self.layers = None;
        self.submitted_layers = None;
        self.view_effects = None;
        self.timeline = effects::EffectTimeline::default();
        self.post = None;
        self.submitted_post = effects::post::PostState::default();
        self.morph_cache.clear();
        self.shatter_cache.clear();
        if let Some(renderer) = &mut self.actor_particles {
            renderer.clear_sources();
        }
        let mut gpu_pal = vec![GpuMaterialSlot::zeroed(); 256];
        for (i, slot) in bundle.palette.slots.iter().take(256).enumerate() {
            gpu_pal[i] = GpuMaterialSlot {
                day_rgba: rgba8_to_f32(slot.albedo_rgba),
                night_rgba: rgba8_to_f32(slot.night_rgba),
                params: [
                    slot.emissive as f32 / 255.0,
                    slot.roughness as f32 / 255.0,
                    slot.wind_weight as f32 / 255.0,
                    slot.kind as u8 as f32,
                ],
            };
        }
        self.queue
            .write_buffer(&self.palette_sbuf, 0, bytemuck::cast_slice(&gpu_pal));

        let mut gpu_lights = vec![GpuPointLight::zeroed(); 256];
        let l_cnt = bundle.environment.lights.len().min(256);
        for (i, l) in bundle.environment.lights.iter().take(256).enumerate() {
            gpu_lights[i] = GpuPointLight {
                pos_radius: [
                    l.position[0],
                    l.position[1],
                    l.position[2],
                    l.radius.max(1.0),
                ],
                color_intensity: [l.color_rgb[0], l.color_rgb[1], l.color_rgb[2], l.intensity],
            };
        }
        self.light_count = l_cnt as u32;
        self.queue
            .write_buffer(&self.lights_sbuf, 0, bytemuck::cast_slice(&gpu_lights));
        self.voxel_pool_sbuf = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("voxlet-voxel-pool-sbuf"),
                contents: &pool_bytes,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });

        drop(pool_bytes);
        self.scene_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-scene-bg"),
            layout: &self.scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.cam_ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.palette_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.voxel_pool_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.lights_sbuf.as_entire_binding(),
                },
            ],
        });

        let mut unpacked_map: HashMap<[i32; 3], Vec<u8>> =
            HashMap::with_capacity(bundle.chunks.len());
        for ch in &bundle.chunks {
            if ch.occupancy_mask != 0 {
                unpacked_map.insert(ch.coord, ch.unpack_dense());
            }
        }

        self.chunk_meshes.clear();
        for ch in &bundle.chunks {
            let meshed = greedy_mesh_chunk(ch, &bundle.palette, |wx, wy, wz| {
                let cx = wx.div_euclid(CHUNK_SIDE as i32);
                let cy = wy.div_euclid(CHUNK_SIDE as i32);
                let cz = wz.div_euclid(CHUNK_SIDE as i32);
                let Some(dense) = unpacked_map.get(&[cx, cy, cz]) else {
                    return 0;
                };
                let lx = wx.rem_euclid(CHUNK_SIDE as i32) as usize;
                let ly = wy.rem_euclid(CHUNK_SIDE as i32) as usize;
                let lz = wz.rem_euclid(CHUNK_SIDE as i32) as usize;
                dense[(lz * CHUNK_SIDE + ly) * CHUNK_SIDE + lx]
            });

            if let Some(m) = meshed {
                let vbuf = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("voxlet-chunk-vbuf"),
                        contents: bytemuck::cast_slice(&m.vertices),
                        usage: wgpu::BufferUsages::VERTEX,
                    });
                let ibuf = self
                    .device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("voxlet-chunk-ibuf"),
                        contents: bytemuck::cast_slice(&m.indices),
                        usage: wgpu::BufferUsages::INDEX,
                    });
                self.chunk_meshes.push(GpuChunkMesh {
                    aabb_min: m.aabb_min,
                    aabb_max: m.aabb_max,
                    vertex_buf: vbuf,
                    index_buf: ibuf,
                    index_count: m.indices.len() as u32,
                });
            }
        }
        self.brick_shatter_cache = None;
        let reused = self
            .surfel_state
            .upload_surfels(&self.device, &self.queue, bundle, editable);
        self.last_render = None;
        if bundle.surfels.is_empty() {
            // Also release these on same-size 3D -> 2D switches. Submitted
            // commands retain their own references until they finish.
            if let Some(targets) = &mut self.targets {
                targets.ewa = None;
            }
            self.surfel_state.release_scratch();
        }
        self.persistent = None;
        Ok(reused)
    }
}
