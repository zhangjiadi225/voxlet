//! Fast domain-agnostic perceptual Oklab pixel & 3D world-space particle matching
//! for real-time GPU morphing, cross-resolution transitions, and cross-form morphs.
//!
//! - **Pass 1A (Stationary Lock)**: when source and destination share dimensions, locks
//!   identical-coordinate opaque pixels within a tight Oklab delta so static details stay sharp.
//! - **Pass 1B (Local ±3px Optical Flow)**: matches remaining pixels within `±3 px` minimizing
//!   `(dx² + dy²) * 0.004 + oklab_dist_sq` for crisp limb/hair/prop motion.
//! - **Pass 1C (Overlap Crossfade)**: locks remaining solid-overlap interior pixels in place
//!   so shading shifts and blinks never tear background holes inside silhouettes.
//! - **Pass 2 (Oklab-Bucket Pairing + Obamify-Style Swap Refinement)**: pairs unmatched pixels
//!   (or arbitrary cross-resolution / 2D↔3D point clouds) using uniform perceptual Oklab buckets
//!   and normalized coordinates, then refines assignments with bounded local pair-swaps.

use std::sync::OnceLock;

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use voxlet_format::{CardFacing, SurfelAsset, VoxletWorldBundle, SURFACE_EMPTY_CELL};
use voxlet_sim::{CameraState, EvaluatedCardInstance, EvaluatedSurfelInstance, SimFrameSnapshot};

