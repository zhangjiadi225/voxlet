//! Universal Sparse World & Brick Constructive Solid Geometry (CSG) Builders.
//!
//! 100% domain-agnostic: all material indices and dimensions are passed explicitly by callers
//! or declarative scene recipes (`scene.json`).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use voxlet_format::{SparseWorldChunk, VoxelBrickAsset, VoxelBrickFrame, CHUNK_SIDE};

/// Parameterized river valley, ashlar stone embankment walls, and paved avenue terrain specification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiverEmbankmentSpec {
    pub x_min: i32,
    pub x_max: i32,
    pub y_min: i32,
    pub y_max: i32,
    pub ground_top_z: i32,
    pub river_center_y: i32,
    pub river_half_width: i32,
    #[serde(default)]
    pub meander_freq: f32,
    #[serde(default)]
    pub meander_amp: f32,
    pub waterline_z: i32,
    #[serde(default)]
    pub mooring_post_interval: i32,
    #[serde(default)]
    pub mooring_post_clear_center: i32,
    #[serde(default)]
    pub avenue_y_ranges: Vec<[i32; 2]>,
    pub mat_earth_deep: u8,
    pub mat_earth_sub: u8,
    pub mat_road_primary: u8,
    pub mat_road_alt: u8,
    pub mat_stone_base: u8,
    pub mat_stone_light: u8,
    pub mat_stone_moss: u8,
    pub mat_mooring_post: u8,
}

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

    /// Stamps a meandering river channel, masonry embankment walls, mooring posts, and surrounding avenues.
    pub fn stamp_river_embankment_terrain(&mut self, spec: &RiverEmbankmentSpec) {
        let gtop = spec.ground_top_z.max(2);
        for x in spec.x_min..=spec.x_max {
            let meander = if spec.meander_amp.abs() > 1e-4 {
                ((x as f32 * spec.meander_freq).sin() * spec.meander_amp).round() as i32
            } else {
                0
            };
            let south_bank_y = spec.river_center_y - spec.river_half_width + meander;
            let north_bank_y = spec.river_center_y + spec.river_half_width + meander;

            for y in spec.y_min..=spec.y_max {
                if y > south_bank_y && y < north_bank_y {
                    self.set(x, y, 0, spec.mat_earth_deep);
                    self.set(x, y, 1, spec.mat_earth_sub);
                } else if y == south_bank_y || y == north_bank_y {
                    for z in 0..=gtop {
                        let mat = if z <= spec.waterline_z && (x + z) % 3 == 0 {
                            spec.mat_stone_moss
                        } else if (x + z) % 4 == 0 {
                            spec.mat_stone_light
                        } else {
                            spec.mat_stone_base
                        };
                        self.set(x, y, z, mat);
                    }
                    if spec.mooring_post_interval > 0
                        && x.rem_euclid(spec.mooring_post_interval) == 0
                        && x.abs() > spec.mooring_post_clear_center
                    {
                        self.set(x, y, gtop + 1, spec.mat_mooring_post);
                        self.set(x, y, gtop + 2, spec.mat_mooring_post);
                    }
                } else {
                    self.fill_box([x, y, 0], [x, y, gtop - 2], spec.mat_earth_deep);
                    let is_avenue = spec
                        .avenue_y_ranges
                        .iter()
                        .any(|&[y0, y1]| (y0..=y1).contains(&y));
                    let top_mat = if is_avenue {
                        if (x + y).rem_euclid(3) == 0 {
                            spec.mat_road_alt
                        } else {
                            spec.mat_road_primary
                        }
                    } else if (x * 13 + y * 7).rem_euclid(5) == 0 {
                        spec.mat_road_primary
                    } else {
                        spec.mat_earth_sub
                    };
                    self.set(x, y, gtop - 1, spec.mat_earth_sub);
                    self.set(x, y, gtop, top_mat);
                }
            }
        }
    }

    /// Stamps a concave-curved pitched tile roof with alternating tile ribs, timber rafters, and upturned corner eaves.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_curved_pitched_roof(
        &mut self,
        center_x: i32,
        center_y: i32,
        half_w: i32,
        half_d: i32,
        eave_z: i32,
        ridge_rise: i32,
        ridge_along_x: bool,
        mat_tile_dark: u8,
        mat_tile_light: u8,
        mat_ridge: u8,
        mat_rafter: u8,
    ) {
        for dx in -half_w..=half_w {
            for dy in -half_d..=half_d {
                let wx = center_x + dx;
                let wy = center_y + dy;
                let (span_u, along_v, max_span, max_along) = if ridge_along_x {
                    (
                        dy.abs() as f32,
                        dx.abs() as f32,
                        half_d.max(1) as f32,
                        half_w.max(1) as f32,
                    )
                } else {
                    (
                        dx.abs() as f32,
                        dy.abs() as f32,
                        half_w.max(1) as f32,
                        half_d.max(1) as f32,
                    )
                };

                let u = (span_u / max_span).clamp(0.0, 1.0);
                let v = (along_v / max_along).clamp(0.0, 1.0);
                let curve = (1.0 - u).powf(1.38) * (ridge_rise as f32);
                let corner_lift = if u > 0.72 && v > 0.72 {
                    ((u - 0.72) / 0.28) * ((v - 0.72) / 0.28) * 2.1
                } else {
                    0.0
                };
                let z_top = eave_z + (curve + corner_lift).round() as i32;

                let furrow = if ridge_along_x {
                    wx.rem_euclid(2) == 0
                } else {
                    wy.rem_euclid(2) == 0
                };
                let tile_mat = if furrow { mat_tile_light } else { mat_tile_dark };

                self.set(wx, wy, z_top - 1, mat_rafter);
                self.set(wx, wy, z_top, tile_mat);
                if furrow && u > 0.08 {
                    self.set(wx, wy, z_top + 1, mat_tile_light);
                }

                if span_u <= 0.6 {
                    let finial_extra = if v > 0.88 { 2 } else { 1 };
                    for rz in 1..=finial_extra {
                        self.set(wx, wy, z_top + rz, mat_ridge);
                    }
                }
            }
        }
    }

    /// Stamps a multi-story timber-frame pavilion / shop building with hollow open ground arcade,
    /// columns, lattice windows, interior counter/lanterns, upper wrap-around balcony, and curved pitched roof.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_timber_pavilion(
        &mut self,
        center_x: i32,
        center_y: i32,
        width: i32,
        depth: i32,
        base_z: i32,
        stories: i32,
        ridge_along_x: bool,
        mat_plinth: u8,
        mat_pillar: u8,
        mat_wall: u8,
        mat_lattice: u8,
        mat_lantern: u8,
        mat_tile_dark: u8,
        mat_tile_light: u8,
    ) {
        let hw = width / 2;
        let hd = depth / 2;
        let x0 = center_x - hw;
        let x1 = center_x + hw;
        let y0 = center_y - hd;
        let y1 = center_y + hd;

        self.fill_box([x0 - 1, y0 - 1, base_z], [x1 + 1, y1 + 1, base_z + 1], mat_plinth);

        let floor_h = 10;
        let num_stories = stories.clamp(1, 3);

        for s in 0..num_stories {
            let fz0 = base_z + 2 + s * floor_h;
            let fz1 = fz0 + floor_h - 1;

            self.fill_box([x0, y0, fz0 - 1], [x1, y1, fz0 - 1], mat_lattice);

            for z in fz0..=fz1 {
                for x in x0..=x1 {
                    self.set(x, y1, z, mat_wall);
                    if s > 0 {
                        let is_window = (z >= fz0 + 2 && z <= fz1 - 2) && ((x - x0) % 4 != 0);
                        let m = if is_window {
                            if z % 2 == 0 {
                                mat_lantern
                            } else {
                                mat_lattice
                            }
                        } else {
                            mat_wall
                        };
                        self.set(x, y0, z, m);
                    } else if z >= fz1 - 2 {
                        self.set(x, y0, z, mat_lattice);
                    }
                }
                for y in y0..=y1 {
                    let is_win = s > 0 && (z >= fz0 + 3 && z <= fz1 - 2) && ((y - y0) % 4 != 0);
                    let m = if is_win { mat_lattice } else { mat_wall };
                    self.set(x0, y, z, m);
                    self.set(x1, y, z, m);
                }
            }

            let bay_step = 6;
            let mut px = x0;
            while px <= x1 {
                for z in fz0..=fz1 {
                    self.set(px, y0, z, mat_pillar);
                    self.set(px, y1, z, mat_pillar);
                }
                px += bay_step;
            }
            for z in fz0..=fz1 {
                self.set(x1, y0, z, mat_pillar);
                self.set(x1, y1, z, mat_pillar);
            }

            if s == 0 {
                self.fill_box(
                    [x0 + 3, center_y + 1, fz0],
                    [x1 - 3, center_y + 2, fz0 + 3],
                    mat_lattice,
                );
                self.fill_box(
                    [center_x - 2, center_y + 2, fz0 + 5],
                    [center_x + 2, center_y + 3, fz0 + 7],
                    mat_lantern,
                );
            }

            if s > 0 {
                let bx0 = x0 - 2;
                let bx1 = x1 + 2;
                let by0 = y0 - 3;
                let by1 = y1 + 1;
                self.fill_box([bx0, by0, fz0 - 1], [bx1, y0, fz0 - 1], mat_pillar);
                for x in bx0..=bx1 {
                    self.set(x, by0, fz0, mat_lattice);
                    if (x - bx0) % 2 == 0 {
                        self.set(x, by0, fz0 + 1, mat_lattice);
                    }
                    self.set(x, by0, fz0 + 2, mat_pillar);
                }
                for y in by0..=by1 {
                    self.set(bx0, y, fz0, mat_lattice);
                    self.set(bx0, y, fz0 + 2, mat_pillar);
                    self.set(bx1, y, fz0, mat_lattice);
                    self.set(bx1, y, fz0 + 2, mat_pillar);
                }
            }
        }

        let roof_base_z = base_z + 2 + num_stories * floor_h;
        self.stamp_curved_pitched_roof(
            center_x,
            center_y,
            hw + 4,
            hd + 4,
            roof_base_z,
            (hd.min(hw) / 2).max(6),
            ridge_along_x,
            mat_tile_dark,
            mat_tile_light,
            mat_plinth,
            mat_pillar,
        );
    }

    /// Stamps a pierless woven-timber arch bridge (`贯木拱桥`) with stone abutments, hollow waterway arch,
    /// stepped deck planks, and carved balustrades.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_woven_arch_bridge(
        &mut self,
        center_x: i32,
        center_y: i32,
        arch_half_span: i32,
        deck_half_width: i32,
        abutment_z: i32,
        crown_rise_z: i32,
        arch_along_x: bool,
        mat_abutment: u8,
        mat_arch_dark: u8,
        mat_arch_light: u8,
        mat_deck: u8,
        mat_railing: u8,
    ) {
        for s in -arch_half_span..=arch_half_span {
            let u = ((s + arch_half_span) as f32 / (2 * arch_half_span).max(1) as f32)
                .clamp(0.0, 1.0);
            let arch_curve = (u * std::f32::consts::PI).sin().powf(0.85);
            let deck_z = abutment_z + (crown_rise_z as f32 * arch_curve).round() as i32;
            let arch_rib_bottom = deck_z - 3;

            for w in -deck_half_width..=deck_half_width {
                let (wx, wy) = if arch_along_x {
                    (center_x + s, center_y + w)
                } else {
                    (center_x + w, center_y + s)
                };

                if !(0.11..=0.89).contains(&u) {
                    for z in (abutment_z - 8)..=deck_z {
                        self.set(wx, wy, z, mat_abutment);
                    }
                } else {
                    let is_rib = (w + deck_half_width) % 3 == 0
                        || w.abs() == deck_half_width
                        || s.rem_euclid(5) == 0;
                    if is_rib {
                        for z in arch_rib_bottom..deck_z {
                            let m = if (s + w) % 2 == 0 {
                                mat_arch_dark
                            } else {
                                mat_arch_light
                            };
                            self.set(wx, wy, z, m);
                        }
                    }
                }

                let plank_mat = if s.rem_euclid(3) == 0 {
                    mat_arch_light
                } else {
                    mat_deck
                };
                self.set(wx, wy, deck_z, plank_mat);

                if w.abs() == deck_half_width {
                    self.set(wx, wy, deck_z + 1, mat_railing);
                    if s.rem_euclid(2) == 0 {
                        self.set(wx, wy, deck_z + 2, mat_railing);
                    }
                    self.set(wx, wy, deck_z + 3, mat_arch_dark);
                    if s.rem_euclid(6) == 0 {
                        self.set(wx, wy, deck_z + 2, mat_arch_dark);
                        self.set(wx, wy, deck_z + 4, mat_railing);
                    }
                }
            }
        }
    }

    /// Stamps a street market stall with counter, display props, corner poles, and striped cloth canopy.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_canopy_stall(
        &mut self,
        cx: i32,
        cy: i32,
        base_z: i32,
        mat_table: u8,
        mat_pole: u8,
        mat_canopy_primary: u8,
        mat_canopy_alt: u8,
        mat_goods_a: u8,
        mat_goods_b: u8,
    ) {
        self.fill_box([cx - 3, cy - 2, base_z], [cx + 3, cy + 2, base_z + 2], mat_table);
        if mat_goods_a != 0 {
            self.set(cx - 2, cy, base_z + 3, mat_goods_a);
        }
        if mat_goods_b != 0 {
            self.set(cx + 1, cy, base_z + 3, mat_goods_b);
        }
        for &px in &[cx - 3, cx + 3] {
            for &py in &[cy - 2, cy + 2] {
                for z in (base_z + 3)..=(base_z + 8) {
                    self.set(px, py, z, mat_pole);
                }
            }
        }
        for dx in -4i32..=4 {
            for dy in -3i32..=3 {
                let z = base_z + 9 + (3 - dy.abs()) / 2;
                let m = if dx.rem_euclid(2) == 0 {
                    mat_canopy_primary
                } else {
                    mat_canopy_alt
                };
                self.set(cx + dx, cy + dy, z, m);
            }
        }
    }

    /// Stamps an organic leaning or upright tree trunk with a layered 3D voxel foliage crown.
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_foliage_tree(
        &mut self,
        tx: i32,
        ty: i32,
        base_z: i32,
        trunk_height: i32,
        lean_dir: [i32; 2],
        crown_radius: i32,
        mat_bark: u8,
        mat_leaf_primary: u8,
        mat_leaf_alt: u8,
    ) {
        let th = trunk_height.max(3);
        for h in 0..th {
            let ox = (h * lean_dir[0]) / 4;
            let oy = (h * lean_dir[1]) / 5;
            let r = if h < 4 { 1 } else { 0 };
            for dx in -r..=r {
                for dy in -r..=r {
                    self.set(tx + ox + dx, ty + oy + dy, base_z + h, mat_bark);
                }
            }
        }
        let crown_x = tx + ((th - 1) * lean_dir[0]) / 4;
        let crown_y = ty + ((th - 1) * lean_dir[1]) / 5;
        let crown_z = base_z + th;
        let r_max = crown_radius.max(2);

        for dz in -2..=(r_max - 1) {
            let rad = (r_max - dz.abs()).max(1);
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    if dx * dx + dy * dy <= rad * rad + 2 {
                        let m = if (dx + dy + dz).rem_euclid(3) == 0 {
                            mat_leaf_alt
                        } else {
                            mat_leaf_primary
                        };
                        self.set(crown_x + dx, crown_y + dy, crown_z + dz, m);
                    }
                }
            }
        }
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
