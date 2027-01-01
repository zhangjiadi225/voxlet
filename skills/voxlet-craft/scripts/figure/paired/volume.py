from __future__ import annotations

from typing import Any

import numpy as np
from scipy import ndimage

VOLUME_PARTS = (
    "body",
    "arm_l",
    "arm_r",
    "foot_l",
    "foot_r",
    "hair_l",
    "hair_r",
)


def _empty_extra() -> dict[str, np.ndarray]:
    return {
        "xyz": np.zeros((0, 3), dtype=np.float32),
        "normal": np.zeros((0, 3), dtype=np.float32),
        "rgb": np.zeros((0, 3), dtype=np.uint8),
        "uv": np.zeros((0, 2), dtype=np.int32),
    }


def _masked_gaussian(
    values: np.ndarray,
    mask: np.ndarray,
    sigma: float | tuple[float, float],
) -> np.ndarray:
    m = mask.astype(np.float32)
    num = ndimage.gaussian_filter(
        np.where(mask, values, 0.0).astype(np.float32),
        sigma=sigma,
        mode="nearest",
    )
    den = ndimage.gaussian_filter(m, sigma=sigma, mode="nearest")
    return np.where(den > 1e-6, num / np.maximum(den, 1e-6), 0.0).astype(np.float32)


def _masked_gaussian_rgb(
    rgb: np.ndarray,
    mask: np.ndarray,
    sigma: float | tuple[float, float],
) -> np.ndarray:
    out = np.empty_like(rgb, dtype=np.float32)
    for c in range(3):
        out[..., c] = _masked_gaussian(rgb[..., c], mask, sigma=sigma)
    return out


