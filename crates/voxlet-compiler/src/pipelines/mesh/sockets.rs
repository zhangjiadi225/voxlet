//! Opt-in procedural modular attachment sockets (`--attach-modular-sockets`) for baked humanoid rigs.
//!
//! Inspects canonical humanoid bone names (`Head`, `RightHand` / `RightLowerArm`, `Chest` / `Spine`)
//! and emits up to 3 `RigSocketSpec` entries (`head_top`, `hand_r`, `back`, each defaulting to `None`
//! so the baked character remains unmodified until an accessory is selected in Studio) paired with
//! lightweight hollow-shell `SparseSurfaceVolume` micro-voxel PBR attachment bricks scaled
//! proportionally to the rig's height.

use std::collections::{HashMap, HashSet};

use glam::{Quat, Vec3};
use voxlet_format::{
    encode_octahedral_normal, BoneVisual, RigSocketSpec, RigTemplate, SocketPartOption,
    SparseSurfaceVolume, VoxelBrickAsset, VoxelBrickFrame, SURFACE_BLOCK_WORDS, SURFACE_EMPTY_CELL,
};

use super::retarget::{classify_humanoid_bone, is_right_hand_bone, is_torso_bone, CanonicalBone};

#[derive(Clone, Copy)]
struct SurfaceVoxel {
    rgb: [u8; 3],
    metallic: f32,
    roughness: f32,
    emissive: f32,
}

/// Lightweight hollow-shell `SparseSurfaceVolume` builder for procedural PBR micro-voxel props.
struct SparseBrickBuilder {
    dims: [u16; 3],
    voxels: HashMap<(u16, u16, u16), SurfaceVoxel>,
}

impl SparseBrickBuilder {
    fn new(dims: [u16; 3]) -> Self {
        Self {
            dims: [
                dims[0].clamp(4, 96),
                dims[1].clamp(4, 96),
                dims[2].clamp(4, 96),
            ],
            voxels: HashMap::new(),
        }
    }

    #[inline]
    fn set(&mut self, x: i32, y: i32, z: i32, vox: SurfaceVoxel) {
        if x >= 0
            && y >= 0
            && z >= 0
            && x < self.dims[0] as i32
            && y < self.dims[1] as i32
            && z < self.dims[2] as i32
        {
            self.voxels.insert((x as u16, y as u16, z as u16), vox);
        }
    }

