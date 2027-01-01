//! Verified particle selection, key validation, and per-part representative sampling.

use std::collections::BTreeMap;

use crate::particle_rig::{Actor, Element, ParticleKey, Rig};

#[derive(Clone, Copy, Default)]
struct PartStats {
    sum_x: u64,
    sum_y: u64,
    alpha_sum: u64,
    max_alpha: u8,
}

#[derive(Clone, Copy)]
struct PartTarget {
    cx: f64,
    cy: f64,
    alpha_floor: u8,
}

#[derive(Clone, Copy)]
struct BestPixel {
    dist2: f64,
    alpha: u8,
    x: u32,
    y: u32,
}

/// Validates that `key` addresses an editable 2D source pixel on `rig`.
///
/// Rejects 3D [`Element::Surface`] keys, external asset keys, out-of-bounds
/// coordinates, transparent source pixels (`alpha == 0`), and unowned pixels
/// (`owner == 0` or invalid/empty part entry).
pub fn check_key(rig: &Rig, key: &ParticleKey) -> Result<[u32; 2], String> {
    let (x, y) = match &key.element {
        Element::Pixel { x, y } => (*x, *y),
        Element::Surface { patch, point_id } => {
            return Err(format!(
                "unsupported surface particle key (patch='{patch}', point_id='{point_id}') for 2D particle rig"
            ));
        }
    };

    if key.asset != rig.asset() {
        return Err(format!(
            "particle key asset '{}' does not match rig asset '{}'",
            key.asset,
            rig.asset()
        ));
    }

    let [width, height] = rig.size();
    if x >= width || y >= height {
        return Err(format!(
            "pixel ({x}, {y}) is out of canvas bounds ({width}x{height})"
        ));
    }

    let index = (y as usize)
        .checked_mul(width as usize)
        .and_then(|row| row.checked_add(x as usize))
        .ok_or_else(|| format!("pixel ({x}, {y}) index overflow"))?;

    let alpha_offset = index
        .checked_mul(4)
        .and_then(|offset| offset.checked_add(3))
        .ok_or_else(|| format!("pixel ({x}, {y}) RGBA offset overflow"))?;
    let alpha = rig
        .source()
        .get(alpha_offset)
        .copied()
        .ok_or_else(|| format!("pixel ({x}, {y}) is outside source RGBA buffer"))?;
    if alpha == 0 {
        return Err(format!("pixel ({x}, {y}) is transparent"));
    }

    let owner = rig
        .owners
        .get(index)
        .copied()
        .ok_or_else(|| format!("pixel ({x}, {y}) is outside owners buffer"))?;
    if owner == 0 {
        return Err(format!("pixel ({x}, {y}) has no owning part"));
    }
    if rig
        .parts()
        .get(usize::from(owner))
        .filter(|name| !name.is_empty())
        .is_none()
    {
        return Err(format!("pixel ({x}, {y}) references invalid owner {owner}"));
    }

    Ok([x, y])
}

/// Picks the dominant confirmed source [`ParticleKey`] at rendered screen pixel `xy`.
///
/// Uses [`Actor::locate`] directly and rejects out-of-bounds pixels, overlay-occluded
/// pixels, transparent pixels, pixels with no positive source contributor, and
/// contributors that fail [`check_key`].
pub fn pick(actor: &Actor, xy: [u32; 2]) -> Result<ParticleKey, String> {
    let hit = actor.locate(xy)?;
    if let Some(overlay) = hit.overlay {
        return Err(format!(
            "pixel ({}, {}) is occluded by overlay '{overlay}'",
            xy[0], xy[1]
        ));
    }
    if hit.rgba[3] == 0 {
        return Err(format!("pixel ({}, {}) is transparent", xy[0], xy[1]));
    }

    let Some(top) = hit.sources.into_iter().next() else {
        return Err(format!(
            "pixel ({}, {}) has no contributing source particle",
            xy[0], xy[1]
        ));
    };
    if !top.weight.is_finite() || top.weight <= 0.0 {
        return Err(format!(
            "pixel ({}, {}) has no positive contributing source particle",
            xy[0], xy[1]
        ));
    }

    check_key(actor.rig(), &top.key)?;
    Ok(top.key)
}