def _segmented_row_metrics(
    mask: np.ndarray,
    edt: np.ndarray,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Measure per-run half-width, center, normalized u in [-1,1], and run max EDT."""
    h, w = mask.shape
    hw = np.zeros((h, w), dtype=np.float32)
    cx = np.zeros((h, w), dtype=np.float32)
    u = np.zeros((h, w), dtype=np.float32)
    run_edt = np.zeros((h, w), dtype=np.float32)

    padded = np.zeros(w + 2, dtype=np.bool_)
    ys = np.flatnonzero(mask.any(axis=1))
    for y in ys:
        padded[1:-1] = mask[y]
        diff = np.diff(padded.view(np.int8))
        starts = np.flatnonzero(diff == 1)
        ends = np.flatnonzero(diff == -1)
        for x0, x1 in zip(starts, ends):
            span = float(x1 - x0)
            half_w = 0.5 * span
            center = x0 + half_w - 0.5
            hw[y, x0:x1] = half_w
            cx[y, x0:x1] = center
            xs = np.arange(x0, x1, dtype=np.float32)
            u[y, x0:x1] = np.clip((xs - center) / max(half_w, 0.5), -1.0, 1.0)
            run_edt[y, x0:x1] = float(edt[y, x0:x1].max())

    return hw, cx, u, run_edt


def _vertical_run_distance(mask: np.ndarray) -> np.ndarray:
    """Distance from each masked pixel to the nearest top/bottom edge of its column run."""
    h, w = mask.shape
    vdist = np.zeros((h, w), dtype=np.float32)
    padded = np.zeros(h + 2, dtype=np.bool_)
    xs = np.flatnonzero(mask.any(axis=0))
    for x in xs:
        padded[1:-1] = mask[:, x]
        diff = np.diff(padded.view(np.int8))
        starts = np.flatnonzero(diff == 1)
        ends = np.flatnonzero(diff == -1)
        for y0, y1 in zip(starts, ends):
            ys = np.arange(y0, y1, dtype=np.float32)
            d_top = ys - float(y0) + 1.0
            d_bot = float(y1) - ys
            vdist[y0:y1, x] = np.minimum(d_top, d_bot)
    return vdist


def _masked_gradients(surf: np.ndarray, mask: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Compute finite differences strictly within mask without NaN bleed."""
    h, w = mask.shape
    gx = np.zeros((h, w), dtype=np.float32)
    gy = np.zeros((h, w), dtype=np.float32)

    s = np.where(mask, surf, 0.0).astype(np.float32)

    left = np.zeros_like(mask)
    right = np.zeros_like(mask)
    left[:, 1:] = mask[:, :-1]
    right[:, :-1] = mask[:, 1:]

    both_x = mask & left & right
    only_r = mask & (~left) & right
    only_l = mask & left & (~right)

    gx[:, 1:-1] = np.where(
        both_x[:, 1:-1],
        0.5 * (s[:, 2:] - s[:, :-2]),
        gx[:, 1:-1],
    )
    gx[:, :-1] = np.where(only_r[:, :-1], s[:, 1:] - s[:, :-1], gx[:, :-1])
    gx[:, 1:] = np.where(only_l[:, 1:], s[:, 1:] - s[:, :-1], gx[:, 1:])

    up = np.zeros_like(mask)
    down = np.zeros_like(mask)
    up[1:, :] = mask[:-1, :]
    down[:-1, :] = mask[1:, :]

    both_y = mask & up & down
    only_d = mask & (~up) & down
    only_u = mask & up & (~down)

    gy[1:-1, :] = np.where(
        both_y[1:-1, :],
        0.5 * (s[2:, :] - s[:-2, :]),
        gy[1:-1, :],
    )
    gy[:-1, :] = np.where(only_d[:-1, :], s[1:, :] - s[:-1, :], gy[:-1, :])
    gy[1:, :] = np.where(only_u[1:, :], s[1:, :] - s[:-1, :], gy[1:, :])

    return np.clip(gx, -6.0, 6.0), np.clip(gy, -6.0, 6.0)


def _surface_normals(
    surf: np.ndarray,
    mask: np.ndarray,
    front: bool,
) -> np.ndarray:
    """Compute smooth outward unit normals for front (+d) or rear (-d) heightfield."""
    gx, gy = _masked_gradients(surf, mask)
    if front:
        nx, ny, nd = -gx, -gy, np.ones_like(gx)
    else:
        nx, ny, nd = gx, gy, -np.ones_like(gx)

    nx = _masked_gaussian(nx, mask, sigma=0.8)
    ny = _masked_gaussian(ny, mask, sigma=0.8)
    nd = _masked_gaussian(nd, mask, sigma=0.8)

    normals = np.stack([nx, ny, nd], axis=-1)
    mag = np.linalg.norm(normals, axis=-1, keepdims=True)
    fallback = np.array([0.0, 0.0, 1.0 if front else -1.0], dtype=np.float32)
    normals = np.where(mag > 1e-6, normals / np.maximum(mag, 1e-6), fallback)
    return normals.astype(np.float32)


def _nearest_interior_rgb(
    layer_rgb: np.ndarray,
    mask: np.ndarray,
    edt: np.ndarray,
    min_edt: float = 2.0,
) -> np.ndarray:
    """Fill every masked pixel from the nearest non-outline, non-dark interior pixel."""
    inner = mask & (edt >= min_edt)
    if int(inner.sum()) < 8:
        inner = mask & (edt >= max(1.4, 0.72 * min_edt))
    if int(inner.sum()) < 6:
        inner = mask & (edt >= 1.0)
    if not inner.any():
        inner = mask

    lum = 0.299 * layer_rgb[..., 0] + 0.587 * layer_rgb[..., 1] + 0.114 * layer_rgb[..., 2]
    local_lum = _masked_gaussian(lum, inner, sigma=5.0)

    # Exclude near-dark silhouette/outline ink pixels relative to local interior brightness
    clean = inner & (lum >= 0.65 * local_lum) & (lum >= np.minimum(26.0, 0.55 * local_lum))
    outer_rim = edt < (min_edt + 1.0)
    clean_strict = clean & ((~outer_rim) | (lum >= 0.74 * local_lum))
    if int(clean_strict.sum()) >= max(6, int(0.18 * int(inner.sum()))):
        clean = clean_strict
    elif int(clean.sum()) < max(4, int(0.15 * int(inner.sum()))):
        inner_lum = lum[inner]
        clean = inner & (lum >= float(np.percentile(inner_lum, 35.0)))
        if int(clean.sum()) < 4:
            clean = inner

    _, idx = ndimage.distance_transform_edt(~clean, return_indices=True)
    return layer_rgb[idx[0], idx[1]].astype(np.float32)


def _sample_ramp(ramp: np.ndarray, tone: np.ndarray) -> np.ndarray:
    """Piecewise-linear RGB interpolation across a multi-stop tone ramp."""
    t_scaled = np.clip(tone, 0.0, 1.0) * float(len(ramp) - 1)
    idx0 = np.clip(np.floor(t_scaled).astype(np.int32), 0, len(ramp) - 2)
    frac = (t_scaled - idx0)[..., None]
    return ramp[idx0] * (1.0 - frac) + ramp[idx0 + 1] * frac


def _finalize_shell(
    mask: np.ndarray,
    d_center: np.ndarray,
    half_d_front: np.ndarray,
    half_d_back: np.ndarray,
    smooth_sigma: float = 0.85,
) -> tuple[np.ndarray, np.ndarray]:
    """Assemble and lightly smooth front/back depth fields within mask."""
    depth_raw = d_center + np.maximum(half_d_front, 0.15)
    back_raw = d_center - np.maximum(half_d_back, 0.15)

    depth_s = _masked_gaussian(depth_raw, mask, sigma=smooth_sigma)
    back_s = _masked_gaussian(back_raw, mask, sigma=smooth_sigma)

    mid = 0.5 * (depth_s + back_s)
    half = np.maximum(0.5 * (depth_s - back_s), 0.15)
    depth_s = mid + half
    back_s = mid - half

    depth = np.full(mask.shape, np.nan, dtype=np.float32)
    back = np.full(mask.shape, np.nan, dtype=np.float32)
    depth[mask] = depth_s[mask]
    back[mask] = back_s[mask]
    return depth, back


def _bridge_slope_edges(
    mask: np.ndarray,
    surf: np.ndarray,
    normals: np.ndarray,
    rgb: np.ndarray,
    step: float = 0.92,
    trigger: float = 1.08,
    max_sub: int = 24,
) -> tuple[list[np.ndarray], list[np.ndarray], list[np.ndarray]]:
    """Subdivide steep 4-connected interior heightfield edges to prevent side gaps."""
    xyz_list: list[np.ndarray] = []
    nrm_list: list[np.ndarray] = []
    rgb_list: list[np.ndarray] = []

    for dy, dx in ((0, 1), (1, 0)):
        if dx == 1:
            valid = mask[:, :-1] & mask[:, 1:]
        else:
            valid = mask[:-1, :] & mask[1:, :]

        ys, xs = np.nonzero(valid)
        if ys.size == 0:
            continue
        y1 = ys + dy
        x1 = xs + dx

        d0 = surf[ys, xs]
        d1 = surf[y1, x1]
        dist = np.hypot(1.0, d1 - d0)
        steep = dist > trigger
        if not np.any(steep):
            continue

        ys = ys[steep]
        xs = xs[steep]
        y1 = y1[steep]
        x1 = x1[steep]
        d0 = d0[steep]
        d1 = d1[steep]
        dist = dist[steep]

        n_sub = np.clip(np.ceil(dist / step).astype(np.int32) - 1, 1, max_sub)
        n0 = normals[ys, xs]
        n1 = normals[y1, x1]
        c0 = rgb[ys, xs]
        c1 = rgb[y1, x1]

        for n in np.unique(n_sub):
            sel = n_sub == n
            ts = (np.arange(1, int(n) + 1, dtype=np.float32) / float(int(n) + 1))[None, :]
            om = 1.0 - ts

            px = (xs[sel, None].astype(np.float32) + ts * float(dx)).reshape(-1)
            py = (ys[sel, None].astype(np.float32) + ts * float(dy)).reshape(-1)
            pd = (om * d0[sel, None] + ts * d1[sel, None]).reshape(-1)
            xyz_list.append(np.stack([px, py, pd], axis=-1).astype(np.float32))

            pn = (om[..., None] * n0[sel, None, :] + ts[..., None] * n1[sel, None, :]).reshape(
                -1, 3
            )
            pmag = np.linalg.norm(pn, axis=-1, keepdims=True)
            pn = np.where(
                pmag > 1e-6,
                pn / np.maximum(pmag, 1e-6),
                np.array([0.0, 0.0, -1.0], dtype=np.float32),
            )
            nrm_list.append(pn.astype(np.float32))

            pc = (om[..., None] * c0[sel, None, :] + ts[..., None] * c1[sel, None, :]).reshape(
                -1, 3
            )
            rgb_list.append(np.clip(np.rint(pc), 0, 255).astype(np.uint8))

    return xyz_list, nrm_list, rgb_list


def _bridge_silhouette_rim(
    mask: np.ndarray,
    depth: np.ndarray,
    back: np.ndarray,
    rgb_front: np.ndarray,
    rgb_back: np.ndarray,
    step: float = 0.90,
    max_sub: int = 32,
) -> tuple[list[np.ndarray], list[np.ndarray], list[np.ndarray]]:
    """Close the silhouette seam between front and back depths at boundary pixels."""
    eroded = ndimage.binary_erosion(
        mask,
        structure=np.ones((3, 3), dtype=np.bool_),
        border_value=0,
    )
    boundary = mask & (~eroded)
    ys, xs = np.nonzero(boundary)
    if ys.size == 0:
        return [], [], []

    mf = mask.astype(np.float32)
    # Outward 2D direction points from 1 (inside) to 0 (outside) -> negative gradient
    ox_map = -ndimage.sobel(mf, axis=1)
    oy_map = -ndimage.sobel(mf, axis=0)
    ox = ox_map[ys, xs]
    oy = oy_map[ys, xs]
    omag = np.hypot(ox, oy)
    ox = np.where(omag > 1e-6, ox / np.maximum(omag, 1e-6), 1.0)
    oy = np.where(omag > 1e-6, oy / np.maximum(omag, 1e-6), 0.0)

    df = depth[ys, xs]
    db = back[ys, xs]
    span = df - db
    need = span > 0.85
    if not np.any(need):
        return [], [], []

    ys = ys[need]
    xs = xs[need]
    ox = ox[need]
    oy = oy[need]
    df = df[need]
    db = db[need]
    span = span[need]

    n_sub = np.clip(np.ceil(span / step).astype(np.int32) - 1, 1, max_sub)
    cf = rgb_front[ys, xs]
    cb = rgb_back[ys, xs]

    xyz_list: list[np.ndarray] = []
    nrm_list: list[np.ndarray] = []
    rgb_list: list[np.ndarray] = []

    for n in np.unique(n_sub):
        sel = n_sub == n
        ts = (np.arange(1, int(n) + 1, dtype=np.float32) / float(int(n) + 1))[None, :]
        om = 1.0 - ts

        px = np.broadcast_to(xs[sel, None].astype(np.float32), (int(sel.sum()), int(n))).reshape(-1)
        py = np.broadcast_to(ys[sel, None].astype(np.float32), (int(sel.sum()), int(n))).reshape(-1)
        pd = (db[sel, None] + ts * span[sel, None]).reshape(-1)
        xyz_list.append(np.stack([px, py, pd], axis=-1).astype(np.float32))

        ang = (ts - 0.5) * np.pi
        ca = np.cos(ang).astype(np.float32)
        sa = np.sin(ang).astype(np.float32)
        pnx = (ox[sel, None] * ca).reshape(-1)
        pny = (oy[sel, None] * ca).reshape(-1)
        pnd = np.broadcast_to(sa, (int(sel.sum()), int(n))).reshape(-1)
        nrm_list.append(np.stack([pnx, pny, pnd], axis=-1).astype(np.float32))

        pc = (om[..., None] * cb[sel, None, :] + ts[..., None] * cf[sel, None, :]).reshape(-1, 3)
        rgb_list.append(np.clip(np.rint(pc), 0, 255).astype(np.uint8))

    return xyz_list, nrm_list, rgb_list


def _assemble_extra(
    mask: np.ndarray,
    depth: np.ndarray,
    back: np.ndarray,
    rgb_back: np.ndarray,
    rgb_side_front: np.ndarray,
) -> dict[str, np.ndarray]:
    """Build inferred rear + steep-slope + rim particle cloud (uv = -1)."""
    ys, xs = np.nonzero(mask)
    if ys.size == 0:
        return _empty_extra()

    n_back = _surface_normals(back, mask, front=False)
    n_front = _surface_normals(depth, mask, front=True)

    # 1. Rear surface grid samples
    xyz_parts = [
        np.stack([xs.astype(np.float32), ys.astype(np.float32), back[ys, xs]], axis=-1),
    ]
    nrm_parts = [n_back[ys, xs]]
    rgb_parts = [np.clip(np.rint(rgb_back[ys, xs]), 0, 255).astype(np.uint8)]

    # 2. Steep rear-slope bridging
    bx, bn, bc = _bridge_slope_edges(mask, back, n_back, rgb_back, step=0.92, trigger=1.08)
    xyz_parts.extend(bx)
    nrm_parts.extend(bn)
    rgb_parts.extend(bc)

    # 3. Steep front-flank bridging (strictly between integer pixels, never duplicating front)
    fx, fn, fc = _bridge_slope_edges(mask, depth, n_front, rgb_side_front, step=0.92, trigger=1.10)
    xyz_parts.extend(fx)
    nrm_parts.extend(fn)
    rgb_parts.extend(fc)

    # 4. Silhouette rim seam bridging
    rx, rn, rc = _bridge_silhouette_rim(mask, depth, back, rgb_side_front, rgb_back, step=0.90)
    xyz_parts.extend(rx)
    nrm_parts.extend(rn)
    rgb_parts.extend(rc)

    xyz = np.concatenate(xyz_parts, axis=0).astype(np.float32, copy=False)
    normal = np.concatenate(nrm_parts, axis=0).astype(np.float32, copy=False)
    rgb = np.concatenate(rgb_parts, axis=0).astype(np.uint8, copy=False)

    # Guarantee unit normals and finite values
    nmag = np.linalg.norm(normal, axis=-1, keepdims=True)
    normal = np.where(
        nmag > 1e-6, normal / np.maximum(nmag, 1e-6), np.array([0.0, 0.0, -1.0], dtype=np.float32)
    )
    uv = np.full((xyz.shape[0], 2), -1, dtype=np.int32)

    return {
        "xyz": xyz,
        "normal": normal.astype(np.float32, copy=False),
        "rgb": rgb,
        "uv": uv,
    }


def _build_body(
    layer: np.ndarray,
    mask: np.ndarray,
    landmarks: dict[str, Any],
    body_depth: float,
) -> tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]:
    h, w = mask.shape
    edt = ndimage.distance_transform_edt(mask).astype(np.float32)
    hw, _, u, _ = _segmented_row_metrics(mask, edt)
    vdist = _vertical_run_distance(mask)

    ys_all = np.flatnonzero(mask.any(axis=1))
    y_min = float(ys_all[0])
    y_max = float(ys_all[-1])
    body_h = max(y_max - y_min + 1.0, 1.0)

    waist_y = float(landmarks.get("waist", [0.0, y_min + 0.42 * body_h])[1])
    hem_y = float(landmarks.get("hem", [0.0, y_max - 0.06 * body_h])[1])
    waist_y = float(np.clip(waist_y, y_min + 0.15 * body_h, y_max - 0.20 * body_h))
    hem_y = float(np.clip(hem_y, min(waist_y + 4.0, y_max), y_max))

    hw_smooth = _masked_gaussian(hw, mask, sigma=(2.2, 1.0))
    hw_ref = float(np.percentile(hw_smooth[mask], 90))
    hw_ref = max(hw_ref, 2.0)

    yy = np.arange(h, dtype=np.float32)[:, None]
    t_skirt = np.clip((yy - waist_y) / max(hem_y - waist_y, 1.0), 0.0, 1.0)

    # Flared bell half-depth envelope driven by measured row-by-row widths
    w_ratio = np.clip(hw_smooth / hw_ref, 0.28, 1.15)
    half_d_env = 0.5 * body_depth * (w_ratio**0.72)

    # Pure elliptical horizontal cross-section + smooth vertical bevel at neck/hem/holes
    p_horiz = np.sqrt(np.maximum(0.0, 1.0 - (0.94 * u) ** 2))
    r_bevel = min(6.0, max(2.0, 0.14 * body_h))
    s_v = np.clip((vdist - 0.5) / r_bevel, 0.0, 1.0)
    p_v = np.sqrt(s_v * (2.0 - s_v))
    p = p_horiz * p_v

    # Stylized skirt fabric folds radiating from waist to hem
    phi_f = u * (0.5 * np.pi)
    phi_b = np.pi - u * (0.5 * np.pi)
    fold_f = np.cos(5.0 * phi_f)
    fold_b = np.cos(5.0 * phi_b)
    fold_env = (t_skirt**1.35) * (p**0.75)

    hem_band_y = hem_y - max(4.0, 0.14 * (hem_y - waist_y))
    t_hem = np.clip((yy - hem_band_y) / max(y_max - hem_band_y, 1.0), 0.0, 1.0)
    ruffle_ripple = np.cos(10.0 * phi_b) * (t_hem**1.2) * (p**0.7)

    half_d_front = half_d_env * p + (0.025 * body_depth) * fold_f * fold_env
    half_d_back = (
        half_d_env * p
        + (0.055 * body_depth) * fold_b * fold_env
        + (0.022 * body_depth) * ruffle_ripple
    )

    d_center = np.zeros((h, w), dtype=np.float32)
    depth, back = _finalize_shell(mask, d_center, half_d_front, half_d_back, smooth_sigma=0.9)

    # Rear & side color inference: measured darker dress flanks + continuing hem ruffles
    layer_rgb = layer[..., :3].astype(np.float32)
    inner_rgb = _nearest_interior_rgb(layer_rgb, mask, edt, min_edt=2.4)
    inner = mask & (edt >= 2.2)
    if int(inner.sum()) < 12:
        inner = mask & (edt >= 1.6)
    if int(inner.sum()) < 8:
        inner = mask

    above_hem = inner & (yy < hem_band_y)
    flank = above_hem & (np.abs(u) >= 0.48) & (np.abs(u) <= 0.92)
    if int(flank.sum()) < 12:
        flank = above_hem & (np.abs(u) >= 0.32)
    if int(flank.sum()) < 8:
        flank = above_hem if above_hem.any() else inner

    flank_cols = layer_rgb[flank]
    flank_lum = 0.299 * flank_cols[:, 0] + 0.587 * flank_cols[:, 1] + 0.114 * flank_cols[:, 2]
    lo_l = float(np.percentile(flank_lum, 10))
    hi_l = float(np.percentile(flank_lum, 55))
    dress_sel = (flank_lum >= lo_l) & (flank_lum <= hi_l)
    dress_base = np.median(flank_cols[dress_sel] if np.any(dress_sel) else flank_cols, axis=0)

    # Row-wise flank dress color (excludes central apron/emblem)
    row_dress = np.broadcast_to(dress_base[None, :], (h, 3)).copy()
    row_hem = np.broadcast_to(dress_base[None, :], (h, 3)).copy()
    for y in ys_all:
        y_i = int(y)
        r_flank = flank[y_i]
        if np.any(r_flank):
            cols = layer_rgb[y_i, r_flank]
            lums = 0.299 * cols[:, 0] + 0.587 * cols[:, 1] + 0.114 * cols[:, 2]
            keep = lums <= hi_l * 1.08
            row_dress[y_i] = np.median(cols[keep] if np.any(keep) else cols, axis=0)
        if y_i >= int(hem_band_y):
            r_hem = inner[y_i] & (np.abs(u[y_i]) >= 0.28)
            if not np.any(r_hem):
                r_hem = inner[y_i]
            if not np.any(r_hem):
                r_hem = mask[y_i]
            if np.any(r_hem):
                row_hem[y_i] = np.median(layer_rgb[y_i, r_hem], axis=0)

    # Smooth vertical profiles
    for c in range(3):
        row_dress[:, c] = ndimage.gaussian_filter1d(row_dress[:, c], sigma=2.5, mode="nearest")
        row_hem[:, c] = ndimage.gaussian_filter1d(row_hem[:, c], sigma=1.2, mode="nearest")

    dress_field = 0.55 * dress_base[None, None, :] + 0.45 * row_dress[:, None, :]
    hem_blend = np.clip((yy - hem_band_y) / 3.0, 0.0, 1.0)[..., None]
    rgb_back = (1.0 - hem_blend) * dress_field + hem_blend * row_hem[:, None, :]

    # Subtle fabric fold & waist AO shading on rear
    waist_ao = 1.0 - 0.04 * np.exp(-(((yy - waist_y) / 5.0) ** 2))
    fold_shade = 0.96 + 0.06 * fold_b * fold_env + 0.03 * ruffle_ripple
    rgb_back = np.clip(rgb_back * (waist_ao * fold_shade)[..., None], 0.0, 255.0)

    rgb_side_front = _masked_gaussian_rgb(inner_rgb, mask, sigma=1.2)
    extra = _assemble_extra(mask, depth, back, rgb_back, rgb_side_front)
    return depth, back, extra