    fn fill_box(&mut self, min: [i32; 3], max_incl: [i32; 3], vox: SurfaceVoxel) {
        let x0 = min[0].max(0);
        let y0 = min[1].max(0);
        let z0 = min[2].max(0);
        let x1 = max_incl[0].min(self.dims[0] as i32 - 1);
        let y1 = max_incl[1].min(self.dims[1] as i32 - 1);
        let z1 = max_incl[2].min(self.dims[2] as i32 - 1);
        for z in z0..=z1 {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    self.voxels.insert((x as u16, y as u16, z as u16), vox);
                }
            }
        }
    }

    fn fill_sphere(&mut self, center: Vec3, radius: f32, vox: SurfaceVoxel) {
        let r2 = radius * radius;
        let x0 = ((center.x - radius).floor() as i32).max(0);
        let y0 = ((center.y - radius).floor() as i32).max(0);
        let z0 = ((center.z - radius).floor() as i32).max(0);
        let x1 = ((center.x + radius).ceil() as i32).min(self.dims[0] as i32 - 1);
        let y1 = ((center.y + radius).ceil() as i32).min(self.dims[1] as i32 - 1);
        let z1 = ((center.z + radius).ceil() as i32).min(self.dims[2] as i32 - 1);
        for z in z0..=z1 {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5);
                    if p.distance_squared(center) <= r2 {
                        self.voxels.insert((x as u16, y as u16, z as u16), vox);
                    }
                }
            }
        }
    }

    fn fill_cylinder_z(
        &mut self,
        cx: f32,
        cy: f32,
        z0: i32,
        z1_incl: i32,
        radius: f32,
        vox: SurfaceVoxel,
    ) {
        let r2 = radius * radius;
        let x0 = ((cx - radius).floor() as i32).max(0);
        let x1 = ((cx + radius).ceil() as i32).min(self.dims[0] as i32 - 1);
        let y0 = ((cy - radius).floor() as i32).max(0);
        let y1 = ((cy + radius).ceil() as i32).min(self.dims[1] as i32 - 1);
        let zs = z0.max(0);
        let ze = z1_incl.min(self.dims[2] as i32 - 1);
        for z in zs..=ze {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let dx = (x as f32 + 0.5) - cx;
                    let dy = (y as f32 + 0.5) - cy;
                    if dx * dx + dy * dy <= r2 {
                        self.voxels.insert((x as u16, y as u16, z as u16), vox);
                    }
                }
            }
        }
    }

    fn into_sparse_brick(self, id: &str, pivot: [f32; 3]) -> VoxelBrickAsset {
        let [dx, dy, dz] = self.dims;
        let gx = dx.div_ceil(8);
        let gy = dy.div_ceil(8);
        let gz = dz.div_ceil(8);
        let total_blocks = (gx as usize) * (gy as usize) * (gz as usize);
        let mut macro_cells = vec![SURFACE_EMPTY_CELL; total_blocks];
        let mut blocks: Vec<Vec<u32>> = Vec::new();

        let has = |x: i32, y: i32, z: i32| -> bool {
            x >= 0
                && y >= 0
                && z >= 0
                && x < dx as i32
                && y < dy as i32
                && z < dz as i32
                && self.voxels.contains_key(&(x as u16, y as u16, z as u16))
        };

        for (&(vx, vy, vz), &vox) in &self.voxels {
            let ix = vx as i32;
            let iy = vy as i32;
            let iz = vz as i32;
            // Keep only exposed surface shell voxels for minimal memory and fast 3D-DDA traversal.
            let is_interior = has(ix - 1, iy, iz)
                && has(ix + 1, iy, iz)
                && has(ix, iy - 1, iz)
                && has(ix, iy + 1, iz)
                && has(ix, iy, iz - 1)
                && has(ix, iy, iz + 1);
            if is_interior {
                continue;
            }

            // Smooth outward normal from empty 3x3x3 neighborhood gradient.
            let mut n = Vec3::ZERO;
            for oz in -1i32..=1 {
                for oy in -1i32..=1 {
                    for ox in -1i32..=1 {
                        if ox == 0 && oy == 0 && oz == 0 {
                            continue;
                        }
                        if !has(ix + ox, iy + oy, iz + oz) {
                            let w = 1.0 / ((ox * ox + oy * oy + oz * oz) as f32);
                            n += Vec3::new(ox as f32, oy as f32, oz as f32) * w;
                        }
                    }
                }
            }
            let unit_n = n.normalize_or(Vec3::Z);

            let mx = (vx / 8) as usize;
            let my = (vy / 8) as usize;
            let mz = (vz / 8) as usize;
            let m_idx = (mz * (gy as usize) + my) * (gx as usize) + mx;
            let blk_id = if macro_cells[m_idx] == SURFACE_EMPTY_CELL {
                let id = blocks.len() as u32;
                macro_cells[m_idx] = id;
                blocks.push(vec![0u32; SURFACE_BLOCK_WORDS]);
                id
            } else {
                macro_cells[m_idx]
            };

            let lx = (vx % 8) as usize;
            let ly = (vy % 8) as usize;
            let lz = (vz % 8) as usize;
            let w_off = ((lz * 8 + ly) * 8 + lx) * 2;

            let meta_a = (255.0 - vox.metallic.clamp(0.0, 1.0) * 254.0)
                .round()
                .clamp(1.0, 255.0) as u8;
            let rgba_u32 = u32::from_le_bytes([vox.rgb[0], vox.rgb[1], vox.rgb[2], meta_a]);
            let oct = encode_octahedral_normal([unit_n.x, unit_n.y, unit_n.z]);
            let rough_u8 = (vox.roughness.clamp(0.04, 1.0) * 255.0).round() as u8;
            let emissive_u8 = (vox.emissive.clamp(0.0, 1.0) * 255.0).round() as u8;
            let norm_u32 = u32::from_le_bytes([oct[0], oct[1], rough_u8, emissive_u8]);

            blocks[blk_id as usize][w_off] = rgba_u32;
            blocks[blk_id as usize][w_off + 1] = norm_u32;
        }

        VoxelBrickAsset {
            id: id.to_string(),
            dims: self.dims,
            pivot,
            frames: vec![VoxelBrickFrame {
                name: "surface_0".into(),
                voxels: Vec::new(),
                sparse_surface: Some(SparseSurfaceVolume {
                    grid_dims: [gx, gy, gz],
                    macro_cells,
                    blocks,
                }),
            }],
        }
    }
}

#[inline]
fn scaled_dim(base: f32, rig_h: f32, min_v: u16, max_v: u16) -> u16 {
    ((base * (rig_h / 128.0)).round() as u16).clamp(min_v, max_v)
}

fn build_socket_crown(rig_h: f32) -> VoxelBrickAsset {
    let w = scaled_dim(22.0, rig_h, 10, 48);
    let h = scaled_dim(14.0, rig_h, 8, 32);
    let mut b = SparseBrickBuilder::new([w, w, h]);
    let gold = SurfaceVoxel {
        rgb: [244, 198, 56],
        metallic: 0.92,
        roughness: 0.22,
        emissive: 0.05,
    };
    let ruby = SurfaceVoxel {
        rgb: [232, 38, 66],
        metallic: 0.15,
        roughness: 0.12,
        emissive: 0.45,
    };
    let sapphire = SurfaceVoxel {
        rgb: [46, 152, 252],
        metallic: 0.15,
        roughness: 0.12,
        emissive: 0.40,
    };

    let c = w as f32 * 0.5;
    let r_out = (w as f32 * 0.44).max(3.2);
    let r_in = (r_out - (w as f32 * 0.14).max(1.5)).max(1.2);
    let band_h = ((h as f32 * 0.42).round() as i32).max(2);

    // Circular band + 5 tapered crown spires around the rim.
    for z in 0..(h as i32 - 1) {
        let zu = z as f32 / (h as f32 - 1.0).max(1.0);
        for y in 0..w as i32 {
            for x in 0..w as i32 {
                let dx = x as f32 + 0.5 - c;
                let dy = y as f32 + 0.5 - c;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist < r_in || dist > r_out {
                    continue;
                }
                if z < band_h {
                    b.set(x, y, z, gold);
                } else {
                    let ang = dy.atan2(dx);
                    let wave = ((ang * 5.0).cos() * 0.5 + 0.5).powf(1.5);
                    let spire_top = 0.40 + 0.56 * wave;
                    if zu <= spire_top {
                        b.set(x, y, z, gold);
                    }
                }
            }
        }
    }

    // 5 golden orb tips + front ruby and side sapphires.
    let mid_r = 0.5 * (r_in + r_out);
    let tip_r = (w as f32 * 0.075).max(1.0);
    for k in 0..5 {
        let ang = (k as f32) * std::f32::consts::TAU / 5.0;
        let tip = Vec3::new(c + ang.cos() * mid_r, c + ang.sin() * mid_r, h as f32 - 1.2);
        b.fill_sphere(tip, tip_r, gold);
    }
    let gem_z = (band_h as f32 * 0.52).max(1.0);
    let gem_r = (w as f32 * 0.08).max(1.1);
    b.fill_sphere(Vec3::new(c, c - r_out + 0.4, gem_z), gem_r, ruby);
    b.fill_sphere(Vec3::new(c - r_out + 0.4, c, gem_z), gem_r * 0.85, sapphire);
    b.fill_sphere(Vec3::new(c + r_out - 0.4, c, gem_z), gem_r * 0.85, sapphire);

    b.into_sparse_brick("socket_crown", [0.5, 0.5, 0.0])
}

