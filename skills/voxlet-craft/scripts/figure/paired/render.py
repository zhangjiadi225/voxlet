from __future__ import annotations

import math
from collections.abc import Mapping, Sequence
from typing import Any

import numpy as np

from .kinematics import matrices, rest, sample

_SPLAT_RADIUS = 0.85
_BACKFACE_DOT = -0.12
_PLANE_NZ_MIN = 0.28
_ELLIPSE_NZ_MIN = 0.35
_DEPTH_EPS = 0.85
_DEPTH_DECAY = 7.5


def _canvas_size(
    g: Mapping[str, Any], layers: Mapping[str, np.ndarray] | None = None
) -> tuple[int, int]:
    size = g.get("size")
    if size is not None:
        return int(size[0]), int(size[1])
    if layers:
        first = next(iter(layers.values()))
        return int(first.shape[1]), int(first.shape[0])
    raise ValueError("Cannot determine canvas size from model or layers")


def _bounds_center(g: Mapping[str, Any], w: int, h: int) -> tuple[float, float]:
    bounds = g.get("bounds")
    if bounds is not None and len(bounds) == 4:
        return 0.5 * (float(bounds[0]) + float(bounds[2])), 0.5 * (
            float(bounds[1]) + float(bounds[3])
        )
    return 0.5 * (w - 1), 0.5 * (h - 1)


def _matvec_rows(vecs: np.ndarray, mat: np.ndarray) -> np.ndarray:
    """Compute vecs @ mat.T via non-BLAS einsum to avoid macOS Accelerate matmul warnings."""
    return np.einsum("ij,kj->ik", vecs, mat, optimize=False)


def _camera_rotation(yaw_deg: float, pitch_deg: float) -> np.ndarray:
    """Orthographic turntable rotation R = Rx(pitch) @ Ry(yaw) in source [x, y, d] coords."""
    yr = math.radians(float(yaw_deg))
    pr = math.radians(float(pitch_deg))
    cy, sy = math.cos(yr), math.sin(yr)
    cp, sp = math.cos(pr), math.sin(pr)
    ry = np.array(
        [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]],
        dtype=np.float32,
    )
    rx = np.array(
        [[1.0, 0.0, 0.0], [0.0, cp, -sp], [0.0, sp, cp]],
        dtype=np.float32,
    )
    return np.einsum("ij,jk->ik", rx, ry, optimize=False).astype(np.float32)


