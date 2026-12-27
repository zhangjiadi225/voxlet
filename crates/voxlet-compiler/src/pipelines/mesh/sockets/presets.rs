//! Geometry and labels used only by the existing opt-in humanoid socket preset.

use super::{SparseBrickBuilder, SurfaceVoxel};
use glam::Vec3;
use voxlet_format::VoxelBrickAsset;

pub(super) struct Part {
    pub id: &'static str,
    pub label: &'static str,
    pub brick: VoxelBrickAsset,
}

pub(super) fn head(height: f32) -> [Part; 3] {
    [
        Part {
            id: "crown",
            label: "Royal Crown",
            brick: build_socket_crown(height),
        },
        Part {
            id: "halo",
            label: "Golden Halo",
            brick: build_socket_halo(height),
        },
        Part {
            id: "antenna",
            label: "Cyber Antenna",
            brick: build_socket_antenna(height),
        },
    ]
}

pub(super) fn hand(height: f32) -> [Part; 2] {
    [
        Part {
            id: "blade",
            label: "Energy Blade",
            brick: build_socket_blade(height),
        },
        Part {
            id: "staff",
            label: "Arcane Staff",
            brick: build_socket_staff(height),
        },
    ]
}

pub(super) fn back(height: f32) -> [Part; 1] {
    [Part {
        id: "jetpack",
        label: "Voxel Jetpack",
        brick: build_socket_jetpack(height),
    }]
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