fn build_socket_halo(rig_h: f32) -> VoxelBrickAsset {
    let w = scaled_dim(26.0, rig_h, 12, 52);
    let h = scaled_dim(10.0, rig_h, 6, 20);
    let mut b = SparseBrickBuilder::new([w, w, h]);
    let halo_gold = SurfaceVoxel {
        rgb: [255, 224, 108],
        metallic: 0.78,
        roughness: 0.14,
        emissive: 0.75,
    };

    let c = w as f32 * 0.5;
    let cz = h as f32 * 0.68;
    let major_r = (w as f32 * 0.37).max(3.5);
    let minor_r = (h as f32 * 0.24).clamp(1.2, 3.2);

    for z in 0..h as i32 {
        for y in 0..w as i32 {
            for x in 0..w as i32 {
                let dx = x as f32 + 0.5 - c;
                let dy = y as f32 + 0.5 - c;
                let dz = z as f32 + 0.5 - cz;
                let ring_d = (dx * dx + dy * dy).sqrt() - major_r;
                if ring_d * ring_d + dz * dz <= minor_r * minor_r {
                    b.set(x, y, z, halo_gold);
                }
            }
        }
    }

    b.into_sparse_brick("socket_halo", [0.5, 0.5, 0.0])
}

fn build_socket_antenna(rig_h: f32) -> VoxelBrickAsset {
    let w = scaled_dim(14.0, rig_h, 8, 32);
    let d = scaled_dim(10.0, rig_h, 8, 24);
    let h = scaled_dim(24.0, rig_h, 12, 52);
    let mut b = SparseBrickBuilder::new([w, d, h]);
    let dark_metal = SurfaceVoxel {
        rgb: [52, 62, 78],
        metallic: 0.85,
        roughness: 0.30,
        emissive: 0.0,
    };
    let chrome = SurfaceVoxel {
        rgb: [204, 218, 234],
        metallic: 0.94,
        roughness: 0.18,
        emissive: 0.0,
    };
    let cyan_glow = SurfaceVoxel {
        rgb: [60, 236, 255],
        metallic: 0.10,
        roughness: 0.10,
        emissive: 0.88,
    };

    let cx = w as f32 * 0.5;
    let cy = d as f32 * 0.5;
    let base_h = ((h as f32 * 0.18).round() as i32).max(2);
    b.fill_cylinder_z(
        cx,
        cy,
        0,
        base_h,
        (w.min(d) as f32 * 0.36).max(1.8),
        dark_metal,
    );

    let mast_top = (h as i32 - 3).max(base_h + 2);
    b.fill_cylinder_z(cx, cy, base_h, mast_top, (w as f32 * 0.10).max(1.0), chrome);

    // Twin angled receiver fins near mid-mast.
    let fin_z = (h as f32 * 0.54).round() as i32;
    let fin_span = (w as i32 / 2 - 1).max(2);
    for step in 1..=fin_span {
        let fz = fin_z + step / 2;
        b.set(cx as i32 - step, cy as i32, fz, chrome);
        b.set(cx as i32 + step, cy as i32, fz, chrome);
        b.set(cx as i32 - step, cy as i32, fz + 1, dark_metal);
        b.set(cx as i32 + step, cy as i32, fz + 1, dark_metal);
    }

    // Glowing cyan orb at tip.
    b.fill_sphere(
        Vec3::new(cx, cy, h as f32 - 2.2),
        (w as f32 * 0.18).clamp(1.5, 4.0),
        cyan_glow,
    );

    b.into_sparse_brick("socket_antenna", [0.5, 0.5, 0.0])
}

