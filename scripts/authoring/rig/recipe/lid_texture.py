"""Outer-boundary texture guide validation and bilinear alpha-weighted sampling."""

from __future__ import annotations

from typing import Any

import numpy as np

from .lid_geometry import project_local
from .params import point as parse_point

GuideLine = tuple[tuple[float, float], tuple[float, float]]
TextureGuides = tuple[GuideLine, GuideLine]


def parse_texture_guides(raw: Any) -> TextureGuides:
    """Validate outer_boundary.texture_guides structure and finite coordinates."""
    if not isinstance(raw, (list, tuple)) or len(raw) != 2:
        raise ValueError("outer_boundary.texture_guides must be a 2-element list of [near, far] lines")
    lines = []
    for i, line in enumerate(raw):
        if not isinstance(line, (list, tuple)) or len(line) != 2:
            raise ValueError(f"outer_boundary.texture_guides[{i}] must be a [near, far] point pair")
        near = parse_point(line[0], f"outer_boundary.texture_guides[{i}][0]")
        far = parse_point(line[1], f"outer_boundary.texture_guides[{i}][1]")
        lines.append((near, far))
    return (lines[0], lines[1])


def _sample_line(
    rgba: np.ndarray,
    near: tuple[float, float],
    far: tuple[float, float],
    s: np.ndarray,
    fallback: np.ndarray,
) -> np.ndarray:
    h, w = rgba.shape[:2]
    px = np.clip(np.float32(near[0]) + s * np.float32(far[0] - near[0]), np.float32(0.0), np.float32(w - 1))
    py = np.clip(np.float32(near[1]) + s * np.float32(far[1] - near[1]), np.float32(0.0), np.float32(h - 1))
    x0 = np.floor(px).astype(np.intp)
    y0 = np.floor(py).astype(np.intp)
    x1 = np.minimum(x0 + 1, w - 1)
    y1 = np.minimum(y0 + 1, h - 1)
    fx = (px - x0).astype(np.float32)
    fy = (py - y0).astype(np.float32)
    inv_fx = np.float32(1.0) - fx
    inv_fy = np.float32(1.0) - fy

    rgb_sum = np.zeros((*s.shape, 3), dtype=np.float32)
    a_sum = np.zeros(s.shape, dtype=np.float32)
    inv_255 = np.float32(1.0 / 255.0)
    for yy, xx, wt in (
        (y0, x0, inv_fx * inv_fy),
        (y0, x1, fx * inv_fy),
        (y1, x0, inv_fx * fy),
        (y1, x1, fx * fy),
    ):
        pix = rgba[yy, xx]
        wa = wt * (pix[..., 3].astype(np.float32) * inv_255)
        rgb_sum += wa[..., None] * pix[..., :3]
        a_sum += wa
    return rgb_sum + (np.float32(1.0) - a_sum)[..., None] * fallback[None, None, :]


def sample_outer_texture(
    rgba: np.ndarray,
    guides: TextureGuides,
    origin: np.ndarray,
    u_axis: np.ndarray,
    n_axis: np.ndarray,
    N: np.ndarray,
    ds: np.ndarray,
    fallback: np.ndarray,
) -> np.ndarray:
    """Sample intact outer texture along two eye-local guide lines and blend across N."""
    if not isinstance(rgba, np.ndarray) or rgba.ndim != 3 or rgba.shape[2] != 4:
        raise ValueError("rgba must be an HxWx4 numpy array")
    h, w = rgba.shape[:2]
    if h < 1 or w < 1:
        raise ValueError("rgba must be non-empty")
    if N.ndim != 2 or ds.ndim != 2 or N.shape != ds.shape:
        raise ValueError("N and ds must be 2D arrays with matching shapes")
    fb = np.asarray(fallback, dtype=np.float32)
    if fb.shape != (3,) or not np.all(np.isfinite(fb)):
        raise ValueError("fallback must be a finite 3-element RGB array")

    (near0, far0), (near1, far1) = guides
    for idx, (pt_x, pt_y) in enumerate((near0, far0, near1, far1)):
        if pt_x < 0.0 or pt_x > w - 1 or pt_y < 0.0 or pt_y > h - 1:
            raise ValueError(
                f"outer_boundary.texture_guides point {idx} ({pt_x}, {pt_y}) is outside [0, {w - 1}]x[0, {h - 1}]"
            )

    xs = np.array([near0[0], far0[0], near1[0], far1[0]], dtype=np.float32)
    ys = np.array([near0[1], far0[1], near1[1], far1[1]], dtype=np.float32)
    ps, pn = project_local(xs, ys, origin, u_axis, n_axis)
    n0, n1 = float(pn[0]), float(pn[2])
    if n1 - n0 <= 1e-6:
        raise ValueError("outer_boundary.texture_guides near points must strictly increase along eye N axis")
    w0, w1 = float(ps[0] - ps[1]), float(ps[2] - ps[3])
    if w0 < 1.0 or w1 < 1.0:
        raise ValueError("outer_boundary.texture_guides lines must project at least 1px along -S axis")

    t = np.clip((N - np.float32(n0)) / np.float32(n1 - n0), np.float32(0.0), np.float32(1.0))
    width = (np.float32(1.0) - t) * np.float32(w0) + t * np.float32(w1)
    s = np.clip((-ds) / width, np.float32(0.0), np.float32(1.0))

    rgb0 = _sample_line(rgba, near0, far0, s, fb)
    rgb1 = _sample_line(rgba, near1, far1, s, fb)
    return ((np.float32(1.0) - t[..., None]) * rgb0 + t[..., None] * rgb1).astype(np.float32, copy=False)
