"""Orientation-agnostic eyelid curve evaluation, stroke SDF, and compositing."""

from __future__ import annotations

from typing import Sequence, Tuple

import numpy as np
from scipy.interpolate import CubicSpline

_SEG_CHUNK = 16


def smoothstep(
    edge0: float | np.ndarray,
    edge1: float | np.ndarray,
    x: float | np.ndarray,
) -> np.ndarray:
    e0 = np.asarray(edge0, dtype=np.float32)
    e1 = np.asarray(edge1, dtype=np.float32)
    xv = np.asarray(x, dtype=np.float32)
    e0, e1, xv = np.broadcast_arrays(e0, e1, xv)
    denom = e1 - e0
    valid = np.isfinite(denom) & (np.abs(denom) >= np.float32(1e-6))
    safe = np.where(valid, denom, np.float32(1.0))
    t = np.clip((xv - e0) / safe, np.float32(0.0), np.float32(1.0))
    smooth = t * t * (np.float32(3.0) - np.float32(2.0) * t)
    fallback = np.where(
        np.isfinite(denom),
        np.where(denom >= np.float32(0.0), xv >= e0, xv <= e0).astype(np.float32),
        np.float32(0.0),
    )
    return np.where(valid, smooth, fallback).astype(np.float32, copy=False)