fn build_socket_blade(rig_h: f32) -> VoxelBrickAsset {
    let w = scaled_dim(10.0, rig_h, 8, 24);
    let d = scaled_dim(12.0, rig_h, 8, 28);
    let h = scaled_dim(56.0, rig_h, 20, 96);
    let mut b = SparseBrickBuilder::new([w, d, h]);
    let grip = SurfaceVoxel {
        rgb: [44, 48, 58],
        metallic: 0.35,
        roughness: 0.55,
        emissive: 0.0,
    };
    let guard = SurfaceVoxel {
        rgb: [212, 182, 82],
        metallic: 0.92,
        roughness: 0.22,
        emissive: 0.04,
    };
    let spine = SurfaceVoxel {
        rgb: [194, 214, 232],
        metallic: 0.90,
        roughness: 0.18,
        emissive: 0.12,
    };
    let edge_glow = SurfaceVoxel {
        rgb: [48, 232, 255],
        metallic: 0.15,
        roughness: 0.10,
        emissive: 0.85,
    };

    let cx = w as f32 * 0.5;
    let cy = d as f32 * 0.5;
    let guard_z = ((h as f32 * 0.22).round() as i32).max(4);

    // Pommel + grip.
    b.fill_sphere(Vec3::new(cx, cy, 1.5), (w as f32 * 0.20).max(1.3), guard);
    b.fill_cylinder_z(cx, cy, 1, guard_z - 1, (w as f32 * 0.14).max(1.1), grip);

    // Crossguard.
    b.fill_box(
        [1, (cy as i32 - 2).max(0), guard_z],
        [w as i32 - 2, (cy as i32 + 2).min(d as i32 - 1), guard_z + 1],
        guard,
    );

    // Tapered energy blade along +Z with glowing front edge (-Y).
    let blade_start = guard_z + 2;
    let blade_len = (h as i32 - blade_start).max(6) as f32;
    for z in blade_start..h as i32 {
        let u = (z - blade_start) as f32 / blade_len;
        let taper = if u > 0.78 {
            (1.0 - (u - 0.78) / 0.22).clamp(0.15, 1.0)
        } else {
            1.0
        };
        let half_y = ((d as f32 * 0.30) * taper).max(0.8);
        let half_x = ((w as f32 * 0.14) * taper).max(0.8);
        let y0 = (cy - half_y).floor() as i32;
        let y1 = (cy + half_y).ceil() as i32;
        let x0 = (cx - half_x).floor() as i32;
        let x1 = (cx + half_x).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let is_front_edge = (y - y0) <= 1 || u > 0.85;
                b.set(x, y, z, if is_front_edge { edge_glow } else { spine });
            }
        }
    }

    b.into_sparse_brick("socket_blade", [0.5, 0.5, 0.16])
}

fn build_socket_staff(rig_h: f32) -> VoxelBrickAsset {
    let w = scaled_dim(12.0, rig_h, 8, 28);
    let d = scaled_dim(12.0, rig_h, 8, 28);
    let h = scaled_dim(66.0, rig_h, 24, 96);
    let mut b = SparseBrickBuilder::new([w, d, h]);
    let wood = SurfaceVoxel {
        rgb: [116, 76, 48],
        metallic: 0.18,
        roughness: 0.58,
        emissive: 0.0,
    };
    let gold = SurfaceVoxel {
        rgb: [238, 194, 68],
        metallic: 0.90,
        roughness: 0.22,
        emissive: 0.05,
    };
    let crystal = SurfaceVoxel {
        rgb: [172, 98, 255],
        metallic: 0.10,
        roughness: 0.10,
        emissive: 0.88,
    };

    let cx = w as f32 * 0.5;
    let cy = d as f32 * 0.5;
    let shaft_top = ((h as f32 * 0.78).round() as i32).max(10);
    let shaft_r = (w as f32 * 0.12).max(1.0);

    b.fill_cylinder_z(cx, cy, 0, shaft_top, shaft_r, wood);
    // Decorative golden ring ferrules along the shaft.
    for frac in [0.05f32, 0.26, 0.76] {
        let rz = (h as f32 * frac).round() as i32;
        b.fill_cylinder_z(cx, cy, rz, rz + 1, shaft_r + 0.7, gold);
    }

    // Golden crescent cradle holding a floating arcane crystal core.
    let orb_cz = h as f32 * 0.87;
    let cradle_r = (w as f32 * 0.34).max(2.6);
    for z in shaft_top..h as i32 {
        for x in 0..w as i32 {
            let dx = x as f32 + 0.5 - cx;
            let dz = z as f32 + 0.5 - orb_cz;
            let dist = (dx * dx + dz * dz).sqrt();
            if dz <= cradle_r * 0.45 && (dist - cradle_r).abs() <= 1.15 {
                b.set(x, cy as i32, z, gold);
                b.set(x, (cy as i32 - 1).max(0), z, gold);
            }
        }
    }
    b.fill_sphere(
        Vec3::new(cx, cy, orb_cz),
        (w as f32 * 0.20).clamp(1.6, 4.5),
        crystal,
    );

    b.into_sparse_brick("socket_staff", [0.5, 0.5, 0.16])
}

