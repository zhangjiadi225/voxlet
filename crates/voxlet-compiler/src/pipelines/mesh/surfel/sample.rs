//! Exterior shell filtering, area-weighted low-discrepancy sampling, normal-aware blue-noise
//! pruning, offline hole-coverage calibration, and progressive prefix-LOD ordering for `SurfelAsset`.

mod oriented;
mod static_parts;
pub(crate) use oriented::{pack_oriented, OrientedSkin};

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use glam::{Mat3, Mat4, Quat, Vec3};
use image::RgbaImage;
use voxlet_format::{
    BoneVisual, LoopMode, MotionClip3D, RigBoneSpec, RigTemplate, SurfelAsset, SurfelLodLevel,
    SurfelRigBinding, SurfelSkinStream, UnpackedSurfel,
};

use super::super::anim::{
    bbox_of_tris, compute_joint_world_mats, is_clip_loop_seamless, sample_surfel_tracks,
    sanitize_clip_id,
};
use super::super::types::{
    linear_to_srgb, sample_triangle_material, AnimImportReport, BakeMeshReport, BakedTriangle,
    GlbAnimProperty, GlbJointSpec, LoadedAnimatedGlb, LoadedMesh, SkinnedBakedTriangle,
};
use super::super::MIN_SURFEL_TARGET;
use super::grid::{
    detect_sharp_triangle_edges, morton3d_normalized, point_to_segment_dist, worker_thread_count,
    FlatSpatialGrid, IntrusiveSpatialGrid,
};

const MAX_SURFEL_HARD_CAP: usize = 650_000;

#[derive(Clone)]
struct CandidateSurfel {
    // Keep the sampling address on the candidate through pruning and LOD permutation.
    source_triangle: u32,
    barycentric: [f32; 3],
    /// Scaled rest-pose position used for surface spacing, AO, LOD & coverage verification.
    rest_pos: Vec3,
    /// Scaled bind-pose position stored inside `SurfelAsset.points` (equals `rest_pos` for static).
    bind_pos: Vec3,
    /// Smooth surface normal in bind space (rest normal for static).
    bind_norm: Vec3,
    /// Smooth surface normal in rest space (for normal-aware pruning & crevice AO).
    rest_norm: Vec3,
    base_lin: [f32; 3],
    metallic: f32,
    roughness: f32,
    emissive: f32,
    /// Local skin joint indices (already remapped into `joint_palette`) and weights.
    skin_joints: [u16; 4],
    skin_weights: [f32; 4],
    /// Local coverage radius in scaled model units (refined offline against hole probes).
    radius: f32,
    /// Distance in scaled units to the nearest sharp crease/boundary edge of its source triangle.
    sharp_edge_dist: f32,
    /// Adaptive target spacing (`0.78x` on high-contrast details, `1.0x` on edges/curvature/joints, up to `1.55x` on flat planes).
    target_spacing: f32,
    /// True when sampled from an unlit / anime MToon material (`KHR_materials_unlit`).
    is_unlit: bool,
    /// Visibility-toggle isolation group (`0` = always-visible rest geometry; `>0` = scale-toggled
    /// expression swap or stowed prop so mutually exclusive meshes never prune/shadow each other).
    toggle_group: u16,
}

#[derive(Clone, Copy)]
struct ProbePoint {
    pos: Vec3,
    norm: Vec3,
    toggle_group: u16,
}

#[inline]
fn is_near_zero_scale(s: Vec3) -> bool {
    s.x.abs() < 1e-4 || s.y.abs() < 1e-4 || s.z.abs() < 1e-4
}

/// Filters completely enclosed interior dead triangles for closed static meshes via an offline
/// coarse-grid exterior air flood fill. Conservatively falls back to keeping all triangles if
/// exterior reachability would discard >85% of surface area (e.g., thin open sheets / flipped shells).
/// When `occluder_mask` is provided, only `occluder_mask[ti]` triangles populate the occupancy
/// grid, and `!occluder_mask[ti]` triangles (visibility-toggled swaps/props) are always kept.
fn filter_exterior_triangles(
    tris: &[BakedTriangle],
    bmin: Vec3,
    bmax: Vec3,
    grid_res: i32,
    occluder_mask: Option<&[bool]>,
) -> Vec<bool> {
    let n = tris.len();
    if n < 32 {
        return vec![true; n];
    }
    let extent = (bmax - bmin).max(Vec3::splat(1e-4));
    let max_ext = extent.max_element();
    let pad = 2i32;
    let dims = [
        ((extent.x / max_ext) * grid_res as f32)
            .ceil()
            .clamp(4.0, grid_res as f32) as i32
            + pad * 2,
        ((extent.y / max_ext) * grid_res as f32)
            .ceil()
            .clamp(4.0, grid_res as f32) as i32
            + pad * 2,
        ((extent.z / max_ext) * grid_res as f32)
            .ceil()
            .clamp(4.0, grid_res as f32) as i32
            + pad * 2,
    ];
    let scale = (grid_res as f32) / max_ext;
    let total = (dims[0] * dims[1] * dims[2]) as usize;
    let mut occ = vec![false; total];
    let cell_idx = |x: i32, y: i32, z: i32| -> usize { ((z * dims[1] + y) * dims[0] + x) as usize };
    let to_cell = |p: Vec3| -> [i32; 3] {
        let q = (p - bmin) * scale + Vec3::splat(pad as f32);
        [
            (q.x.floor() as i32).clamp(1, dims[0] - 2),
            (q.y.floor() as i32).clamp(1, dims[1] - 2),
            (q.z.floor() as i32).clamp(1, dims[2] - 2),
        ]
    };

    // Conservative coarse rasterization of all occluding triangles onto the occupancy grid.
    for (ti, tri) in tris.iter().enumerate() {
        if let Some(om) = occluder_mask {
            if !om[ti] {
                continue;
            }
        }
        let p0 = (tri.pos[0] - bmin) * scale + Vec3::splat(pad as f32);
        let p1 = (tri.pos[1] - bmin) * scale + Vec3::splat(pad as f32);
        let p2 = (tri.pos[2] - bmin) * scale + Vec3::splat(pad as f32);
        let max_edge = p1.distance(p0).max(p2.distance(p0)).max(p2.distance(p1));
        let steps = (max_edge / 0.5).ceil().clamp(1.0, 48.0) as i32;
        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let rem = steps - i;
            for j in 0..=rem {
                let v = j as f32 / steps as f32;
                let w = 1.0 - u - v;
                let p = p0 * w + p1 * u + p2 * v;
                let cx = (p.x.floor() as i32).clamp(1, dims[0] - 2);
                let cy = (p.y.floor() as i32).clamp(1, dims[1] - 2);
                let cz = (p.z.floor() as i32).clamp(1, dims[2] - 2);
                occ[cell_idx(cx, cy, cz)] = true;
            }
        }
    }

    // BFS flood fill from exterior air border (0, 0, 0).
    let mut ext_air = vec![false; total];
    let mut queue = VecDeque::new();
    let start = cell_idx(0, 0, 0);
    ext_air[start] = true;
    queue.push_back((0i32, 0i32, 0i32));
    while let Some((x, y, z)) = queue.pop_front() {
        for (dx, dy, dz) in [
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ] {
            let nx = x + dx;
            let ny = y + dy;
            let nz = z + dz;
            if nx < 0 || ny < 0 || nz < 0 || nx >= dims[0] || ny >= dims[1] || nz >= dims[2] {
                continue;
            }
            let ni = cell_idx(nx, ny, nz);
            if !ext_air[ni] && !occ[ni] {
                ext_air[ni] = true;
                queue.push_back((nx, ny, nz));
            }
        }
    }

    // A triangle is exterior-reachable if any of its sample points touches a 26-neighbor of ext_air.
    let mut keep = vec![false; n];
    let mut kept_count = 0usize;
    for (ti, tri) in tris.iter().enumerate() {
        if let Some(om) = occluder_mask {
            if !om[ti] {
                keep[ti] = true;
                kept_count += 1;
                continue;
            }
        }
        let samples = [
            tri.pos[0],
            tri.pos[1],
            tri.pos[2],
            (tri.pos[0] + tri.pos[1] + tri.pos[2]) / 3.0,
        ];
        'tri_check: for sp in samples {
            let [cx, cy, cz] = to_cell(sp);
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let nx = (cx + dx).clamp(0, dims[0] - 1);
                        let ny = (cy + dy).clamp(0, dims[1] - 1);
                        let nz = (cz + dz).clamp(0, dims[2] - 1);
                        if ext_air[cell_idx(nx, ny, nz)] {
                            keep[ti] = true;
                            kept_count += 1;
                            break 'tri_check;
                        }
                    }
                }
            }
        }
    }

    if kept_count * 7 < n {
        vec![true; n]
    } else {
        keep
    }
}

/// R2 2D quasi-random low-discrepancy sequence in `[0, 1)^2` for uniform deterministic triangle sampling.
#[inline]
fn r2_sample(idx: u64) -> (f32, f32) {
    // Generalized golden ratio plastic constant g = 1.324717957244746...
    const A1: f64 = 0.754_877_666_246_692_7;
    const A2: f64 = 0.569_840_290_998_053_2;
    let n = (idx + 1) as f64;
    let u = (0.5 + A1 * n).fract() as f32;
    let v = (0.5 + A2 * n).fract() as f32;
    (u, v)
}