use crate::types::{BrickFramePoolMeta, SurfaceMask, SurfelMorphPairGpu};

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MorphPixelGpu {
    /// Normalized source UV `[0..1]` (`y = 0` bottom, `y = 1` top).
    pub src_xy: [f32; 2],
    /// Normalized destination UV `[0..1]` (`y = 0` bottom, `y = 1` top).
    pub dst_xy: [f32; 2],
    /// `[src_rgba_u32, dst_rgba_u32]` little-endian packed RGBA8.
    pub rgba_pair: [u32; 2],
    /// `meta_pad[0]`: low 2 bits = `0` persistent / `1` fade_out / `2` fade_in; bits 8..15 = seed.
    pub meta_pad: [u32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct MorphParticle3DGpu {
    pub src_pos: [f32; 3],
    pub src_size: f32,
    pub dst_pos: [f32; 3],
    pub dst_size: f32,
    pub rgba_pair: [u32; 2],
    /// `meta[0]`: low 2 bits = `0` persistent / `1` fade_out / `2` fade_in; bits 8..15 = seed.
    /// `meta[1]`: low 16 bits = outline_group; high 16 bits = optional per-particle blend (`u16` when `u_cam.morph_params.w > 0.5`).
    pub meta: [u32; 2],
}

#[derive(Debug, Clone, Copy)]
pub struct WorldMorphPoint {
    pub pos: [f32; 3],
    pub size: f32,
    pub rgba: [u8; 4],
    pub outline_group: u16,
}

#[derive(Clone, Copy)]
struct UnmatchedPx {
    x: usize,
    y: usize,
    uv: [f32; 2],
    ok: [f32; 3],
    packed: u32,
    bucket: u8,
}

#[derive(Clone, Copy)]
struct IndexedWorldPt {
    pt: WorldMorphPoint,
    norm: [f32; 3],
    ok: [f32; 3],
    packed: u32,
    bucket: u8,
    orig_idx: usize,
}

#[inline]
fn srgb_to_linear_f32(c: u8) -> f32 {
    static LINEAR: OnceLock<[f32; 256]> = OnceLock::new();
    LINEAR.get_or_init(|| {
        std::array::from_fn(|i| {
            let v = i as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    })[c as usize]
}

// Direct-mapped palette cache. Compare all RGB bits on collisions. Alpha is not a color channel.
fn cached_oklab() -> impl FnMut([u8; 4]) -> [f32; 3] {
    let mut slots = [(u32::MAX, [0.0; 3]); 256];
    move |rgba| {
        let rgb = u32::from_le_bytes(rgba) & 0x00ff_ffff;
        let slot = &mut slots[(rgb.wrapping_mul(0x9e37_79b9) >> 24) as usize];
        if slot.0 != rgb {
            *slot = (rgb, rgba_to_oklab(rgba));
        }
        slot.1
    }
}

/// Converts an sRGB RGBA8 color into Björn Ottosson's perceptual Oklab `[L, a, b]`.
#[inline]
pub fn rgba_to_oklab(rgba: [u8; 4]) -> [f32; 3] {
    let r = srgb_to_linear_f32(rgba[0]);
    let g = srgb_to_linear_f32(rgba[1]);
    let b = srgb_to_linear_f32(rgba[2]);

    let l = 0.412_221_5 * r + 0.536_332_5 * g + 0.051_446 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_397 * b;
    let s = 0.088_302_5 * r + 0.281_718_8 * g + 0.629_978_7 * b;

    let l_ = l.max(0.0).cbrt();
    let m_ = m.max(0.0).cbrt();
    let s_ = s.max(0.0).cbrt();

    [
        0.210_454_3 * l_ + 0.793_617_8 * m_ - 0.004_072 * s_,
        1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
        0.025_904 * l_ + 0.782_771_8 * m_ - 0.808_675_8 * s_,
    ]
}

#[inline]
pub fn oklab_dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dl = a[0] - b[0];
    let da = a[1] - b[1];
    let db = a[2] - b[2];
    dl * dl + da * da + db * db
}

/// Domain-agnostic perceptual Oklab bucket:
/// - Low chroma (`sqrt(a² + b²) < 0.04`): neutral dark (0), mid (1), light (2).
/// - Chromatic: 8 uniform hue sectors × 2 lightness bands (`L >= 0.55`) -> buckets `3..=18`.
#[inline]
fn oklab_bucket(ok: [f32; 3]) -> u8 {
    let chroma_sq = ok[1] * ok[1] + ok[2] * ok[2];
    if chroma_sq < 0.04 * 0.04 {
        if ok[0] < 0.35 {
            0
        } else if ok[0] < 0.75 {
            1
        } else {
            2
        }
    } else {
        let hue = (ok[2].atan2(ok[1]) + std::f32::consts::PI) / std::f32::consts::TAU;
        let sector = ((hue * 8.0) as u8) & 7;
        let light_band = if ok[0] >= 0.55 { 1u8 } else { 0u8 };
        3 + sector * 2 + light_band
    }
}

#[inline]
fn px_hash(x: usize, y: usize) -> u32 {
    let n = (x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663);
    (n >> 8) & 0xFF
}

#[inline]
fn pt_seed(idx: usize, pos: [f32; 3]) -> u32 {
    let n = (idx as u32).wrapping_mul(73_856_093)
        ^ pos[0].to_bits().wrapping_mul(19_349_663)
        ^ pos[1].to_bits().wrapping_mul(83_492_791)
        ^ pos[2].to_bits().wrapping_mul(2_654_435_761);
    (n >> 16) & 0xFF
}

#[inline]
fn norm_uv(x: usize, y: usize, w: usize, h: usize) -> [f32; 2] {
    [
        (x as f32 + 0.5) / w.max(1) as f32,
        1.0 - (y as f32 + 0.5) / h.max(1) as f32,
    ]
}

fn refine_swaps_2d(pairs: &mut [(UnmatchedPx, UnmatchedPx)]) {
    let n = pairs.len();
    if n < 2 {
        return;
    }
    let pair_cost = |a: &UnmatchedPx, b: &UnmatchedPx| -> f32 {
        let dx = a.uv[0] - b.uv[0];
        let dy = a.uv[1] - b.uv[1];
        (dx * dx + dy * dy) * 2.5 + oklab_dist_sq(a.ok, b.ok)
    };
    for _ in 0..2 {
        let mut improved = false;
        for i in 0..n {
            let end = (i + 17).min(n);
            for j in (i + 1)..end {
                let cur = pair_cost(&pairs[i].0, &pairs[i].1) + pair_cost(&pairs[j].0, &pairs[j].1);
                let alt = pair_cost(&pairs[i].0, &pairs[j].1) + pair_cost(&pairs[j].0, &pairs[i].1);
                if alt + 1e-6 < cur {
                    let tmp = pairs[i].1;
                    pairs[i].1 = pairs[j].1;
                    pairs[j].1 = tmp;
                    improved = true;
                }
            }
        }
        if !improved {
            break;
        }
    }
}

fn refine_swaps_3d(pairs: &mut [(IndexedWorldPt, IndexedWorldPt)]) {
    let n = pairs.len();
    if n < 2 {
        return;
    }
    let pair_cost = |a: &IndexedWorldPt, b: &IndexedWorldPt| -> f32 {
        let dx = a.norm[0] - b.norm[0];
        let dy = a.norm[1] - b.norm[1];
        let dz = a.norm[2] - b.norm[2];
        (dx * dx + dy * dy + dz * dz) * 2.5 + oklab_dist_sq(a.ok, b.ok)
    };
    for _ in 0..2 {
        let mut improved = false;
        for i in 0..n {
            let end = (i + 17).min(n);
            for j in (i + 1)..end {
                let cur = pair_cost(&pairs[i].0, &pairs[i].1) + pair_cost(&pairs[j].0, &pairs[j].1);
                let alt = pair_cost(&pairs[i].0, &pairs[j].1) + pair_cost(&pairs[j].0, &pairs[i].1);
                if alt + 1e-6 < cur {
                    let tmp = pairs[i].1;
                    pairs[i].1 = pairs[j].1;
                    pairs[j].1 = tmp;
                    improved = true;
                }
            }
        }
        if !improved {
            break;
        }
    }
}

/// Builds a 1-to-1 perceptual Oklab GPU morph table between two RGBA8 frames of arbitrary size.
pub fn build_pixel_morph_table_ex(
    w_a: usize,
    h_a: usize,
    frame_a: &[u8],
    w_b: usize,
    h_b: usize,
    frame_b: &[u8],
) -> Vec<MorphPixelGpu> {
    let total_a = w_a.saturating_mul(h_a);
    let total_b = w_b.saturating_mul(h_b);
    if total_a == 0 || total_b == 0 || frame_a.len() < total_a * 4 || frame_b.len() < total_b * 4 {
        return Vec::new();
    }

    let mut lookup = cached_oklab();
    let pix_a = frame_a[..total_a * 4].as_chunks::<4>().0;
    let pix_b = frame_b[..total_b * 4].as_chunks::<4>().0;

    let mut used_a = vec![false; total_a];
    let mut used_b = vec![false; total_b];
    let mut out = Vec::with_capacity(total_a.max(total_b) / 2);

    if w_a == w_b && h_a == h_b {
        let w = w_a;
        let h = h_a;
        let mut ok_a = vec![[0.0f32; 3]; total_a];
        let mut ok_b = vec![[0.0f32; 3]; total_b];
        for i in 0..total_a {
            if pix_a[i][3] >= 128 {
                ok_a[i] = lookup(pix_a[i]);
            }
            if pix_b[i][3] >= 128 {
                ok_b[i] = lookup(pix_b[i]);
            }
        }

        // Pass 1A: Lock stationary identical-coordinate pixels with small Oklab delta.
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                let ca = pix_a[idx];
                let cb = pix_b[idx];
                if ca[3] >= 128 && cb[3] >= 128 && oklab_dist_sq(ok_a[idx], ok_b[idx]) <= 0.012 {
                    used_a[idx] = true;
                    used_b[idx] = true;
                    let uv = norm_uv(x, y, w, h);
                    out.push(MorphPixelGpu {
                        src_xy: uv,
                        dst_xy: uv,
                        rgba_pair: [u32::from_le_bytes(ca), u32::from_le_bytes(cb)],
                        meta_pad: [px_hash(x, y) << 8, 0],
                    });
                }
            }
        }

        // Pass 1B: Local ±3px optical flow minimizing spatial distance + Oklab distance.
        let wi = w as i32;
        let hi = h as i32;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                let ca = pix_a[idx];
                if used_a[idx] || ca[3] < 128 {
                    continue;
                }
                let mut best_idx: Option<(usize, usize, usize)> = None;
                let mut best_cost = 0.085f32;

                let y0 = (y as i32 - 3).max(0);
                let y1 = (y as i32 + 3).min(hi - 1);
                let x0 = (x as i32 - 3).max(0);
                let x1 = (x as i32 + 3).min(wi - 1);
                for ny in y0..=y1 {
                    let nrow = (ny as usize) * w;
                    let dy = ny - y as i32;
                    for nx in x0..=x1 {
                        let nidx = nrow + (nx as usize);
                        if used_b[nidx] || pix_b[nidx][3] < 128 {
                            continue;
                        }
                        let dx = nx - x as i32;
                        let cost = (dx * dx + dy * dy) as f32 * 0.004
                            + oklab_dist_sq(ok_a[idx], ok_b[nidx]);
                        if cost < best_cost {
                            best_cost = cost;
                            best_idx = Some((nx as usize, ny as usize, nidx));
                        }
                    }
                }

                if let Some((nx, ny, nidx)) = best_idx {
                    used_a[idx] = true;
                    used_b[nidx] = true;
                    out.push(MorphPixelGpu {
                        src_xy: norm_uv(x, y, w, h),
                        dst_xy: norm_uv(nx, ny, w, h),
                        rgba_pair: [u32::from_le_bytes(ca), u32::from_le_bytes(pix_b[nidx])],
                        meta_pad: [px_hash(x, y) << 8, 0],
                    });
                }
            }
        }

        // Pass 1C: Keep remaining solid-overlap interior pixels in place for smooth crossfade.
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                if used_a[idx] || used_b[idx] {
                    continue;
                }
                let ca = pix_a[idx];
                let cb = pix_b[idx];
                if ca[3] >= 128 && cb[3] >= 128 {
                    used_a[idx] = true;
                    used_b[idx] = true;
                    let uv = norm_uv(x, y, w, h);
                    out.push(MorphPixelGpu {
                        src_xy: uv,
                        dst_xy: uv,
                        rgba_pair: [u32::from_le_bytes(ca), u32::from_le_bytes(cb)],
                        meta_pad: [px_hash(x, y) << 8, 0],
                    });
                }
            }
        }
    }

    // Pass 2: Global Oklab-bucket normalized spatial pairing + Obamify-style swap refinement.
    let mut rem_a = Vec::new();
    for y in 0..h_a {
        let row = y * w_a;
        for x in 0..w_a {
            let idx = row + x;
            let ca = pix_a[idx];
            if !used_a[idx] && ca[3] >= 128 {
                let ok = lookup(ca);
                rem_a.push(UnmatchedPx {
                    x,
                    y,
                    uv: norm_uv(x, y, w_a, h_a),
                    ok,
                    packed: u32::from_le_bytes(ca),
                    bucket: oklab_bucket(ok),
                });
            }
        }
    }

    let mut rem_b = Vec::new();
    for y in 0..h_b {
        let row = y * w_b;
        for x in 0..w_b {
            let idx = row + x;
            let cb = pix_b[idx];
            if !used_b[idx] && cb[3] >= 128 {
                let ok = lookup(cb);
                rem_b.push(UnmatchedPx {
                    x,
                    y,
                    uv: norm_uv(x, y, w_b, h_b),
                    ok,
                    packed: u32::from_le_bytes(cb),
                    bucket: oklab_bucket(ok),
                });
            }
        }
    }

    let sort_key = |p: &UnmatchedPx| {
        (
            p.bucket,
            ((1.0 - p.uv[1]).clamp(0.0, 1.0) * 16.0) as u32,
            (p.uv[0].clamp(0.0, 1.0) * 1024.0) as u32,
        )
    };
    rem_a.sort_by_key(sort_key);
    rem_b.sort_by_key(sort_key);

    let paired = rem_a.len().min(rem_b.len());
    let mut pairs: Vec<(UnmatchedPx, UnmatchedPx)> = rem_a[..paired]
        .iter()
        .copied()
        .zip(rem_b[..paired].iter().copied())
        .collect();
    refine_swaps_2d(&mut pairs);

    for (a, b) in &pairs {
        out.push(MorphPixelGpu {
            src_xy: a.uv,
            dst_xy: b.uv,
            rgba_pair: [a.packed, b.packed],
            meta_pad: [px_hash(a.x, a.y) << 8, 0],
        });
    }

    let center_a = if !rem_a.is_empty() {
        let mut sum = [0.0f32; 2];
        for p in &rem_a {
            sum[0] += p.uv[0];
            sum[1] += p.uv[1];
        }
        let inv = 1.0 / rem_a.len() as f32;
        [sum[0] * inv, sum[1] * inv]
    } else {
        [0.5f32, 0.48f32]
    };
    let center_b = if !rem_b.is_empty() {
        let mut sum = [0.0f32; 2];
        for p in &rem_b {
            sum[0] += p.uv[0];
            sum[1] += p.uv[1];
        }
        let inv = 1.0 / rem_b.len() as f32;
        [sum[0] * inv, sum[1] * inv]
    } else {
        [0.5f32, 0.48f32]
    };

    // Excess source pixels shrink softly inward toward destination center.
    for a in &rem_a[paired..] {
        let du = [
            a.uv[0] + (center_b[0] - a.uv[0]) * 0.25,
            a.uv[1] + (center_b[1] - a.uv[1]) * 0.25,
        ];
        out.push(MorphPixelGpu {
            src_xy: a.uv,
            dst_xy: du,
            rgba_pair: [a.packed, a.packed],
            meta_pad: [1u32 | (px_hash(a.x, a.y) << 8), 0],
        });
    }

    // Excess destination pixels emerge smoothly outward from source center.
    for b in &rem_b[paired..] {
        let su = [
            b.uv[0] + (center_a[0] - b.uv[0]) * 0.22,
            b.uv[1] + (center_a[1] - b.uv[1]) * 0.22,
        ];
        out.push(MorphPixelGpu {
            src_xy: su,
            dst_xy: b.uv,
            rgba_pair: [b.packed, b.packed],
            meta_pad: [2u32 | (px_hash(b.x, b.y) << 8), 0],
        });
    }

    out
}