fn build_socket_jetpack(rig_h: f32) -> VoxelBrickAsset {
    let w = scaled_dim(30.0, rig_h, 14, 60);
    let d = scaled_dim(16.0, rig_h, 10, 34);
    let h = scaled_dim(32.0, rig_h, 14, 64);
    let mut b = SparseBrickBuilder::new([w, d, h]);
    let hull = SurfaceVoxel {
        rgb: [74, 86, 104],
        metallic: 0.84,
        roughness: 0.32,
        emissive: 0.0,
    };
    let silver = SurfaceVoxel {
        rgb: [188, 202, 218],
        metallic: 0.92,
        roughness: 0.22,
        emissive: 0.0,
    };
    let accent = SurfaceVoxel {
        rgb: [218, 62, 54],
        metallic: 0.35,
        roughness: 0.28,
        emissive: 0.08,
    };
    let flame = SurfaceVoxel {
        rgb: [72, 224, 255],
        metallic: 0.05,
        roughness: 0.10,
        emissive: 0.92,
    };

    let wi = w as i32;
    let di = d as i32;
    let hi = h as i32;

    // Central armored housing mounted flush at y = 0..d*0.65.
    let body_x0 = (wi as f32 * 0.26).round() as i32;
    let body_x1 = (wi as f32 * 0.74).round() as i32;
    let body_z0 = (hi as f32 * 0.24).round() as i32;
    let body_z1 = (hi as f32 * 0.84).round() as i32;
    let body_y1 = (di as f32 * 0.64).round() as i32;
    b.fill_box([body_x0, 0, body_z0], [body_x1, body_y1, body_z1], hull);

    // Accent racing stripe on rear central plate.
    let stripe_x0 = (wi as f32 * 0.44).round() as i32;
    let stripe_x1 = (wi as f32 * 0.56).round() as i32;
    b.fill_box(
        [stripe_x0, body_y1, body_z0 + 1],
        [stripe_x1, (body_y1 + 1).min(di - 1), body_z1 - 1],
        accent,
    );

    // Twin cylindrical side thruster pods + glowing plasma nozzles at the base.
    let pod_r = (w as f32 * 0.18).max(2.2);
    let pod_y = (d as f32 * 0.54).clamp(pod_r, d as f32 - pod_r);
    let pod_z0 = (hi as f32 * 0.18).round() as i32;
    let pod_z1 = (hi as f32 * 0.88).round() as i32;
    for pod_x in [w as f32 * 0.22, w as f32 * 0.78] {
        b.fill_cylinder_z(pod_x, pod_y, pod_z0, pod_z1, pod_r, silver);
        // Rounded top cap
        b.fill_sphere(Vec3::new(pod_x, pod_y, pod_z1 as f32), pod_r * 0.92, accent);
        // Flared nozzle rim
        b.fill_cylinder_z(
            pod_x,
            pod_y,
            (pod_z0 - 2).max(1),
            pod_z0,
            pod_r * 0.82,
            hull,
        );
        // Glowing plasma exhaust core
        b.fill_cylinder_z(pod_x, pod_y, 0, (pod_z0 - 1).max(1), pod_r * 0.58, flame);
    }

    b.into_sparse_brick("socket_jetpack", [0.5, 0.0, 0.5])
}

fn brick_world_aabb(
    brick: &VoxelBrickAsset,
    world_pos: Vec3,
    world_rot: Quat,
    world_scale: Vec3,
) -> (Vec3, Vec3) {
    let dims = Vec3::new(
        brick.dims[0] as f32,
        brick.dims[1] as f32,
        brick.dims[2] as f32,
    );
    let pivot = Vec3::from_array(brick.pivot);
    let lmin = -dims * pivot;
    let lmax = dims * (Vec3::ONE - pivot);
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for &x in &[lmin.x, lmax.x] {
        for &y in &[lmin.y, lmax.y] {
            for &z in &[lmin.z, lmax.z] {
                let p = world_pos + world_rot * (Vec3::new(x, y, z) * world_scale);
                bmin = bmin.min(p);
                bmax = bmax.max(p);
            }
        }
    }
    (bmin, bmax)
}

