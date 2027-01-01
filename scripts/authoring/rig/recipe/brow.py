from __future__ import annotations

import math

import numpy as np
from scipy.ndimage import distance_transform_edt, gaussian_filter

from .params import axis, box, channel, integer, keys, number, part, point
from .sampling import bilinear_sample, trap_ramp

_RAMP_EPS = 0.20
_TARGET_MIN_DET = 0.36
_TARGET_MAX_DET = 1.72
_FALLBACK_MIN_DET = 0.34
_FALLBACK_MAX_DET = 1.75


def _cell_jacobian_det(dx: np.ndarray, dy: np.ndarray, step: float) -> tuple[np.ndarray, np.ndarray]:
    """Compute exact cell-wise bilinear Jacobian determinant min/max across all four corners."""
    inv_s = 1.0 / step
    jxx_t = 1.0 + (dx[:-1, 1:] - dx[:-1, :-1]) * inv_s
    jxx_b = 1.0 + (dx[1:, 1:] - dx[1:, :-1]) * inv_s
    jxy_l = (dx[1:, :-1] - dx[:-1, :-1]) * inv_s
    jxy_r = (dx[1:, 1:] - dx[:-1, 1:]) * inv_s
    jyx_t = (dy[:-1, 1:] - dy[:-1, :-1]) * inv_s
    jyx_b = (dy[1:, 1:] - dy[1:, :-1]) * inv_s
    jyy_l = 1.0 + (dy[1:, :-1] - dy[:-1, :-1]) * inv_s
    jyy_r = 1.0 + (dy[1:, 1:] - dy[:-1, 1:]) * inv_s

    det_tl = jxx_t * jyy_l - jxy_l * jyx_t
    det_tr = jxx_t * jyy_r - jxy_r * jyx_t
    det_bl = jxx_b * jyy_l - jxy_l * jyx_b
    det_br = jxx_b * jyy_r - jxy_r * jyx_b
    det_min = np.minimum(np.minimum(det_tl, det_tr), np.minimum(det_bl, det_br))
    det_max = np.maximum(np.maximum(det_tl, det_tr), np.maximum(det_bl, det_br))
    return det_min, det_max


def _enforce_jacobian_bounds(
    dx: np.ndarray,
    dy: np.ndarray,
    interior_mask: np.ndarray,
    step: float,
) -> tuple[np.ndarray, np.ndarray]:
    if dx.shape[0] < 2 or dx.shape[1] < 2:
        return dx, dy

    det_min, det_max = _cell_jacobian_det(dx, dy, step)
    if float(det_min.min()) >= _TARGET_MIN_DET and float(det_max.max()) <= _TARGET_MAX_DET:
        return dx, dy

    cur_dx = dx.astype(np.float32, copy=True)
    cur_dy = dy.astype(np.float32, copy=True)

    # Local Jacobi relaxation only around cells violating Jacobian bounds; boundary stays 0.
    for _ in range(12):
        bad_cells = (det_min < _TARGET_MIN_DET) | (det_max > _TARGET_MAX_DET)
        if not np.any(bad_cells):
            return cur_dx, cur_dy

        node_mask = np.zeros(cur_dx.shape, dtype=bool)
        node_mask[:-1, :-1] |= bad_cells
        node_mask[:-1, 1:] |= bad_cells
        node_mask[1:, :-1] |= bad_cells
        node_mask[1:, 1:] |= bad_cells
        node_mask &= interior_mask
        if not np.any(node_mask):
            break

        if cur_dx.shape[0] >= 3 and cur_dx.shape[1] >= 3:
            avg_dx = 0.5 * cur_dx[1:-1, 1:-1] + 0.125 * (
                cur_dx[:-2, 1:-1] + cur_dx[2:, 1:-1] + cur_dx[1:-1, :-2] + cur_dx[1:-1, 2:]
            )
            avg_dy = 0.5 * cur_dy[1:-1, 1:-1] + 0.125 * (
                cur_dy[:-2, 1:-1] + cur_dy[2:, 1:-1] + cur_dy[1:-1, :-2] + cur_dy[1:-1, 2:]
            )
            sub_mask = node_mask[1:-1, 1:-1]
            cur_dx[1:-1, 1:-1] = np.where(sub_mask, avg_dx, cur_dx[1:-1, 1:-1])
            cur_dy[1:-1, 1:-1] = np.where(sub_mask, avg_dy, cur_dy[1:-1, 1:-1])

        det_min, det_max = _cell_jacobian_det(cur_dx, cur_dy, step)

    if float(det_min.min()) >= _FALLBACK_MIN_DET and float(det_max.max()) <= _FALLBACK_MAX_DET:
        return cur_dx, cur_dy

    lo, hi = 0.0, 1.0
    for _ in range(10):
        mid = 0.5 * (lo + hi)
        dmin, dmax = _cell_jacobian_det(cur_dx * mid, cur_dy * mid, step)
        if float(dmin.min()) >= _FALLBACK_MIN_DET and float(dmax.max()) <= _FALLBACK_MAX_DET:
            lo = mid
        else:
            hi = mid
    return (cur_dx * lo).astype(np.float32), (cur_dy * lo).astype(np.float32)