/// Builds a 1-to-1 GPU morph table transforming opaque pixels of `frame_a` into `frame_b`.
pub fn build_pixel_morph_table(
    w: usize,
    h: usize,
    frame_a: &[u8],
    frame_b: &[u8],
) -> Vec<MorphPixelGpu> {
    build_pixel_morph_table_ex(w, h, frame_a, w, h, frame_b)
}

/// Derives `(cam_right, cam_up, cam_forward)` matching `camera_uniform.rs`.
pub fn camera_basis_from_state(cam: CameraState) -> (Vec3, Vec3, Vec3) {
    let (sin_y, cos_y) = cam.yaw_rad.sin_cos();
    let (sin_p, cos_p) = cam.pitch_rad.sin_cos();
    let cam_right = Vec3::new(cos_y, sin_y, 0.0).normalize();
    let cam_forward = Vec3::new(-sin_y * cos_p, cos_y * cos_p, -sin_p).normalize();
    let cam_up = cam_right.cross(cam_forward).normalize();
    (cam_right, cam_up, cam_forward)
}

/// Computes `(right_dir, up_dir, normal)` for a card instance matching `card.wgsl`.
pub fn card_basis_vectors(
    ci: &EvaluatedCardInstance,
    cam_right: Vec3,
    cam_up: Vec3,
    cam_forward: Vec3,
) -> (Vec3, Vec3, Vec3) {
    let cam_r = cam_right.normalize();
    let cam_u = cam_up.normalize();
    let cam_n = (-cam_forward).normalize();
    if matches!(ci.facing, CardFacing::CameraBillboardYaw) {
        let (sr, cr) = ci.roll.sin_cos();
        (cam_r * cr + cam_u * sr, -cam_r * sr + cam_u * cr, cam_n)
    } else {
        let (sy, cy) = ci.yaw.sin_cos();
        let (sp, cp) = ci.pitch.sin_cos();
        let (sr, cr) = ci.roll.sin_cos();
        let rx = Vec3::new(cy * cp, sy * cp, -sp).normalize();
        let ry = Vec3::new(cy * sp * sr - sy * cr, sy * sp * sr + cy * cr, cp * sr);
        let rz = Vec3::new(cy * sp * cr + sy * sr, sy * sp * cr - cy * sr, cp * cr).normalize();
        (rx, rz, (-ry).normalize())
    }
}