fn safe_quat(raw: [f32; 4]) -> Quat {
    let q = Quat::from_array(raw);
    if q.length_squared() > 1e-6 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// Inspects `rig.bones` via canonical humanoid classification and attaches up to 3 opt-in
/// `RigSocketSpec` entries (`head_top`, `hand_r`, `back`, with `default_part_id: None`) plus
/// their procedurally built `SparseSurfaceVolume` micro-voxel bricks (`socket_crown`,
/// `socket_halo`, `socket_antenna`, `socket_blade`, `socket_staff`, `socket_jetpack`).
///
/// Returns the number of sockets attached (0 for non-humanoid / static single-bone rigs).
pub fn attach_modular_sockets_to_rig(
    rig: &mut RigTemplate,
    bricks: &mut Vec<VoxelBrickAsset>,
    overall_dims: [u16; 3],
) -> usize {
    if rig.bones.is_empty() {
        return 0;
    }

    // 1. Compute rest-pose world transforms for every bone.
    let mut world_pos: Vec<Vec3> = Vec::with_capacity(rig.bones.len());
    let mut world_rot: Vec<Quat> = Vec::with_capacity(rig.bones.len());
    let mut world_scale: Vec<Vec3> = Vec::with_capacity(rig.bones.len());

    for (bi, bone) in rig.bones.iter().enumerate() {
        let lt = Vec3::from_array(bone.rest_offset);
        let lr = safe_quat(bone.rest_rotation_quat);
        let ls = Vec3::from_array(bone.rest_scale);
        let (wp, wr, ws) = match bone.parent_index {
            Some(pi) if (pi as usize) < bi => {
                let p = pi as usize;
                (
                    world_pos[p] + world_rot[p] * (lt * world_scale[p]),
                    (world_rot[p] * lr).normalize(),
                    world_scale[p] * ls,
                )
            }
            _ => (lt, lr, ls),
        };
        world_pos.push(wp);
        world_rot.push(wr);
        world_scale.push(ws);
    }

    // 2. Classify target attachment bones: Head, RightHand/RightLowerArm, Chest/Torso/Spine.
    let mut head_idx: Option<usize> = None;
    let mut hand_r_idx: Option<usize> = None;
    let mut lower_arm_r_idx: Option<usize> = None;
    let mut upper_arm_r_idx: Option<usize> = None;
    let mut chest_idx: Option<usize> = None;
    let mut torso_idx: Option<usize> = None;
    let mut spine_idx: Option<usize> = None;
    let mut hips_idx: Option<usize> = None;

    for (bi, bone) in rig.bones.iter().enumerate() {
        if is_right_hand_bone(&bone.id) && hand_r_idx.is_none() {
            hand_r_idx = Some(bi);
        }
        if is_torso_bone(&bone.id) && torso_idx.is_none() {
            torso_idx = Some(bi);
        }
        if let Some(canon) = classify_humanoid_bone(&bone.id) {
            match canon {
                CanonicalBone::Head if head_idx.is_none() => head_idx = Some(bi),
                CanonicalBone::RightLowerArm if lower_arm_r_idx.is_none() => {
                    lower_arm_r_idx = Some(bi)
                }
                CanonicalBone::RightUpperArm if upper_arm_r_idx.is_none() => {
                    upper_arm_r_idx = Some(bi)
                }
                CanonicalBone::Chest if chest_idx.is_none() => chest_idx = Some(bi),
                CanonicalBone::Spine if spine_idx.is_none() => spine_idx = Some(bi),
                CanonicalBone::Hips if hips_idx.is_none() => hips_idx = Some(bi),
                _ => {}
            }
        }
    }

    let resolved_hand_r = hand_r_idx.or(lower_arm_r_idx).or(upper_arm_r_idx);
    let resolved_back = chest_idx.or(torso_idx).or(spine_idx).or(hips_idx);
    if head_idx.is_none() && resolved_hand_r.is_none() && resolved_back.is_none() {
        return 0;
    }

    // 3. Compute per-bone and whole-character world AABBs from existing bricks.
    let brick_lookup: HashMap<String, usize> = bricks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.clone(), i))
        .collect();
    let mut bone_aabbs: Vec<Option<(Vec3, Vec3)>> = vec![None; rig.bones.len()];
    let mut char_min = Vec3::splat(f32::INFINITY);
    let mut char_max = Vec3::splat(f32::NEG_INFINITY);

    for (bi, bone) in rig.bones.iter().enumerate() {
        if let BoneVisual::Brick { brick_id, .. } = &bone.visual {
            if let Some(&bidx) = brick_lookup.get(brick_id) {
                let (bmin, bmax) =
                    brick_world_aabb(&bricks[bidx], world_pos[bi], world_rot[bi], world_scale[bi]);
                bone_aabbs[bi] = Some((bmin, bmax));
                char_min = char_min.min(bmin);
                char_max = char_max.max(bmax);
            }
        }
    }
    if !char_min.x.is_finite() {
        let hx = overall_dims[0].max(8) as f32 * 0.5;
        let hy = overall_dims[1].max(8) as f32 * 0.5;
        let hz = overall_dims[2].max(16) as f32;
        char_min = Vec3::new(-hx, -hy, 0.0);
        char_max = Vec3::new(hx, hy, hz);
    }

    let rig_h = (char_max.z - char_min.z)
        .max(overall_dims[2] as f32)
        .max(16.0);
    let gap = (rig_h * 0.015).clamp(0.5, 2.0);
    let char_center_x = 0.5 * (char_min.x + char_max.x);

    let to_bone_local =
        |bi: usize, world_anchor: Vec3, desired_world_rot: Quat| -> ([f32; 3], [f32; 4]) {
            let r_inv = world_rot[bi].inverse();
            let s = world_scale[bi];
            let rel = r_inv * (world_anchor - world_pos[bi]);
            let local_offset = [
                if s.x.abs() > 1e-4 { rel.x / s.x } else { rel.x },
                if s.y.abs() > 1e-4 { rel.y / s.y } else { rel.y },
                if s.z.abs() > 1e-4 { rel.z / s.z } else { rel.z },
            ];
            let local_rot = (r_inv * desired_world_rot).normalize().to_array();
            (local_offset, local_rot)
        };

    let mut existing_brick_ids: HashSet<String> = bricks.iter().map(|b| b.id.clone()).collect();
    let mut existing_socket_ids: HashSet<String> =
        rig.sockets.iter().map(|s| s.id.clone()).collect();
    let mut push_brick_unique = |brick: VoxelBrickAsset| {
        if existing_brick_ids.insert(brick.id.clone()) {
            bricks.push(brick);
        }
    };

    let mut attached = 0usize;

    // Socket 1: `head_top` (Royal Crown, Golden Halo, Cyber Antenna)
    if let Some(hi) = head_idx {
        if existing_socket_ids.insert("head_top".to_string()) {
            push_brick_unique(build_socket_crown(rig_h));
            push_brick_unique(build_socket_halo(rig_h));
            push_brick_unique(build_socket_antenna(rig_h));

            let world_anchor = if let Some((hmin, hmax)) = bone_aabbs[hi] {
                Vec3::new(
                    0.5 * (hmin.x + hmax.x),
                    0.5 * (hmin.y + hmax.y),
                    hmax.z + gap,
                )
            } else {
                Vec3::new(world_pos[hi].x, world_pos[hi].y, char_max.z + gap)
            };
            let (local_offset, local_rotation_quat) =
                to_bone_local(hi, world_anchor, Quat::IDENTITY);

            rig.sockets.push(RigSocketSpec {
                id: "head_top".into(),
                label: "Head Top".into(),
                bone_id: rig.bones[hi].id.clone(),
                category: "head".into(),
                local_offset,
                local_rotation_quat,
                local_scale: [1.0, 1.0, 1.0],
                default_part_id: None,
                hides_bones: vec![],
                allowed_parts: vec![
                    SocketPartOption {
                        id: "crown".into(),
                        label: "Royal Crown".into(),
                        visual: BoneVisual::Brick {
                            brick_id: "socket_crown".into(),
                            default_frame: 0,
                        },
                    },
                    SocketPartOption {
                        id: "halo".into(),
                        label: "Golden Halo".into(),
                        visual: BoneVisual::Brick {
                            brick_id: "socket_halo".into(),
                            default_frame: 0,
                        },
                    },
                    SocketPartOption {
                        id: "antenna".into(),
                        label: "Cyber Antenna".into(),
                        visual: BoneVisual::Brick {
                            brick_id: "socket_antenna".into(),
                            default_frame: 0,
                        },
                    },
                ],
            });
            attached += 1;
        }
    }

    // Socket 2: `hand_r` (Energy Blade, Arcane Staff)
    if let Some(ri) = resolved_hand_r {
        if existing_socket_ids.insert("hand_r".to_string()) {
            let blade = build_socket_blade(rig_h);
            let staff = build_socket_staff(rig_h);
            let max_prop_half_x = (blade.dims[0].max(staff.dims[0]) as f32) * 0.5;
            push_brick_unique(blade);
            push_brick_unique(staff);

            let side_sign = if (world_pos[ri].x - char_center_x) <= 0.0 {
                -1.0
            } else {
                1.0
            };
            let ref_aabb = bone_aabbs[ri].or_else(|| {
                rig.bones[ri]
                    .parent_index
                    .and_then(|pi| bone_aabbs.get(pi as usize).copied().flatten())
            });
            let world_anchor = if let Some((rmin, rmax)) = ref_aabb {
                let ax = if side_sign < 0.0 {
                    rmin.x - max_prop_half_x - gap
                } else {
                    rmax.x + max_prop_half_x + gap
                };
                Vec3::new(
                    ax,
                    0.5 * (rmin.y + rmax.y) - gap * 0.5,
                    rmin.z + (rmax.z - rmin.z) * 0.35,
                )
            } else {
                Vec3::new(
                    world_pos[ri].x + side_sign * (max_prop_half_x + gap),
                    world_pos[ri].y - gap,
                    world_pos[ri].z,
                )
            };
            let (local_offset, local_rotation_quat) =
                to_bone_local(ri, world_anchor, Quat::from_rotation_x(-0.18));

            rig.sockets.push(RigSocketSpec {
                id: "hand_r".into(),
                label: "Right Hand".into(),
                bone_id: rig.bones[ri].id.clone(),
                category: "hand".into(),
                local_offset,
                local_rotation_quat,
                local_scale: [1.0, 1.0, 1.0],
                default_part_id: None,
                hides_bones: vec![],
                allowed_parts: vec![
                    SocketPartOption {
                        id: "blade".into(),
                        label: "Energy Blade".into(),
                        visual: BoneVisual::Brick {
                            brick_id: "socket_blade".into(),
                            default_frame: 0,
                        },
                    },
                    SocketPartOption {
                        id: "staff".into(),
                        label: "Arcane Staff".into(),
                        visual: BoneVisual::Brick {
                            brick_id: "socket_staff".into(),
                            default_frame: 0,
                        },
                    },
                ],
            });
            attached += 1;
        }
    }

    // Socket 3: `back` (Voxel Jetpack)
    if let Some(bi) = resolved_back {
        if existing_socket_ids.insert("back".to_string()) {
            push_brick_unique(build_socket_jetpack(rig_h));

            let world_anchor = if let Some((cmin, cmax)) = bone_aabbs[bi] {
                Vec3::new(
                    0.5 * (cmin.x + cmax.x),
                    cmax.y + gap,
                    cmin.z + (cmax.z - cmin.z) * 0.55,
                )
            } else {
                Vec3::new(world_pos[bi].x, char_max.y + gap, world_pos[bi].z)
            };
            let (local_offset, local_rotation_quat) =
                to_bone_local(bi, world_anchor, Quat::IDENTITY);

            rig.sockets.push(RigSocketSpec {
                id: "back".into(),
                label: "Back Pack".into(),
                bone_id: rig.bones[bi].id.clone(),
                category: "back".into(),
                local_offset,
                local_rotation_quat,
                local_scale: [1.0, 1.0, 1.0],
                default_part_id: None,
                hides_bones: vec![],
                allowed_parts: vec![SocketPartOption {
                    id: "jetpack".into(),
                    label: "Voxel Jetpack".into(),
                    visual: BoneVisual::Brick {
                        brick_id: "socket_jetpack".into(),
                        default_frame: 0,
                    },
                }],
            });
            attached += 1;
        }
    }

    attached
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipelines::mesh::showroom::build_showroom_from_parts;
    use crate::pipelines::mesh::types::BakeMeshReport;
    use crate::validator::{validate_asset_pack, validate_world_bundle, validate_world_spatial};
    use voxlet_format::{RigBoneSpec, VoxletLimits};

    fn make_box_sparse_brick(id: &str, dims: [u16; 3], pivot: [f32; 3]) -> VoxelBrickAsset {
        let mut b = SparseBrickBuilder::new(dims);
        b.fill_box(
            [0, 0, 0],
            [dims[0] as i32 - 1, dims[1] as i32 - 1, dims[2] as i32 - 1],
            SurfaceVoxel {
                rgb: [140, 160, 200],
                metallic: 0.1,
                roughness: 0.6,
                emissive: 0.0,
            },
        );
        b.into_sparse_brick(id, pivot)
    }

    #[test]
    fn attaches_three_non_overlapping_sockets_and_passes_strict_spatial_validation() {
        let mut bricks = vec![
            make_box_sparse_brick("hero_chest", [20, 14, 24], [0.5, 0.5, 0.0]),
            make_box_sparse_brick("hero_head", [14, 14, 16], [0.5, 0.5, 0.0]),
            make_box_sparse_brick("hero_rarm", [8, 8, 20], [0.5, 0.5, 1.0]),
        ];
        let mut rig = RigTemplate {
            id: "hero_rig".into(),
            walk_reference_speed: 1.0,
            bones: vec![
                RigBoneSpec {
                    id: "mixamorig:Spine2".into(),
                    parent_index: None,
                    rest_offset: [0.0, 0.0, 28.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Brick {
                        brick_id: "hero_chest".into(),
                        default_frame: 0,
                    },
                },
                RigBoneSpec {
                    id: "mixamorig:Head".into(),
                    parent_index: Some(0),
                    rest_offset: [0.0, 0.0, 24.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Brick {
                        brick_id: "hero_head".into(),
                        default_frame: 0,
                    },
                },
                RigBoneSpec {
                    id: "mixamorig:RightForeArm".into(),
                    parent_index: Some(0),
                    rest_offset: [-14.0, 0.0, 18.0],
                    rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                    rest_scale: [1.0, 1.0, 1.0],
                    visual: BoneVisual::Brick {
                        brick_id: "hero_rarm".into(),
                        default_frame: 0,
                    },
                },
            ],
            clips: Vec::new(),
            sockets: Vec::new(),
            extensions: None,
        };

        let attached = attach_modular_sockets_to_rig(&mut rig, &mut bricks, [36, 20, 68]);
        assert_eq!(attached, 3);
        assert_eq!(rig.sockets.len(), 3);
        assert_eq!(bricks.len(), 3 + 6);

        let socket_ids: Vec<&str> = rig.sockets.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(socket_ids, vec!["head_top", "hand_r", "back"]);
        for s in &rig.sockets {
            assert!(
                s.default_part_id.is_none(),
                "socket '{}' default_part_id must be None",
                s.id
            );
        }

        // Verify all 6 generated socket bricks carry valid non-empty SparseSurfaceVolume shells.
        for expected_id in [
            "socket_crown",
            "socket_halo",
            "socket_antenna",
            "socket_blade",
            "socket_staff",
            "socket_jetpack",
        ] {
            let brick = bricks
                .iter()
                .find(|b| b.id == expected_id)
                .unwrap_or_else(|| panic!("missing socket brick '{expected_id}'"));
            let sparse = brick.frames[0]
                .sparse_surface
                .as_ref()
                .expect("socket brick must use SparseSurfaceVolume");
            assert!(
                sparse.active_voxel_count() > 0,
                "socket brick '{expected_id}' must have active surface voxels"
            );
        }

        // Verify head_top sits strictly above head brick (local_offset.z > head height 16.0)
        // and back sits strictly behind chest brick (local_offset.y > chest half-depth 7.0).
        let head_sock = rig.sockets.iter().find(|s| s.id == "head_top").unwrap();
        assert!(head_sock.local_offset[2] > 16.0);
        let back_sock = rig.sockets.iter().find(|s| s.id == "back").unwrap();
        assert!(back_sock.local_offset[1] > 7.0);

        let report = BakeMeshReport {
            brick_dims: [36, 20, 68],
            macro_grid_dims: [5, 3, 9],
            occupied_blocks: 10,
            total_blocks: 135,
            active_voxels: 500,
            occupancy_ratio: 0.08,
            surfel_count: 0,
            surfel_skinned_joints: 0,
            surfel_vram_bytes: 0,
            surfel_lod_tiers: 0,
            surfel_coverage_ratio: 0.0,
            anim_report: None,
        };
        let (pack, bundle) = build_showroom_from_parts(bricks, rig, &report, "hero");
        let limits = VoxletLimits::default();
        let pack_val = validate_asset_pack(&pack, &limits);
        assert!(pack_val.is_valid(), "pack errors: {:?}", pack_val.errors);
        let bundle_val = validate_world_bundle(&bundle, &limits);
        assert!(
            bundle_val.is_valid(),
            "bundle errors: {:?}",
            bundle_val.errors
        );
        let spatial_val = validate_world_spatial(&bundle, true);
        assert!(
            spatial_val.is_valid(),
            "strict spatial errors: {:?}",
            spatial_val.errors
        );
    }

    #[test]
    fn non_humanoid_rig_attaches_zero_sockets() {
        let mut bricks = vec![make_box_sparse_brick(
            "wheel",
            [12, 12, 12],
            [0.5, 0.5, 0.0],
        )];
        let mut rig = RigTemplate {
            id: "car_rig".into(),
            walk_reference_speed: 1.0,
            bones: vec![RigBoneSpec {
                id: "root".into(),
                parent_index: None,
                rest_offset: [0.0; 3],
                rest_rotation_quat: [0.0, 0.0, 0.0, 1.0],
                rest_scale: [1.0; 3],
                visual: BoneVisual::Brick {
                    brick_id: "wheel".into(),
                    default_frame: 0,
                },
            }],
            clips: Vec::new(),
            sockets: Vec::new(),
            extensions: None,
        };
        assert_eq!(
            attach_modular_sockets_to_rig(&mut rig, &mut bricks, [12, 12, 12]),
            0
        );
        assert!(rig.sockets.is_empty());
        assert_eq!(bricks.len(), 1);
    }
}
