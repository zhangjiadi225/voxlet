//! Live source-pixel color editing for particle rigs.
//!
//! Rebuilds an [`Actor`]'s authoritative `rgba` buffer deterministically from its
//! immutable [`Rig`] source pixels followed by all active color layers in order,
//! updating `actor.revision` only when at least one byte changes and never mutating
//! `actor.token` or source alpha.

use super::{Actor, Element, Layer, Scope};

/// Maximum number of active color layers stored inline on the stack without heap allocation.
const MAX_INLINE_LAYERS: usize = 64;

/// Rec. 709 sRGB luminance coefficients.
const LUMA_R: f32 = 0.2126;
const LUMA_G: f32 = 0.7152;
const LUMA_B: f32 = 0.0722;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PreparedScope {
    Point,
    Brush,
    Part,
}

#[derive(Clone, Copy)]
struct PreparedColorLayer {
    cx: u32,
    cy: u32,
    owner: u16,
    scope: PreparedScope,
    rgb: [u8; 3],
    mix: f32,
    tint: bool,
    radius: f32,
    radius_sq: f32,
    min_x: u32,
    max_x: u32,
    min_y: u32,
    max_y: u32,
}

impl PreparedColorLayer {
    const EMPTY: Self = Self {
        cx: 0,
        cy: 0,
        owner: 0,
        scope: PreparedScope::Point,
        rgb: [0, 0, 0],
        mix: 0.0,
        tint: false,
        radius: 0.0,
        radius_sq: 0.0,
        min_x: 0,
        max_x: 0,
        min_y: 0,
        max_y: 0,
    };
}