def _build_arm(
    layer: np.ndarray,
    mask: np.ndarray,
    body_depth: float,
    arm_depth: float,
    body_front: np.ndarray | None,
) -> tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]:
    h, w = mask.shape
    edt = ndimage.distance_transform_edt(mask).astype(np.float32)
    _, _, _, run_edt = _segmented_row_metrics(mask, edt)

    r_spine = np.maximum(_masked_gaussian(run_edt, mask, sigma=2.0), 1.0)
    r_ref = max(float(np.percentile(r_spine[mask], 88)), 1.5)

    # Rounded tubular cross-section adapting to local sleeve/wrist/hand width
    s = np.clip((edt - 0.5) / r_spine, 0.0, 1.0)
    p = np.sqrt(s * (2.0 - s))
    scale = np.clip(r_spine / r_ref, 0.40, 1.10)
    half_d = 0.5 * arm_depth * (scale**0.78) * p

    # Sleeve center ~0.35 * body_depth; smoothly lift overlapping hand/arm above torso front
    d_center = np.full((h, w), 0.35 * body_depth, dtype=np.float32)
    if body_front is not None:
        overlap = mask & np.isfinite(body_front)
        if np.any(overlap):
            req = np.zeros((h, w), dtype=np.float32)
            req[overlap] = np.maximum(
                0.0,
                (body_front[overlap] + 2.0) - (d_center[overlap] + half_d[overlap]),
            )
            if float(req.max()) > 0.0:
                req_smooth = _masked_gaussian(req, mask, sigma=3.5)
                shift = np.where(overlap, np.maximum(req, req_smooth), req_smooth)
                d_center = d_center + shift

    depth, back = _finalize_shell(mask, d_center, half_d, half_d, smooth_sigma=0.8)

    # Enforce strict > torso front at every overlapping pixel after smoothing
    if body_front is not None:
        overlap = mask & np.isfinite(body_front)
        if np.any(overlap):
            deficit = np.maximum(0.0, (body_front[overlap] + 1.2) - depth[overlap])
            if float(deficit.max()) > 0.0:
                depth[overlap] += deficit
                back[overlap] += deficit

    layer_rgb = layer[..., :3].astype(np.float32)
    inner_rgb = _nearest_interior_rgb(layer_rgb, mask, edt, min_edt=2.0)
    rgb_side_front = _masked_gaussian_rgb(inner_rgb, mask, sigma=1.2)
    rgb_back = np.clip(_masked_gaussian_rgb(inner_rgb, mask, sigma=2.0) * 0.92, 0.0, 255.0)

    extra = _assemble_extra(mask, depth, back, rgb_back, rgb_side_front)
    return depth, back, extra