/// Computes one deterministic representative [`ParticleKey`] per populated part on `rig`.
///
/// Runs in two linear passes (`O(pixels + parts)`): pass 1 accumulates each part's
/// alpha-weighted centroid and peak alpha from `rig.owners` and `rig.source()`; pass 2
/// selects the closest high-alpha pixel to that centroid with deterministic tie-breaking.
/// Parts without any valid non-transparent owned pixels are omitted rather than guessed.
pub fn part_keys(rig: &Rig) -> BTreeMap<String, ParticleKey> {
    let parts = rig.parts();
    let part_count = parts.len();
    let [width, height] = rig.size();
    if part_count <= 1 || width == 0 || height == 0 {
        return BTreeMap::new();
    }

    let rgba = rig.source();
    let owners = &rig.owners;
    let width_usize = width as usize;
    let height_usize = height as usize;
    let Some(expected_pixels) = width_usize.checked_mul(height_usize) else {
        return BTreeMap::new();
    };
    if owners.len() < expected_pixels || rgba.len() / 4 < expected_pixels {
        return BTreeMap::new();
    }

    // Pass 1: accumulate alpha-weighted centroids and maximum alpha per owning part.
    let mut stats = vec![PartStats::default(); part_count];
    for y in 0..height {
        let row_start = (y as usize) * width_usize;
        let y_u64 = u64::from(y);
        for x in 0..width {
            let idx = row_start + (x as usize);
            let alpha = rgba[idx * 4 + 3];
            if alpha == 0 {
                continue;
            }
            let owner = usize::from(owners[idx]);
            if owner == 0 || owner >= part_count || parts[owner].is_empty() {
                continue;
            }
            let a_u64 = u64::from(alpha);
            let entry = &mut stats[owner];
            entry.sum_x += u64::from(x) * a_u64;
            entry.sum_y += y_u64 * a_u64;
            entry.alpha_sum += a_u64;
            if alpha > entry.max_alpha {
                entry.max_alpha = alpha;
            }
        }
    }

    // Derive per-part centroid targets and high-alpha thresholds in O(parts).
    let mut targets: Vec<Option<PartTarget>> = vec![None; part_count];
    let mut any_part = false;
    for (owner, stat) in stats.iter().enumerate().skip(1) {
        if stat.alpha_sum == 0 || parts[owner].is_empty() {
            continue;
        }
        any_part = true;
        let denom = stat.alpha_sum as f64;
        targets[owner] = Some(PartTarget {
            cx: stat.sum_x as f64 / denom,
            cy: stat.sum_y as f64 / denom,
            alpha_floor: preferred_alpha_floor(stat.max_alpha),
        });
    }
    if !any_part {
        return BTreeMap::new();
    }

    // Pass 2: pick the deterministic high-alpha pixel nearest each part's centroid.
    let mut best: Vec<Option<BestPixel>> = vec![None; part_count];
    for y in 0..height {
        let row_start = (y as usize) * width_usize;
        let y_f64 = f64::from(y);
        for x in 0..width {
            let idx = row_start + (x as usize);
            let alpha = rgba[idx * 4 + 3];
            if alpha == 0 {
                continue;
            }
            let owner = usize::from(owners[idx]);
            let Some(target) = targets.get(owner).copied().flatten() else {
                continue;
            };
            if alpha < target.alpha_floor {
                continue;
            }
            let dx = f64::from(x) - target.cx;
            let dy = y_f64 - target.cy;
            let candidate = BestPixel {
                dist2: dx * dx + dy * dy,
                alpha,
                x,
                y,
            };
            let replace = match best[owner] {
                None => true,
                Some(current) => is_better_candidate(candidate, current),
            };
            if replace {
                best[owner] = Some(candidate);
            }
        }
    }

    let asset = rig.asset();
    let mut out = BTreeMap::new();
    for (owner, chosen) in best.into_iter().enumerate().skip(1) {
        let Some(px) = chosen else {
            continue;
        };
        out.insert(
            parts[owner].clone(),
            ParticleKey {
                asset: asset.to_string(),
                element: Element::Pixel { x: px.x, y: px.y },
            },
        );
    }
    out
}

/// Reads the current straight RGBA8 color of a verified source particle on `actor`.
pub fn source_color(actor: &Actor, key: &ParticleKey) -> Result<[u8; 4], String> {
    let [x, y] = check_key(actor.rig(), key)?;
    let [width, _] = actor.rig().size();
    let offset = (y as usize)
        .checked_mul(width as usize)
        .and_then(|row| row.checked_add(x as usize))
        .and_then(|idx| idx.checked_mul(4))
        .ok_or_else(|| format!("pixel ({x}, {y}) RGBA offset overflow"))?;
    let end = offset
        .checked_add(4)
        .ok_or_else(|| format!("pixel ({x}, {y}) RGBA offset overflow"))?;
    let Some(px) = actor.rgba().get(offset..end) else {
        return Err(format!("pixel ({x}, {y}) is outside actor RGBA buffer"));
    };
    Ok([px[0], px[1], px[2], px[3]])
}

/// Minimum alpha considered high-alpha for a part whose peak alpha is `max_alpha`.
/// Always satisfies `1 <= floor <= max_alpha` for any `max_alpha >= 1`.
#[inline]
fn preferred_alpha_floor(max_alpha: u8) -> u8 {
    if max_alpha >= 240 {
        240
    } else {
        ((u16::from(max_alpha) * 3) / 4).max(1) as u8
    }
}

/// Deterministic ordering: smaller distance to centroid, then higher alpha, then `(y, x)`.
#[inline]
fn is_better_candidate(candidate: BestPixel, current: BestPixel) -> bool {
    candidate
        .dist2
        .total_cmp(&current.dist2)
        .then_with(|| current.alpha.cmp(&candidate.alpha))
        .then_with(|| candidate.y.cmp(&current.y))
        .then_with(|| candidate.x.cmp(&current.x))
        .is_lt()
}