/// Rebuilds `actor.rgba` from `actor.rig.rgba` and applies all color layers in order.
///
/// Expects validated layers, performs safe bounds checks throughout, avoids per-call
/// heap allocations for up to 64 active color layers, preserves source alpha and
/// `actor.token`, and increments `actor.revision` only when `actor.rgba` changes.
pub(super) fn rebuild(actor: &mut Actor, layers: &[Layer]) {
    let [w_u32, h_u32] = actor.rig.size();
    let w = w_u32 as usize;
    let h = h_u32 as usize;
    let Some(pixel_count) = w.checked_mul(h) else {
        return;
    };
    let Some(expected_rgba_len) = pixel_count.checked_mul(4) else {
        return;
    };
    if actor.rig.rgba.len() < expected_rgba_len || actor.rig.owners.len() < pixel_count {
        return;
    }

    let mut changed = false;
    if actor.rgba.len() != actor.rig.rgba.len() {
        actor.rgba.clone_from(&actor.rig.rgba);
        changed = true;
    }

    let mut inline_buf = [PreparedColorLayer::EMPTY; MAX_INLINE_LAYERS];
    let mut inline_len = 0usize;
    let mut overflow: Option<Vec<PreparedColorLayer>> = None;

    let mut has_part_layer = false;
    let mut active_owner_mask = 0u64;
    let mut has_high_owner = false;
    let mut global_min_x = w_u32;
    let mut global_max_x = 0u32;
    let mut global_min_y = h_u32;
    let mut global_max_y = 0u32;

    let asset = actor.rig.asset();
    let max_dim = w_u32.max(h_u32) as f32;

    for layer in layers {
        let Some(color) = &layer.color else {
            continue;
        };
        if !color.mix.is_finite() {
            continue;
        }
        let mix = color.mix.clamp(0.0, 1.0);
        if mix <= 0.0 {
            continue;
        }
        let Element::Pixel { x: cx, y: cy } = layer.key.element else {
            continue;
        };
        if layer.key.asset != asset || cx >= w_u32 || cy >= h_u32 {
            continue;
        }
        let Some(center_idx) = (cy as usize)
            .checked_mul(w)
            .and_then(|row| row.checked_add(cx as usize))
        else {
            continue;
        };
        let center_owner = actor.rig.owners.get(center_idx).copied().unwrap_or(0);
        let center_alpha = actor
            .rig
            .rgba
            .get(center_idx.saturating_mul(4).saturating_add(3))
            .copied()
            .unwrap_or(0);
        if center_owner == 0 || center_alpha == 0 {
            continue;
        }

        let (scope, radius, radius_sq, min_x, max_x, min_y, max_y) = match color.scope {
            Scope::Point => (PreparedScope::Point, 0.0, 0.0, cx, cx, cy, cy),
            Scope::Brush => {
                if !layer.radius.is_finite() || layer.radius <= 0.0 {
                    continue;
                }
                let r_ceil = layer.radius.ceil().min(max_dim) as u32;
                (
                    PreparedScope::Brush,
                    layer.radius,
                    layer.radius * layer.radius,
                    cx.saturating_sub(r_ceil),
                    cx.saturating_add(r_ceil).min(w_u32 - 1),
                    cy.saturating_sub(r_ceil),
                    cy.saturating_add(r_ceil).min(h_u32 - 1),
                )
            }
            Scope::Part => {
                has_part_layer = true;
                (PreparedScope::Part, 0.0, 0.0, 0, w_u32 - 1, 0, h_u32 - 1)
            }
        };

        if center_owner < 64 {
            active_owner_mask |= 1u64 << center_owner;
        } else {
            has_high_owner = true;
        }

        global_min_x = global_min_x.min(min_x);
        global_max_x = global_max_x.max(max_x);
        global_min_y = global_min_y.min(min_y);
        global_max_y = global_max_y.max(max_y);

        let prepared = PreparedColorLayer {
            cx,
            cy,
            owner: center_owner,
            scope,
            rgb: color.rgb,
            mix,
            tint: color.tint,
            radius,
            radius_sq,
            min_x,
            max_x,
            min_y,
            max_y,
        };

        if let Some(vec) = overflow.as_mut() {
            vec.push(prepared);
        } else if inline_len < MAX_INLINE_LAYERS {
            inline_buf[inline_len] = prepared;
            inline_len += 1;
        } else {
            let mut vec = Vec::with_capacity(MAX_INLINE_LAYERS + 1);
            vec.extend_from_slice(&inline_buf);
            vec.push(prepared);
            overflow = Some(vec);
        }
    }

    let active: &[PreparedColorLayer] = match overflow.as_deref() {
        Some(slice) => slice,
        None => &inline_buf[..inline_len],
    };

    if active.is_empty() {
        if sync_slice(&mut actor.rgba, &actor.rig.rgba) {
            changed = true;
        }
        if changed {
            actor.revision = actor.revision.saturating_add(1);
        }
        return;
    }

    let x_start = if has_part_layer {
        0
    } else {
        global_min_x as usize
    };
    let x_end = if has_part_layer {
        w
    } else {
        (global_max_x as usize).saturating_add(1).min(w)
    };
    let left_bytes = x_start.saturating_mul(4);
    let right_bytes = x_end.saturating_mul(4);

    let rig_rgba = &actor.rig.rgba;
    let rig_owners = &actor.rig.owners;
    let actor_rgba = &mut actor.rgba;

    for y in 0..h {
        let row_px_start = y * w;
        let row_px_end = row_px_start + w;
        let row_byte_start = row_px_start * 4;
        let row_byte_end = row_px_end * 4;

        let (Some(rig_row), Some(actor_row), Some(owner_row)) = (
            rig_rgba.get(row_byte_start..row_byte_end),
            actor_rgba.get_mut(row_byte_start..row_byte_end),
            rig_owners.get(row_px_start..row_px_end),
        ) else {
            break;
        };

        let y_u32 = y as u32;
        if !has_part_layer && (y_u32 < global_min_y || y_u32 > global_max_y) {
            if sync_slice(actor_row, rig_row) {
                changed = true;
            }
            continue;
        }

        if let (Some(rig_left), Some(actor_left)) =
            (rig_row.get(..left_bytes), actor_row.get_mut(..left_bytes))
        {
            if sync_slice(actor_left, rig_left) {
                changed = true;
            }
        }

        if let (Some(rig_right), Some(actor_right)) =
            (rig_row.get(right_bytes..), actor_row.get_mut(right_bytes..))
        {
            if sync_slice(actor_right, rig_right) {
                changed = true;
            }
        }

        let (Some(rig_mid), Some(actor_mid), Some(owner_mid)) = (
            rig_row.get(left_bytes..right_bytes),
            actor_row.get_mut(left_bytes..right_bytes),
            owner_row.get(x_start..x_end),
        ) else {
            continue;
        };

        for (rel_x, ((src_px, dst_px), &owner)) in rig_mid
            .as_chunks::<4>()
            .0
            .iter()
            .zip(actor_mid.as_chunks_mut::<4>().0.iter_mut())
            .zip(owner_mid.iter())
            .enumerate()
        {
            let src_a = src_px[3];
            let owner_active = owner != 0
                && src_a != 0
                && (has_high_owner || (owner < 64 && (active_owner_mask & (1u64 << owner)) != 0));

            if !owner_active {
                if sync_slice(dst_px, src_px) {
                    changed = true;
                }
                continue;
            }

            let x_u32 = (x_start + rel_x) as u32;
            let mut rgb = [src_px[0], src_px[1], src_px[2]];

            for layer in active {
                if layer.owner != owner {
                    continue;
                }
                let eff_mix = match layer.scope {
                    PreparedScope::Point => {
                        if x_u32 == layer.cx && y_u32 == layer.cy {
                            layer.mix
                        } else {
                            continue;
                        }
                    }
                    PreparedScope::Brush => {
                        if x_u32 < layer.min_x
                            || x_u32 > layer.max_x
                            || y_u32 < layer.min_y
                            || y_u32 > layer.max_y
                        {
                            continue;
                        }
                        let dx = x_u32 as f32 - layer.cx as f32;
                        let dy = y_u32 as f32 - layer.cy as f32;
                        let dist_sq = dx * dx + dy * dy;
                        if dist_sq >= layer.radius_sq {
                            continue;
                        }
                        let falloff = if dist_sq == 0.0 {
                            1.0
                        } else {
                            let t = (dist_sq.sqrt() / layer.radius).clamp(0.0, 1.0);
                            let u = 1.0 - t;
                            u * u * (3.0 - 2.0 * u)
                        };
                        layer.mix * falloff
                    }
                    PreparedScope::Part => layer.mix,
                };

                if eff_mix > 0.0 {
                    rgb = blend_rgb(rgb, layer.rgb, eff_mix, layer.tint);
                }
            }

            if dst_px[0] != rgb[0]
                || dst_px[1] != rgb[1]
                || dst_px[2] != rgb[2]
                || dst_px[3] != src_a
            {
                dst_px[0] = rgb[0];
                dst_px[1] = rgb[1];
                dst_px[2] = rgb[2];
                dst_px[3] = src_a;
                changed = true;
            }
        }
    }

    if changed {
        actor.revision = actor.revision.saturating_add(1);
    }
}