/// Merges up to 12 vertex skin influences across a triangle by **joint ID** (never by slot index),
/// keeping the Top-4 weights normalized.
fn interpolate_tri_skin_by_joint_id(
    joints: &[[u16; 4]; 3],
    weights: &[[f32; 4]; 3],
    bary: [f32; 3],
) -> ([u16; 4], [f32; 4]) {
    let mut accum: [(u16, f32); 12] = [(0, 0.0); 12];
    let mut len = 0usize;
    for k in 0..3 {
        let bk = bary[k];
        if bk <= 1e-6 {
            continue;
        }
        for s in 0..4 {
            let w = weights[k][s] * bk;
            if w <= 1e-6 {
                continue;
            }
            let j = joints[k][s];
            if let Some(slot) = accum[..len].iter_mut().find(|e| e.0 == j) {
                slot.1 += w;
            } else if len < 12 {
                accum[len] = (j, w);
                len += 1;
            }
        }
    }
    if len == 0 {
        return ([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
    }
    accum[..len].sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut out_j = [0u16; 4];
    let mut out_w = [0.0f32; 4];
    let mut sum = 0.0f32;
    for i in 0..len.min(4) {
        out_j[i] = accum[i].0;
        out_w[i] = accum[i].1;
        sum += accum[i].1;
    }
    if sum > 1e-6 {
        let inv = 1.0 / sum;
        for w in &mut out_w {
            *w *= inv;
        }
    } else {
        out_w = [1.0, 0.0, 0.0, 0.0];
    }
    (out_j, out_w)
}

// A single chunk still needs to run inline on the web. Even one native
// thread would trap in the browser compiler, including during LOD calibration.
fn run_worker<'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    work: impl FnOnce() + Send + 'scope,
) {
    if cfg!(target_arch = "wasm32") {
        work();
    } else {
        scope.spawn(work);
    }
}

/// Computes surface-normal-aware crevice AO in parallel using a flat spatial grid.
fn apply_surfel_crevice_ao(surfels: &mut [CandidateSurfel], spacing: f32) {
    let n = surfels.len();
    if n == 0 {
        return;
    }
    let positions: Vec<Vec3> = surfels.iter().map(|s| s.rest_pos).collect();
    let normals: Vec<Vec3> = surfels.iter().map(|s| s.rest_norm).collect();
    let emissives: Vec<f32> = surfels.iter().map(|s| s.emissive).collect();
    let unlits: Vec<bool> = surfels.iter().map(|s| s.is_unlit).collect();
    let toggle_groups: Vec<u16> = surfels.iter().map(|s| s.toggle_group).collect();

    let search_r = spacing * 2.8;
    let search_r2 = search_r * search_r;
    let grid = FlatSpatialGrid::build(&positions, (search_r * 0.65).max(0.25));
    let threads = worker_thread_count(n);
    let chunk_sz = n.div_ceil(threads);
    let mut ao_muls = vec![1.0f32; n];

    std::thread::scope(|scope| {
        for (ci, out_chunk) in ao_muls.chunks_mut(chunk_sz).enumerate() {
            let start = ci * chunk_sz;
            let grid_ref = &grid;
            let pos_ref = &positions;
            let nrm_ref = &normals;
            let em_ref = &emissives;
            let unlit_ref = &unlits;
            let tg_ref = &toggle_groups;
            run_worker(scope, move || {
                for (local_i, dst) in out_chunk.iter_mut().enumerate() {
                    let i = start + local_i;
                    let p = pos_ref[i];
                    let nm = nrm_ref[i];
                    let tg_i = tg_ref[i];
                    let c = grid_ref.cell_of(p);
                    let mut occ = 0.0f32;
                    grid_ref.for_each_in_27(c, |j| {
                        if j == i {
                            return;
                        }
                        let tg_j = tg_ref[j];
                        if tg_j != 0 && tg_j != tg_i {
                            return;
                        }
                        let diff = pos_ref[j] - p;
                        let d2 = diff.length_squared();
                        if d2 < 1e-5 || d2 > search_r2 {
                            return;
                        }
                        let dist = d2.sqrt();
                        let w = (diff.dot(nm) / dist) - 0.38;
                        if w > 0.0 {
                            occ += w * (1.0 - dist / search_r);
                        }
                    });
                    // Keep anime / unlit textures clean and luminous (<= 6% crevice tint);
                    // apply gentle sculpted cavity shading (<= 24%) for PBR models.
                    let strength = if unlit_ref[i] { 0.06 } else { 0.24 };
                    let cavity_ao =
                        (1.0 - (occ / 3.2).min(1.0) * strength).clamp(1.0 - strength, 1.0);
                    *dst = 1.0 - (1.0 - cavity_ao) * (1.0 - em_ref[i]);
                }
            });
        }
    });

    for (s, ao_mul) in surfels.iter_mut().zip(ao_muls) {
        s.base_lin[0] *= ao_mul;
        s.base_lin[1] *= ao_mul;
        s.base_lin[2] *= ao_mul;
    }
}

/// Classifies local surface flatness, texture/material contrast, and skin-weight boundaries
/// in parallel so flat uniform planes relax spacing up to `1.72x` while edges, textures,
/// curved silhouettes, and bending joints retain full `1.0x` precision.
fn classify_adaptive_spacings(
    candidates: &mut [CandidateSurfel],
    base_spacing: f32,
    enable_adaptive: bool,
) {
    let n = candidates.len();
    if !enable_adaptive || n < 4096 {
        for c in candidates {
            c.target_spacing = base_spacing;
        }
        return;
    }

    let positions: Vec<Vec3> = candidates.iter().map(|c| c.rest_pos).collect();
    let normals: Vec<Vec3> = candidates.iter().map(|c| c.rest_norm).collect();
    let features: Vec<[f32; 6]> = candidates
        .iter()
        .map(|c| {
            [
                c.base_lin[0].max(0.0).sqrt(),
                c.base_lin[1].max(0.0).sqrt(),
                c.base_lin[2].max(0.0).sqrt(),
                c.metallic,
                c.roughness,
                c.emissive,
            ]
        })
        .collect();
    let skin_sig: Vec<(u16, f32)> = candidates
        .iter()
        .map(|c| (c.skin_joints[0], c.skin_weights[0]))
        .collect();
    let edge_dists: Vec<f32> = candidates.iter().map(|c| c.sharp_edge_dist).collect();
    let toggle_groups: Vec<u16> = candidates.iter().map(|c| c.toggle_group).collect();

    let search_r = base_spacing * 2.35;
    let search_r2 = search_r * search_r;
    let grid = FlatSpatialGrid::build(&positions, search_r.max(0.25));
    let threads = worker_thread_count(n);
    let chunk_sz = n.div_ceil(threads);
    let mut spacings = vec![base_spacing; n];

    std::thread::scope(|scope| {
        for (ci, out_chunk) in spacings.chunks_mut(chunk_sz).enumerate() {
            let start = ci * chunk_sz;
            let grid_ref = &grid;
            let pos_ref = &positions;
            let nrm_ref = &normals;
            let feat_ref = &features;
            let skin_ref = &skin_sig;
            let ed_ref = &edge_dists;
            let tg_ref = &toggle_groups;
            run_worker(scope, move || {
                for (local_i, dst) in out_chunk.iter_mut().enumerate() {
                    let i = start + local_i;
                    let ed = ed_ref[i];
                    if ed < base_spacing * 1.35 {
                        *dst = base_spacing;
                        continue;
                    }
                    let p = pos_ref[i];
                    let nm = nrm_ref[i];
                    let fi = feat_ref[i];
                    let (j0_i, w0_i) = skin_ref[i];
                    let tg_i = tg_ref[i];
                    let c = grid_ref.cell_of(p);

                    let mut min_ndot = 1.0f32;
                    let mut max_plane_dev = 0.0f32;
                    let mut max_mat_diff = 0.0f32;
                    let mut max_skin_diff = 0.0f32;

                    grid_ref.for_each_in_27(c, |j| {
                        if j == i || tg_ref[j] != tg_i {
                            return;
                        }
                        let diff = pos_ref[j] - p;
                        let d2 = diff.length_squared();
                        if d2 > search_r2 {
                            return;
                        }
                        let nd = nm.dot(nrm_ref[j]);
                        // Ignore opposing sheet of a thin wall when checking local flatness.
                        if nd < 0.25 {
                            return;
                        }
                        if nd < min_ndot {
                            min_ndot = nd;
                        }
                        let pdev = diff.dot(nm).abs();
                        if pdev > max_plane_dev {
                            max_plane_dev = pdev;
                        }
                        let fj = feat_ref[j];
                        let md = (fi[0] - fj[0])
                            .abs()
                            .max((fi[1] - fj[1]).abs())
                            .max((fi[2] - fj[2]).abs())
                            + (fi[3] - fj[3]).abs() * 0.5
                            + (fi[4] - fj[4]).abs() * 0.5
                            + (fi[5] - fj[5]).abs();
                        if md > max_mat_diff {
                            max_mat_diff = md;
                        }
                        let (j0_j, w0_j) = skin_ref[j];
                        let sd = if j0_i != j0_j {
                            1.0
                        } else {
                            (w0_i - w0_j).abs()
                        };
                        if sd > max_skin_diff {
                            max_skin_diff = sd;
                        }
                    });

                    if max_mat_diff > 0.14 {
                        // Concentrate sharper particle density on eyes, lips, lace, and high-contrast textures.
                        *dst = base_spacing * 0.78;
                    } else if ed > base_spacing * 2.25
                        && min_ndot > 0.97
                        && max_plane_dev < base_spacing * 0.22
                        && max_mat_diff < 0.04
                        && max_skin_diff < 0.05
                    {
                        *dst = base_spacing * 1.55;
                    } else if min_ndot > 0.94
                        && max_plane_dev < base_spacing * 0.35
                        && max_mat_diff < 0.07
                        && max_skin_diff < 0.12
                    {
                        *dst = base_spacing * 1.25;
                    } else {
                        *dst = base_spacing;
                    }
                }
            });
        }
    });

    for (c, sp) in candidates.iter_mut().zip(spacings) {
        c.target_spacing = sp;
    }
}

/// Detail-first, normal-aware adaptive Poisson / blue-noise spatial pruning using an intrusive
/// flat hash grid (zero per-cell heap allocations). High-detail edge/texture surfels are placed
/// first at full `1.0x` density; flat uniform interiors smoothly grade up to `1.72x` spacing.
fn prune_surfels_blue_noise(
    mut candidates: Vec<CandidateSurfel>,
    base_spacing: f32,
    max_keep: usize,
    static_tris: Option<&[BakedTriangle]>,
) -> Vec<CandidateSurfel> {
    if candidates.is_empty() {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by(|&a, &b| {
        candidates[a]
            .target_spacing
            .total_cmp(&candidates[b].target_spacing)
            .then_with(|| a.cmp(&b))
    });

    let max_min_dist = (base_spacing * 1.72 * 0.78).max(1e-3);
    let mut grid =
        IntrusiveSpatialGrid::with_capacity(candidates.len().min(max_keep), max_min_dist);
    let mut kept_pos: Vec<Vec3> = Vec::with_capacity(candidates.len().min(max_keep));
    let mut kept_nrm: Vec<Vec3> = Vec::with_capacity(candidates.len().min(max_keep));
    let mut kept_min_d: Vec<f32> = Vec::with_capacity(candidates.len().min(max_keep));
    let mut kept_tg: Vec<u16> = Vec::with_capacity(candidates.len().min(max_keep));
    let mut kept_indices: Vec<usize> = Vec::with_capacity(candidates.len().min(max_keep));

    for idx in order {
        if kept_indices.len() >= max_keep {
            break;
        }
        let c_pos = candidates[idx].rest_pos;
        let c_nrm = candidates[idx].rest_norm;
        let c_min_d = candidates[idx].target_spacing * 0.78;
        let c_tg = candidates[idx].toggle_group;
        let cell = grid.cell_of(c_pos);

        let too_close = grid.any_in_27(cell, |ki| {
            if kept_tg[ki] != c_tg || kept_nrm[ki].dot(c_nrm) <= 0.35 {
                return false;
            }
            let req = 0.5 * (kept_min_d[ki] + c_min_d);
            (kept_pos[ki] - c_pos).length_squared() < req * req
        });
        if !too_close {
            let ki = kept_indices.len() as u32;
            kept_indices.push(idx);
            kept_pos.push(c_pos);
            kept_nrm.push(c_nrm);
            kept_min_d.push(c_min_d);
            kept_tg.push(c_tg);
            grid.insert(ki, cell);
        }
    }

    if let Some(tris) = static_tris {
        static_parts::retain_pruned_primitives(tris, &candidates, &mut kept_indices, max_keep);
    }
    let mut slots: Vec<Option<CandidateSurfel>> = candidates.drain(..).map(Some).collect();
    let mut kept = Vec::with_capacity(kept_indices.len());
    for idx in kept_indices {
        if let Some(s) = slots[idx].take() {
            kept.push(s);
        }
    }
    kept
}

fn build_lod_tier_counts(n: usize) -> Vec<usize> {
    let tier_targets = [
        4_000usize, 6_000, 9_000, 13_000, 19_000, 28_000, 42_000, 62_000, 92_000, 136_000, 200_000,
        300_000, n,
    ];
    let mut tier_counts = Vec::with_capacity(tier_targets.len());
    for &t in &tier_targets {
        let clamped = t.min(n).max(1);
        if clamped < n && (clamped as f32) < (n as f32) * 0.015 {
            continue;
        }
        if tier_counts.last().copied() != Some(clamped) {
            tier_counts.push(clamped);
        }
    }
    if tier_counts.last().copied() != Some(n) {
        tier_counts.push(n);
    }
    tier_counts
}

/// Orders surfels into a progressive prefix-LOD sequence using hierarchical multi-scale spatial
/// strata (coarse -> fine), then sorts each discrete LOD tier slice `[prev_tier..cur_tier)` in
/// strict 30-bit 3D Morton Z-order for 4x-8x lossless LZ4 compression and GPU cache locality.
fn order_progressive_lod(
    surfels: &mut [CandidateSurfel],
    base_spacing: f32,
) -> (Vec<usize>, Vec<usize>) {
    let n = surfels.len();
    let tier_counts = build_lod_tier_counts(n);
    if n <= 16 {
        return ((0..n).collect(), tier_counts);
    }

    let mut assigned = vec![false; n];
    let mut ordered_indices = Vec::with_capacity(n);

    // 7 dyadic spatial strata from coarse (64x spacing) down to base spacing.
    let multipliers = [64.0f32, 32.0, 16.0, 8.0, 4.0, 2.0, 1.0];
    for &mul in &multipliers {
        let cell = (base_spacing * mul).max(1e-3);
        let inv_cell = 1.0 / cell;
        let mut chosen_in_stratum: HashMap<(i32, i32, i32, u8), (usize, f32)> = HashMap::new();
        for i in 0..n {
            if assigned[i] {
                continue;
            }
            let p = surfels[i].rest_pos;
            let nrm = surfels[i].rest_norm;
            let oct = if nrm.x.abs() >= nrm.y.abs() && nrm.x.abs() >= nrm.z.abs() {
                if nrm.x >= 0.0 {
                    0u8
                } else {
                    1
                }
            } else if nrm.y.abs() >= nrm.z.abs() {
                if nrm.y >= 0.0 {
                    2
                } else {
                    3
                }
            } else if nrm.z >= 0.0 {
                4
            } else {
                5
            };
            let cx = (p.x * inv_cell).floor() as i32;
            let cy = (p.y * inv_cell).floor() as i32;
            let cz = (p.z * inv_cell).floor() as i32;
            let center = Vec3::new(
                (cx as f32 + 0.5) * cell,
                (cy as f32 + 0.5) * cell,
                (cz as f32 + 0.5) * cell,
            );
            let dist2 = (p - center).length_squared();
            let key = (cx, cy, cz, oct);
            match chosen_in_stratum.get(&key) {
                Some(&(_, best_d2)) if dist2 >= best_d2 => {}
                _ => {
                    chosen_in_stratum.insert(key, (i, dist2));
                }
            }
        }
        let mut stratum_list: Vec<usize> =
            chosen_in_stratum.into_values().map(|(i, _)| i).collect();
        // Deterministic spatial-hash shuffle distributes strata evenly across discrete tier cuts.
        stratum_list.sort_by_key(|&idx| {
            let h = (idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            h ^ (h >> 27)
        });
        for idx in stratum_list {
            assigned[idx] = true;
            ordered_indices.push(idx);
        }
    }

    let mut rem: Vec<usize> = (0..n).filter(|&i| !assigned[i]).collect();
    rem.sort_by_key(|&idx| {
        let h = (idx as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h ^ (h >> 31)
    });
    ordered_indices.extend(rem);
    arrange_tiers(surfels, &mut ordered_indices, &tier_counts);
    (ordered_indices, tier_counts)
}

/// The importer and the direct surface compiler share the same within-tier codec order.
fn arrange_tiers(
    surfels: &mut [CandidateSurfel],
    ordered_indices: &mut [usize],
    tier_counts: &[usize],
) {
    let n = surfels.len();
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for s in surfels.iter() {
        bmin = bmin.min(s.bind_pos);
        bmax = bmax.max(s.bind_pos);
    }
    let inv_span = Vec3::ONE / (bmax - bmin).max(Vec3::splat(1e-4));

    // Sort each discrete LOD tier slice by 3D Morton Z-order of `bind_pos` so LZ4 SoA delta
    // encoding achieves near-optimal spatial compression without altering any prefix tier's set.
    let mut prev_t = 0usize;
    for &t in tier_counts {
        let end = t.min(ordered_indices.len());
        if end > prev_t + 1 {
            let slice = &mut ordered_indices[prev_t..end];
            slice.sort_by_key(|&idx| {
                let s = &surfels[idx];
                (
                    s.skin_joints[0],
                    morton3d_normalized(s.bind_pos, bmin, inv_span),
                )
            });
        }
        prev_t = end;
    }

    // Apply the permutation in place. Retain destination -> source for provenance.
    let mut destination = vec![0; n];
    for (dst, &src) in ordered_indices.iter().enumerate() {
        destination[src] = dst;
    }
    for i in 0..n {
        while destination[i] != i {
            let dst = destination[i];
            surfels.swap(i, dst);
            destination.swap(i, dst);
        }
    }
}

/// Evaluates offline surface coverage against dense surface probes for a prefix `0..count`
/// using a flat spatial grid, returning `(coverage_ratio, p99_needed_mul)`.
fn evaluate_prefix_coverage(
    surfels: &[CandidateSurfel],
    count: usize,
    probes: &[ProbePoint],
    base_spacing: f32,
) -> (f32, f32) {
    let k = count.min(surfels.len());
    if k == 0 || probes.is_empty() {
        return (1.0, 1.0);
    }
    let ratio = (surfels.len() as f32 / k as f32).sqrt();
    let expected_r = (base_spacing * 1.15 * ratio).max(0.35);
    let cell_sz = (expected_r * 1.9).max(0.6);

    let positions: Vec<Vec3> = surfels[..k].iter().map(|s| s.rest_pos).collect();
    let grid = FlatSpatialGrid::build(&positions, cell_sz);

    let mut covered = 0usize;
    let mut needed_ratios: Vec<f32> = Vec::with_capacity(probes.len());
    for pr in probes {
        let c = grid.cell_of(pr.pos);
        let mut best_norm_dist = f32::INFINITY;
        grid.for_each_in_27(c, |si| {
            let s = &surfels[si];
            if s.toggle_group != pr.toggle_group || s.rest_norm.dot(pr.norm) < 0.15 {
                return;
            }
            let diff = pr.pos - s.rest_pos;
            let dn = diff.dot(s.rest_norm);
            let tan_d2 = (diff - s.rest_norm * dn).length_squared();
            let eff_d = (tan_d2 + (dn * 0.65).powi(2)).sqrt();
            let norm_d = eff_d / s.radius.max(1e-4);
            if norm_d < best_norm_dist {
                best_norm_dist = norm_d;
            }
        });
        if best_norm_dist <= 1.05 {
            covered += 1;
        }
        if best_norm_dist.is_finite() {
            needed_ratios.push(best_norm_dist.min(ratio * 2.2));
        }
    }

    let cov = covered as f32 / probes.len() as f32;
    let calibrated_mul = if needed_ratios.is_empty() {
        ratio.max(1.0)
    } else {
        needed_ratios.sort_by(|a, b| a.total_cmp(b));
        let p99 = needed_ratios[(needed_ratios.len() * 99 / 100).min(needed_ratios.len() - 1)];
        p99.max(ratio * 0.94).clamp(1.0, (ratio * 1.55).max(1.45))
    };
    (cov, calibrated_mul)
}

/// Calibrates individual local surfel radii against Voronoi gaps in parallel, gently clamps
/// overhang on sharp crease edges, and evaluates all progressive LOD tiers concurrently.
fn calibrate_radii_and_build_lods(
    surfels: &mut [CandidateSurfel],
    tier_counts: &[usize],
    probes: &[ProbePoint],
    base_spacing: f32,
) -> (Vec<SurfelLodLevel>, f32) {
    let n = surfels.len();
    if n == 0 {
        return (Vec::new(), 1.0);
    }

    // Step 1: Parallel Voronoi 3rd-nearest-neighbor radius calibration with sharp-edge tightening.
    let positions: Vec<Vec3> = surfels.iter().map(|s| s.rest_pos).collect();
    let normals: Vec<Vec3> = surfels.iter().map(|s| s.rest_norm).collect();
    let target_sp: Vec<f32> = surfels.iter().map(|s| s.target_spacing).collect();
    let edge_dists: Vec<f32> = surfels.iter().map(|s| s.sharp_edge_dist).collect();
    let toggle_groups: Vec<u16> = surfels.iter().map(|s| s.toggle_group).collect();

    let cell_sz = (base_spacing * 3.4).max(0.6);
    let grid = FlatSpatialGrid::build(&positions, cell_sz);
    let threads = worker_thread_count(n);
    let chunk_sz = n.div_ceil(threads);
    let mut radii = vec![base_spacing; n];

    std::thread::scope(|scope| {
        for (ci, out_chunk) in radii.chunks_mut(chunk_sz).enumerate() {
            let start = ci * chunk_sz;
            let grid_ref = &grid;
            let pos_ref = &positions;
            let nrm_ref = &normals;
            let tsp_ref = &target_sp;
            let ed_ref = &edge_dists;
            let tg_ref = &toggle_groups;
            run_worker(scope, move || {
                for (local_i, dst) in out_chunk.iter_mut().enumerate() {
                    let i = start + local_i;
                    let p = pos_ref[i];
                    let nrm = nrm_ref[i];
                    let sp = tsp_ref[i];
                    let tg_i = tg_ref[i];
                    let c = grid_ref.cell_of(p);
                    let mut d1 = f32::INFINITY;
                    let mut d2 = f32::INFINITY;
                    let mut d3 = f32::INFINITY;
                    grid_ref.for_each_in_27(c, |j| {
                        if j == i || tg_ref[j] != tg_i || nrm_ref[j].dot(nrm) < 0.25 {
                            return;
                        }
                        let dist = (pos_ref[j] - p).length();
                        if dist < d1 {
                            d3 = d2;
                            d2 = d1;
                            d1 = dist;
                        } else if dist < d2 {
                            d3 = d2;
                            d2 = dist;
                        } else if dist < d3 {
                            d3 = dist;
                        }
                    });
                    let local_spacing = if d3.is_finite() {
                        d3
                    } else if d1.is_finite() {
                        d1
                    } else {
                        sp
                    };
                    let min_local_r = sp * 0.78;
                    let max_local_r = sp * 1.44;
                    let mut r = (local_spacing * 0.88).clamp(min_local_r, max_local_r);
                    // Trim excessive overhang past sharp hard-surface edges without opening gaps.
                    let ed = ed_ref[i];
                    if ed < base_spacing * 1.15 {
                        let edge_cap = (ed + base_spacing * 0.44).max(base_spacing * 0.78);
                        r = r.min(edge_cap);
                    }
                    *dst = r;
                }
            });
        }
    });

    for (s, r) in surfels.iter_mut().zip(radii) {
        s.radius = r;
    }

    // Step 2: Evaluate all discrete progressive LOD tiers concurrently.
    let mut tier_results = vec![(1.0f32, 1.0f32); tier_counts.len()];
    let surfels_ref: &[CandidateSurfel] = surfels;
    std::thread::scope(|scope| {
        for (&cnt, dst) in tier_counts.iter().zip(tier_results.iter_mut()) {
            run_worker(scope, move || {
                *dst = evaluate_prefix_coverage(surfels_ref, cnt, probes, base_spacing);
            });
        }
    });

    let mut lods = Vec::with_capacity(tier_counts.len());
    let mut full_coverage = 1.0f32;
    for (&cnt, &(cov, cal_mul)) in tier_counts.iter().zip(tier_results.iter()) {
        if cnt == n {
            full_coverage = cov;
        }
        lods.push(SurfelLodLevel {
            count: cnt as u32,
            radius_multiplier: if cnt == n {
                cal_mul.clamp(1.0, 1.12)
            } else {
                cal_mul
            },
        });
    }

    // Ensure radius_multiplier is monotonically non-increasing from coarse -> fine.
    for i in (0..lods.len().saturating_sub(1)).rev() {
        if lods[i].radius_multiplier < lods[i + 1].radius_multiplier {
            lods[i].radius_multiplier = lods[i + 1].radius_multiplier;
        }
    }

    (lods, full_coverage)
}

#[derive(Clone, Copy)]
struct SamplingConfig {
    origin_offset: Vec3,
    scale: f32,
    target_surfels: usize,
    base_spacing: f32,
}

fn sample_surface_candidates(
    rest_tris: &[BakedTriangle],
    bind_tris: Option<&[SkinnedBakedTriangle]>,
    textures: &[RgbaImage],
    keep_mask: &[bool],
    tri_toggle_groups: Option<&[u16]>,
    cfg: SamplingConfig,
) -> (Vec<CandidateSurfel>, Vec<ProbePoint>, f32) {
    let SamplingConfig {
        origin_offset,
        scale,
        target_surfels,
        base_spacing,
    } = cfg;
    let mut total_area = 0.0f32;
    let mut tri_areas = vec![0.0f32; rest_tris.len()];
    for (ti, tri) in rest_tris.iter().enumerate() {
        if !keep_mask[ti] {
            continue;
        }
        let p0 = (tri.pos[0] - origin_offset) * scale;
        let p1 = (tri.pos[1] - origin_offset) * scale;
        let p2 = (tri.pos[2] - origin_offset) * scale;
        let area: f32 = 0.5 * (p1 - p0).cross(p2 - p0).length();
        if area > 1e-6 && area.is_finite() {
            tri_areas[ti] = area;
            total_area += area;
        }
    }
    if total_area <= 1e-6 {
        return (Vec::new(), Vec::new(), 0.0);
    }

    // Oversample ~2.8x candidates before surface-aware blue-noise pruning.
    let oversample_budget = ((target_surfels as f32) * 2.8)
        .round()
        .clamp(MIN_SURFEL_TARGET as f32, (MAX_SURFEL_HARD_CAP as f32) * 2.2)
        as usize;
    let probe_budget = 4096usize;
    let mut candidates = Vec::with_capacity(oversample_budget);
    let mut probes = Vec::with_capacity(probe_budget);

    let sharp_edges = detect_sharp_triangle_edges(rest_tris, origin_offset, scale);
    let mut seq_idx = 0u64;
    let mut area_carry = 0.0f32;
    let mut probe_carry = 0.0f32;
    let cand_per_area = oversample_budget as f32 / total_area;
    let probe_per_area = probe_budget as f32 / total_area;

    for (ti, tri) in rest_tris.iter().enumerate() {
        let area = tri_areas[ti];
        if area <= 0.0 {
            continue;
        }
        let exact_c = area * cand_per_area + area_carry;
        let count = exact_c.floor() as usize;
        area_carry = exact_c - count as f32;

        let exact_p = area * probe_per_area + probe_carry;
        let p_count = exact_p.floor() as usize;
        probe_carry = exact_p - p_count as f32;

        if count == 0 && p_count == 0 {
            continue;
        }

        let rp0 = (tri.pos[0] - origin_offset) * scale;
        let rp1 = (tri.pos[1] - origin_offset) * scale;
        let rp2 = (tri.pos[2] - origin_offset) * scale;
        let rface_n = (rp1 - rp0).cross(rp2 - rp0).normalize_or(Vec3::Z);
        let skin_ref = bind_tris.map(|st_slice| &st_slice[ti]);

        for _ in 0..count {
            let (u, v) = r2_sample(seq_idx);
            seq_idx += 1;
            let su = u.sqrt();
            let b0 = 1.0 - su;
            let b1 = su * (1.0 - v);
            let b2 = su * v;
            let uv = tri.uv[0] * b0 + tri.uv[1] * b1 + tri.uv[2] * b2;
            let Some(mat) = sample_triangle_material(tri, textures, uv, [b0, b1, b2]) else {
                continue;
            };
            let rest_pos = rp0 * b0 + rp1 * b1 + rp2 * b2;
            let se = sharp_edges[ti];
            let mut sharp_edge_dist = f32::INFINITY;
            if se[0] {
                sharp_edge_dist = sharp_edge_dist.min(point_to_segment_dist(rest_pos, rp0, rp1));
            }
            if se[1] {
                sharp_edge_dist = sharp_edge_dist.min(point_to_segment_dist(rest_pos, rp1, rp2));
            }
            if se[2] {
                sharp_edge_dist = sharp_edge_dist.min(point_to_segment_dist(rest_pos, rp2, rp0));
            }
            let rest_norm =
                (tri.norm[0] * b0 + tri.norm[1] * b1 + tri.norm[2] * b2).normalize_or(rface_n);
            // Store surfels in scaled rest-pose rig world space so `radius` matches 1:1 with
            // `rig_rest_worlds[gi].inverse()` (avoiding 100x radius/position distortion on
            // cm-exported or rigid-bone-attached armatures like `RobotExpressive.glb`).
            let bind_pos = rest_pos;
            let bind_norm = rest_norm;
            let (skin_joints, skin_weights) = if let Some(st) = skin_ref {
                interpolate_tri_skin_by_joint_id(&st.joints, &st.weights, [b0, b1, b2])
            } else {
                ([0; 4], [1.0, 0.0, 0.0, 0.0])
            };
            let tri_tg = tri_toggle_groups
                .and_then(|tgs| tgs.get(ti).copied())
                .unwrap_or(0);
            candidates.push(CandidateSurfel {
                source_triangle: ti as u32,
                barycentric: [b0, b1, b2],
                rest_pos,
                bind_pos,
                bind_norm,
                rest_norm,
                base_lin: mat.base_lin,
                metallic: mat.metallic,
                roughness: mat.roughness,
                emissive: mat.emissive,
                skin_joints,
                skin_weights,
                radius: base_spacing * 0.9,
                sharp_edge_dist,
                target_spacing: base_spacing,
                is_unlit: tri.is_unlit,
                toggle_group: tri_tg,
            });
        }

        let probe_tg = tri_toggle_groups
            .and_then(|tgs| tgs.get(ti).copied())
            .unwrap_or(0);
        for _ in 0..p_count {
            let (u, v) = r2_sample(seq_idx);
            seq_idx += 1;
            let su = u.sqrt();
            let b0 = 1.0 - su;
            let b1 = su * (1.0 - v);
            let b2 = su * v;
            let uv = tri.uv[0] * b0 + tri.uv[1] * b1 + tri.uv[2] * b2;
            if sample_triangle_material(tri, textures, uv, [b0, b1, b2]).is_none() {
                continue;
            }
            let pos = rp0 * b0 + rp1 * b1 + rp2 * b2;
            let norm =
                (tri.norm[0] * b0 + tri.norm[1] * b1 + tri.norm[2] * b2).normalize_or(rface_n);
            probes.push(ProbePoint {
                pos,
                norm,
                toggle_group: probe_tg,
            });
        }
    }

    (candidates, probes, total_area)
}

#[allow(clippy::too_many_arguments)]
fn pack_surfel_asset(
    id: impl Into<String>,
    surfels: &[CandidateSurfel],
    surface_area: f32,
    lod_levels: Vec<SurfelLodLevel>,
    joint_palette: Option<Vec<u16>>,
    scaled_ibms: Option<&[Mat4]>,
    outline_enabled: bool,
    double_sided: bool,
    unlit_shading: bool,
) -> SurfelAsset {
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    let mut max_radius = 0.01f32;
    for s in surfels {
        bmin = bmin.min(s.bind_pos);
        bmax = bmax.max(s.bind_pos);
        max_radius = max_radius.max(s.radius);
    }
    if !bmin.x.is_finite() {
        bmin = Vec3::ZERO;
        bmax = Vec3::ONE;
    }
    // Small epsilon pad prevents zero-span axes on flat planes.
    for k in 0..3 {
        if (bmax[k] - bmin[k]).abs() < 1e-3 {
            bmin[k] -= 0.5;
            bmax[k] += 0.5;
        }
    }
    let bounds_min = bmin.to_array();
    let bounds_max = bmax.to_array();
    let radius_scale = (max_radius * 1.05).max(0.05);

    let mut points = Vec::with_capacity(surfels.len());
    for s in surfels {
        let r = (linear_to_srgb(s.base_lin[0]) * 255.0).round() as u8;
        let g = (linear_to_srgb(s.base_lin[1]) * 255.0).round() as u8;
        let b = (linear_to_srgb(s.base_lin[2]) * 255.0).round() as u8;
        let unpacked = UnpackedSurfel {
            pos: s.bind_pos.to_array(),
            radius: s.radius,
            rgb: [r, g, b],
            metallic: s.metallic,
            normal: s.bind_norm.to_array(),
            roughness: s.roughness,
            emissive: s.emissive,
        };
        points.push(SurfelAsset::pack_point(
            bounds_min,
            bounds_max,
            radius_scale,
            &unpacked,
        ));
    }

    let skin = joint_palette.map(|palette| {
        let j_count = palette.len();
        let use_extended = j_count > 256;
        let mut influences = Vec::with_capacity(surfels.len());
        let mut extended_joints = if use_extended {
            Vec::with_capacity(surfels.len())
        } else {
            Vec::new()
        };
        let mut bone_weighted_centroids = vec![[0.0f32; 4]; j_count];
        let mut bone_min = vec![Vec3::splat(f32::INFINITY); j_count];
        let mut bone_max = vec![Vec3::splat(f32::NEG_INFINITY); j_count];

        for s in surfels {
            let qw = SurfelAsset::quantize_weights_u8(s.skin_weights);
            if use_extended {
                influences.push([0u32, u32::from_le_bytes(qw)]);
                extended_joints.push(s.skin_joints);
            } else {
                let j8 = [
                    s.skin_joints[0].min(255) as u8,
                    s.skin_joints[1].min(255) as u8,
                    s.skin_joints[2].min(255) as u8,
                    s.skin_joints[3].min(255) as u8,
                ];
                influences.push([u32::from_le_bytes(j8), u32::from_le_bytes(qw)]);
            }
            for k in 0..4 {
                let wf = qw[k] as f32 / 255.0;
                if wf <= 1e-6 {
                    continue;
                }
                let lj = s.skin_joints[k] as usize;
                if lj < j_count {
                    bone_weighted_centroids[lj][0] += wf * s.bind_pos.x;
                    bone_weighted_centroids[lj][1] += wf * s.bind_pos.y;
                    bone_weighted_centroids[lj][2] += wf * s.bind_pos.z;
                    bone_weighted_centroids[lj][3] += wf;
                    if let Some(ibms) = scaled_ibms {
                        if let Some(&ibm) = ibms.get(lj) {
                            let local_p = ibm.transform_point3(s.bind_pos);
                            bone_min[lj] = bone_min[lj].min(local_p);
                            bone_max[lj] = bone_max[lj].max(local_p);
                        }
                    }
                }
            }
        }

        let bone_local_bounds = (0..j_count)
            .map(|lj| {
                if bone_min[lj].x.is_finite() {
                    (bone_min[lj].to_array(), bone_max[lj].to_array())
                } else {
                    ([0.0; 3], [0.0; 3])
                }
            })
            .collect();

        SurfelSkinStream {
            joint_palette: palette,
            influences,
            extended_joints,
            bone_weighted_centroids,
            bone_local_bounds,
        }
    });

    SurfelAsset {
        id: id.into(),
        bounds_min,
        bounds_max,
        radius_scale,
        surface_area,
        points: points.into(),
        skin,
        lod_levels,
        outline_enabled,
        double_sided,
        unlit_shading,
        morph_table: None,
    }
}

fn unique_bone_ids_for_surfel(joints: &[GlbJointSpec]) -> Vec<String> {
    let mut used = HashSet::new();
    let mut out = Vec::with_capacity(joints.len());
    for (ji, j) in joints.iter().enumerate() {
        let base = if j.name.is_empty() {
            format!("joint_{ji}")
        } else {
            j.name.clone()
        };
        if used.insert(base.clone()) {
            out.push(base);
        } else {
            let mut suffix = 1usize;
            loop {
                let cand = format!("{base}_{suffix}");
                if used.insert(cand.clone()) {
                    out.push(cand);
                    break;
                }
                suffix += 1;
            }
        }
    }
    out
}

fn surfel_budget_cap(max_surfels: Option<usize>) -> usize {
    max_surfels
        .unwrap_or(MAX_SURFEL_HARD_CAP)
        .clamp(MIN_SURFEL_TARGET, MAX_SURFEL_HARD_CAP)
}

fn compute_target_budget(
    total_area: f32,
    resolution: u16,
    max_surfels: Option<usize>,
) -> (usize, f32) {
    // At resolution `R`, one voxel is 1.0 unit; target ~1.05 unit surface spacing on hero shells
    // (roughly matching SparseSurfaceVolume density while using 3-4x less VRAM).
    let base_spacing = if resolution <= 64 {
        0.92f32
    } else if resolution <= 160 {
        1.00f32
    } else {
        1.08f32
    };
    let area_budget = (total_area / (base_spacing * base_spacing * 0.866)).round() as usize;
    let target = area_budget.clamp(MIN_SURFEL_TARGET, surfel_budget_cap(max_surfels));
    let effective_spacing =
        ((total_area / (target as f32 * 0.866)).sqrt()).max(base_spacing * 0.65);
    (target, effective_spacing)
}

/// Bakes a static 3D mesh (`.glb` / `.obj`) into a hollow `SurfelAsset` with exterior culling,
/// surface-aware blue-noise sampling, offline hole calibration, and progressive prefix LOD.
pub fn bake_mesh_to_surfel(
    mesh: &LoadedMesh,
    surfel_id: impl Into<String>,
    max_resolution: u16,
    max_surfels: Option<usize>,
    outline_enabled: bool,
) -> (SurfelAsset, BakeMeshReport) {
    let res = max_resolution.clamp(16, 384) as f32;
    let (bmin, bmax) = bbox_of_tris(&mesh.triangles);
    let extent = (bmax - bmin).max(Vec3::splat(1e-4));
    let scale = (res - 2.0) / extent.max_element();
    let origin_offset = Vec3::new(0.5 * (bmin.x + bmax.x), 0.5 * (bmin.y + bmax.y), bmin.z);

    let dims = [
        ((extent.x * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.y * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.z * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
    ];

    let keep_mask = filter_exterior_triangles(&mesh.triangles, bmin, bmax, 48, None);
    let mut est_area = 0.0f32;
    let mut ds_area = 0.0f32;
    let mut unlit_area = 0.0f32;
    for (ti, tri) in mesh.triangles.iter().enumerate() {
        if !keep_mask[ti] {
            continue;
        }
        let p0 = (tri.pos[0] - origin_offset) * scale;
        let p1 = (tri.pos[1] - origin_offset) * scale;
        let p2 = (tri.pos[2] - origin_offset) * scale;
        let a: f32 = 0.5 * (p1 - p0).cross(p2 - p0).length();
        if a.is_finite() {
            est_area += a;
            if tri.double_sided {
                ds_area += a;
            }
            if tri.is_unlit {
                unlit_area += a;
            }
        }
    }
    let double_sided = est_area > 0.0 && (ds_area / est_area) > 0.04;
    let unlit_shading = est_area > 0.0 && (unlit_area / est_area) > 0.50;
    let (target_n, spacing) = compute_target_budget(est_area.max(1.0), max_resolution, max_surfels);
    let (mut candidates, probes, surface_area) = sample_surface_candidates(
        &mesh.triangles,
        None,
        &mesh.textures,
        &keep_mask,
        None,
        SamplingConfig {
            origin_offset,
            scale,
            target_surfels: target_n,
            base_spacing: spacing,
        },
    );
    classify_adaptive_spacings(&mut candidates, spacing, target_n >= 8_000);
    let mut pruned = prune_surfels_blue_noise(candidates, spacing, target_n, None);
    apply_surfel_crevice_ao(&mut pruned, spacing);
    let mut ordered = pruned;
    let (_, tier_counts) = order_progressive_lod(&mut ordered, spacing);
    let (lod_levels, coverage_ratio) =
        calibrate_radii_and_build_lods(&mut ordered, &tier_counts, &probes, spacing);

    let asset = pack_surfel_asset(
        surfel_id,
        &ordered,
        surface_area,
        lod_levels,
        None,
        None,
        outline_enabled,
        double_sided,
        unlit_shading,
    );
    let report = BakeMeshReport {
        brick_dims: dims,
        macro_grid_dims: [
            dims[0].div_ceil(8),
            dims[1].div_ceil(8),
            dims[2].div_ceil(8),
        ],
        occupied_blocks: 0,
        total_blocks: 0,
        active_voxels: asset.point_count(),
        occupancy_ratio: 0.0,
        surfel_count: asset.point_count(),
        surfel_skinned_joints: 0,
        surfel_vram_bytes: asset.estimated_vram_bytes(),
        surfel_lod_tiers: asset.lod_levels.len(),
        surfel_coverage_ratio: coverage_ratio,
        anim_report: None,
    };
    (asset, report)
}

/// Bakes a rigged/animated `.glb`/`.vrm` into a single **4-bone GPU-skinned `SurfelAsset`**,
/// its `SurfelRigBinding` (scaled inverse bind matrices), and the matching `RigTemplate`.
pub fn bake_animated_glb_to_surfel(
    glb: &LoadedAnimatedGlb,
    base_id: &str,
    max_resolution: u16,
    max_surfels: Option<usize>,
    outline_enabled: bool,
) -> (SurfelAsset, SurfelRigBinding, RigTemplate, BakeMeshReport) {
    bake_with_sources(
        glb,
        base_id,
        max_resolution,
        max_surfels,
        outline_enabled,
        None,
        None,
    )
}

pub(crate) fn bake_with_sources(
    glb: &LoadedAnimatedGlb,
    base_id: &str,
    max_resolution: u16,
    max_surfels: Option<usize>,
    outline_enabled: bool,
    capture: Option<&mut super::super::types::ModelProvenance>,
    selected_static_nodes: Option<&BTreeSet<usize>>,
) -> (SurfelAsset, SurfelRigBinding, RigTemplate, BakeMeshReport) {
    let res = max_resolution.clamp(16, 384) as f32;
    let node_to_joint: HashMap<usize, usize> = glb
        .joints
        .iter()
        .enumerate()
        .map(|(ji, j)| (j.node_idx, ji))
        .collect();

    // Detect scale-toggled visibility-swap bones (e.g. expression meshes & stowed props whose
    // glTF rest_scale is [0,0,0] but scale to [1,1,1] in clips, or vice versa). We sample them
    // in their visible reference scale and isolate them into distinct toggle_groups so mutually
    // exclusive parts never prune, occlude, or distort each other's radii.
    let joint_cnt = glb.joints.len();
    let mut is_rest_hidden = vec![false; joint_cnt];
    let mut is_toggle_joint = vec![false; joint_cnt];
    let mut active_sample_scale: Vec<Vec3> = glb
        .joints
        .iter()
        .enumerate()
        .map(|(ji, j)| {
            let rs = Vec3::from_array(j.rest_scale);
            if is_near_zero_scale(rs) {
                is_rest_hidden[ji] = true;
                is_toggle_joint[ji] = true;
            }
            rs
        })
        .collect();
    for anim in &glb.animations {
        for ch in &anim.channels {
            if ch.property != GlbAnimProperty::Scale {
                continue;
            }
            let Some(&ji) = node_to_joint.get(&ch.joint_node_idx) else {
                continue;
            };
            for v in &ch.values {
                let sv = Vec3::new(v[0], v[1], v[2]);
                if is_near_zero_scale(sv) {
                    is_toggle_joint[ji] = true;
                } else if is_near_zero_scale(active_sample_scale[ji]) {
                    active_sample_scale[ji] = sv;
                }
            }
        }
    }
    // Propagate hidden-at-rest and toggle_group flags topologically down the joint hierarchy.
    let mut joint_rest_hidden_tree = is_rest_hidden.clone();
    let mut joint_toggle_group = vec![0u16; joint_cnt];
    for (ji, j) in glb.joints.iter().enumerate() {
        if let Some(pi) = j.parent_joint_idx {
            if pi < ji {
                if joint_rest_hidden_tree[pi] {
                    joint_rest_hidden_tree[ji] = true;
                }
                joint_toggle_group[ji] = joint_toggle_group[pi];
            }
        }
        if is_toggle_joint[ji] {
            joint_toggle_group[ji] = (ji as u16).saturating_add(1);
        }
    }

    let sample_locals: Vec<(Vec3, Quat, Vec3)> = glb
        .joints
        .iter()
        .enumerate()
        .map(|(ji, j)| {
            (
                Vec3::from_array(j.rest_translation),
                Quat::from_array(j.rest_rotation).normalize(),
                active_sample_scale[ji],
            )
        })
        .collect();
    let sample_worlds = compute_joint_world_mats(&glb.joints, &sample_locals);
    let sample_skin_mats: Vec<Mat4> = glb
        .joints
        .iter()
        .enumerate()
        .map(|(ji, j)| sample_worlds[ji] * j.inverse_bind_matrix)
        .collect();

    let sample_skin_nmats: Vec<(Mat3, f32)> = sample_skin_mats
        .iter()
        .map(|m| {
            let upper = Mat3::from_mat4(*m);
            let det = upper.determinant();
            if det.abs() > 1e-8 {
                (upper.inverse().transpose(), det)
            } else {
                (Mat3::IDENTITY, 1.0)
            }
        })
        .collect();

    // Evaluate visible-reference triangles for surface sampling, area, spacing, and crevice AO.
    let mut rest_world_tris = Vec::with_capacity(glb.skinned_tris.len());
    let mut tri_toggle_groups = Vec::with_capacity(glb.skinned_tris.len());
    let mut tri_rest_visible = Vec::with_capacity(glb.skinned_tris.len());
    for st in &glb.skinned_tris {
        let tri = &st.tri;
        let mut wp = [Vec3::ZERO; 3];
        let mut wn = [Vec3::ZERO; 3];
        let mut det_acc = 0.0f32;
        let mut dom_j = 0usize;
        let mut dom_w = -1.0f32;
        for k in 0..3 {
            let w = st.weights[k];
            let wsum = w[0] + w[1] + w[2] + w[3];
            if wsum <= 1e-5 {
                wp[k] = tri.pos[k];
                wn[k] = tri.norm[k];
                det_acc += 1.0;
            } else {
                let inv_s = 1.0 / wsum;
                let mut p_acc = Vec3::ZERO;
                let mut n_acc = Vec3::ZERO;
                let mut d_acc = 0.0f32;
                for s in 0..4 {
                    if w[s] <= 1e-5 {
                        continue;
                    }
                    let ji = st.joints[k][s] as usize;
                    if w[s] > dom_w {
                        dom_w = w[s];
                        dom_j = ji;
                    }
                    let sm = sample_skin_mats.get(ji).copied().unwrap_or(Mat4::IDENTITY);
                    let (nm, det) = sample_skin_nmats
                        .get(ji)
                        .copied()
                        .unwrap_or((Mat3::IDENTITY, 1.0));
                    let wf = w[s] * inv_s;
                    p_acc += sm.transform_point3(tri.pos[k]) * wf;
                    n_acc += (nm * tri.norm[k]) * wf;
                    d_acc += det.signum() * wf;
                }
                wp[k] = p_acc;
                wn[k] = n_acc;
                det_acc += d_acc;
            }
        }
        let raw_fn = (wp[1] - wp[0]).cross(wp[2] - wp[0]).normalize_or(Vec3::Z);
        let fnrm = if det_acc < 0.0 { -raw_fn } else { raw_fn };
        rest_world_tris.push(BakedTriangle {
            pos: wp,
            norm: [
                wn[0].normalize_or(fnrm),
                wn[1].normalize_or(fnrm),
                wn[2].normalize_or(fnrm),
            ],
            ..tri.clone()
        });
        tri_toggle_groups.push(joint_toggle_group.get(dom_j).copied().unwrap_or(0));
        tri_rest_visible.push(!joint_rest_hidden_tree.get(dom_j).copied().unwrap_or(false));
    }

    // Frame scale/origin from rest-visible geometry so stowed props never distort framing.
    let mut rest_bmin = Vec3::splat(f32::INFINITY);
    let mut rest_bmax = Vec3::splat(f32::NEG_INFINITY);
    for (ti, tri) in rest_world_tris.iter().enumerate() {
        if !tri_rest_visible[ti] {
            continue;
        }
        for p in tri.pos {
            rest_bmin = rest_bmin.min(p);
            rest_bmax = rest_bmax.max(p);
        }
    }
    if !rest_bmin.x.is_finite() {
        let (fb_min, fb_max) = if !rest_world_tris.is_empty() {
            bbox_of_tris(&rest_world_tris)
        } else {
            bbox_of_tris(&glb.base_mesh.triangles)
        };
        rest_bmin = fb_min;
        rest_bmax = fb_max;
    }
    let extent = (rest_bmax - rest_bmin).max(Vec3::splat(1e-4));
    let scale = (res - 2.0) / extent.max_element();
    let origin_offset = Vec3::new(
        0.5 * (rest_bmin.x + rest_bmax.x),
        0.5 * (rest_bmin.y + rest_bmax.y),
        rest_bmin.z,
    );
    let dims = [
        ((extent.x * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.y * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
        ((extent.z * scale).ceil() as u16)
            .saturating_add(2)
            .clamp(8, 384),
    ];

    // Conservative 64^3 exterior visibility filter removes completely enclosed hidden interior
    // shells while preserving all visibility-toggled expression swaps & stowed props.
    let occluder_mask: Vec<bool> = tri_toggle_groups
        .iter()
        .zip(&tri_rest_visible)
        .map(|(&tg, &vis)| vis && tg == 0)
        .collect();
    let mut keep_mask = filter_exterior_triangles(
        &rest_world_tris,
        rest_bmin,
        rest_bmax,
        64,
        Some(&occluder_mask),
    );
    let static_nodes = selected_static_nodes.filter(|nodes| !nodes.is_empty());
    if let Some(nodes) = static_nodes {
        static_parts::retain_enclosed_instances(&rest_world_tris, &mut keep_mask, nodes);
    }
    let mut base_area = 0.0f32;
    let mut total_kept_area = 0.0f32;
    let mut ds_area = 0.0f32;
    let mut unlit_area = 0.0f32;
    for (ti, tri) in rest_world_tris.iter().enumerate() {
        if !keep_mask[ti] {
            continue;
        }
        let p0 = (tri.pos[0] - origin_offset) * scale;
        let p1 = (tri.pos[1] - origin_offset) * scale;
        let p2 = (tri.pos[2] - origin_offset) * scale;
        let a: f32 = 0.5 * (p1 - p0).cross(p2 - p0).length();
        if a.is_finite() {
            total_kept_area += a;
            if tri_rest_visible[ti] {
                base_area += a;
                if tri.double_sided {
                    ds_area += a;
                }
                if tri.is_unlit {
                    unlit_area += a;
                }
            }
        }
    }
    let est_area = if base_area > 1e-3 {
        base_area
    } else {
        total_kept_area
    };
    let double_sided = est_area > 0.0 && (ds_area / est_area) > 0.04;
    let unlit_shading = est_area > 0.0 && (unlit_area / est_area) > 0.50;
    let (base_target_n, spacing) =
        compute_target_budget(est_area.max(1.0), max_resolution, max_surfels);
    let swap_boost = if base_area > 1e-3 {
        (total_kept_area / base_area).clamp(1.0, 2.2)
    } else {
        1.0
    };
    let target_n = (((base_target_n as f32) * swap_boost).round() as usize)
        .clamp(MIN_SURFEL_TARGET, surfel_budget_cap(max_surfels));
    let (mut candidates, probes, surface_area) = sample_surface_candidates(
        &rest_world_tris,
        Some(&glb.skinned_tris),
        &glb.base_mesh.textures,
        &keep_mask,
        Some(&tri_toggle_groups),
        SamplingConfig {
            origin_offset,
            scale,
            target_surfels: target_n,
            base_spacing: spacing,
        },
    );
    classify_adaptive_spacings(&mut candidates, spacing, target_n >= 8_000);
    let mut pruned = prune_surfels_blue_noise(
        candidates,
        spacing,
        target_n,
        static_nodes.map(|_| rest_world_tris.as_slice()),
    );
    apply_surfel_crevice_ao(&mut pruned, spacing);
    let mut ordered = pruned;
    let (_, tier_counts) = order_progressive_lod(&mut ordered, spacing);
    let (lod_levels, coverage_ratio) =
        calibrate_radii_and_build_lods(&mut ordered, &tier_counts, &probes, spacing);

    if let Some(model) = capture {
        model.units_scale = scale;
        model.origin_offset = origin_offset.to_array();
        for sample in &ordered {
            let index = sample.source_triangle as usize;
            let tri = glb.skinned_tris[index].tri.provenance.unwrap_or(
                super::super::types::TriangleProvenance {
                    node_idx: 0,
                    mesh_idx: 0,
                    primitive_idx: 0,
                    triangle_idx: index,
                    vertex_indices: [index * 3, index * 3 + 1, index * 3 + 2],
                },
            );
            model.samples.push(super::super::types::SurfelSourceSample {
                tri,
                barycentric: sample.barycentric,
                joints: sample.skin_joints,
                weights: sample.skin_weights,
            });
        }
    }
    // Compact joint palette: map only active joints referenced by sampled surfels.
    let mut used_joints: Vec<u16> = Vec::new();
    let mut joint_remap: HashMap<u16, u16> = HashMap::new();
    for s in &mut ordered {
        for k in 0..4 {
            if s.skin_weights[k] <= 1e-6 && k > 0 {
                s.skin_joints[k] = 0;
                continue;
            }
            let global_j =
                (s.skin_joints[k] as usize).min(glb.joints.len().saturating_sub(1)) as u16;
            let local_j = *joint_remap.entry(global_j).or_insert_with(|| {
                let id = used_joints.len() as u16;
                used_joints.push(global_j);
                id
            });
            s.skin_joints[k] = local_j;
        }
    }
    if used_joints.is_empty() && !glb.joints.is_empty() {
        used_joints.push(0);
    }

    // Build RigTemplate bones first so `scaled_ibms` is computed as the exact inverse of each
    // emitted bone's rest-pose rig world matrix. Because `s.bind_pos` is sampled directly from
    // `rest_world_tris` (already in scaled rest-pose rig world space), `W_rig_rest[j] * IBM_j = I`
    // holds identically for skinned, multi-skin, and rigid bone-attached meshes even when the
    // source armature carries non-unit scales (e.g. `scale=100` on `RobotExpressive.glb`).
    let bone_ids = unique_bone_ids_for_surfel(&glb.joints);
    let mut rig_bones = Vec::with_capacity(glb.joints.len());
    let mut rig_rest_worlds = Vec::with_capacity(glb.joints.len());
    for (ji, j) in glb.joints.iter().enumerate() {
        let rest_offset = if j.parent_joint_idx.is_none() {
            (Vec3::from_array(j.rest_translation) - origin_offset) * scale
        } else {
            Vec3::from_array(j.rest_translation) * scale
        };
        let rest_rot = Quat::from_array(j.rest_rotation).normalize();
        let ref_scale = active_sample_scale[ji];
        let local_m = Mat4::from_scale_rotation_translation(ref_scale, rest_rot, rest_offset);
        let wm = match j.parent_joint_idx {
            Some(pi) if pi < ji => rig_rest_worlds[pi] * local_m,
            _ => local_m,
        };
        rig_rest_worlds.push(wm);
        rig_bones.push(RigBoneSpec {
            id: bone_ids[ji].clone(),
            parent_index: j.parent_joint_idx.map(|p| p as u16),
            rest_offset: rest_offset.to_array(),
            rest_rotation_quat: rest_rot.to_array(),
            rest_scale: ref_scale.to_array(),
            visual: BoneVisual::Empty,
        });
    }

    let scaled_ibms: Vec<Mat4> = used_joints
        .iter()
        .map(|&gi| {
            let wm = rig_rest_worlds
                .get(gi as usize)
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            if wm.determinant().abs() > 1e-12 {
                wm.inverse()
            } else {
                Mat4::IDENTITY
            }
        })
        .collect();
    let ibm_arrays: Vec<[f32; 16]> = scaled_ibms.iter().map(|m| m.to_cols_array()).collect();

    let surfel_id = base_id.to_string();
    let asset = pack_surfel_asset(
        &surfel_id,
        &ordered,
        surface_area,
        lod_levels,
        Some(used_joints.clone()),
        Some(&scaled_ibms),
        outline_enabled,
        double_sided,
        unlit_shading,
    );

    let mut clips = Vec::with_capacity(glb.animations.len());
    let mut reports = Vec::new();
    for (ci, anim) in glb.animations.iter().enumerate() {
        let dur = anim.duration_sec.max(1.0 / 60.0);
        let mut tracks = sample_surfel_tracks(
            &glb.joints,
            &bone_ids,
            &node_to_joint,
            &active_sample_scale,
            &is_rest_hidden,
            anim,
            scale,
        );
        let id = sanitize_clip_id(&anim.name, ci);
        reports.push(super::super::sampling::adapt(
            &rig_bones,
            &mut tracks,
            anim,
            &id,
            scale,
        ));
        let mode = if is_clip_loop_seamless(&tracks) {
            LoopMode::Loop
        } else {
            LoopMode::Once
        };
        clips.push(MotionClip3D {
            id,
            duration_ms: (dur * 1000.0).round().max(16.0) as u32,
            mode,
            art_tick_hz: 0,
            tracks,
        });
    }

    let rig_id = format!("{base_id}_rig");
    let rig = RigTemplate {
        id: rig_id.clone(),
        walk_reference_speed: 1.0,
        bones: rig_bones,
        clips,
        sockets: Vec::new(),
        extensions: None,
    };
    let binding = SurfelRigBinding {
        rig_id,
        surfel_id,
        root_bone_id: None,
        inverse_bind_matrices: ibm_arrays,
    };

    let report = BakeMeshReport {
        brick_dims: dims,
        macro_grid_dims: [
            dims[0].div_ceil(8),
            dims[1].div_ceil(8),
            dims[2].div_ceil(8),
        ],
        occupied_blocks: 0,
        total_blocks: 0,
        active_voxels: asset.point_count(),
        occupancy_ratio: 0.0,
        surfel_count: asset.point_count(),
        surfel_skinned_joints: used_joints.len(),
        surfel_vram_bytes: asset.estimated_vram_bytes(),
        surfel_lod_tiers: asset.lod_levels.len(),
        surfel_coverage_ratio: coverage_ratio,
        anim_report: Some(AnimImportReport {
            clips: reports,
            unsupported_channels: glb.unsupported_channels.clone(),
        }),
    };
    (asset, binding, rig, report)
}

#[allow(clippy::too_many_arguments)]
#[cfg(test)]
mod tests {
    use super::super::super::anim::{collect_bone_candidate_times, sample_joint_locals};
    use super::super::super::types::{
        GlbAnimChannel, GlbAnimInterpolation, GlbAnimProperty, GlbAnimationClip,
    };
    use super::*;
    use voxlet_format::{BoneKeyframe, EasingKind};

    #[test]
    fn timestamp_first_surfel_tracks_match_per_joint_sampling() {
        let joints: Vec<_> = (0..3)
            .map(|i| GlbJointSpec {
                node_idx: 20 - i,
                name: format!("bone_{i}"),
                parent_joint_idx: None,
                rest_translation: [1.0, 2.0, 3.0],
                rest_rotation: Quat::from_rotation_x(0.35).to_array(),
                rest_scale: [0.0, 2.0, 0.5],
                inverse_bind_matrix: Mat4::IDENTITY,
            })
            .collect();
        let ids = unique_bone_ids_for_surfel(&joints);
        let lookup = joints
            .iter()
            .enumerate()
            .map(|(i, j)| (j.node_idx, i))
            .collect();
        let anim = GlbAnimationClip {
            name: "mixed".into(),
            duration_sec: 2.0,
            channels: vec![
                GlbAnimChannel {
                    joint_node_idx: 18,
                    property: GlbAnimProperty::Rotation,
                    interpolation: GlbAnimInterpolation::Step,
                    times: vec![0.0, 0.5, 2.0],
                    values: vec![
                        Quat::IDENTITY.to_array(),
                        (-Quat::from_rotation_y(0.4)).to_array(),
                        Quat::from_rotation_z(0.6).to_array(),
                    ],
                },
                GlbAnimChannel {
                    joint_node_idx: 20,
                    property: GlbAnimProperty::Translation,
                    interpolation: GlbAnimInterpolation::Linear,
                    times: vec![0.0, 1.0, 2.0],
                    values: vec![[1.0; 4], [4.0; 4], [2.0; 4]],
                },
                GlbAnimChannel {
                    joint_node_idx: 20,
                    property: GlbAnimProperty::Scale,
                    interpolation: GlbAnimInterpolation::Step,
                    times: vec![0.0, 2.0],
                    values: vec![[1.0; 4], [3.0; 4]],
                },
            ],
        };
        let active_scales: Vec<Vec3> = joints
            .iter()
            .map(|j| Vec3::from_array(j.rest_scale))
            .collect();
        let is_rest_hidden = [false, true, false];
        let mut active_scales_with_toggle = active_scales.clone();
        active_scales_with_toggle[1] = Vec3::ONE;
        let tracks = sample_surfel_tracks(
            &joints,
            &ids,
            &lookup,
            &active_scales_with_toggle,
            &is_rest_hidden,
            &anim,
            1.75,
        );
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[2].bone_id, ids[1]);
        assert_eq!(tracks[2].keyframes.len(), 2);
        assert_eq!(tracks[2].keyframes[0].scale, [0.0; 3]);
        // Independent joint-major reference, including per-track quaternion continuity.
        for (track, ji) in tracks[..2].iter().zip([0, 2]) {
            let times = collect_bone_candidate_times(&anim, joints[ji].node_idx, 2.0);
            assert_eq!(track.bone_id, ids[ji]);
            assert_eq!(track.keyframes.len(), times.len());
            let j = &joints[ji];
            let rest_inv = Quat::from_array(j.rest_rotation).normalize().inverse();
            let mut prev: Option<Quat> = None;
            for (&time, actual) in times.iter().zip(&track.keyframes) {
                let (at, ar, a_s) = sample_joint_locals(&joints, &anim, time)[ji];
                let mut dq = (rest_inv * ar).normalize();
                if prev.is_some_and(|q| q.dot(dq) < 0.0) {
                    dq = -dq;
                }
                prev = Some(dq);
                let expected = BoneKeyframe {
                    t: time / 2.0,
                    translation: ((at - Vec3::from_array(j.rest_translation)) * 1.75).to_array(),
                    rotation_quat: dq.to_array(),
                    scale: [1.0, a_s.y / 2.0, a_s.z / 0.5],
                    easing: if ji == 2 {
                        EasingKind::StepHold
                    } else {
                        EasingKind::Linear
                    },
                    ..Default::default()
                };
                assert_eq!(
                    serde_json::to_vec(actual).unwrap(),
                    serde_json::to_vec(&expected).unwrap()
                );
            }
        }
    }
}