/// Extracts world-space morph points from a single 2D/2.5D card frame (true-color or palette-indexed).
pub fn extract_card_world_points(
    bundle: &VoxletWorldBundle,
    ci: &EvaluatedCardInstance,
    frame_idx: usize,
    cam_right: Vec3,
    cam_up: Vec3,
    cam_forward: Vec3,
) -> Vec<WorldMorphPoint> {
    let Some(card) = bundle.cards.get(ci.card_index as usize) else {
        return Vec::new();
    };
    let w = card.width as usize;
    let h = card.height as usize;
    let total = w.saturating_mul(h);
    if total == 0 {
        return Vec::new();
    }

    let (right_dir, up_dir, _) = card_basis_vectors(ci, cam_right, cam_up, cam_forward);
    let px_size = (ci.size_voxels.x / w as f32).max(ci.size_voxels.y / h as f32);
    let piv = card.pivot_uv;
    let mut out = Vec::with_capacity(total / 2);

    if card.is_true_color() {
        let frame: std::borrow::Cow<'_, [u8]> = if card.is_indexed_palette() {
            let Some(decoded) = card.decode_true_color_frame_rgba(frame_idx) else {
                return out;
            };
            std::borrow::Cow::Owned(decoded)
        } else {
            if card.rgba_frames.is_empty() {
                return out;
            }
            let fi = frame_idx.min(card.rgba_frames.len() - 1);
            std::borrow::Cow::Borrowed(card.rgba_frames[fi].as_slice())
        };
        if frame.len() < total * 4 {
            return out;
        }
        let pixels = frame[..total * 4].as_chunks::<4>().0;
        for y in 0..h {
            let row = y * w;
            let uv_y = 1.0 - (y as f32 + 0.5) / h as f32;
            let ly = (uv_y - piv[1]) * ci.size_voxels.y;
            for x in 0..w {
                let rgba = pixels[row + x];
                if rgba[3] < 128 {
                    continue;
                }
                let uv_x = (x as f32 + 0.5) / w as f32;
                let lx = (uv_x - piv[0]) * ci.size_voxels.x;
                let pos = ci.anchor_world + right_dir * lx + up_dir * ly;
                out.push(WorldMorphPoint {
                    pos: pos.to_array(),
                    size: px_size,
                    rgba,
                    outline_group: ci.outline_group,
                });
            }
        }
    } else if !card.frames.is_empty() {
        let fi = frame_idx.min(card.frames.len() - 1);
        let frame = &card.frames[fi];
        if frame.len() < total {
            return out;
        }
        for y in 0..h {
            let row = y * w;
            let uv_y = 1.0 - (y as f32 + 0.5) / h as f32;
            let ly = (uv_y - piv[1]) * ci.size_voxels.y;
            for x in 0..w {
                let mat = frame[row + x];
                if mat == 0 {
                    continue;
                }
                let rgba = bundle.palette.slot(mat).albedo_rgba;
                if rgba[3] == 0 {
                    continue;
                }
                let uv_x = (x as f32 + 0.5) / w as f32;
                let lx = (uv_x - piv[0]) * ci.size_voxels.x;
                let pos = ci.anchor_world + right_dir * lx + up_dir * ly;
                out.push(WorldMorphPoint {
                    pos: pos.to_array(),
                    size: px_size,
                    rgba,
                    outline_group: ci.outline_group,
                });
            }
        }
    }

    out
}

/// Extracts bounded world-space morph points from 3D bricks (`SparseSurfaceVolume` and dense
/// `VoxelBrick`) in a simulation snapshot without unbounded allocation on large models.
pub fn extract_brick_morph_points(
    bundle: &VoxletWorldBundle,
    brick_instances: &[voxlet_sim::EvaluatedBrickInstance],
    max_points: usize,
) -> Vec<WorldMorphPoint> {
    extract_indexed_brick_points(bundle, brick_instances, max_points, &[])
}