/// Copies `rig_slice` into `actor_slice` only when their bytes differ, returning `true` if updated.
#[inline]
fn sync_slice(actor_slice: &mut [u8], rig_slice: &[u8]) -> bool {
    if actor_slice != rig_slice {
        actor_slice.copy_from_slice(rig_slice);
        true
    } else {
        false
    }
}

/// Blends `cur` toward `target` (or its luminance-preserving tint) by `mix` in `[0, 1]`.
///
/// When `tint == false` and `mix >= 1.0`, returns `target` directly without rounding drift.
#[inline]
fn blend_rgb(cur: [u8; 3], target: [u8; 3], mix: f32, tint: bool) -> [u8; 3] {
    let w = mix.clamp(0.0, 1.0);
    if w <= 0.0 {
        return cur;
    }
    if !tint {
        if w >= 1.0 {
            return target;
        }
        return [
            lerp_u8(cur[0], target[0], w),
            lerp_u8(cur[1], target[1], w),
            lerp_u8(cur[2], target[2], w),
        ];
    }

    let tinted = tint_rgb_f32(cur, target);
    if w >= 1.0 {
        return [
            tinted[0].round().clamp(0.0, 255.0) as u8,
            tinted[1].round().clamp(0.0, 255.0) as u8,
            tinted[2].round().clamp(0.0, 255.0) as u8,
        ];
    }
    [
        lerp_f32_to_u8(cur[0] as f32, tinted[0], w),
        lerp_f32_to_u8(cur[1] as f32, tinted[1], w),
        lerp_f32_to_u8(cur[2] as f32, tinted[2], w),
    ]
}

#[inline]
fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let v = (a as f32) + ((b as f32) - (a as f32)) * t;
    v.round().clamp(0.0, 255.0) as u8
}

#[inline]
fn lerp_f32_to_u8(a: f32, b: f32, t: f32) -> u8 {
    let v = a + (b - a) * t;
    v.round().clamp(0.0, 255.0) as u8
}

#[inline]
fn luma(r: f32, g: f32, b: f32) -> f32 {
    LUMA_R * r + LUMA_G * g + LUMA_B * b
}

/// Computes luminance-preserving hue/chroma tinting (`SetLum` + `ClipColor` in sRGB).
///
/// Preserves the source pixel's perceived luminance detail across shadows and highlights
/// while scaling out-of-gamut chroma back toward the source luminance to avoid pure-white
/// or pure-black clipping.
#[inline]
fn tint_rgb_f32(base: [u8; 3], target: [u8; 3]) -> [f32; 3] {
    let br = base[0] as f32 / 255.0;
    let bg = base[1] as f32 / 255.0;
    let bb = base[2] as f32 / 255.0;
    let l = luma(br, bg, bb);

    let tr = target[0] as f32 / 255.0;
    let tg = target[1] as f32 / 255.0;
    let tb = target[2] as f32 / 255.0;
    let d = l - luma(tr, tg, tb);

    let mut r = tr + d;
    let mut g = tg + d;
    let mut b = tb + d;

    let min_c = r.min(g).min(b);
    if min_c < 0.0 {
        let denom = l - min_c;
        if denom > 1e-6 {
            let scale = l / denom;
            r = l + (r - l) * scale;
            g = l + (g - l) * scale;
            b = l + (b - l) * scale;
        } else {
            r = l;
            g = l;
            b = l;
        }
    }

    let max_c = r.max(g).max(b);
    if max_c > 1.0 {
        let denom = max_c - l;
        if denom > 1e-6 {
            let scale = (1.0 - l) / denom;
            r = l + (r - l) * scale;
            g = l + (g - l) * scale;
            b = l + (b - l) * scale;
        } else {
            r = l;
            g = l;
            b = l;
        }
    }

    [
        (r * 255.0).clamp(0.0, 255.0),
        (g * 255.0).clamp(0.0, 255.0),
        (b * 255.0).clamp(0.0, 255.0),
    ]
}
