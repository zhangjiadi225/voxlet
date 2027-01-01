"""Bilinear cell activity and affine Jacobian determinant kernels."""

from __future__ import annotations

import numpy as np


def active_cells(alpha: np.ndarray, xs: np.ndarray, ys: np.ndarray) -> np.ndarray:
    """Return bool[Hcells, Wcells] where each closed cell has any alpha > 0 pixel."""
    y0, y1 = int(ys[0]), int(ys[-1])
    x0, x1 = int(xs[0]), int(xs[-1])
    # Slice only the grid's bounding box; OR-reduceat over half-open spans plus
    # the right/bottom boundary pixel covers each closed cell [xs[i], xs[i+1]]
    # x [ys[j], ys[j+1]] and marks shared edges active on both sides.
    sub = alpha[y0 : y1 + 1, x0 : x1 + 1] > 0
    ry = np.asarray(ys, dtype=np.intp) - y0
    rx = np.asarray(xs, dtype=np.intp) - x0
    row_any = np.logical_or.reduceat(sub, ry[:-1], axis=0) | sub[ry[1:]]
    return np.logical_or.reduceat(row_any, rx[:-1], axis=1) | row_any[:, rx[1:]]


def corner_dets(
    disp: np.ndarray,
    step: float,
    xs: np.ndarray,
    ys: np.ndarray,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Evaluate det(I + grad D) at (TL, TR, BL, BR) corners of every grid cell.

    For bilinear D(u, v) on u in [0, fx], v in [0, fy] with uniform derivative
    denominator `step`:
      J_x(v) = (1, 0) + a0 + v*c,  J_y(u) = (0, 1) + b0 + u*c
    where a0 = (d10 - d00)/step, b0 = (d01 - d00)/step, and
    c = (d11 - d10 - d01 + d00)/step. Since c x c == 0, det(u, v) is affine:
      det(u, v) = det(0, 0) + u * (J_x(0) x c) + v * (c x J_y(0)).
    """
    d = np.asarray(disp, dtype=np.float32)
    inv_step = np.float32(1.0 / float(step))
    d00 = d[:-1, :-1]
    d10 = d[:-1, 1:]
    d01 = d[1:, :-1]
    d11 = d[1:, 1:]

    j0x_x = np.float32(1.0) + (d10[..., 0] - d00[..., 0]) * inv_step
    j0x_y = (d10[..., 1] - d00[..., 1]) * inv_step
    j0y_x = (d01[..., 0] - d00[..., 0]) * inv_step
    j0y_y = np.float32(1.0) + (d01[..., 1] - d00[..., 1]) * inv_step
    cx = (d11[..., 0] - d10[..., 0] - d01[..., 0] + d00[..., 0]) * inv_step
    cy = (d11[..., 1] - d10[..., 1] - d01[..., 1] + d00[..., 1]) * inv_step

    fx = np.diff(xs).astype(np.float32) * inv_step
    fy = np.diff(ys).astype(np.float32) * inv_step

    tl = j0x_x * j0y_y - j0x_y * j0y_x
    du = (j0x_x * cy - j0x_y * cx) * fx[None, :]
    dv = (cx * j0y_y - cy * j0y_x) * fy[:, None]
    tr = tl + du
    bl = tl + dv
    br = tr + dv
    return tl, tr, bl, br