pub(crate) fn extract_indexed_brick_points(
    bundle: &VoxletWorldBundle,
    brick_instances: &[voxlet_sim::EvaluatedBrickInstance],
    max_points: usize,
    frame_metas: &[Vec<BrickFramePoolMeta>],
) -> Vec<WorldMorphPoint> {
    let cap = max_points.max(1);
    let mut points = Vec::new();

    for inst in brick_instances {
        let Some(brick) = bundle.bricks.get(inst.brick_index as usize) else {
            continue;
        };
        if brick.frames.is_empty() {
            continue;
        }
        let fi = (inst.frame_index as usize).min(brick.frames.len() - 1);
        let frame = &brick.frames[fi];
        let inst_scale = inst.world_from_local.x_axis.truncate().length().max(0.05);
        let dims = [
            inst.dims[0] as usize,
            inst.dims[1] as usize,
            inst.dims[2] as usize,
        ];
        let pivot = Vec3::from_array(inst.pivot)
            * Vec3::new(dims[0] as f32, dims[1] as f32, dims[2] as f32);

        if let Some(sparse) = &frame.sparse_surface {
            let [gx, gy, gz] = [
                sparse.grid_dims[0] as usize,
                sparse.grid_dims[1] as usize,
                sparse.grid_dims[2] as usize,
            ];
            let macro_len = gx.saturating_mul(gy).saturating_mul(gz);
            if macro_len == 0 || sparse.macro_cells.len() < macro_len {
                continue;
            }
            let est_surface = sparse.blocks.len().saturating_mul(128);
            let stride = (est_surface / cap.saturating_mul(2)).max(1);
            let pt_size = inst_scale * 1.15 * (stride as f32).sqrt().min(2.0);
            let mut seen = 0usize;

            let masks = frame_metas
                .get(inst.brick_index as usize)
                .and_then(|frames| frames.get(fi))
                .map_or(&[][..], |frame| frame.masks.as_slice());
            for (cell, &blk_id) in sparse.macro_cells[..macro_len].iter().enumerate() {
                if blk_id == SURFACE_EMPTY_CELL {
                    continue;
                }
                let Some(blk) = sparse.blocks.get(blk_id as usize) else {
                    continue;
                };
                // Standalone cross-form extraction may not have a renderer or uploaded pool.
                let local_mask;
                let mask = if let Some(mask) = masks.get(blk_id as usize) {
                    mask
                } else {
                    local_mask = SurfaceMask::new(blk);
                    &local_mask
                };
                let (x, y, z) = (cell % gx * 8, cell / gx % gy * 8, cell / (gx * gy) * 8);
                for i in mask.indices() {
                    seen += 1;
                    if stride > 1 && !seen.is_multiple_of(stride) {
                        continue;
                    }
                    let local = Vec3::new(
                        (x + (i & 7)) as f32 + 0.5,
                        (y + ((i >> 3) & 7)) as f32 + 0.5,
                        (z + (i >> 6)) as f32 + 0.5,
                    ) - pivot;
                    let mut rgba = blk[2 * i].to_le_bytes();
                    rgba[3] = 255; // alpha encodes metallic in SparseSurfaceVolume
                    points.push(WorldMorphPoint {
                        pos: inst.world_from_local.transform_point3(local).to_array(),
                        size: pt_size,
                        rgba,
                        outline_group: inst.outline_group,
                    });
                }
            }
        } else {
            let [dx, dy, dz] = dims;
            let expected = dx.saturating_mul(dy).saturating_mul(dz);
            if expected == 0 || frame.voxels.len() < expected {
                continue;
            }
            let voxels = &frame.voxels;
            // Match apply_palette_remap in brick_dda.wgsl. Resolve a source
            // once, even when its replacement is itself a mapped source.
            let remap = [inst.remap_pair0, inst.remap_pair1];
            let material = |raw: u8| {
                for &[a, b, c, d] in &remap {
                    if raw == a {
                        return b;
                    }
                    if raw == c {
                        return d;
                    }
                }
                raw
            };
            let is_solid = |x: isize, y: isize, z: isize| -> bool {
                if x < 0
                    || y < 0
                    || z < 0
                    || x >= dx as isize
                    || y >= dy as isize
                    || z >= dz as isize
                {
                    return false;
                }
                voxels[(z as usize * dy + y as usize) * dx + x as usize] != 0
            };
            let pt_size = inst_scale * 1.15;
            for z in 0..dz {
                for y in 0..dy {
                    for x in 0..dx {
                        let mat = voxels[(z * dy + y) * dx + x];
                        if mat == 0 {
                            continue;
                        }
                        let xi = x as isize;
                        let yi = y as isize;
                        let zi = z as isize;
                        let exposed = !is_solid(xi - 1, yi, zi)
                            || !is_solid(xi + 1, yi, zi)
                            || !is_solid(xi, yi - 1, zi)
                            || !is_solid(xi, yi + 1, zi)
                            || !is_solid(xi, yi, zi - 1)
                            || !is_solid(xi, yi, zi + 1);
                        if !exposed {
                            continue;
                        }
                        let rgba = bundle.palette.slot(material(mat)).albedo_rgba;
                        if rgba[3] == 0 {
                            continue;
                        }
                        let local =
                            Vec3::new(x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5) - pivot;
                        let world_pos = inst.world_from_local.transform_point3(local);
                        points.push(WorldMorphPoint {
                            pos: world_pos.to_array(),
                            size: pt_size,
                            rgba,
                            outline_group: inst.outline_group,
                        });
                    }
                }
            }
        }
    }

    if points.len() > cap {
        let len = points.len();
        let mut sampled = Vec::with_capacity(cap);
        for i in 0..cap {
            let idx = ((i as u64) * (len as u64) / (cap as u64)) as usize;
            sampled.push(points[idx]);
        }
        points = sampled;
    }

    points
}

/// Extracts bounded world-space morph points from all cards and 3D bricks (`SparseSurfaceVolume`
/// and dense `VoxelBrick`) in a simulation snapshot without unbounded allocation on large models.
pub fn extract_snapshot_morph_points(
    bundle: &VoxletWorldBundle,
    snapshot: &SimFrameSnapshot,
    max_points: usize,
) -> Vec<WorldMorphPoint> {
    let cap = max_points.max(1);
    let (cam_right, cam_up, cam_forward) = camera_basis_from_state(snapshot.camera);
    let mut points = Vec::new();

    for ci in &snapshot.card_instances {
        let card_pts = extract_card_world_points(
            bundle,
            ci,
            ci.frame_index as usize,
            cam_right,
            cam_up,
            cam_forward,
        );
        points.extend(card_pts);
    }

    points.extend(extract_brick_morph_points(
        bundle,
        &snapshot.brick_instances,
        cap,
    ));

    points.extend(sample_surfaces(
        bundle,
        &snapshot.surfel_instances,
        &snapshot.surfel_skin_matrices,
        &snapshot.surfel_morph_weights,
        cap,
        0.25,
    ));

    if points.len() > cap {
        let len = points.len();
        let mut sampled = Vec::with_capacity(cap);
        for i in 0..cap {
            let idx = ((i as u64) * (len as u64) / (cap as u64)) as usize;
            sampled.push(points[idx]);
        }
        points = sampled;
    }

    points
}

/// Compatibility entry point for legacy snapshots with no per-instance morph weights.
pub fn extract_surfel_morph_points(
    bundle: &VoxletWorldBundle,
    surfel_instances: &[EvaluatedSurfelInstance],
    skin_matrices: &[[[f32; 4]; 3]],
    max_points: usize,
) -> Vec<WorldMorphPoint> {
    sample_surfaces(
        bundle,
        surfel_instances,
        skin_matrices,
        &[],
        max_points.max(1),
        0.25,
    )
}

/// Capture exactly one instance in a view. Hidden or absent targets cannot borrow another draw.
pub fn extract_surfel_morph_points_for(
    bundle: &VoxletWorldBundle,
    snapshot: &SimFrameSnapshot,
    actor_index: u32,
    surface_id: &str,
    max_points: usize,
) -> Vec<WorldMorphPoint> {
    let Some(draw) = snapshot.surfel_instances.iter().find(|d| {
        d.actor_index == actor_index
            && bundle
                .surfels
                .get(d.surfel_index as usize)
                .is_some_and(|asset| asset.id == surface_id)
    }) else {
        return Vec::new();
    };
    sample_surfaces(
        bundle,
        std::slice::from_ref(draw),
        &snapshot.surfel_skin_matrices,
        &snapshot.surfel_morph_weights,
        max_points,
        0.25,
    )
}

pub(crate) fn sample_surfaces(
    bundle: &VoxletWorldBundle,
    instances: &[EvaluatedSurfelInstance],
    skin_matrices: &[[[f32; 4]; 3]],
    weights: &[f32],
    budget: usize,
    min_size: f32,
) -> Vec<WorldMorphPoint> {
    let mut out = Vec::new();
    // Allocate progressively, so an earlier large actor cannot consume a later actor's share.
    let mut remaining: u64 = instances
        .iter()
        .filter_map(|inst| {
            bundle
                .surfels
                .get(inst.surfel_index as usize)
                .map(|s| s.points.len() as u64)
        })
        .sum();
    for inst in instances {
        let Some(asset) = bundle.surfels.get(inst.surfel_index as usize) else {
            continue;
        };
        let n = asset.points.len() as u64;
        if n == 0 || out.len() >= budget {
            continue;
        }
        let slots = ((budget - out.len()) as u64).min(remaining);
        let take = (slots * n).div_ceil(remaining);
        remaining -= n;
        let plan = crate::surfel_rt::Sampling::new(&asset.lod_levels, n as u32, take as u32);
        out.reserve(plan.count as usize);
        for lane in 0..plan.count {
            let i = plan.point(lane) as usize;
            let Some((position, _, radius)) = inst.sample_world(asset, skin_matrices, weights, i)
            else {
                continue;
            };
            let [r, g, b] = inst
                .material_override
                .map_or_else(|| asset.unpack_point(asset.points[i]).rgb, |m| m.rgb);
            out.push(WorldMorphPoint {
                pos: position.to_array(),
                size: (radius * plan.radius * 1.45).max(min_size),
                rgba: [r, g, b, 255],
                outline_group: inst.outline_group,
            });
        }
    }
    out
}