def eye_frame(
    outer_pt: Tuple[float, float],
    inner_pt: Tuple[float, float],
) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Return (origin, u_axis, n_axis) with u outer->inner and n pointing downward."""
    o = np.array(outer_pt, dtype=np.float32)
    d = np.array(inner_pt, dtype=np.float32) - o
    length = float(np.hypot(d[0], d[1]))
    if length < 1e-3:
        raise ValueError("eye outer and inner corners coincide")
    u_axis = (d / length).astype(np.float32)
    n_axis = np.array([-u_axis[1], u_axis[0]], dtype=np.float32)
    if n_axis[1] < 0.0:
        n_axis = -n_axis
    return o, u_axis, n_axis


def eval_spline(
    pts: Sequence[Tuple[float, float]],
    n_pts: int,
) -> Tuple[np.ndarray, np.ndarray]:
    """Evaluate a natural cubic spline over normalized chord length."""
    arr = np.asarray(pts, dtype=np.float64)
    diffs = np.diff(arr, axis=0)
    seg = np.hypot(diffs[:, 0], diffs[:, 1])
    s = np.concatenate(([0.0], np.cumsum(seg)))
    total = float(s[-1])
    if total < 1e-4 or np.any(seg <= 1e-6):
        raise ValueError("curve control points must be strictly distinct")
    t = s / total
    u = np.linspace(0.0, 1.0, n_pts, dtype=np.float64)
    xs = CubicSpline(t, arr[:, 0], bc_type="natural")(u).astype(np.float32)
    ys = CubicSpline(t, arr[:, 1], bc_type="natural")(u).astype(np.float32)
    return xs, ys


def project_local(
    x: np.ndarray,
    y: np.ndarray,
    origin: np.ndarray,
    u_axis: np.ndarray,
    n_axis: np.ndarray,
) -> Tuple[np.ndarray, np.ndarray]:
    dx = x - origin[0]
    dy = y - origin[1]
    return (dx * u_axis[0] + dy * u_axis[1]).astype(np.float32), (dx * n_axis[0] + dy * n_axis[1]).astype(
        np.float32
    )


def interp_profile(s_grid: np.ndarray, curve_s: np.ndarray, curve_n: np.ndarray) -> np.ndarray:
    order = np.argsort(curve_s)
    return np.interp(s_grid, curve_s[order], curve_n[order]).astype(np.float32)


def _eval_segments_chunked(
    X: np.ndarray,
    Y: np.ndarray,
    px: np.ndarray,
    py: np.ndarray,
    half_widths: np.ndarray,
    need_t: bool = True,
) -> Tuple[np.ndarray, np.ndarray]:
    """Chunked vectorized signed distance to a tapered polyline (bounded peak memory)."""
    ax, ay = px[:-1], py[:-1]
    bx, by = px[1:], py[1:]
    abx, aby = bx - ax, by - ay
    ab2 = abx * abx + aby * aby + np.float32(1e-8)
    wa = half_widths[:-1]
    dw = half_widths[1:] - wa
    n_seg = len(ax)

    min_sd = np.full(X.shape, np.float32(1e6), dtype=np.float32)
    best_t = np.zeros(X.shape, dtype=np.float32)
    x3 = X[None, :, :]
    y3 = Y[None, :, :]

    for start in range(0, n_seg, _SEG_CHUNK):
        end = min(start + _SEG_CHUNK, n_seg)
        s_ax = ax[start:end, None, None]
        s_ay = ay[start:end, None, None]
        s_abx = abx[start:end, None, None]
        s_aby = aby[start:end, None, None]
        s_ab2 = ab2[start:end, None, None]
        s_wa = wa[start:end, None, None]
        s_dw = dw[start:end, None, None]

        t = np.clip(((x3 - s_ax) * s_abx + (y3 - s_ay) * s_aby) / s_ab2, np.float32(0.0), np.float32(1.0))
        dx = x3 - (s_ax + t * s_abx)
        dy = y3 - (s_ay + t * s_aby)
        sd = np.sqrt(dx * dx + dy * dy) - (s_wa + t * s_dw)

        if need_t:
            idx = np.argmin(sd, axis=0)
            c_sd = np.take_along_axis(sd, idx[None, :, :], axis=0)[0]
            better = c_sd < min_sd
            if np.any(better):
                c_t = np.take_along_axis(t, idx[None, :, :], axis=0)[0]
                min_sd = np.where(better, c_sd, min_sd)
                best_t = np.where(better, (start + idx.astype(np.float32) + c_t) / np.float32(n_seg), best_t)
        else:
            c_sd = np.min(sd, axis=0)
            min_sd = np.minimum(min_sd, c_sd)

    return min_sd, best_t


def stroke_sdf(
    X: np.ndarray,
    Y: np.ndarray,
    px: np.ndarray,
    py: np.ndarray,
    half_widths: np.ndarray,
) -> Tuple[np.ndarray, np.ndarray]:
    """Signed distance (dist - half_width) and normalized arc parameter to a tapered polyline."""
    return _eval_segments_chunked(X, Y, px, py, half_widths, need_t=True)


def stroke_sdf_roi(
    X: np.ndarray,
    Y: np.ndarray,
    px: np.ndarray,
    py: np.ndarray,
    half_widths: np.ndarray,
    pad: float,
    need_t: bool = True,
) -> Tuple[int, int, int, int, np.ndarray, np.ndarray]:
    """Evaluate stroke SDF only inside the tight pixel ROI around the polyline."""
    bh, bw = X.shape
    x0 = float(X[0, 0])
    y0 = float(Y[0, 0])
    margin = float(np.max(half_widths)) + float(pad)
    c0 = max(0, int(np.floor(float(np.min(px)) - margin - x0)))
    c1 = min(bw, int(np.ceil(float(np.max(px)) + margin - x0)) + 1)
    r0 = max(0, int(np.floor(float(np.min(py)) - margin - y0)))
    r1 = min(bh, int(np.ceil(float(np.max(py)) + margin - y0)) + 1)
    if r0 >= r1 or c0 >= c1:
        empty = np.empty((0, 0), dtype=np.float32)
        return 0, 0, 0, 0, empty, empty
    sd, t = _eval_segments_chunked(X[r0:r1, c0:c1], Y[r0:r1, c0:c1], px, py, half_widths, need_t=need_t)
    return r0, r1, c0, c1, sd, t


def over(
    dst_rgb: np.ndarray,
    dst_a: np.ndarray,
    src_rgb: np.ndarray,
    src_a: np.ndarray,
) -> Tuple[np.ndarray, np.ndarray]:
    """Straight-alpha Porter-Duff source-over compositing."""
    out_a = src_a + dst_a * (1.0 - src_a)
    safe = np.maximum(out_a, 1e-6)
    out_rgb = (src_rgb * src_a[..., None] + dst_rgb * (dst_a * (1.0 - src_a))[..., None]) / safe[..., None]
    return out_rgb, out_a


def wing_polyline(
    anchor_x: float,
    anchor_y: float,
    u_axis: np.ndarray,
    n_axis: np.ndarray,
    length: float,
    lift: float,
    width: float,
) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Build a 5-point upward-curling outer-corner lash flick in the eye's local frame."""
    # Wing extends opposite to u_axis (outward) and along n_axis (lift < 0 curls upward)
    s_frac = np.array([-0.15, 0.32, 0.64, 0.86, 1.0], dtype=np.float32) * (-length)
    n_frac = np.array([0.04, 0.16, 0.46, 0.78, 1.0], dtype=np.float32) * lift
    wx = anchor_x + s_frac * u_axis[0] + n_frac * n_axis[0]
    wy = anchor_y + s_frac * u_axis[1] + n_frac * n_axis[1]
    whw = np.array([width, width * 0.74, width * 0.43, width * 0.19, 0.10], dtype=np.float32)
    return wx.astype(np.float32), wy.astype(np.float32), whw