def register(c, cfg: dict) -> None:
    keys(
        cfg,
        ("channel", "box", "part"),
        ("tilt_channel", "inner", "skin", "center", "lift", "tilt", "angle", "pad", "protect", "knots"),
    )
    ch = channel(cfg["channel"], c)
    tilt_ch = channel(cfg["tilt_channel"], c) if "tilt_channel" in cfg else None
    if tilt_ch is not None:
        if ch == tilt_ch:
            raise ValueError("channel and tilt_channel must be distinct")
    else:
        bad = [k for k in ("tilt", "angle") if k in cfg]
        if bad:
            raise ValueError(f"{', '.join(bad)} require tilt_channel")

    x0, y0, x1, y1 = box(cfg["box"], c, local=True)
    h, w_px = y1 - y0, x1 - x0
    if w_px < 4 or h < 4:
        raise ValueError("brow box must be at least 4x4 pixels")

    brow_name = part(cfg["part"], c)
    brow_id = c.ids[brow_name]
    if tilt_ch is not None and "inner" not in cfg:
        raise ValueError("inner is required when tilt_channel is specified")
    inner = integer(cfg.get("inner", 1), "inner", -1, 1)
    if inner == 0:
        raise ValueError("inner must be -1 or 1")

    skin_id = 0
    if "skin" in cfg:
        skin_name = part(cfg["skin"], c)
        if skin_name == brow_name:
            raise ValueError("skin must be distinct from part")
        skin_id = c.ids[skin_name]

    lift = number(cfg.get("lift", 8.0), "lift", -40.0, 40.0)
    if lift == 0.0:
        raise ValueError("brow lift must be non-zero")
    if tilt_ch is not None:
        tilt = number(cfg.get("tilt", 6.0), "tilt", -40.0, 40.0)
        angle = number(cfg.get("angle", 8.0), "angle", -30.0, 30.0)
        if tilt == 0.0 and angle == 0.0:
            raise ValueError("brow tilt_channel requires non-zero tilt or angle")
    else:
        tilt = 0.0
        angle = 0.0

    pad = number(cfg.get("pad", 18.0), "pad", 1.0, 80.0)
    protect = number(cfg.get("protect", 8.0), "protect", 0.0, 40.0)
    knots = integer(cfg.get("knots", 5), "knots", 3, 11)

    owner_roi = c.owner[y0:y1, x0:x1]
    brow_mask = owner_roi == brow_id
    ys, xs = np.nonzero(brow_mask)
    if xs.size == 0:
        raise ValueError(f"part {brow_name!r} has no pixels inside box")

    if "center" in cfg:
        cx, cy = point(cfg["center"], "center")
        if not (x0 <= cx <= x1 and y0 <= cy <= y1):
            raise ValueError("center must lie inside box")
    else:
        cx = x0 + float(xs.mean())
        cy = y0 + float(ys.mean())

    span_x = max(0.5 * float(xs.max() - xs.min()), 4.0)
    allowed = brow_mask | (owner_roi == skin_id) if skin_id else brow_mask

    # Local ROI distance fields for smooth skin transition and soft protection of adjacent hair/parts.
    d_brow = distance_transform_edt(~brow_mask).astype(np.float32)
    env_brow = trap_ramp(1.0 - d_brow / float(pad), _RAMP_EPS)

    if protect > 0.0:
        d_forbid = distance_transform_edt(allowed).astype(np.float32)
        env_prot = trap_ramp(d_forbid / float(protect), _RAMP_EPS)
        # Preserve brow core weight while softening the transition into adjacent hair/bangs.
        raw_weight = np.maximum(env_brow * env_prot, brow_mask.astype(np.float32) * 0.85)
        sigma = max(2.0, min(0.35 * float(protect), 0.15 * float(min(h, w_px))))
        smooth_weight = gaussian_filter(raw_weight, sigma=sigma, mode="nearest").astype(np.float32)
    else:
        smooth_weight = env_brow

    # Wide C1 edge taper so displacement is strictly zero on box boundary without steep cliffs.
    yy, xx = np.mgrid[0:h, 0:w_px].astype(np.float32)
    d_edge = np.minimum(np.minimum(xx, float(w_px - 1) - xx), np.minimum(yy, float(h - 1) - yy))
    edge_margin = max(float(c.step) * 4.0, min(0.45 * float(min(h, w_px)), max(float(pad), 16.0)))
    env_edge = trap_ramp(d_edge / edge_margin, _RAMP_EPS)

    weight_roi = (smooth_weight * env_edge).astype(np.float32)
    angle_rad = math.radians(angle)
    step = float(c.step)

    def _eval(
        X: np.ndarray,
        Y: np.ndarray,
        v_lift: float,
        v_tilt: float = 0.0,
    ) -> tuple[np.ndarray, np.ndarray]:
        if v_lift == 0.0 and v_tilt == 0.0:
            zeros = np.zeros_like(X, dtype=np.float32)
            return zeros, zeros

        w = bilinear_sample(weight_roi, X - x0, Y - y0)

        if v_tilt != 0.0:
            rx = (X - cx).astype(np.float32)
            ry = (Y - cy).astype(np.float32)
            inv_theta = inner * v_tilt * angle_rad
            ct = math.cos(inv_theta)
            st = math.sin(inv_theta)
            rot_dx = (rx * ct - ry * st) - rx
            rot_dy = (rx * st + ry * ct) - ry

            u = np.tanh(rx * (float(inner) / (span_x * 1.15))).astype(np.float32)
            dx = (w * rot_dx).astype(np.float32)
            dy = (w * (rot_dy + v_lift * lift + v_tilt * tilt * u)).astype(np.float32)
        else:
            dx = np.zeros_like(X, dtype=np.float32)
            dy = (w * (v_lift * lift)).astype(np.float32)

        interior_mask = (X > x0) & (X < x1 - 1) & (Y > y0) & (Y < y1 - 1)
        return _enforce_jacobian_bounds(dx, dy, interior_mask, step)

    axes = [axis(c, ch, count=knots)]
    if tilt_ch is not None:
        axes.append(axis(c, tilt_ch, count=knots))
    c.field(True, (x0, y0, x1, y1), axes, _eval)