def project(
    points: np.ndarray,
    g: Mapping[str, Any],
    yaw: float = 0.0,
    pitch: float = 0.0,
    scale: int = 1,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Project (N, 3) source-space points to screen (x_scr, y_scr, z_cam)."""
    scale_i = int(scale)
    if scale_i < 1:
        raise ValueError("scale must be >= 1")
    w, h = _canvas_size(g)
    cx, cy = _bounds_center(g, w, h)
    pts = np.asarray(points, dtype=np.float32)
    if pts.size == 0:
        empty = np.empty((0,), dtype=np.float32)
        return empty, empty, empty
    r_cam = _camera_rotation(yaw, pitch)
    center = np.array([cx, cy, 0.0], dtype=np.float32)
    p_cam = _matvec_rows(pts - center, r_cam)
    x_scr = (p_cam[:, 0] + cx + 0.5) * scale_i - 0.5
    y_scr = (p_cam[:, 1] + cy + 0.5) * scale_i - 0.5
    z_cam = p_cam[:, 2]
    return x_scr, y_scr, z_cam


def flat(
    layers: Mapping[str, np.ndarray],
    g: Mapping[str, Any],
    pose: Mapping[str, Sequence[float]] | None = None,
) -> np.ndarray:
    """Render 2D layered sprite in painter order with nearest crisp pixels and full alpha composite."""
    w, h = _canvas_size(g, layers)
    active_pose = rest(g) if pose is None else pose
    mats = matrices(g, active_pose, flat=True)

    dst_pm = np.zeros((h, w, 3), dtype=np.float32)
    dst_a = np.zeros((h, w), dtype=np.float32)

    grid_x: np.ndarray | None = None
    grid_y: np.ndarray | None = None

    part_order = list(g.get("parts", {}).keys())
    for name in layers:
        if name not in g.get("parts", {}):
            part_order.append(name)

    for name in part_order:
        layer = layers.get(name)
        if layer is None:
            continue
        arr = np.asarray(layer, dtype=np.uint8)
        if arr.shape[0] != h or arr.shape[1] != w or arr.shape[2] != 4:
            raise ValueError(f"Layer '{name}' shape {arr.shape} does not match ({h}, {w}, 4)")

        m = np.asarray(mats.get(name, np.eye(4)), dtype=np.float64)
        a2 = m[:2, :2]
        t2 = m[:2, 3]

        if np.allclose(a2, np.eye(2), atol=1e-6) and np.allclose(t2, 0.0, atol=1e-6):
            sampled = arr
        else:
            det = float(a2[0, 0] * a2[1, 1] - a2[0, 1] * a2[1, 0])
            if abs(det) < 1e-9:
                continue
            inv_a = np.linalg.inv(a2)
            if grid_x is None or grid_y is None:
                grid_y, grid_x = np.indices((h, w), dtype=np.float64)
            dx = grid_x - t2[0]
            dy = grid_y - t2[1]
            sx = inv_a[0, 0] * dx + inv_a[0, 1] * dy
            sy = inv_a[1, 0] * dx + inv_a[1, 1] * dy
            ix = np.floor(sx + 0.5).astype(np.int32)
            iy = np.floor(sy + 0.5).astype(np.int32)
            valid = (ix >= 0) & (ix < w) & (iy >= 0) & (iy < h)
            sampled = np.zeros((h, w, 4), dtype=np.uint8)
            if np.any(valid):
                sampled[valid] = arr[iy[valid], ix[valid]]

        alpha_u8 = sampled[:, :, 3]
        nz_mask = alpha_u8 > 0
        if not np.any(nz_mask):
            continue

        sa = alpha_u8[nz_mask].astype(np.float32) * (1.0 / 255.0)
        inv_sa = 1.0 - sa
        srgb = sampled[:, :, :3][nz_mask].astype(np.float32)
        dst_pm[nz_mask] = srgb * sa[:, None] + dst_pm[nz_mask] * inv_sa[:, None]
        dst_a[nz_mask] = sa + dst_a[nz_mask] * inv_sa

    out = np.zeros((h, w, 4), dtype=np.uint8)
    vis = dst_a > 1e-6
    if np.any(vis):
        rgb = dst_pm[vis] / dst_a[vis, None]
        out[:, :, :3][vis] = np.clip(np.rint(rgb), 0.0, 255.0).astype(np.uint8)
        out[:, :, 3][vis] = np.clip(np.rint(dst_a[vis] * 255.0), 0.0, 255.0).astype(np.uint8)
    return out


def _transform_cloud(
    cloud: Mapping[str, Mapping[str, np.ndarray]],
    g: Mapping[str, Any],
    pose: Mapping[str, Sequence[float]],
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    mats = matrices(g, pose, flat=False)
    part_order = list(g.get("parts", {}).keys())
    for name in cloud:
        if name not in g.get("parts", {}):
            part_order.append(name)

    pts_list: list[np.ndarray] = []
    nrm_list: list[np.ndarray] = []
    rgb_list: list[np.ndarray] = []
    obs_list: list[np.ndarray] = []

    for name in part_order:
        entry = cloud.get(name)
        if not entry:
            continue
        xyz = np.asarray(entry["xyz"], dtype=np.float32)
        if xyz.size == 0:
            continue
        nrm = np.asarray(entry["normal"], dtype=np.float32)
        rgb = np.asarray(entry["rgb"], dtype=np.uint8)
        uv = np.asarray(entry["uv"], dtype=np.int32)

        m = np.asarray(mats.get(name, np.eye(4)), dtype=np.float64)
        m3 = m[:3, :3]
        r3 = m3.astype(np.float32)
        t3 = m[:3, 3].astype(np.float32)

        p_w = _matvec_rows(xyz, r3) + t3
        det = float(np.linalg.det(m3))
        if abs(det) > 1e-9:
            inv_m3 = np.linalg.inv(m3).astype(np.float32)
            n_w = np.einsum("ij,jk->ik", nrm, inv_m3, optimize=False)
        else:
            pinv_m3 = np.linalg.pinv(m3).astype(np.float32)
            n_w = np.einsum("ij,jk->ik", nrm, pinv_m3, optimize=False)

        finite = np.isfinite(p_w).all(axis=1) & np.isfinite(n_w).all(axis=1)
        if not np.all(finite):
            p_w = p_w[finite]
            n_w = n_w[finite]
            rgb = rgb[finite]
            uv = uv[finite]
        if p_w.shape[0] == 0:
            continue

        n_len = np.linalg.norm(n_w, axis=1, keepdims=True)
        zero_n = n_len[:, 0] < 1e-6
        if np.any(zero_n):
            n_w = n_w.copy()
            n_w[zero_n] = np.array([0.0, 0.0, 1.0], dtype=np.float32)
            n_len[zero_n] = 1.0
        n_w = n_w / n_len

        obs = (uv[:, 0] >= 0).astype(np.float32)
        pts_list.append(p_w)
        nrm_list.append(n_w)
        rgb_list.append(rgb)
        obs_list.append(obs)

    if not pts_list:
        return (
            np.empty((0, 3), dtype=np.float32),
            np.empty((0, 3), dtype=np.float32),
            np.empty((0, 3), dtype=np.uint8),
            np.empty((0,), dtype=np.float32),
        )

    return (
        np.concatenate(pts_list, axis=0),
        np.concatenate(nrm_list, axis=0),
        np.concatenate(rgb_list, axis=0),
        np.concatenate(obs_list, axis=0),
    )


def _kernel_offsets(r_px: float) -> list[tuple[int, int]]:
    max_off = math.ceil(r_px + 0.5)
    r2 = r_px * r_px
    offsets: list[tuple[int, int]] = []
    for oy in range(-max_off, max_off + 1):
        min_dy = max(0.0, abs(oy) - 0.5)
        for ox in range(-max_off, max_off + 1):
            min_dx = max(0.0, abs(ox) - 0.5)
            if min_dx * min_dx + min_dy * min_dy <= r2:
                offsets.append((ox, oy))
    return offsets


def _fill_interior_pinholes(
    cov: np.ndarray,
    rgb: np.ndarray,
    nrm: np.ndarray,
    z_img: np.ndarray,
    obs_img: np.ndarray,
) -> None:
    """Seal isolated 1px interior pinholes where all 4 cardinal neighbors are covered."""
    h, w = cov.shape
    if h < 3 or w < 3:
        return
    inner = (~cov[1:-1, 1:-1]) & cov[:-2, 1:-1] & cov[2:, 1:-1] & cov[1:-1, :-2] & cov[1:-1, 2:]
    if not np.any(inner):
        return
    ys, xs = np.nonzero(inner)
    ys += 1
    xs += 1
    rgb[ys, xs] = 0.25 * (rgb[ys - 1, xs] + rgb[ys + 1, xs] + rgb[ys, xs - 1] + rgb[ys, xs + 1])
    n_avg = 0.25 * (nrm[ys - 1, xs] + nrm[ys + 1, xs] + nrm[ys, xs - 1] + nrm[ys, xs + 1])
    n_len = np.maximum(np.linalg.norm(n_avg, axis=1, keepdims=True), 1e-6)
    nrm[ys, xs] = n_avg / n_len
    z_img[ys, xs] = 0.25 * (
        z_img[ys - 1, xs] + z_img[ys + 1, xs] + z_img[ys, xs - 1] + z_img[ys, xs + 1]
    )
    obs_img[ys, xs] = 0.25 * (
        obs_img[ys - 1, xs] + obs_img[ys + 1, xs] + obs_img[ys, xs - 1] + obs_img[ys, xs + 1]
    )
    cov[ys, xs] = True


def _shade_and_ink(
    cov: np.ndarray,
    rgb: np.ndarray,
    nrm: np.ndarray,
    z_img: np.ndarray,
    obs_img: np.ndarray,
    scale: int,
) -> np.ndarray:
    h, w = cov.shape
    out = np.zeros((h, w, 4), dtype=np.uint8)
    if not np.any(cov):
        return out

    # Gentle studio lighting in camera space (+x right, +y down, +z toward camera)
    # with soft lower-right bounce fill so downward contours don't band harshly.
    key_dir = np.array([-0.30, -0.34, 0.891], dtype=np.float32)
    key_dir /= np.linalg.norm(key_dir)
    fill_dir = np.array([0.42, 0.12, 0.900], dtype=np.float32)
    fill_dir /= np.linalg.norm(fill_dir)
    half_key = key_dir + np.array([0.0, 0.0, 1.0], dtype=np.float32)
    half_key /= np.linalg.norm(half_key)

    nx = nrm[:, :, 0]
    ny = nrm[:, :, 1]
    nz = np.clip(nrm[:, :, 2], 0.0, 1.0)

    ndotl_key = np.clip(nx * key_dir[0] + ny * key_dir[1] + nz * key_dir[2], -1.0, 1.0)
    diff_key = 0.5 + 0.5 * ndotl_key
    ndotl_fill = np.clip(nx * fill_dir[0] + ny * fill_dir[1] + nz * fill_dir[2], 0.0, 1.0)
    hemi = 0.5 - 0.5 * ny

    base_shade = 0.78 + 0.18 * diff_key + 0.05 * ndotl_fill + 0.025 * (hemi - 0.5)

    # Preserve front observed pixel-art colors smoothly through 3/4 views while keeping 3D shading on sides/back.
    obs_preserve = 0.55 * obs_img * np.sqrt(nz)
    shade = base_shade * (1.0 - obs_preserve) + obs_preserve

    # Subtle cool-shadow / warm-key shift.
    warmth = (diff_key - 0.65) * (1.0 - obs_preserve)
    tint = np.stack(
        [
            1.0 + 0.022 * warmth,
            1.0 + 0.005 * warmth,
            1.0 - 0.022 * warmth,
        ],
        axis=-1,
    )

    # Subtle Blinn-Phong highlight gated off dark ink.
    ndoth = np.clip(nx * half_key[0] + ny * half_key[1] + nz * half_key[2], 0.0, 1.0)
    luma = (0.299 * rgb[:, :, 0] + 0.587 * rgb[:, :, 1] + 0.114 * rgb[:, :, 2]) * (1.0 / 255.0)
    luma_gate = np.clip((luma - 0.14) / 0.25, 0.0, 1.0)
    spec = (ndoth**24.0) * 14.0 * luma_gate * (1.0 - 0.65 * obs_preserve)

    shaded = rgb * (shade[:, :, None] * tint) + spec[:, :, None]

    # Occlusion-aware outer silhouette and material-aware internal depth crease ink.
    pad_cov = np.pad(cov, 1, mode="constant", constant_values=False)
    pad_z = np.pad(z_img, 1, mode="edge")
    pad_rgb = np.pad(rgb, ((1, 1), (1, 1), (0, 0)), mode="edge")

    c_u = pad_cov[:-2, 1:-1]
    c_d = pad_cov[2:, 1:-1]
    c_l = pad_cov[1:-1, :-2]
    c_r = pad_cov[1:-1, 2:]
    sil_edge = cov & (~c_u | ~c_d | ~c_l | ~c_r)

    base_z_thresh = max(3.5, 5.0 / float(scale))
    inv_nz = 1.0 / np.maximum(nz, _PLANE_NZ_MIN)
    slope_x = np.minimum(np.abs(nx) * inv_nz / float(scale), 4.0)
    slope_y = np.minimum(np.abs(ny) * inv_nz / float(scale), 4.0)

    crease = np.zeros((h, w), dtype=np.float32)
    neighbors = (
        (c_u, pad_z[:-2, 1:-1], pad_rgb[:-2, 1:-1], slope_y),
        (c_d, pad_z[2:, 1:-1], pad_rgb[2:, 1:-1], slope_y),
        (c_l, pad_z[1:-1, :-2], pad_rgb[1:-1, :-2], slope_x),
        (c_r, pad_z[1:-1, 2:], pad_rgb[1:-1, 2:], slope_x),
    )
    for c_nb, z_nb, rgb_nb, slope_nb in neighbors:
        pair = cov & c_nb
        if not np.any(pair):
            continue
        z_thr = base_z_thresh + slope_nb
        dz_behind = np.where(pair, z_nb - z_img, 0.0)
        dz_front = np.where(pair, z_img - z_nb, 0.0)
        occ_b = np.clip((dz_behind - z_thr) * (1.0 / 6.0), 0.0, 1.0)
        occ_f = np.clip((dz_front - z_thr) * (1.0 / 6.0), 0.0, 1.0)
        raw_c = np.maximum(occ_b * 0.48, occ_f * 0.22)
        if np.any(raw_c > 0.0):
            dr = rgb_nb[:, :, 0] - rgb[:, :, 0]
            dg = rgb_nb[:, :, 1] - rgb[:, :, 1]
            db = rgb_nb[:, :, 2] - rgb[:, :, 2]
            cdiff = np.sqrt(dr * dr + dg * dg + db * db) * (1.0 / 255.0)
            mat_diff = np.clip((cdiff - 0.10) * (1.0 / 0.25), 0.0, 1.0)
            mat_w = 0.12 + 0.88 * mat_diff
            crease = np.maximum(crease, raw_c * mat_w)

    # Attenuate synthetic ink on front-facing observed pixels that already carry painted outlines.
    ink_gate = 1.0 - 0.80 * obs_img * np.clip((nz - 0.25) * 2.0, 0.0, 1.0)
    ink_amount = np.maximum(sil_edge.astype(np.float32) * 0.52, crease * 0.42) * ink_gate

    # Tinted dark ink derived from local color for cohesive pixel-art look.
    ink_tint = np.array([0.36, 0.37, 0.42], dtype=np.float32)
    shaded = shaded * (1.0 - ink_amount[:, :, None]) + (shaded * ink_tint) * ink_amount[:, :, None]

    out[:, :, :3][cov] = np.clip(np.rint(shaded[cov]), 0.0, 255.0).astype(np.uint8)
    out[:, :, 3][cov] = 255
    return out


def solid(
    cloud: Mapping[str, Mapping[str, np.ndarray]],
    g: Mapping[str, Any],
    pose: Mapping[str, Sequence[float]] | None = None,
    yaw: float = 0.0,
    pitch: float = 0.0,
    scale: int = 1,
) -> np.ndarray:
    """Render oriented 3D particle shell with orthographic z-buffer and EWA splatting."""
    scale_i = int(scale)
    if scale_i < 1:
        raise ValueError("scale must be >= 1")
    w, h = _canvas_size(g)
    w_out = w * scale_i
    h_out = h * scale_i
    n_pix = w_out * h_out

    active_pose = rest(g) if pose is None else pose
    pts, nrm, rgb, obs = _transform_cloud(cloud, g, active_pose)
    if pts.shape[0] == 0:
        return np.zeros((h_out, w_out, 4), dtype=np.uint8)

    cx, cy = _bounds_center(g, w, h)
    r_cam = _camera_rotation(yaw, pitch)
    center = np.array([cx, cy, 0.0], dtype=np.float32)

    p_cam = _matvec_rows(pts - center, r_cam)
    n_cam = _matvec_rows(nrm, r_cam)

    front = n_cam[:, 2] > _BACKFACE_DOT
    if not np.any(front):
        return np.zeros((h_out, w_out, 4), dtype=np.uint8)

    p_cam = p_cam[front]
    n_cam = n_cam[front]
    rgb_f = rgb[front].astype(np.float32)
    obs_f = obs[front]

    x_scr = (p_cam[:, 0] + cx + 0.5) * scale_i - 0.5
    y_scr = (p_cam[:, 1] + cy + 0.5) * scale_i - 0.5
    z_cam = p_cam[:, 2]

    nx = n_cam[:, 0]
    ny = n_cam[:, 1]
    nz = n_cam[:, 2]
    inv_nz_plane = 1.0 / np.maximum(nz, _PLANE_NZ_MIN)
    inv_nz_ell = 1.0 / np.maximum(nz, _ELLIPSE_NZ_MIN)

    r = _SPLAT_RADIUS
    r2 = r * r
    inv_r2 = 1.0 / r2
    inv_scale = 1.0 / float(scale_i)

    ix0 = np.rint(x_scr).astype(np.int32)
    iy0 = np.rint(y_scr).astype(np.int32)
    offsets = _kernel_offsets(r * scale_i)

    # Pass 1: visibility z-buffer (largest depth visible) with cached splat hits.
    z_buf_flat = np.full((n_pix,), -np.inf, dtype=np.float32)
    hits_cache: list[tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]] = []

    for ox, oy in offsets:
        px = ix0 + ox
        py = iy0 + oy
        in_bounds = (px >= 0) & (px < w_out) & (py >= 0) & (py < h_out)
        if not np.any(in_bounds):
            continue
        ib = np.flatnonzero(in_bounds)
        ux = (px[ib] - x_scr[ib]) * inv_scale
        uy = (py[ib] - y_scr[ib]) * inv_scale
        dot_xy = nx[ib] * ux + ny[ib] * uy
        uz_ell = -dot_xy * inv_nz_ell[ib]
        d2 = ux * ux + uy * uy + uz_ell * uz_ell
        hit = d2 <= r2
        if not np.any(hit):
            continue
        src_i = ib[hit]
        uz = np.clip(-dot_xy[hit] * inv_nz_plane[src_i], -r, r)
        z_s = z_cam[src_i] + uz
        pix_i = py[src_i] * w_out + px[src_i]
        np.maximum.at(z_buf_flat, pix_i, z_s)
        rad_w = np.maximum(1.0 - d2[hit] * inv_r2, 1e-4)
        rad_w *= rad_w
        hits_cache.append((pix_i, src_i, z_s, rad_w))

    if not hits_cache:
        return np.zeros((h_out, w_out, 4), dtype=np.uint8)

    # Pass 2: depth-gated EWA weighted accumulation.
    acc_w = np.zeros((n_pix,), dtype=np.float64)
    acc_z = np.zeros((n_pix,), dtype=np.float64)
    acc_obs = np.zeros((n_pix,), dtype=np.float64)
    acc_r = np.zeros((n_pix,), dtype=np.float64)
    acc_g = np.zeros((n_pix,), dtype=np.float64)
    acc_b = np.zeros((n_pix,), dtype=np.float64)
    acc_nx = np.zeros((n_pix,), dtype=np.float64)
    acc_ny = np.zeros((n_pix,), dtype=np.float64)
    acc_nz = np.zeros((n_pix,), dtype=np.float64)

    for pix_i, src_i, z_s, rad_w in hits_cache:
        dz = z_buf_flat[pix_i] - z_s
        vis = dz <= _DEPTH_EPS
        if not np.any(vis):
            continue
        p_v = pix_i[vis]
        s_v = src_i[vis]
        w_v = rad_w[vis] * np.exp(-np.maximum(dz[vis], 0.0) * _DEPTH_DECAY)
        acc_w += np.bincount(p_v, weights=w_v, minlength=n_pix)
        acc_z += np.bincount(p_v, weights=w_v * z_s[vis], minlength=n_pix)
        acc_obs += np.bincount(p_v, weights=w_v * obs_f[s_v], minlength=n_pix)
        acc_r += np.bincount(p_v, weights=w_v * rgb_f[s_v, 0], minlength=n_pix)
        acc_g += np.bincount(p_v, weights=w_v * rgb_f[s_v, 1], minlength=n_pix)
        acc_b += np.bincount(p_v, weights=w_v * rgb_f[s_v, 2], minlength=n_pix)
        acc_nx += np.bincount(p_v, weights=w_v * nx[s_v], minlength=n_pix)
        acc_ny += np.bincount(p_v, weights=w_v * ny[s_v], minlength=n_pix)
        acc_nz += np.bincount(p_v, weights=w_v * nz[s_v], minlength=n_pix)

    cov_flat = acc_w > 1e-12
    if not np.any(cov_flat):
        return np.zeros((h_out, w_out, 4), dtype=np.uint8)

    inv_w = np.zeros((n_pix,), dtype=np.float32)
    inv_w[cov_flat] = (1.0 / acc_w[cov_flat]).astype(np.float32)

    rgb_img = (
        np.stack(
            [acc_r * inv_w, acc_g * inv_w, acc_b * inv_w],
            axis=-1,
        )
        .astype(np.float32)
        .reshape(h_out, w_out, 3)
    )

    nrm_img = (
        np.stack(
            [acc_nx * inv_w, acc_ny * inv_w, acc_nz * inv_w],
            axis=-1,
        )
        .astype(np.float32)
        .reshape(h_out, w_out, 3)
    )
    cov = cov_flat.reshape(h_out, w_out)
    n_len = np.maximum(np.linalg.norm(nrm_img[cov], axis=-1, keepdims=True), 1e-6)
    nrm_img[cov] = nrm_img[cov] / n_len

    z_img = (acc_z * inv_w).astype(np.float32).reshape(h_out, w_out)
    obs_img = np.clip((acc_obs * inv_w).astype(np.float32), 0.0, 1.0).reshape(h_out, w_out)

    _fill_interior_pinholes(cov, rgb_img, nrm_img, z_img, obs_img)
    return _shade_and_ink(cov, rgb_img, nrm_img, z_img, obs_img, scale_i)


def render_pair(
    layers: Mapping[str, np.ndarray],
    cloud: Mapping[str, Mapping[str, np.ndarray]],
    g: Mapping[str, Any],
    pose: Mapping[str, Sequence[float]] | None = None,
    yaw: float = 0.0,
    pitch: float = 0.0,
    scale: int = 1,
) -> dict[str, np.ndarray]:
    """Render both flat 2D and solid 3D views for a pose, returning RGBA arrays only."""
    active_pose = rest(g) if pose is None else pose
    return {
        "flat": flat(layers, g, active_pose),
        "solid": solid(cloud, g, active_pose, yaw=yaw, pitch=pitch, scale=scale),
    }


def render_clip(
    layers: Mapping[str, np.ndarray],
    cloud: Mapping[str, Mapping[str, np.ndarray]],
    g: Mapping[str, Any],
    clip: Mapping[str, Any],
    times_ms: Sequence[float],
    yaw: float = 0.0,
    pitch: float = 0.0,
    scale: int = 1,
) -> dict[str, list[np.ndarray]]:
    """Sample a motion clip at times_ms and render both flat and solid RGBA array lists."""
    flat_frames: list[np.ndarray] = []
    solid_frames: list[np.ndarray] = []
    for ms in times_ms:
        pose = sample(clip, ms)
        flat_frames.append(flat(layers, g, pose))
        solid_frames.append(solid(cloud, g, pose, yaw=yaw, pitch=pitch, scale=scale))
    return {"flat": flat_frames, "solid": solid_frames}


def turntable(
    cloud: Mapping[str, Mapping[str, np.ndarray]],
    g: Mapping[str, Any],
    pose: Mapping[str, Sequence[float]] | None = None,
    yaws: Sequence[float] = (0.0, 45.0, 90.0, 180.0, -90.0),
    pitch: float = 0.0,
    scale: int = 1,
) -> dict[float, np.ndarray]:
    """Render solid 3D views across arbitrary yaw angles, returning RGBA arrays only."""
    active_pose = rest(g) if pose is None else pose
    return {
        float(y): solid(cloud, g, active_pose, yaw=float(y), pitch=pitch, scale=scale) for y in yaws
    }