/// Builds compact **8 B/pair** `(src_idx, dst_idx)` correspondence pairs between two `SurfelAsset`
/// shells using Oklab perceptual buckets + normalized spatial sorting with ZERO 24k downsampling.
/// High bit (`0x8000_0000`) marks missing endpoints for smooth fade-out / fade-in when counts differ.
pub fn build_surfel_morph_pairs(
    src: &SurfelAsset,
    src_count: usize,
    dst: &SurfelAsset,
    dst_count: usize,
) -> Vec<SurfelMorphPairGpu> {
    let a = surfel_sort_keys(&src.points, 0..src_count.min(src.points.len()) as u32);
    let b = surfel_sort_keys(&dst.points, 0..dst_count.min(dst.points.len()) as u32);
    pair_surfel_keys(a, b)
}

/// Each sort key travels with the original GPU address, including for a
/// sampled refinement that skips some intervening point records.
pub(crate) fn surfel_sort_keys(
    points: &[[u32; 4]],
    indices: impl Iterator<Item = u32>,
) -> Vec<(u32, u32)> {
    let mut lookup = cached_oklab();
    indices
        .map(|id| {
            let w = &points[id as usize];
            let bucket = oklab_bucket(lookup(w[2].to_le_bytes())) as u32;
            let key = (bucket << 24)
                | (((w[1] & 0xffff) >> 12) << 20)
                | ((w[0] >> 27) << 15)
                | (((w[0] & 0xffff) >> 6) << 5);
            (key, id)
        })
        .collect()
}

pub(crate) fn pair_surfel_keys(
    mut src: Vec<(u32, u32)>,
    mut dst: Vec<(u32, u32)>,
) -> Vec<SurfelMorphPairGpu> {
    const MISSING_BIT: u32 = 0x8000_0000;
    let (n_src, n_dst) = (src.len(), dst.len());
    if n_src == 0 || n_dst == 0 {
        return Vec::new();
    }
    src.sort_unstable();
    dst.sort_unstable();
    let paired = n_src.min(n_dst);
    let total = n_src.max(n_dst);
    let mut out = Vec::with_capacity(total);

    for i in 0..paired {
        out.push(SurfelMorphPairGpu {
            src_idx: src[i].1,
            dst_idx: dst[i].1,
        });
    }
    for &(_, s_idx) in &src[paired..] {
        out.push(SurfelMorphPairGpu {
            src_idx: s_idx,
            dst_idx: MISSING_BIT,
        });
    }
    for &(_, d_idx) in &dst[paired..] {
        out.push(SurfelMorphPairGpu {
            src_idx: MISSING_BIT,
            dst_idx: d_idx,
        });
    }
    out
}

/// Builds 3D world-space shatter (`mode == 0`: outward explosion) or singularity (`mode == 1`:
/// helical collapse to centroid) particles from extracted world points so ANY 3D voxel asset
/// shares the same shatter & implode base animation capabilities as 2D/2.5D pixel cards.
pub fn build_world_shatter_particles(pts: &[WorldMorphPoint], mode: u8) -> Vec<MorphParticle3DGpu> {
    if pts.is_empty() {
        return Vec::new();
    }
    let (mn, mx, centroid) = compute_bounds_and_centroid(pts);
    let span = Vec3::new(mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]);
    let extent = (span.length() * 0.5).max(8.0);
    let c = Vec3::from_array(centroid);

    let mut out = Vec::with_capacity(pts.len());
    for (idx, pt) in pts.iter().enumerate() {
        let seed = pt_seed(idx, pt.pos);
        let seed_f = (seed as f32) / 255.0;
        let packed = u32::from_le_bytes(pt.rgba);
        let p = Vec3::from_array(pt.pos);

        let (dst_pos, dst_size) = if mode == 1 {
            // Singularity / Implode: spiral every voxel cleanly into the 3D centroid point
            (centroid, (pt.size * 0.14).max(0.12))
        } else {
            // Shatter / Explode: radial burst + seeded 3D scatter + upward pop
            let h1 = (((seed.wrapping_mul(73) ^ (idx as u32)) & 255) as f32 / 127.5) - 1.0;
            let h2 = (((seed.wrapping_mul(151) ^ (idx as u32 >> 2)) & 255) as f32 / 127.5) - 1.0;
            let h3 = (((seed.wrapping_mul(211) ^ (idx as u32 >> 4)) & 255) as f32 / 127.5) - 1.0;
            let jitter = Vec3::new(h1, h2, h3);
            let radial = p - c;
            let dir = (radial.normalize_or_zero() * 0.72 + jitter.normalize_or_zero() * 0.45)
                .normalize_or_zero();
            let dir = if dir.length_squared() < 1e-4 {
                Vec3::Z
            } else {
                dir
            };
            let dist = extent * (0.65 + seed_f * 1.05);
            let target = p + dir * dist + Vec3::new(0.0, 0.0, extent * (0.16 + seed_f * 0.35));
            (target.to_array(), (pt.size * 0.68).max(0.25))
        };

        out.push(MorphParticle3DGpu {
            src_pos: pt.pos,
            src_size: pt.size,
            dst_pos,
            dst_size,
            rgba_pair: [packed, packed],
            meta: [seed << 8, pt.outline_group as u32],
        });
    }
    out
}

fn compute_bounds_and_centroid(pts: &[WorldMorphPoint]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    if pts.is_empty() {
        return ([0.0; 3], [1.0; 3], [0.0; 3]);
    }
    let mut mn = [f32::INFINITY; 3];
    let mut mx = [f32::NEG_INFINITY; 3];
    let mut sum = [0.0f64; 3];
    for p in pts {
        for k in 0..3 {
            mn[k] = mn[k].min(p.pos[k]);
            mx[k] = mx[k].max(p.pos[k]);
            sum[k] += p.pos[k] as f64;
        }
    }
    let inv = 1.0 / pts.len() as f64;
    (
        mn,
        mx,
        [
            (sum[0] * inv) as f32,
            (sum[1] * inv) as f32,
            (sum[2] * inv) as f32,
        ],
    )
}

