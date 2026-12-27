use super::Canvas;
use glam::{Mat4, Vec3};
use voxlet_format::{VoxletWorldBundle, CHUNK_SIDE, SUBBLOCK_SIDE, SURFACE_EMPTY_CELL};
use voxlet_sim::SimFrameSnapshot;

fn position(i: usize, w: usize, d: usize) -> Vec3 {
    Vec3::new((i % w) as f32, (i / w % d) as f32, (i / w / d) as f32)
}

impl Canvas {
    fn cube(&mut self, point: Vec3, transform: Mat4, color: [u8; 4]) -> Result<(), String> {
        if color[3] == 0 {
            return Ok(());
        }
        let p = transform.transform_point3(point + Vec3::splat(0.5));
        let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| transform.transform_vector3(v * 0.5));
        for i in 0..3 {
            let axis = axes[i];
            let facing = axis.dot(self.forward);
            if facing.abs() > 1e-6 {
                self.plane(
                    p - axis * facing.signum(),
                    axes[(i + 1) % 3],
                    axes[(i + 2) % 3],
                    |_| color,
                )?;
            }
        }
        Ok(())
    }

    pub(super) fn voxels(
        &mut self,
        world: &VoxletWorldBundle,
        frame: &SimFrameSnapshot,
    ) -> Result<(), String> {
        for chunk in &world.chunks {
            let base = Vec3::from(chunk.coord.map(|v| v as f32)) * CHUNK_SIDE as f32;
            if chunk.packed_subblocks.len()
                != chunk.occupancy_mask.count_ones() as usize * voxlet_format::SUBBLOCK_VOXELS
            {
                return Err("malformed world chunk".into());
            }
            for (i, slot) in chunk.unpack_dense().into_iter().enumerate() {
                if slot != 0 {
                    self.cube(
                        base + position(i, CHUNK_SIDE, CHUNK_SIDE),
                        Mat4::IDENTITY,
                        world.palette.slot(slot).albedo_rgba,
                    )?;
                }
            }
        }
        for d in &frame.brick_instances {
            let brick = world
                .bricks
                .get(d.brick_index as usize)
                .ok_or("missing brick")?;
            let current = brick
                .frames
                .get(d.frame_index as usize)
                .ok_or("missing brick frame")?;
            let pivot = Vec3::from(d.pivot) * Vec3::from(d.dims.map(f32::from));
            let [w, h, _] = d.dims.map(usize::from);
            if w == 0 || h == 0 {
                return Err("empty brick".into());
            }
            if let Some(volume) = &current.sparse_surface {
                let [gw, gh, _] = volume.grid_dims.map(usize::from);
                if gw == 0 || gh == 0 {
                    return Err("empty surface grid".into());
                }
                for (i, &index) in volume.macro_cells.iter().enumerate() {
                    if index == SURFACE_EMPTY_CELL {
                        continue;
                    }
                    let block = volume
                        .blocks
                        .get(index as usize)
                        .ok_or("missing surface block")?;
                    let base = position(i, gw, gh) * SUBBLOCK_SIDE as f32;
                    for (j, [rgba, _]) in block.as_chunks::<2>().0.iter().enumerate() {
                        self.cube(
                            base + position(j, SUBBLOCK_SIDE, SUBBLOCK_SIDE) - pivot,
                            d.world_from_local,
                            rgba.to_le_bytes(),
                        )?;
                    }
                }
            } else {
                for (i, &slot) in current.voxels.iter().enumerate() {
                    if slot != 0 {
                        self.cube(
                            position(i, w, h) - pivot,
                            d.world_from_local,
                            world.palette.slot(slot).albedo_rgba,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }
}
