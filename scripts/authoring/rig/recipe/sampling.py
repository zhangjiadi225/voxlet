from __future__ import annotations

import numpy as np


def trap_ramp(t: np.ndarray, eps: float) -> np.ndarray:
    """C1 smooth ramp from 0 to 1 on [0, 1] with peak slope 1 / (1 - eps)."""
    u = np.clip(t, 0.0, 1.0)
    m = 1.0 / (1.0 - eps)
    inv_2e = 0.5 * m / eps
    out = np.where(
        u < eps,
        inv_2e * u * u,
        np.where(
            u <= 1.0 - eps,
            m * (u - 0.5 * eps),
            1.0 - inv_2e * (1.0 - u) * (1.0 - u),
        ),
    )
    return out.astype(t.dtype, copy=False)


def bilinear_sample(grid: np.ndarray, x: np.ndarray, y: np.ndarray) -> np.ndarray:
    """Bilinearly sample a 2D (H, W) grid at (x, y) coordinates; out-of-bounds returns 0."""
    h, w = grid.shape
    valid = (x >= 0.0) & (x <= float(w - 1)) & (y >= 0.0) & (y <= float(h - 1))
    x0 = np.clip(np.floor(x).astype(np.int32), 0, w - 1)
    y0 = np.clip(np.floor(y).astype(np.int32), 0, h - 1)
    x1 = np.minimum(x0 + 1, w - 1)
    y1 = np.minimum(y0 + 1, h - 1)
    fx = np.clip(x - x0, 0.0, 1.0).astype(x.dtype, copy=False)
    fy = np.clip(y - y0, 0.0, 1.0).astype(y.dtype, copy=False)
    v00 = grid[y0, x0]
    v01 = grid[y0, x1]
    v10 = grid[y1, x0]
    v11 = grid[y1, x1]
    out = (v00 * (1.0 - fx) + v01 * fx) * (1.0 - fy) + (v10 * (1.0 - fx) + v11 * fx) * fy
    return np.where(valid, out, out.dtype.type(0.0))