/// Builds 3D world-space morph particles between two arbitrary point clouds (2D↔2D, 2D↔3D, 3D↔3D)
/// using perceptual Oklab buckets, normalized AABB coordinates, and bounded local swap refinement.
pub fn build_world_morph_particles(
    src: &[WorldMorphPoint],
    dst: &[WorldMorphPoint],
) -> Vec<MorphParticle3DGpu> {
    if src.is_empty() && dst.is_empty() {
        return Vec::new();
    }

    let (src_min, src_max, raw_src_c) = compute_bounds_and_centroid(src);
    let (dst_min, dst_max, raw_dst_c) = compute_bounds_and_centroid(dst);
    let src_centroid = if src.is_empty() { raw_dst_c } else { raw_src_c };
    let dst_centroid = if dst.is_empty() { raw_src_c } else { raw_dst_c };

    let index_pts = |pts: &[WorldMorphPoint], mn: [f32; 3], mx: [f32; 3]| -> Vec<IndexedWorldPt> {
        let span = [
            (mx[0] - mn[0]).max(1e-4),
            (mx[1] - mn[1]).max(1e-4),
            (mx[2] - mn[2]).max(1e-4),
        ];
        pts.iter()
            .enumerate()
            .map(|(orig_idx, &pt)| {
                let ok = rgba_to_oklab(pt.rgba);
                let norm = [
                    ((pt.pos[0] - mn[0]) / span[0]).clamp(0.0, 1.0),
                    ((pt.pos[1] - mn[1]) / span[1]).clamp(0.0, 1.0),
                    ((pt.pos[2] - mn[2]) / span[2]).clamp(0.0, 1.0),
                ];
                IndexedWorldPt {
                    pt,
                    norm,
                    ok,
                    packed: u32::from_le_bytes(pt.rgba),
                    bucket: oklab_bucket(ok),
                    orig_idx,
                }
            })
            .collect()
    };

    let mut src_v = index_pts(src, src_min, src_max);
    let mut dst_v = index_pts(dst, dst_min, dst_max);

    let sort_key = |p: &IndexedWorldPt| {
        (
            p.bucket,
            (p.norm[2] * 8.0) as u32,
            (p.norm[1] * 16.0) as u32,
            (p.norm[0] * 1024.0) as u32,
        )
    };
    src_v.sort_by_key(sort_key);
    dst_v.sort_by_key(sort_key);

    let paired = src_v.len().min(dst_v.len());
    let mut pairs: Vec<(IndexedWorldPt, IndexedWorldPt)> = src_v[..paired]
        .iter()
        .copied()
        .zip(dst_v[..paired].iter().copied())
        .collect();
    refine_swaps_3d(&mut pairs);

    let mut out = Vec::with_capacity(src_v.len().max(dst_v.len()));
    for (a, b) in &pairs {
        let seed = pt_seed(a.orig_idx, a.pt.pos);
        out.push(MorphParticle3DGpu {
            src_pos: a.pt.pos,
            src_size: a.pt.size,
            dst_pos: b.pt.pos,
            dst_size: b.pt.size,
            rgba_pair: [a.packed, b.packed],
            meta: [seed << 8, b.pt.outline_group as u32],
        });
    }

    for a in &src_v[paired..] {
        let seed = pt_seed(a.orig_idx, a.pt.pos);
        let dp = [
            a.pt.pos[0] + (dst_centroid[0] - a.pt.pos[0]) * 0.75,
            a.pt.pos[1] + (dst_centroid[1] - a.pt.pos[1]) * 0.75,
            a.pt.pos[2] + (dst_centroid[2] - a.pt.pos[2]) * 0.75,
        ];
        out.push(MorphParticle3DGpu {
            src_pos: a.pt.pos,
            src_size: a.pt.size,
            dst_pos: dp,
            dst_size: a.pt.size * 0.2,
            rgba_pair: [a.packed, a.packed],
            meta: [1u32 | (seed << 8), a.pt.outline_group as u32],
        });
    }

    for b in &dst_v[paired..] {
        let seed = pt_seed(b.orig_idx, b.pt.pos);
        let sp = [
            b.pt.pos[0] + (src_centroid[0] - b.pt.pos[0]) * 0.75,
            b.pt.pos[1] + (src_centroid[1] - b.pt.pos[1]) * 0.75,
            b.pt.pos[2] + (src_centroid[2] - b.pt.pos[2]) * 0.75,
        ];
        out.push(MorphParticle3DGpu {
            src_pos: sp,
            src_size: b.pt.size * 0.2,
            dst_pos: b.pt.pos,
            dst_size: b.pt.size,
            rgba_pair: [b.packed, b.packed],
            meta: [2u32 | (seed << 8), b.pt.outline_group as u32],
        });
    }

    out
}

/// Builds 3D world-space morph particles between a card instance's previous and current frame.
pub fn build_card_world_morph_particles(
    bundle: &VoxletWorldBundle,
    ci: &EvaluatedCardInstance,
    cam_right: Vec3,
    cam_up: Vec3,
    cam_forward: Vec3,
) -> Vec<MorphParticle3DGpu> {
    let src = extract_card_world_points(
        bundle,
        ci,
        ci.prev_frame_index as usize,
        cam_right,
        cam_up,
        cam_forward,
    );
    let dst = extract_card_world_points(
        bundle,
        ci,
        ci.frame_index as usize,
        cam_right,
        cam_up,
        cam_forward,
    );
    build_world_morph_particles(&src, &dst)
}