def _build_foot(
    layer: np.ndarray,
    mask: np.ndarray,
    foot_depth: float,
) -> tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]:
    h, w = mask.shape
    edt = ndimage.distance_transform_edt(mask).astype(np.float32)
    _, _, _, run_edt = _segmented_row_metrics(mask, edt)

    r_spine = np.maximum(_masked_gaussian(run_edt, mask, sigma=1.5), 1.0)
    r_ref = max(float(np.percentile(r_spine[mask], 88)), 1.5)

    s = np.clip((edt - 0.5) / r_spine, 0.0, 1.0)
    p = np.sqrt(s * (2.0 - s))
    scale = np.clip(r_spine / r_ref, 0.45, 1.08)
    half_d = 0.5 * foot_depth * (scale**0.75) * p

    d_center = np.zeros((h, w), dtype=np.float32)
    depth, back = _finalize_shell(mask, d_center, half_d, half_d, smooth_sigma=0.75)

    layer_rgb = layer[..., :3].astype(np.float32)
    inner_rgb = _nearest_interior_rgb(layer_rgb, mask, edt, min_edt=1.8)
    rgb_side_front = _masked_gaussian_rgb(inner_rgb, mask, sigma=1.0)
    rgb_back = np.clip(_masked_gaussian_rgb(inner_rgb, mask, sigma=1.8) * 0.90, 0.0, 255.0)

    extra = _assemble_extra(mask, depth, back, rgb_back, rgb_side_front)
    return depth, back, extra


