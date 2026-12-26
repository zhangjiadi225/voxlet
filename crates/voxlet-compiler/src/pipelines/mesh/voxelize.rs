use std::collections::HashMap;

use glam::{Vec2, Vec3};
use voxlet_format::{
    encode_octahedral_normal, SparseSurfaceVolume, VoxelBrickAsset, VoxelBrickFrame,
    SURFACE_BLOCK_WORDS, SURFACE_EMPTY_CELL,
};

use super::types::{
    linear_to_srgb, sample_tex_rgba, srgb_to_linear, AlphaMode, BakeMeshReport, LoadedMesh,
    VoxelAccum,
};

/// Rasterizes a loaded 3D mesh surface conservatively into a 2-level `8×8×8` `SparseSurfaceVolume`
/// preserving true-color RGB8 samples and smooth octahedral-encoded surface normals.
pub fn bake_mesh_to_sparse_brick(
    mesh: &LoadedMesh,
    brick_id: impl Into<String>,
    max_resolution: u16,
) -> (VoxelBrickAsset, BakeMeshReport) {
    let res = max_resolution.clamp(16, 384) as f32;
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for tri in &mesh.triangles {
        for p in tri.pos {
            bmin = bmin.min(p);
            bmax = bmax.max(p);
        }
    }
    if !bmin.x.is_finite() {
        bmin = Vec3::ZERO;
        bmax = Vec3::ONE;
    }

    let extent = (bmax - bmin).max(Vec3::splat(1e-4));
    let max_ext = extent.max_element();
    let scale = (res - 2.0) / max_ext;

    let dims_x = ((extent.x * scale).ceil() as u16)
        .saturating_add(2)
        .clamp(8, 384);
    let dims_y = ((extent.y * scale).ceil() as u16)
        .saturating_add(2)
        .clamp(8, 384);
    let dims_z = ((extent.z * scale).ceil() as u16)
        .saturating_add(2)
        .clamp(8, 384);

    let mut accum: HashMap<(u16, u16, u16), VoxelAccum> = HashMap::new();

    for tri in &mesh.triangles {
        let p0 = (tri.pos[0] - bmin) * scale + Vec3::splat(1.0);
        let p1 = (tri.pos[1] - bmin) * scale + Vec3::splat(1.0);
        let p2 = (tri.pos[2] - bmin) * scale + Vec3::splat(1.0);
        let e1 = p1.distance(p0);
        let e2 = p2.distance(p0);
        let e3 = p2.distance(p1);
        let max_edge = e1.max(e2).max(e3);
        let steps = (max_edge / 0.35).ceil().clamp(1.0, 512.0) as i32;
        let tex = tri.texture_idx.and_then(|ti| mesh.textures.get(ti));
        let mr_tex = tri.mr_texture_idx.and_then(|ti| mesh.textures.get(ti));
        let em_tex = tri
            .emissive_texture_idx
            .and_then(|ti| mesh.textures.get(ti));

        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let rem = steps - i;
            for j in 0..=rem {
                let v = j as f32 / steps as f32;
                let w = 1.0 - u - v;
                let p = p0 * w + p1 * u + p2 * v;
                let n = (tri.norm[0] * w + tri.norm[1] * u + tri.norm[2] * v).normalize_or(Vec3::Z);
                let uv = tri.uv[0] * w + tri.uv[1] * u + tri.uv[2] * v;
                let v_gltf = 1.0 - uv.y;
                let uv_t = Vec2::new(
                    uv.x * tri.uv_scale.x + tri.uv_offset.x,
                    1.0 - (v_gltf * tri.uv_scale.y + tri.uv_offset.y),
                );

                let vcol = [
                    tri.color[0][0] * w + tri.color[1][0] * u + tri.color[2][0] * v,
                    tri.color[0][1] * w + tri.color[1][1] * u + tri.color[2][1] * v,
                    tri.color[0][2] * w + tri.color[1][2] * u + tri.color[2][2] * v,
                    tri.color[0][3] * w + tri.color[1][3] * u + tri.color[2][3] * v,
                ];
                let (mut base_lin, eff_alpha) = if let Some(t) = tex {
                    let tc = sample_tex_rgba(t, uv_t);
                    (
                        [
                            srgb_to_linear(tc[0]) * tri.base_color[0] * vcol[0],
                            srgb_to_linear(tc[1]) * tri.base_color[1] * vcol[1],
                            srgb_to_linear(tc[2]) * tri.base_color[2] * vcol[2],
                        ],
                        tc[3] * tri.base_color[3] * vcol[3],
                    )
                } else {
                    (
                        [
                            tri.base_color[0] * vcol[0],
                            tri.base_color[1] * vcol[1],
                            tri.base_color[2] * vcol[2],
                        ],
                        tri.base_color[3] * vcol[3],
                    )
                };

                if !tri.is_glass
                    && ((tri.alpha_mode == AlphaMode::Mask && eff_alpha < tri.alpha_cutoff)
                        || (tri.alpha_mode == AlphaMode::Blend && eff_alpha < 0.25))
                {
                    continue;
                }

                let (roughness, metallic) = if tri.is_glass {
                    base_lin = [0.015, 0.035, 0.065];
                    (0.05f32, 0.28f32)
                } else if let Some(mt) = mr_tex {
                    let mc = sample_tex_rgba(mt, uv_t);
                    (
                        (mc[1] * tri.roughness_factor).clamp(0.04, 1.0),
                        (mc[2] * tri.metallic_factor).clamp(0.0, 1.0),
                    )
                } else {
                    (
                        tri.roughness_factor.clamp(0.04, 1.0),
                        tri.metallic_factor.clamp(0.0, 1.0),
                    )
                };

                let em_lin = if let Some(et) = em_tex {
                    let ec = sample_tex_rgba(et, uv_t);
                    [
                        srgb_to_linear(ec[0]) * tri.emissive_factor[0],
                        srgb_to_linear(ec[1]) * tri.emissive_factor[1],
                        srgb_to_linear(ec[2]) * tri.emissive_factor[2],
                    ]
                } else {
                    tri.emissive_factor
                };
                let em_mag = em_lin[0].max(em_lin[1]).max(em_lin[2]);
                let emissive_val = if em_mag > 0.04 {
                    base_lin = [
                        base_lin[0].max(em_lin[0]).min(1.0),
                        base_lin[1].max(em_lin[1]).min(1.0),
                        base_lin[2].max(em_lin[2]).min(1.0),
                    ];
                    (em_mag / 1.5).clamp(0.0, 1.0)
                } else {
                    0.0
                };

                let vx = (p.x.floor() as i32).clamp(0, dims_x as i32 - 1) as u16;
                let vy = (p.y.floor() as i32).clamp(0, dims_y as i32 - 1) as u16;
                let vz = (p.z.floor() as i32).clamp(0, dims_z as i32 - 1) as u16;
                let entry = accum.entry((vx, vy, vz)).or_default();
                entry.r += base_lin[0];
                entry.g += base_lin[1];
                entry.b += base_lin[2];
                entry.nx += n.x;
                entry.ny += n.y;
                entry.nz += n.z;
                entry.rough += roughness;
                entry.metallic += metallic;
                entry.emissive += emissive_val;
                entry.count += 1.0;
            }
        }
    }

    let gx = dims_x.div_ceil(8);
    let gy = dims_y.div_ceil(8);
    let gz = dims_z.div_ceil(8);
    let total_blocks = (gx as usize) * (gy as usize) * (gz as usize);
    let mut macro_cells = vec![SURFACE_EMPTY_CELL; total_blocks];
    let mut blocks: Vec<Vec<u32>> = Vec::new();
    let active_voxels = accum.len();

    // Precompute the 18 local 3x3x3 neighbor offsets (Manhattan distance 1..=2) for cavity AO.
    let mut ao_offsets = Vec::with_capacity(18);
    for dz in -1i32..=1 {
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let man = dx.abs() + dy.abs() + dz.abs();
                if (1..=2).contains(&man) {
                    ao_offsets.push((
                        dx,
                        dy,
                        dz,
                        Vec3::new(dx as f32, dy as f32, dz as f32).normalize(),
                    ));
                }
            }
        }
    }

    for (&(vx, vy, vz), a) in &accum {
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

        let inv_c = 1.0 / a.count.max(1.0);
        let unit_n = Vec3::new(a.nx, a.ny, a.nz).normalize_or(Vec3::Z);
        let metallic = (a.metallic * inv_c).clamp(0.0, 1.0);
        let rough = (a.rough * inv_c).clamp(0.04, 1.0);
        let emissive = (a.emissive * inv_c).clamp(0.0, 1.0);

        // Smooth hemisphere crevice AO: only neighbors clearly *above* the local tangent plane
        // contribute, eliminating stair-step contour rings on smooth convex curves while keeping
        // deep contact shadows in wheel wells, skirt folds, and undercuts.
        let mut occ_weight = 0.0f32;
        for &(dx, dy, dz, dir) in &ao_offsets {
            let w = dir.dot(unit_n) - 0.35;
            if w <= 0.0 {
                continue;
            }
            let nx = vx as i32 + dx;
            let ny = vy as i32 + dy;
            let nz = vz as i32 + dz;
            if nx >= 0
                && ny >= 0
                && nz >= 0
                && accum.contains_key(&(nx as u16, ny as u16, nz as u16))
            {
                occ_weight += w;
            }
        }
        let cavity_ao = (1.0 - (occ_weight / 2.2).min(1.0) * 0.45).clamp(0.55, 1.0);
        let ao_mul = 1.0 - (1.0 - cavity_ao) * (1.0 - emissive);

        let r = (linear_to_srgb(a.r * inv_c * ao_mul) * 255.0).round() as u8;
        let g = (linear_to_srgb(a.g * inv_c * ao_mul) * 255.0).round() as u8;
        let b = (linear_to_srgb(a.b * inv_c * ao_mul) * 255.0).round() as u8;
        // Pack metallic into Word 0 alpha (1..=255; legacy alpha=255 decodes as metallic=0.0).
        let meta_a = (255.0 - metallic * 254.0).round().clamp(1.0, 255.0) as u8;
        let rgba_u32 = u32::from_le_bytes([r, g, b, meta_a]);

        let oct = encode_octahedral_normal([unit_n.x, unit_n.y, unit_n.z]);
        let rough_u8 = (rough * 255.0).round() as u8;
        let emissive_u8 = (emissive * 255.0).round() as u8;
        let norm_u32 = u32::from_le_bytes([oct[0], oct[1], rough_u8, emissive_u8]);

        blocks[blk_id as usize][w_off] = rgba_u32;
        blocks[blk_id as usize][w_off + 1] = norm_u32;
    }

    let sparse = SparseSurfaceVolume {
        grid_dims: [gx, gy, gz],
        macro_cells,
        blocks,
    };
    let report = BakeMeshReport {
        brick_dims: [dims_x, dims_y, dims_z],
        macro_grid_dims: [gx, gy, gz],
        occupied_blocks: sparse.blocks.len(),
        total_blocks,
        active_voxels,
        occupancy_ratio: sparse.occupancy_ratio(),
        surfel_count: 0,
        surfel_skinned_joints: 0,
        surfel_vram_bytes: 0,
        surfel_lod_tiers: 0,
        surfel_coverage_ratio: 0.0,
        anim_report: None,
    };

    let brick = VoxelBrickAsset {
        id: brick_id.into(),
        dims: [dims_x, dims_y, dims_z],
        pivot: [0.5, 0.5, 0.0],
        frames: vec![VoxelBrickFrame {
            name: "surface_0".into(),
            voxels: Vec::new(),
            sparse_surface: Some(sparse),
        }],
    };
    (brick, report)
}