/// Projects a cached 2D `MorphPixelGpu` table into world-space `MorphParticle3DGpu` instances
/// with per-particle blend packed into the high 16 bits of `meta[1]`.
#[allow(clippy::too_many_arguments)]
pub fn project_morph_table_to_world_particles(
    pairs: &[MorphPixelGpu],
    ci: &EvaluatedCardInstance,
    pivot_uv: [f32; 2],
    pixel_world_sz: f32,
    cam_right: Vec3,
    cam_up: Vec3,
    cam_forward: Vec3,
    out: &mut Vec<MorphParticle3DGpu>,
) {
    let (right_dir, up_dir, _) = card_basis_vectors(ci, cam_right, cam_up, cam_forward);
    let blend_u16 = (ci.frame_blend.clamp(0.0, 1.0) * 65535.0).round() as u32;
    let meta1 = (ci.outline_group as u32) | (blend_u16 << 16);
    let size = ci.size_voxels;
    let anchor = ci.anchor_world;
    let px_sz = pixel_world_sz * 1.12;
    out.reserve(pairs.len());
    for m in pairs {
        let slx = (m.src_xy[0] - pivot_uv[0]) * size.x;
        let sly = (m.src_xy[1] - pivot_uv[1]) * size.y;
        let dlx = (m.dst_xy[0] - pivot_uv[0]) * size.x;
        let dly = (m.dst_xy[1] - pivot_uv[1]) * size.y;
        let src_pos = anchor + right_dir * slx + up_dir * sly;
        let dst_pos = anchor + right_dir * dlx + up_dir * dly;
        out.push(MorphParticle3DGpu {
            src_pos: src_pos.to_array(),
            src_size: px_sz,
            dst_pos: dst_pos.to_array(),
            dst_size: px_sz,
            rgba_pair: m.rgba_pair,
            meta: [m.meta_pad[0], meta1],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_lut_and_palette_hits_match_exact_conversion_including_collisions() {
        let mut lookup = cached_oklab();
        for c in 0..=255u8 {
            let v = c as f32 / 255.0;
            let expected = if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            };
            assert_eq!(srgb_to_linear_f32(c), expected);
            for rgba in [[c, c, c, 255], [255 - c, 0, c, 0], [c, c, c, 128]] {
                assert_eq!(lookup(rgba), rgba_to_oklab(rgba));
                assert_eq!(lookup(rgba), rgba_to_oklab(rgba));
            }
        }
    }

    #[test]
    fn oklab_bucketing_is_domain_agnostic() {
        assert_eq!(std::mem::size_of::<MorphParticle3DGpu>(), 48);
        let dark = oklab_bucket(rgba_to_oklab([10, 10, 12, 255]));
        let mid = oklab_bucket(rgba_to_oklab([128, 128, 128, 255]));
        let light = oklab_bucket(rgba_to_oklab([245, 245, 242, 255]));
        assert_eq!((dark, mid, light), (0, 1, 2));

        let red = oklab_bucket(rgba_to_oklab([230, 30, 30, 255]));
        let green = oklab_bucket(rgba_to_oklab([30, 220, 40, 255]));
        let blue = oklab_bucket(rgba_to_oklab([30, 60, 235, 255]));
        assert!((3..=18).contains(&red));
        assert!((3..=18).contains(&green));
        assert!((3..=18).contains(&blue));
        assert_ne!(red, green);
        assert_ne!(green, blue);
        assert_ne!(red, blue);

        let r_ok = rgba_to_oklab([230, 30, 30, 255]);
        let r2_ok = rgba_to_oklab([220, 35, 35, 255]);
        let b_ok = rgba_to_oklab([30, 60, 235, 255]);
        assert!(oklab_dist_sq(r_ok, r2_ok) < oklab_dist_sq(r_ok, b_ok));
    }

    #[test]
    fn sampled_morph_pairs_keep_gpu_addresses_even_when_sorted_and_unpaired() {
        let a = vec![(9, 92), (3, 6), (4, 53)];
        let b = vec![(7, 17), (1, 8)];
        let pairs = pair_surfel_keys(a, b);
        let ids: Vec<_> = pairs.iter().map(|p| (p.src_idx, p.dst_idx)).collect();
        assert_eq!(ids, [(6, 8), (53, 17), (92, 0x8000_0000)]);
    }

    #[test]
    fn cross_resolution_pixel_morph_pairs_cleanly() {
        let (w_a, h_a) = (32usize, 32usize);
        let (w_b, h_b) = (64usize, 48usize);
        let mut frame_a = vec![0u8; w_a * h_a * 4];
        let mut frame_b = vec![0u8; w_b * h_b * 4];

        for y in 8..24 {
            for x in 8..24 {
                let off = (y * w_a + x) * 4;
                frame_a[off..off + 4].copy_from_slice(&[220, 80, 60, 255]);
            }
        }
        for y in 12..36 {
            for x in 16..48 {
                let off = (y * w_b + x) * 4;
                frame_b[off..off + 4].copy_from_slice(&[215, 90, 65, 255]);
            }
        }

        let tbl = build_pixel_morph_table_ex(w_a, h_a, &frame_a, w_b, h_b, &frame_b);
        let count_a = 16 * 16;
        let count_b = 32 * 24;
        assert_eq!(tbl.len(), count_b);
        let persistent = tbl.iter().filter(|p| (p.meta_pad[0] & 3) == 0).count();
        let fade_in = tbl.iter().filter(|p| (p.meta_pad[0] & 3) == 2).count();
        assert_eq!(persistent, count_a);
        assert_eq!(fade_in, count_b - count_a);
        for p in &tbl {
            assert!(p.src_xy[0] >= 0.0 && p.src_xy[0] <= 1.0);
            assert!(p.dst_xy[1] >= 0.0 && p.dst_xy[1] <= 1.0);
        }
    }

    #[test]
    fn world_morph_particles_handle_2d_to_3d_counts() {
        let src: Vec<WorldMorphPoint> = (0..12)
            .map(|i| WorldMorphPoint {
                pos: [i as f32, 0.0, 2.0],
                size: 0.5,
                rgba: [40, 140, 240, 255],
                outline_group: 1,
            })
            .collect();
        let dst: Vec<WorldMorphPoint> = (0..30)
            .map(|i| WorldMorphPoint {
                pos: [(i % 6) as f32, (i / 6) as f32, (i % 3) as f32],
                size: 1.0,
                rgba: [240, 180, 60, 255],
                outline_group: 2,
            })
            .collect();

        let grow = build_world_morph_particles(&src, &dst);
        assert_eq!(grow.len(), 30);
        assert_eq!(grow.iter().filter(|p| (p.meta[0] & 3) == 0).count(), 12);
        assert_eq!(grow.iter().filter(|p| (p.meta[0] & 3) == 2).count(), 18);

        let shrink = build_world_morph_particles(&dst, &src);
        assert_eq!(shrink.len(), 30);
        assert_eq!(shrink.iter().filter(|p| (p.meta[0] & 3) == 0).count(), 12);
        assert_eq!(shrink.iter().filter(|p| (p.meta[0] & 3) == 1).count(), 18);
    }

    #[test]
    fn world_shatter_particles_explode_and_converge_cleanly() {
        let pts: Vec<WorldMorphPoint> = (0..16)
            .map(|i| WorldMorphPoint {
                pos: [(i % 4) as f32 * 2.0, (i / 4) as f32 * 2.0, 4.0],
                size: 1.0,
                rgba: [94, 242, 255, 255],
                outline_group: 100,
            })
            .collect();
        let exploded = build_world_shatter_particles(&pts, 0);
        assert_eq!(exploded.len(), pts.len());
        for p in &exploded {
            let dx = p.dst_pos[0] - p.src_pos[0];
            let dy = p.dst_pos[1] - p.src_pos[1];
            let dz = p.dst_pos[2] - p.src_pos[2];
            assert!(
                (dx * dx + dy * dy + dz * dz).sqrt() > 4.0,
                "shatter mode must propel 3D voxels outward"
            );
        }

        let converged = build_world_shatter_particles(&pts, 1);
        assert_eq!(converged.len(), pts.len());
        let first_dst = converged[0].dst_pos;
        for p in &converged {
            assert_eq!(
                p.dst_pos, first_dst,
                "implode mode must converge every 3D voxel to the exact shared centroid"
            );
        }
    }
}
