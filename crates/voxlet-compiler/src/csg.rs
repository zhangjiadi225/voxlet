//! Sparse world and brick construction. Scene recipes use the same canvas operations.

mod presets;
pub use presets::RiverEmbankmentSpec;

use std::collections::HashMap;

use voxlet_format::{SparseWorldChunk, VoxelBrickAsset, VoxelBrickFrame, CHUNK_SIDE};

/// Unbounded sparse voxel canvas indexed by world `(wx, wy, wz)` coordinates, compiling cleanly
/// into `32×32×32` `SparseWorldChunk` blocks.
#[derive(Default)]
pub struct WorldVoxelCanvas {
    chunks: HashMap<[i32; 3], Vec<u8>>,
}

impl WorldVoxelCanvas {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn set(&mut self, wx: i32, wy: i32, wz: i32, mat: u8) {
        let cx = wx.div_euclid(CHUNK_SIDE as i32);
        let cy = wy.div_euclid(CHUNK_SIDE as i32);
        let cz = wz.div_euclid(CHUNK_SIDE as i32);
        if mat == 0 && !self.chunks.contains_key(&[cx, cy, cz]) {
            return;
        }
        let chunk = self
            .chunks
            .entry([cx, cy, cz])
            .or_insert_with(|| vec![0u8; CHUNK_SIDE * CHUNK_SIDE * CHUNK_SIDE]);
        let lx = wx.rem_euclid(CHUNK_SIDE as i32) as usize;
        let ly = wy.rem_euclid(CHUNK_SIDE as i32) as usize;
        let lz = wz.rem_euclid(CHUNK_SIDE as i32) as usize;
        chunk[(lz * CHUNK_SIDE + ly) * CHUNK_SIDE + lx] = mat;
    }

    #[inline]
    pub fn get(&self, wx: i32, wy: i32, wz: i32) -> u8 {
        let cx = wx.div_euclid(CHUNK_SIDE as i32);
        let cy = wy.div_euclid(CHUNK_SIDE as i32);
        let cz = wz.div_euclid(CHUNK_SIDE as i32);
        let Some(chunk) = self.chunks.get(&[cx, cy, cz]) else {
            return 0;
        };
        let lx = wx.rem_euclid(CHUNK_SIDE as i32) as usize;
        let ly = wy.rem_euclid(CHUNK_SIDE as i32) as usize;
        let lz = wz.rem_euclid(CHUNK_SIDE as i32) as usize;
        chunk[(lz * CHUNK_SIDE + ly) * CHUNK_SIDE + lx]
    }

    pub fn fill_box(&mut self, min: [i32; 3], max_incl: [i32; 3], mat: u8) {
        for z in min[2]..=max_incl[2] {
            for y in min[1]..=max_incl[1] {
                for x in min[0]..=max_incl[0] {
                    self.set(x, y, z, mat);
                }
            }
        }
    }

    pub fn fill_dithered_box(
        &mut self,
        min: [i32; 3],
        max_incl: [i32; 3],
        mat_primary: u8,
        mat_alt: u8,
        period: i32,
    ) {
        let p = period.max(2);
        for z in min[2]..=max_incl[2] {
            for y in min[1]..=max_incl[1] {
                for x in min[0]..=max_incl[0] {
                    let h = (x.wrapping_mul(73) ^ y.wrapping_mul(179) ^ z.wrapping_mul(31))
                        .rem_euclid(p);
                    self.set(x, y, z, if h == 0 { mat_alt } else { mat_primary });
                }
            }
        }
    }

    pub fn subtract_box(&mut self, min: [i32; 3], max_incl: [i32; 3]) {
        self.fill_box(min, max_incl, 0);
    }

    pub fn compile_chunks(&self) -> Vec<SparseWorldChunk> {
        let mut coords: Vec<[i32; 3]> = self.chunks.keys().copied().collect();
        coords.sort_unstable();
        let mut out = Vec::with_capacity(coords.len());
        for c in coords {
            let dense = &self.chunks[&c];
            let chunk = SparseWorldChunk::from_dense(c, dense);
            if chunk.occupancy_mask != 0 {
                out.push(chunk);
            }
        }
        out
    }
}

/// Builder for dynamic 3D `VoxelBrickAsset` parts.
pub struct BrickBuilder {
    pub width: u16,
    pub depth: u16,
    pub height: u16,
    pub voxels: Vec<u8>,
}

impl BrickBuilder {
    pub fn new(width: u16, depth: u16, height: u16) -> Self {
        Self {
            width,
            depth,
            height,
            voxels: vec![0u8; (width as usize) * (depth as usize) * (height as usize)],
        }
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, z: i32, mat: u8) {
        if x >= 0
            && y >= 0
            && z >= 0
            && x < self.width as i32
            && y < self.depth as i32
            && z < self.height as i32
        {
            let idx = ((z as usize) * (self.depth as usize) + (y as usize)) * (self.width as usize)
                + (x as usize);
            self.voxels[idx] = mat;
        }
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        if x >= 0
            && y >= 0
            && z >= 0
            && x < self.width as i32
            && y < self.depth as i32
            && z < self.height as i32
        {
            let idx = ((z as usize) * (self.depth as usize) + (y as usize)) * (self.width as usize)
                + (x as usize);
            self.voxels[idx]
        } else {
            0
        }
    }

    pub fn fill_box(&mut self, min: [i32; 3], max_incl: [i32; 3], mat: u8) {
        for z in min[2]..=max_incl[2] {
            for y in min[1]..=max_incl[1] {
                for x in min[0]..=max_incl[0] {
                    self.set(x, y, z, mat);
                }
            }
        }
    }

    pub fn fill_ellipsoid(&mut self, center: [f32; 3], radii: [f32; 3], mat: u8) {
        for z in 0..(self.height as i32) {
            for y in 0..(self.depth as i32) {
                for x in 0..(self.width as i32) {
                    let dx = (x as f32 + 0.5 - center[0]) / radii[0].max(0.1);
                    let dy = (y as f32 + 0.5 - center[1]) / radii[1].max(0.1);
                    let dz = (z as f32 + 0.5 - center[2]) / radii[2].max(0.1);
                    if dx * dx + dy * dy + dz * dz <= 1.0 {
                        self.set(x, y, z, mat);
                    }
                }
            }
        }
    }

    pub fn into_single_frame_asset(
        self,
        id: impl Into<String>,
        pivot: [f32; 3],
    ) -> VoxelBrickAsset {
        VoxelBrickAsset {
            id: id.into(),
            dims: [self.width, self.depth, self.height],
            pivot,
            frames: vec![VoxelBrickFrame {
                name: "default".to_string(),
                voxels: self.voxels,
                sparse_surface: None,
            }],
        }
    }
}
