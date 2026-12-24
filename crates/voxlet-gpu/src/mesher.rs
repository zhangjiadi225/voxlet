//! Sparse `32×32×32` world chunk Greedy Quad Mesher with 4-level baked Voxel Corner AO.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use voxlet_format::{MaterialKind, MaterialPalette, SparseWorldChunk, CHUNK_SIDE};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct ChunkVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub ao: f32,
    pub palette_index: u32,
    pub outline_group: u32,
}

pub struct MeshedChunkCpu {
    pub coord: [i32; 3],
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
    pub vertices: Vec<ChunkVertex>,
    pub indices: Vec<u32>,
}

/// Computes classic 0..3 voxel vertex ambient occlusion factor mapped to `[0.38 .. 1.0]`.
#[inline]
fn vertex_ao(side1: bool, side2: bool, corner: bool) -> u8 {
    if side1 && side2 {
        0
    } else {
        3 - (side1 as u8 + side2 as u8 + corner as u8)
    }
}

#[inline]
fn ao_level_to_float(level: u8) -> f32 {
    match level {
        0 => 0.42,
        1 => 0.64,
        2 => 0.82,
        _ => 1.0,
    }
}

/// Meshes a `32×32×32` chunk, merging coplanar quads sharing `(material, corner_ao)` and culling hidden interior faces.
/// `neighbor_lookup` allows seamless cross-chunk occlusion & AO across adjacent `32³` world chunks.
pub fn greedy_mesh_chunk<F>(
    chunk: &SparseWorldChunk,
    palette: &MaterialPalette,
    sample_world_voxel: F,
) -> Option<MeshedChunkCpu>
where
    F: Fn(i32, i32, i32) -> u8,
{
    if chunk.occupancy_mask == 0 {
        return None;
    }

    let base_wx = chunk.coord[0] * (CHUNK_SIDE as i32);
    let base_wy = chunk.coord[1] * (CHUNK_SIDE as i32);
    let base_wz = chunk.coord[2] * (CHUNK_SIDE as i32);

    let is_solid = |wx: i32, wy: i32, wz: i32| -> bool {
        let mat = sample_world_voxel(wx, wy, wz);
        if mat == 0 {
            return false;
        }
        let kind = palette
            .slots
            .get(mat as usize)
            .map(|s| s.kind)
            .unwrap_or(MaterialKind::Solid);
        kind != MaterialKind::Water
    };

    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    // 6 cardinal face directions: (axis: 0=X,1=Y,2=Z, dir_sign: -1 or +1)
    for axis in 0..3usize {
        let u_axis = (axis + 1) % 3;
        let v_axis = (axis + 2) % 3;

        for &sign in &[-1i32, 1i32] {
            let mut normal = [0.0f32; 3];
            normal[axis] = sign as f32;

            // 2D slice mask storing packed `(mat: u8, ao00: u8, ao10: u8, ao11: u8, ao01: u8)`
            let mut mask = [(0u8, [3u8; 4]); CHUNK_SIDE * CHUNK_SIDE];

            for d in 0..(CHUNK_SIDE as i32) {
                mask.fill((0, [3; 4]));
                let mut any_face = false;

                for v in 0..(CHUNK_SIDE as i32) {
                    for u in 0..(CHUNK_SIDE as i32) {
                        let mut lpos = [0i32; 3];
                        lpos[axis] = d;
                        lpos[u_axis] = u;
                        lpos[v_axis] = v;

                        let wx = base_wx + lpos[0];
                        let wy = base_wy + lpos[1];
                        let wz = base_wz + lpos[2];
                        let mat = sample_world_voxel(wx, wy, wz);
                        if mat == 0 {
                            continue;
                        }
                        let kind = palette
                            .slots
                            .get(mat as usize)
                            .map(|s| s.kind)
                            .unwrap_or(MaterialKind::Solid);
                        if kind == MaterialKind::Water {
                            continue;
                        }

                        let mut npos = [wx, wy, wz];
                        npos[axis] += sign;
                        if is_solid(npos[0], npos[1], npos[2]) {
                            continue;
                        }

                        // Compute 4-corner Voxel Ambient Occlusion in the neighbor air plane `npos`
                        let sample_air_neighbor = |du: i32, dv: i32| -> bool {
                            let mut p = npos;
                            p[u_axis] += du;
                            p[v_axis] += dv;
                            is_solid(p[0], p[1], p[2])
                        };

                        let s_um = sample_air_neighbor(-1, 0);
                        let s_up = sample_air_neighbor(1, 0);
                        let s_vm = sample_air_neighbor(0, -1);
                        let s_vp = sample_air_neighbor(0, 1);
                        let c_mm = sample_air_neighbor(-1, -1);
                        let c_pm = sample_air_neighbor(1, -1);
                        let c_pp = sample_air_neighbor(1, 1);
                        let c_mp = sample_air_neighbor(-1, 1);

                        let ao = [
                            vertex_ao(s_um, s_vm, c_mm), // (0, 0)
                            vertex_ao(s_up, s_vm, c_pm), // (1, 0)
                            vertex_ao(s_up, s_vp, c_pp), // (1, 1)
                            vertex_ao(s_um, s_vp, c_mp), // (0, 1)
                        ];
                        mask[(v as usize) * CHUNK_SIDE + (u as usize)] = (mat, ao);
                        any_face = true;
                    }
                }

                if !any_face {
                    continue;
                }

                // Greedy merge identical `(mat, ao)` cells into maximal rectangles
                for v in 0..CHUNK_SIDE {
                    let mut u = 0;
                    while u < CHUNK_SIDE {
                        let cell = mask[v * CHUNK_SIDE + u];
                        if cell.0 == 0 {
                            u += 1;
                            continue;
                        }

                        let mut w = 1usize;
                        while u + w < CHUNK_SIDE && mask[v * CHUNK_SIDE + u + w] == cell {
                            w += 1;
                        }

                        let mut h = 1usize;
                        'outer: while v + h < CHUNK_SIDE {
                            for k in 0..w {
                                if mask[(v + h) * CHUNK_SIDE + u + k] != cell {
                                    break 'outer;
                                }
                            }
                            h += 1;
                        }

                        for dv in 0..h {
                            for du in 0..w {
                                mask[(v + dv) * CHUNK_SIDE + u + du] = (0, [3; 4]);
                            }
                        }

                        let slice_coord = (if sign > 0 { d + 1 } else { d }) as f32;
                        let u0 = u as f32;
                        let v0 = v as f32;
                        let u1 = (u + w) as f32;
                        let v1 = (v + h) as f32;

                        let make_pos = |cu: f32, cv: f32| -> [f32; 3] {
                            let mut p = [0.0f32; 3];
                            p[axis] = slice_coord;
                            p[u_axis] = cu;
                            p[v_axis] = cv;
                            [
                                base_wx as f32 + p[0],
                                base_wy as f32 + p[1],
                                base_wz as f32 + p[2],
                            ]
                        };

                        let p00 = make_pos(u0, v0);
                        let p10 = make_pos(u1, v0);
                        let p11 = make_pos(u1, v1);
                        let p01 = make_pos(u0, v1);

                        let (mat_idx, ao) = cell;
                        // Group terrain ground separately from architecture structures for crisp silhouette outlines
                        let kind = palette
                            .slots
                            .get(mat_idx as usize)
                            .map(|s| s.kind)
                            .unwrap_or(MaterialKind::Solid);
                        let outline_grp = if kind == MaterialKind::SilkGround {
                            1u32
                        } else {
                            2u32
                        };

                        let base_vi = vertices.len() as u32;
                        vertices.push(ChunkVertex {
                            position: p00,
                            normal,
                            ao: ao_level_to_float(ao[0]),
                            palette_index: mat_idx as u32,
                            outline_group: outline_grp,
                        });
                        vertices.push(ChunkVertex {
                            position: p10,
                            normal,
                            ao: ao_level_to_float(ao[1]),
                            palette_index: mat_idx as u32,
                            outline_group: outline_grp,
                        });
                        vertices.push(ChunkVertex {
                            position: p11,
                            normal,
                            ao: ao_level_to_float(ao[2]),
                            palette_index: mat_idx as u32,
                            outline_group: outline_grp,
                        });
                        vertices.push(ChunkVertex {
                            position: p01,
                            normal,
                            ao: ao_level_to_float(ao[3]),
                            palette_index: mat_idx as u32,
                            outline_group: outline_grp,
                        });

                        let flip_diag = (ao[0] as u16 + ao[2] as u16) < (ao[1] as u16 + ao[3] as u16);
                        if sign > 0 {
                            if !flip_diag {
                                indices.extend_from_slice(&[
                                    base_vi,
                                    base_vi + 1,
                                    base_vi + 2,
                                    base_vi,
                                    base_vi + 2,
                                    base_vi + 3,
                                ]);
                            } else {
                                indices.extend_from_slice(&[
                                    base_vi + 1,
                                    base_vi + 2,
                                    base_vi + 3,
                                    base_vi + 1,
                                    base_vi + 3,
                                    base_vi,
                                ]);
                            }
                        } else if !flip_diag {
                            indices.extend_from_slice(&[
                                base_vi,
                                base_vi + 2,
                                base_vi + 1,
                                base_vi,
                                base_vi + 3,
                                base_vi + 2,
                            ]);
                        } else {
                            indices.extend_from_slice(&[
                                base_vi + 1,
                                base_vi + 3,
                                base_vi + 2,
                                base_vi + 1,
                                base_vi,
                                base_vi + 3,
                            ]);
                        }

                        u += w;
                    }
                }
            }
        }
    }

    if indices.is_empty() {
        return None;
    }

    let min = Vec3::new(base_wx as f32, base_wy as f32, base_wz as f32);
    let max = min + Vec3::splat(CHUNK_SIDE as f32);

    Some(MeshedChunkCpu {
        coord: chunk.coord,
        aabb_min: min,
        aabb_max: max,
        vertices,
        indices,
    })
}
