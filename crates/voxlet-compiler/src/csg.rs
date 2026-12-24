//! Sparse World & Brick Constructive Solid Geometry (CSG) + Song Dynasty (`营造法式`) Primitives.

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

    /// Stamps an authentic Song Dynasty `举折` curved pitched tile roof (`悬山/歇山瓦顶`)
    /// with alternating tile ridges (`瓦垄`), dark timber fascia, and upturned corner eaves (`飞檐起翘`)!
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_song_pitched_roof(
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
        mat_timber: u8,
    ) {
        for dx in -half_w..=half_w {
            for dy in -half_d..=half_d {
                let wx = center_x + dx;
                let wy = center_y + dy;
                let (span_u, along_v, max_span, max_along) = if ridge_along_x {
                    (dy.abs() as f32, dx.abs() as f32, half_d.max(1) as f32, half_w.max(1) as f32)
                } else {
                    (dx.abs() as f32, dy.abs() as f32, half_w.max(1) as f32, half_d.max(1) as f32)
                };

                // Song Dynasty `举折` concave curve: steeper near ridge (`u -> 0`), flattening toward eaves (`u -> 1`)
                let u = (span_u / max_span).clamp(0.0, 1.0);
                let v = (along_v / max_along).clamp(0.0, 1.0);
                let juzhe = (1.0 - u).powf(1.38) * (ridge_rise as f32);
                // Corner `飞檐` subtle upward flick near outer corners
                let corner_lift = if u > 0.72 && v > 0.72 {
                    ((u - 0.72) / 0.28) * ((v - 0.72) / 0.28) * 2.1
                } else {
                    0.0
                };
                let z_top = eave_z + (juzhe + corner_lift).round() as i32;

                // Alternating tile furrow ribs (`瓦垄`) every 2 voxels along ridge axis
                let furrow = if ridge_along_x {
                    wx.rem_euclid(2) == 0
                } else {
                    wy.rem_euclid(2) == 0
                };
                let tile_mat = if furrow { mat_tile_light } else { mat_tile_dark };

                // Timber rafter underside + 1-2 layers of clay tile
                self.set(wx, wy, z_top - 1, mat_timber);
                self.set(wx, wy, z_top, tile_mat);
                if furrow && u > 0.08 {
                    self.set(wx, wy, z_top + 1, mat_tile_light);
                }

                // Main crest ridge (`正脊`) + upturned `鸱吻` finials at ridge ends
                if span_u <= 0.6 {
                    let finial_extra = if v > 0.88 { 2 } else { 1 };
                    for rz in 1..=finial_extra {
                        self.set(wx, wy, z_top + rz, mat_ridge);
                    }
                }
            }
        }
    }

    /// Stamps a multi-story Song Dynasty timber-frame shop / riverside wine tavern (`孙羊正店 / 脚店`)
    /// with hollow ground-floor open porch (`敞轩`), pillars, lattice windows, glowing interior lanterns,
    /// 2nd-floor wooden `勾栏` balcony, and curved Song Dynasty pitched roof!
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_song_tavern_building(
        &mut self,
        center_x: i32,
        center_y: i32,
        width: i32,
        depth: i32,
        base_z: i32,
        stories: i32,
        ridge_along_x: bool,
        mat_stone_plinth: u8,
        mat_timber_pillar: u8,
        mat_plaster_wall: u8,
        mat_wood_lattice: u8,
        mat_lantern_glow: u8,
        mat_tile_dark: u8,
        mat_tile_light: u8,
    ) {
        let hw = width / 2;
        let hd = depth / 2;
        let x0 = center_x - hw;
        let x1 = center_x + hw;
        let y0 = center_y - hd;
        let y1 = center_y + hd;

        // 1. Stone foundation plinth (`台基`)
        self.fill_box([x0 - 1, y0 - 1, base_z], [x1 + 1, y1 + 1, base_z + 1], mat_stone_plinth);

        let floor_h = 10;
        let num_stories = stories.clamp(1, 3);

        for s in 0..num_stories {
            let fz0 = base_z + 2 + s * floor_h;
            let fz1 = fz0 + floor_h - 1;

            // Floor slab
            self.fill_box([x0, y0, fz0 - 1], [x1, y1, fz0 - 1], mat_wood_lattice);

            // Outer walls on side/back, leaving South/river-facing front open arcade on 1st floor (`敞轩`)
            for z in fz0..=fz1 {
                for x in x0..=x1 {
                    // Back wall
                    self.set(x, y1, z, mat_plaster_wall);
                    // Front wall: open colonnade on ground floor, lattice windows on upper floor
                    if s > 0 {
                        let is_window = (z >= fz0 + 2 && z <= fz1 - 2) && ((x - x0) % 4 != 0);
                        let m = if is_window {
                            if z % 2 == 0 {
                                mat_lantern_glow
                            } else {
                                mat_wood_lattice
                            }
                        } else {
                            mat_plaster_wall
                        };
                        self.set(x, y0, z, m);
                    } else if z >= fz1 - 2 {
                        // Carved wooden lintel frieze (`雀替/阑额`) under eaves
                        self.set(x, y0, z, mat_wood_lattice);
                    }
                }
                for y in y0..=y1 {
                    let is_win = s > 0 && (z >= fz0 + 3 && z <= fz1 - 2) && ((y - y0) % 4 != 0);
                    let m = if is_win { mat_wood_lattice } else { mat_plaster_wall };
                    self.set(x0, y, z, m);
                    self.set(x1, y, z, m);
                }
            }

            // Corner & bay timber columns (`立柱`)
            let bay_step = 6;
            let mut px = x0;
            while px <= x1 {
                for z in fz0..=fz1 {
                    self.set(px, y0, z, mat_timber_pillar);
                    self.set(px, y1, z, mat_timber_pillar);
                }
                px += bay_step;
            }
            for z in fz0..=fz1 {
                self.set(x1, y0, z, mat_timber_pillar);
                self.set(x1, y1, z, mat_timber_pillar);
            }

            // Warm interior counter & glowing lanterns inside ground-floor open tavern
            if s == 0 {
                self.fill_box(
                    [x0 + 3, center_y + 1, fz0],
                    [x1 - 3, center_y + 2, fz0 + 3],
                    mat_wood_lattice,
                );
                self.fill_box(
                    [center_x - 2, center_y + 2, fz0 + 5],
                    [center_x + 2, center_y + 3, fz0 + 7],
                    mat_lantern_glow,
                );
            }

            // Upper-story overhanging wooden `勾栏` wrap-around balcony + waist eave (`腰檐`)
            if s > 0 {
                let bx0 = x0 - 2;
                let bx1 = x1 + 2;
                let by0 = y0 - 3;
                let by1 = y1 + 1;
                self.fill_box([bx0, by0, fz0 - 1], [bx1, y0, fz0 - 1], mat_timber_pillar);
                for x in bx0..=bx1 {
                    self.set(x, by0, fz0, mat_wood_lattice);
                    if (x - bx0) % 2 == 0 {
                        self.set(x, by0, fz0 + 1, mat_wood_lattice);
                    }
                    self.set(x, by0, fz0 + 2, mat_timber_pillar);
                }
                for y in by0..=by1 {
                    self.set(bx0, y, fz0, mat_wood_lattice);
                    self.set(bx0, y, fz0 + 2, mat_timber_pillar);
                    self.set(bx1, y, fz0, mat_wood_lattice);
                    self.set(bx1, y, fz0 + 2, mat_timber_pillar);
                }
            }
        }

        let roof_base_z = base_z + 2 + num_stories * floor_h;
        self.stamp_song_pitched_roof(
            center_x,
            center_y,
            hw + 4,
            hd + 4,
            roof_base_z,
            (hd.min(hw) / 2).max(6),
            ridge_along_x,
            mat_tile_dark,
            mat_tile_light,
            mat_stone_plinth,
            mat_timber_pillar,
        );
    }

    /// Stamps the iconic **Bianjing Rainbow Bridge (`汴水虹桥` — 无柱贯木拱桥)**!
    /// Spans cleanly across the Y-axis river (`y_south .. y_north`) or X-axis, leaving the arched
    /// waterway completely hollow underneath so tall boats lowering their masts glide straight under!
    /// Here the Bian River flows horizontally along `X` (or diagonally), or wait:
    /// In Zhang Zeduan's 《清明上河图》虹桥 section, the Bian River winds from lower-left/east up through
    /// the central arch! Even cleaner for a 50,000-voxel horizontal handscroll:
    /// Either the river runs along `X` with Rainbow Bridge arching North-South (`Y`), OR the bridge arches
    /// dramatically in full profile (`X` arch) across a bend of the Bian River!
    /// Let's support BOTH orientations (`arch_along_x: bool`) so the camera sees the glorious
    /// full woven-timber arch silhouette AND the boat passing cleanly through the hollow arch!
    #[allow(clippy::too_many_arguments)]
    pub fn stamp_rainbow_arch_bridge(
        &mut self,
        center_x: i32,
        center_y: i32,
        arch_half_span: i32,
        deck_half_width: i32,
        abutment_z: i32,
        crown_rise_z: i32,
        arch_along_x: bool,
        mat_stone_abutment: u8,
        mat_timber_dark: u8,
        mat_timber_warm: u8,
        mat_deck_plank: u8,
        mat_railing: u8,
    ) {
        for s in -arch_half_span..=arch_half_span {
            let u = ((s + arch_half_span) as f32 / (2 * arch_half_span).max(1) as f32).clamp(0.0, 1.0);
            let arch_curve = (u * std::f32::consts::PI).sin().powf(0.85);
            let deck_z = abutment_z + (crown_rise_z as f32 * arch_curve).round() as i32;
            // Inner woven-timber arch soffit sits 3 voxels below deck surface at crown, thickening at abutments
            let arch_rib_bottom = deck_z - 3;

            for w in -deck_half_width..=deck_half_width {
                let (wx, wy) = if arch_along_x {
                    (center_x + s, center_y + w)
                } else {
                    (center_x + w, center_y + s)
                };

                // Stone abutments at both riverbanks (`u < 0.11` or `u > 0.89`)
                if !(0.11..=0.89).contains(&u) {
                    for z in (abutment_z - 8)..=deck_z {
                        self.set(wx, wy, z, mat_stone_abutment);
                    }
                } else {
                    // Woven timber arch ribs (`贯木拱骨`: alternating interlocking beams every 3 voxels across width!)
                    let is_rib = (w + deck_half_width) % 3 == 0
                        || w.abs() == deck_half_width
                        || s.rem_euclid(5) == 0;
                    if is_rib {
                        for z in arch_rib_bottom..deck_z {
                            let m = if (s + w) % 2 == 0 {
                                mat_timber_dark
                            } else {
                                mat_timber_warm
                            };
                            self.set(wx, wy, z, m);
                        }
                    }
                }

                // Stepped wooden bridge deck (`桥面铺板`)
                let plank_mat = if s.rem_euclid(3) == 0 {
                    mat_timber_warm
                } else {
                    mat_deck_plank
                };
                self.set(wx, wy, deck_z, plank_mat);

                // Carved Song Dynasty `勾栏` bridge balustrades along both outer edges
                if w.abs() == deck_half_width {
                    self.set(wx, wy, deck_z + 1, mat_railing);
                    if s.rem_euclid(2) == 0 {
                        self.set(wx, wy, deck_z + 2, mat_railing);
                    }
                    self.set(wx, wy, deck_z + 3, mat_timber_dark);
                    // Vertical newel posts (`望柱`) every 6 voxels
                    if s.rem_euclid(6) == 0 {
                        self.set(wx, wy, deck_z + 2, mat_timber_dark);
                        self.set(wx, wy, deck_z + 4, mat_railing);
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

/// Builder for dynamic 3D `VoxelBrickAsset` parts (humanoid limbs, heads, hats, boat hulls, masts, carts).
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
            let idx =
                ((z as usize) * (self.depth as usize) + (y as usize)) * (self.width as usize)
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
            let idx =
                ((z as usize) * (self.depth as usize) + (y as usize)) * (self.width as usize)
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

    pub fn into_single_frame_asset(self, id: impl Into<String>, pivot: [f32; 3]) -> VoxelBrickAsset {
        VoxelBrickAsset {
            id: id.into(),
            dims: [self.width, self.depth, self.height],
            pivot,
            frames: vec![VoxelBrickFrame {
                name: "default".to_string(),
                voxels: self.voxels,
            }],
        }
    }
}