def _extract_hair_lock_palette(
    layer_rgb: np.ndarray,
    mask: np.ndarray,
    edt: np.ndarray,
    t_len: np.ndarray,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Measure clean interior 5-stop hair ramp and root/mid/tip midtones excluding shadows/outlines."""
    lum = 0.299 * layer_rgb[..., 0] + 0.587 * layer_rgb[..., 1] + 0.114 * layer_rgb[..., 2]

    core = mask & (edt >= 2.0)
    if int(core.sum()) < 16:
        core = mask & (edt >= 1.5)
    if int(core.sum()) < 10:
        core = mask & (edt >= 1.0)
    if not core.any():
        core = mask

    core_rgb = layer_rgb[core]
    core_lum = lum[core]

    p35 = float(np.percentile(core_lum, 35.0))
    p82 = float(np.percentile(core_lum, 82.0))
    mid_sel = (core_lum >= p35) & (core_lum <= p82)
    c_mid_seed = np.median(core_rgb[mid_sel] if np.any(mid_sel) else core_rgb, axis=0)

    d_col = np.linalg.norm(layer_rgb - c_mid_seed[None, None, :], axis=-1)
    d_cut = max(46.0, float(np.percentile(d_col[core], 82.0)))
    lum_cut = max(18.0, float(np.percentile(core_lum, 24.0)))
    valid = core & (lum >= lum_cut) & (d_col <= d_cut)
    if int(valid.sum()) < max(8, int(0.15 * int(core.sum()))):
        valid = core & (lum >= float(np.percentile(core_lum, 25.0)))
    if int(valid.sum()) < 4:
        valid = core

    v_rgb = layer_rgb[valid]
    v_lum = lum[valid]

    def _band_mean(p_lo: float, p_hi: float) -> np.ndarray:
        lo = float(np.percentile(v_lum, p_lo))
        hi = float(np.percentile(v_lum, p_hi))
        sel = (v_lum >= lo) & (v_lum <= hi)
        if not np.any(sel):
            return np.median(v_rgb, axis=0).astype(np.float32)
        return np.mean(v_rgb[sel], axis=0).astype(np.float32)

    c_valley = _band_mean(10.0, 26.0)
    c_dark = _band_mean(26.0, 44.0)
    c_mid = _band_mean(44.0, 64.0)
    c_light = _band_mean(66.0, 84.0)
    c_crest = _band_mean(84.0, 96.0)
    ramp = np.stack([c_valley, c_dark, c_mid, c_light, c_crest], axis=0).astype(np.float32)

    def _vert_midtone(t0: float, t1: float) -> np.ndarray:
        b_mask = valid & (t_len >= t0) & (t_len <= t1)
        if int(b_mask.sum()) < 8:
            return c_mid.copy()
        cols = layer_rgb[b_mask]
        lums = lum[b_mask]
        lo = float(np.percentile(lums, 35.0))
        hi = float(np.percentile(lums, 78.0))
        sel = (lums >= lo) & (lums <= hi)
        return np.median(cols[sel] if np.any(sel) else cols, axis=0).astype(np.float32)

    c_root = _vert_midtone(0.0, 0.38)
    c_mid_b = _vert_midtone(0.30, 0.72)
    c_tip = _vert_midtone(0.62, 1.01)

    def _lum(c: np.ndarray) -> float:
        return float(0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2])

    # Guard lower bands against cast-shadow darkening while preserving genuine root-to-tip gradients
    if _lum(c_mid_b) < 0.80 * _lum(c_root):
        c_mid_b = (0.45 * c_mid_b + 0.55 * c_root).astype(np.float32)
    if _lum(c_tip) < 0.82 * _lum(c_mid_b):
        c_tip = (0.35 * c_tip + 0.65 * c_mid_b).astype(np.float32)

    return ramp, c_root, c_mid_b, c_tip


def _hair_matte_spine(
    mask: np.ndarray,
    ys_all: np.ndarray,
    lock_h: float,
) -> tuple[np.ndarray, np.ndarray]:
    """Trace smooth per-row matte center and half-width from top to tip."""
    h = mask.shape[0]
    row_cx = np.empty(ys_all.size, dtype=np.float32)
    row_hw = np.empty(ys_all.size, dtype=np.float32)
    for i, y in enumerate(ys_all):
        xs_row = np.flatnonzero(mask[int(y)])
        x0 = float(xs_row[0])
        x1 = float(xs_row[-1])
        row_cx[i] = 0.5 * (x0 + x1)
        row_hw[i] = max(0.5 * (x1 - x0 + 1.0), 1.0)

    y_idx = np.arange(h, dtype=np.float32)
    ys_f = ys_all.astype(np.float32)
    spine_x = np.interp(y_idx, ys_f, row_cx).astype(np.float32)
    spine_hw = np.interp(y_idx, ys_f, row_hw).astype(np.float32)
    sig = max(2.0, 0.06 * lock_h)
    spine_x = ndimage.gaussian_filter1d(spine_x, sigma=sig, mode="nearest").astype(np.float32)
    spine_hw = np.maximum(
        ndimage.gaussian_filter1d(spine_hw, sigma=sig, mode="nearest"),
        1.5,
    ).astype(np.float32)
    return spine_x, spine_hw


def _build_hair(
    layer: np.ndarray,
    mask: np.ndarray,
    head_depth: float,
    hair_depth: float,
    hair_ridge: float,
    side_sign: float,
    body_front: np.ndarray | None,
) -> tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]:
    h, w = mask.shape
    edt = ndimage.distance_transform_edt(mask).astype(np.float32)
    hw, _, _, run_edt = _segmented_row_metrics(mask, edt)

    ys_all = np.flatnonzero(mask.any(axis=1))
    y_min = float(ys_all[0])
    y_max = float(ys_all[-1])
    lock_h = max(y_max - y_min + 1.0, 1.0)

    r_spine = np.maximum(_masked_gaussian(run_edt, mask, sigma=1.8), 1.0)
    r_ref = max(float(np.percentile(r_spine[mask], 88)), 1.5)
    hw_med = max(float(np.median(hw[mask])), 2.0)

    # Smooth normalized profile handling splits, curls, holes, and tapering continuous tips
    s = np.clip((edt - 0.5) / r_spine, 0.0, 1.0)
    p = np.sqrt(s * (2.0 - s))
    width_scale = np.clip(r_spine / r_ref, 0.22, 1.12)
    half_d_base = 0.5 * hair_depth * (width_scale**0.80) * p

    # Centroid sits behind head/body around -0.25*head_depth and drapes smoothly along length
    yy = np.arange(h, dtype=np.float32)[:, None]
    xx = np.arange(w, dtype=np.float32)[None, :]
    t_len = np.clip((yy - y_min) / lock_h, 0.0, 1.0)
    d_center = (
        -0.25 * head_depth
        + 0.055 * head_depth * np.sin(np.pi * (t_len - 0.20))
        - 0.035 * head_depth * t_len
    )
    d_center = np.broadcast_to(d_center, (h, w)).copy()

    # Trace real matte from top to tip for continuous lateral coordinate u_s in [-1 (inner), +1 (outer)]
    spine_x, spine_hw = _hair_matte_spine(mask, ys_all, lock_h)
    u_matte = np.clip((xx - spine_x[:, None]) / spine_hw[:, None], -1.0, 1.0)
    u_s = u_matte * float(side_sign)

    # Sculpted tapered locks (inner, central primary, outer sweeping) drifting smoothly from top to tip
    c0 = -0.52 + 0.11 * np.sin(1.65 * np.pi * t_len + 0.40 + 0.20 * side_sign) + 0.10 * t_len
    w0 = 0.36 * (1.0 - 0.36 * (t_len**1.15))
    a0 = 0.88 * np.clip((t_len + 0.18) / 0.30, 0.0, 1.0) * ((1.0 - 0.68 * (t_len**1.5)) ** 0.65)

    c1 = 0.00 + 0.15 * np.sin(1.90 * np.pi * t_len - 0.25 - 0.20 * side_sign)
    w1 = 0.40 * (1.0 - 0.30 * (t_len**1.25))
    a1 = 1.00 * ((1.0 - 0.52 * (t_len**1.7)) ** 0.60)

    c2 = 0.52 + 0.12 * np.sin(1.55 * np.pi * t_len + 1.05 + 0.15 * side_sign) - 0.12 * t_len
    w2 = 0.37 * (1.0 - 0.38 * (t_len**1.15))
    a2 = 0.92 * np.clip((t_len + 0.15) / 0.28, 0.0, 1.0) * ((1.0 - 0.64 * (t_len**1.5)) ** 0.65)

    lobe0 = a0 * np.power(np.maximum(0.0, 1.0 - ((u_s - c0) / np.maximum(w0, 0.12)) ** 2), 1.30)
    lobe1 = a1 * np.power(np.maximum(0.0, 1.0 - ((u_s - c1) / np.maximum(w1, 0.12)) ** 2), 1.30)
    lobe2 = a2 * np.power(np.maximum(0.0, 1.0 - ((u_s - c2) / np.maximum(w2, 0.12)) ** 2), 1.30)
    lock_height = np.clip(
        np.power(lobe0**4 + lobe1**4 + lobe2**4, 0.25),
        0.0,
        1.0,
    ).astype(np.float32)

    # Smoothly drifting multi-harmonic strand flow ridges along the matte
    swirl = 0.14 * np.sin(1.85 * np.pi * t_len + 0.35 + 0.15 * side_sign)
    u_flow = u_s - swirl
    n_strands = float(np.clip(hw_med / 3.0, 2.5, 5.5))
    flow_phase = n_strands * np.pi * u_flow + 0.50 * np.sin(2.3 * np.pi * t_len + 0.6 * side_sign)
    strand_wave = (
        0.65 * np.cos(flow_phase)
        + 0.35 * np.cos(1.85 * flow_phase + 0.90 + 0.35 * np.sin(3.0 * np.pi * t_len))
    ).astype(np.float32)

    rib_mask = (p**0.75) * np.clip(width_scale, 0.0, 1.0)
    rib_disp = float(max(hair_ridge, 0.0)) * (0.30 + 0.70 * (0.5 + 0.5 * strand_wave)) * rib_mask

    # Keep front depth unchanged; sculpt rear into continuous tapered locks + strand ridges
    half_d_front = half_d_base
    half_d_back = (0.60 + 0.48 * lock_height) * half_d_base + rib_disp

    # Ensure hair stays behind body front where overlapping
    if body_front is not None:
        overlap = mask & np.isfinite(body_front)
        if np.any(overlap):
            excess = np.zeros((h, w), dtype=np.float32)
            excess[overlap] = np.maximum(
                0.0,
                (d_center[overlap] + half_d_front[overlap]) - (body_front[overlap] - 1.5),
            )
            if float(excess.max()) > 0.0:
                excess_s = _masked_gaussian(excess, mask, sigma=3.0)
                d_center = d_center - np.where(overlap, np.maximum(excess, excess_s), excess_s)

    depth, back = _finalize_shell(mask, d_center, half_d_front, half_d_back, smooth_sigma=0.72)

    # Representative lock interior midtone root/tip palette (excludes apron shadows & dark outlines)
    layer_rgb = layer[..., :3].astype(np.float32)
    hair_ramp, c_root, c_mid_b, c_tip = _extract_hair_lock_palette(layer_rgb, mask, edt, t_len)
    c_mid_ref = np.maximum(hair_ramp[2], 1.0)

    # Smooth root -> mid -> tip vertical color profile
    w_up = np.clip(t_len / 0.5, 0.0, 1.0)
    w_lo = np.clip((t_len - 0.5) / 0.5, 0.0, 1.0)
    col_up = (1.0 - w_up)[..., None] * c_root[None, None, :] + w_up[..., None] * c_mid_b[
        None, None, :
    ]
    col_lo = (1.0 - w_lo)[..., None] * c_mid_b[None, None, :] + w_lo[..., None] * c_tip[
        None, None, :
    ]
    root_tip_col = np.where((t_len <= 0.5)[..., None], col_up, col_lo).astype(np.float32)
    root_tip_tint = np.clip(root_tip_col / c_mid_ref[None, None, :], 0.78, 1.25)

    # Coherent lock-crest/groove & strand-flow shading on unseen rear hair
    sheen_band = np.exp(-0.5 * ((t_len - 0.34) / 0.13) ** 2)
    sheen = 0.14 * sheen_band * lock_height * np.clip(0.5 + 0.5 * strand_wave, 0.0, 1.0)
    tone = np.clip(
        0.54
        - 0.12 * (t_len**1.4)
        + 0.24 * (lock_height - 0.5)
        + 0.14 * strand_wave * rib_mask
        + sheen,
        0.0,
        1.0,
    )
    rgb_back = np.clip(_sample_ramp(hair_ramp, tone) * root_tip_tint, 0.0, 255.0).astype(np.float32)

    # Clean side color free of dark silhouette edge pixels and cast-shadow dips
    inner_rgb = _nearest_interior_rgb(layer_rgb, mask, edt, min_edt=2.0)
    rgb_side_raw = _masked_gaussian_rgb(inner_rgb, mask, sigma=1.2)
    side_lum = (
        0.299 * rgb_side_raw[..., 0] + 0.587 * rgb_side_raw[..., 1] + 0.114 * rgb_side_raw[..., 2]
    )
    ref_lum = float(0.299 * c_mid_ref[0] + 0.587 * c_mid_ref[1] + 0.114 * c_mid_ref[2])
    shadow_w = np.clip((0.84 * ref_lum - side_lum) / max(0.32 * ref_lum, 10.0), 0.0, 0.85)[
        ..., None
    ]
    rgb_side_front = np.clip(
        (1.0 - shadow_w) * rgb_side_raw + shadow_w * root_tip_col,
        0.0,
        255.0,
    ).astype(np.float32)

    extra = _assemble_extra(mask, depth, back, rgb_back, rgb_side_front)
    return depth, back, extra


def volumes(
    image: np.ndarray,
    g: dict[str, Any],
    layers: dict[str, np.ndarray],
) -> dict[str, tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]]:
    """Reconstruct closed 3D shells for the seven non-head body/appendage parts."""
    h, w = image.shape[:2]
    params = g.get("params", {})
    landmarks = g.get("landmarks", {})
    bounds = g.get("bounds", [0, 0, w - 1, h - 1])
    bw = max(float(bounds[2] - bounds[0] + 1), 1.0)

    head_depth = float(params.get("head_depth", 0.65 * bw))
    body_depth = float(params.get("body_depth", 0.55 * head_depth))
    hair_depth = float(params.get("hair_depth", 0.42 * head_depth))
    arm_depth = float(params.get("arm_depth", 0.26 * head_depth))
    foot_depth = float(params.get("foot_depth", 0.22 * head_depth))
    hair_ridge = float(params.get("hair_ridge", 2.0))

    results: dict[str, tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]] = {}

    def _get_mask(part: str) -> tuple[np.ndarray | None, np.ndarray]:
        layer = layers.get(part)
        if layer is None or layer.shape[:2] != (h, w):
            return None, np.zeros((h, w), dtype=np.bool_)
        return layer, layer[..., 3] > 0

    def _empty_result() -> tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]:
        return (
            np.full((h, w), np.nan, dtype=np.float32),
            np.full((h, w), np.nan, dtype=np.float32),
            _empty_extra(),
        )

    # 1. Body first so arms and hair can respect torso front depth where overlapping
    body_layer, body_mask = _get_mask("body")
    if body_layer is not None and body_mask.any():
        results["body"] = _build_body(body_layer, body_mask, landmarks, body_depth)
        body_front: np.ndarray | None = results["body"][0]
    else:
        results["body"] = _empty_result()
        body_front = None

    # 2. Arms (positioned forward of torso, hands strictly in front where overlapping)
    for part in ("arm_l", "arm_r"):
        layer, mask = _get_mask(part)
        if layer is not None and mask.any():
            results[part] = _build_arm(layer, mask, body_depth, arm_depth, body_front)
        else:
            results[part] = _empty_result()

    # 3. Feet (centered at d = 0)
    for part in ("foot_l", "foot_r"):
        layer, mask = _get_mask(part)
        if layer is not None and mask.any():
            results[part] = _build_foot(layer, mask, foot_depth)
        else:
            results[part] = _empty_result()

    # 4. Hair locks (behind head/body at -0.25*head_depth with wavy rear strand ribs)
    for part, side_sign in (("hair_l", -1.0), ("hair_r", 1.0)):
        layer, mask = _get_mask(part)
        if layer is not None and mask.any():
            results[part] = _build_hair(
                layer,
                mask,
                head_depth,
                hair_depth,
                hair_ridge,
                side_sign,
                body_front,
            )
        else:
            results[part] = _empty_result()

    return results
