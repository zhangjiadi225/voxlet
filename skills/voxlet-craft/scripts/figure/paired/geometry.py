"""Assemble 3D particle clouds by combining front layer surfaces with sibling side/back shells."""

from __future__ import annotations

from typing import Any

import numpy as np
from scipy import ndimage

from .head import head_sections
from .volume import volumes

_FEATURE_OFFSETS: dict[str, float] = {
    "eye_l": 0.85,
    "eye_r": 0.85,
    "mouth": 0.75,
    "accent": 0.90,
}

_EYE_SLIDE_FRAC = 0.06
_EYE_SLIDE_BLEND = 0.85
_EYE_BLINK_BLEND = 0.70
_MOUTH_SLIDE_BLEND = 0.85
_EYE_MAX_EXTRA = 2.55
_MOUTH_MAX_EXTRA = 1.85

_MAX_SUPPORT_LIFT: dict[str, float] = {
    "arm_l": 1.5,
    "arm_r": 1.5,
    "body": 1.0,
    "head": 0.8,
}

_SUPPORT_CLEARANCE = 0.55
_HIDE_CLEARANCE = 0.55
_STEEP_THRESHOLD = 1.4
_DENSIFY_SPACING = 0.92
_MAX_DENSIFY_STEPS = 24
_MAX_NORMAL_SLOPE = 6.0


def _empty_cloud_entry() -> dict[str, np.ndarray]:
    return {
        "xyz": np.empty((0, 3), dtype=np.float32),
        "normal": np.empty((0, 3), dtype=np.float32),
        "rgb": np.empty((0, 3), dtype=np.uint8),
        "uv": np.empty((0, 2), dtype=np.int32),
    }


def _normalize_vectors(
    vectors: np.ndarray,
    fallback: tuple[float, float, float] = (0.0, 0.0, 1.0),
) -> np.ndarray:
    arr = np.asarray(vectors, dtype=np.float32)
    if arr.size == 0:
        return arr.reshape(arr.shape[:-1] + (3,))
    norms = np.linalg.norm(arr, axis=-1, keepdims=True)
    bad = (
        (~np.isfinite(norms)) | (norms < 1e-6) | (~np.all(np.isfinite(arr), axis=-1, keepdims=True))
    )
    safe = np.where(bad, 1.0, norms)
    fb = np.asarray(fallback, dtype=np.float32)
    out = np.where(bad, fb, arr / safe)
    return out.astype(np.float32, copy=False)


def _fill_nearest_2d(values: np.ndarray, fallback: float) -> tuple[np.ndarray, np.ndarray]:
    arr = np.asarray(values, dtype=np.float32)
    valid = np.isfinite(arr)
    if not np.any(valid):
        h, w = arr.shape
        return (
            np.full((h, w), float(fallback), dtype=np.float32),
            np.full((h, w), float(max(h, w)), dtype=np.float32),
        )
    if np.all(valid):
        return arr.copy(), np.zeros(arr.shape, dtype=np.float32)
    dist, indices = ndimage.distance_transform_edt(
        ~valid, return_distances=True, return_indices=True
    )
    filled = arr[indices[0], indices[1]].astype(np.float32, copy=False)
    return filled, dist.astype(np.float32, copy=False)


def _fill_nearest_normals(
    normals: np.ndarray,
    valid: np.ndarray,
    fallback: tuple[float, float, float] = (0.0, 0.0, 1.0),
) -> np.ndarray:
    h, w = valid.shape
    if not np.any(valid):
        out = np.empty((h, w, 3), dtype=np.float32)
        out[..., :] = np.asarray(fallback, dtype=np.float32)
        return out
    if np.all(valid):
        return _normalize_vectors(normals, fallback)
    indices = ndimage.distance_transform_edt(~valid, return_distances=False, return_indices=True)
    filled = normals[indices[0], indices[1]]
    return _normalize_vectors(filled, fallback)


def _normalized_gaussian_2d(values: np.ndarray, mask: np.ndarray, sigma: float) -> np.ndarray:
    if not np.any(mask):
        return np.full(values.shape, np.nan, dtype=np.float32)
    w = mask.astype(np.float32)
    v = np.where(mask, values, 0.0).astype(np.float32)
    w_blur = ndimage.gaussian_filter(w, sigma=sigma, mode="nearest")
    v_blur = ndimage.gaussian_filter(v, sigma=sigma, mode="nearest")
    safe_w = np.where(w_blur > 1e-6, w_blur, 1.0)
    return np.where(mask, v_blur / safe_w, np.nan).astype(np.float32, copy=False)


def _compute_front_normals(depth: np.ndarray, mask: np.ndarray) -> np.ndarray:
    h, w = depth.shape
    out = np.zeros((h, w, 3), dtype=np.float32)
    out[..., 2] = 1.0
    if not np.any(mask):
        return out

    smooth_d = _normalized_gaussian_2d(depth, mask, sigma=1.0)
    d_safe = np.where(mask & np.isfinite(smooth_d), smooth_d, 0.0)

    gx = np.zeros((h, w), dtype=np.float32)
    if w > 1:
        has_l = np.zeros((h, w), dtype=bool)
        has_r = np.zeros((h, w), dtype=bool)
        has_l[:, 1:] = mask[:, :-1]
        has_r[:, :-1] = mask[:, 1:]
        both = mask & has_l & has_r
        only_r = mask & (~has_l) & has_r
        only_l = mask & has_l & (~has_r)

        d_l = np.empty((h, w), dtype=np.float32)
        d_r = np.empty((h, w), dtype=np.float32)
        d_l[:, 0] = d_safe[:, 0]
        d_l[:, 1:] = d_safe[:, :-1]
        d_r[:, -1] = d_safe[:, -1]
        d_r[:, :-1] = d_safe[:, 1:]

        gx = np.where(both, 0.5 * (d_r - d_l), gx)
        gx = np.where(only_r, d_r - d_safe, gx)
        gx = np.where(only_l, d_safe - d_l, gx)

    gy = np.zeros((h, w), dtype=np.float32)
    if h > 1:
        has_u = np.zeros((h, w), dtype=bool)
        has_d = np.zeros((h, w), dtype=bool)
        has_u[1:, :] = mask[:-1, :]
        has_d[:-1, :] = mask[1:, :]
        both = mask & has_u & has_d
        only_d = mask & (~has_u) & has_d
        only_u = mask & has_u & (~has_d)

        d_u = np.empty((h, w), dtype=np.float32)
        d_d = np.empty((h, w), dtype=np.float32)
        d_u[0, :] = d_safe[0, :]
        d_u[1:, :] = d_safe[:-1, :]
        d_d[-1, :] = d_safe[-1, :]
        d_d[:-1, :] = d_safe[1:, :]

        gy = np.where(both, 0.5 * (d_d - d_u), gy)
        gy = np.where(only_d, d_d - d_safe, gy)
        gy = np.where(only_u, d_safe - d_u, gy)

    slope = np.hypot(gx, gy)
    scale = np.where(slope > _MAX_NORMAL_SLOPE, _MAX_NORMAL_SLOPE / np.maximum(slope, 1e-6), 1.0)
    gx = gx * scale
    gy = gy * scale

    raw_n = np.stack((-gx, -gy, np.ones((h, w), dtype=np.float32)), axis=-1)
    unit_n = _normalize_vectors(raw_n)

    w_mask = mask.astype(np.float32)
    w_blur = ndimage.gaussian_filter(w_mask, sigma=0.7, mode="nearest")
    safe_w = np.where(w_blur > 1e-6, w_blur, 1.0)
    smoothed = np.empty((h, w, 3), dtype=np.float32)
    for c in range(3):
        chan = np.where(mask, unit_n[..., c], 0.0)
        smoothed[..., c] = ndimage.gaussian_filter(chan, sigma=0.7, mode="nearest") / safe_w
    smoothed = _normalize_vectors(smoothed)
    return np.where(mask[..., None], smoothed, out).astype(np.float32, copy=False)


def _densify_steep_front(
    depth: np.ndarray,
    mask: np.ndarray,
    normals: np.ndarray,
    rgb_grid: np.ndarray,
) -> dict[str, np.ndarray]:
    """Interpolate subpoints across steep adjacent front depth steps (>1.4 px)."""
    h, w = depth.shape
    d_safe = np.where(mask & np.isfinite(depth), depth, 0.0).astype(np.float32, copy=False)
    p0_list: list[np.ndarray] = []
    p1_list: list[np.ndarray] = []
    n0_list: list[np.ndarray] = []
    n1_list: list[np.ndarray] = []
    c0_list: list[np.ndarray] = []
    c1_list: list[np.ndarray] = []

    if w > 1:
        h_valid = mask[:, :-1] & mask[:, 1:]
        dh = np.abs(d_safe[:, 1:] - d_safe[:, :-1])
        hr, hc = np.nonzero(h_valid & (dh > _STEEP_THRESHOLD))
        if hr.size > 0:
            p0_list.append(
                np.stack((hc.astype(np.float32), hr.astype(np.float32), d_safe[hr, hc]), axis=1)
            )
            p1_list.append(
                np.stack(
                    ((hc + 1).astype(np.float32), hr.astype(np.float32), d_safe[hr, hc + 1]), axis=1
                )
            )
            n0_list.append(normals[hr, hc])
            n1_list.append(normals[hr, hc + 1])
            c0_list.append(rgb_grid[hr, hc])
            c1_list.append(rgb_grid[hr, hc + 1])

    if h > 1:
        v_valid = mask[:-1, :] & mask[1:, :]
        dv = np.abs(d_safe[1:, :] - d_safe[:-1, :])
        vr, vc = np.nonzero(v_valid & (dv > _STEEP_THRESHOLD))
        if vr.size > 0:
            p0_list.append(
                np.stack((vc.astype(np.float32), vr.astype(np.float32), d_safe[vr, vc]), axis=1)
            )
            p1_list.append(
                np.stack(
                    (vc.astype(np.float32), (vr + 1).astype(np.float32), d_safe[vr + 1, vc]), axis=1
                )
            )
            n0_list.append(normals[vr, vc])
            n1_list.append(normals[vr + 1, vc])
            c0_list.append(rgb_grid[vr, vc])
            c1_list.append(rgb_grid[vr + 1, vc])

    if not p0_list:
        return _empty_cloud_entry()

    p0 = np.concatenate(p0_list, axis=0)
    p1 = np.concatenate(p1_list, axis=0)
    n0 = np.concatenate(n0_list, axis=0)
    n1 = np.concatenate(n1_list, axis=0)
    c0 = np.concatenate(c0_list, axis=0).astype(np.float32)
    c1 = np.concatenate(c1_list, axis=0).astype(np.float32)

    # Orient each edge from farther endpoint to nearer endpoint so biased xy stays inside
    # the nearer pixel's column with strictly smaller depth (preserving scale=1 front registration).
    swap = p0[:, 2] > p1[:, 2]
    p_far = np.where(swap[:, None], p1, p0)
    p_near = np.where(swap[:, None], p0, p1)
    n_far = np.where(swap[:, None], n1, n0)
    n_near = np.where(swap[:, None], n0, n1)
    c_far = np.where(swap[:, None], c1, c0)
    c_near = np.where(swap[:, None], c0, c1)

    dd = p_near[:, 2] - p_far[:, 2]
    seg_len = np.hypot(1.0, dd)
    n_segs = np.clip(
        np.ceil(seg_len / _DENSIFY_SPACING).astype(np.int32), 2, _MAX_DENSIFY_STEPS + 1
    )
    counts = n_segs - 1
    total = int(np.sum(counts))
    if total <= 0:
        return _empty_cloud_entry()

    edge_idx = np.repeat(np.arange(counts.size, dtype=np.int32), counts)
    offsets = np.cumsum(counts, dtype=np.int64) - counts
    local_step = np.arange(total, dtype=np.int64) - np.repeat(offsets, counts) + 1
    s = (local_step / n_segs[edge_idx]).astype(np.float32)[:, None]

    # Depth spans linearly between endpoints; xy stays within 0.45 px of nearer endpoint.
    xy = p_near[edge_idx, :2] + (0.45 * (1.0 - s)) * (p_far[edge_idx, :2] - p_near[edge_idx, :2])
    z = (1.0 - s) * p_far[edge_idx, 2:3] + s * p_near[edge_idx, 2:3]
    xyz = np.concatenate((xy, z), axis=1).astype(np.float32, copy=False)

    normal = _normalize_vectors((1.0 - s) * n_far[edge_idx] + s * n_near[edge_idx])
    rgb = np.clip(np.rint((1.0 - s) * c_far[edge_idx] + s * c_near[edge_idx]), 0.0, 255.0).astype(
        np.uint8
    )
    uv = np.full((total, 2), -1, dtype=np.int32)
    return {"xyz": xyz, "normal": normal, "rgb": rgb, "uv": uv}


def _sanitize_extra(extra: dict[str, Any] | None) -> dict[str, np.ndarray]:
    if not extra:
        return _empty_cloud_entry()
    xyz = np.asarray(extra.get("xyz", np.empty((0, 3), dtype=np.float32)), dtype=np.float32)
    normal = np.asarray(extra.get("normal", np.empty((0, 3), dtype=np.float32)), dtype=np.float32)
    rgb = np.asarray(extra.get("rgb", np.empty((0, 3), dtype=np.uint8)), dtype=np.uint8)
    uv = np.asarray(extra.get("uv", np.empty((0, 2), dtype=np.int32)), dtype=np.int32)

    if xyz.size == 0:
        return _empty_cloud_entry()

    xyz = xyz.reshape(-1, 3)
    n_pts = xyz.shape[0]
    if normal.size == 0:
        normal = np.tile(np.array([[0.0, 0.0, -1.0]], dtype=np.float32), (n_pts, 1))
    else:
        normal = normal.reshape(-1, 3)
    rgb = rgb.reshape(-1, 3)
    if uv.size == 0:
        uv = np.full((n_pts, 2), -1, dtype=np.int32)
    else:
        uv = uv.reshape(-1, 2)

    if not (normal.shape[0] == n_pts and rgb.shape[0] == n_pts and uv.shape[0] == n_pts):
        raise ValueError(
            f"Mismatched extra array lengths: xyz={n_pts}, normal={normal.shape[0]}, "
            f"rgb={rgb.shape[0]}, uv={uv.shape[0]}"
        )

    finite = np.all(np.isfinite(xyz), axis=1)
    if not np.all(finite):
        xyz = xyz[finite]
        normal = normal[finite]
        rgb = rgb[finite]
        n_pts = xyz.shape[0]

    normal = _normalize_vectors(normal, fallback=(0.0, 0.0, -1.0))
    uv = np.full((n_pts, 2), -1, dtype=np.int32)
    return {
        "xyz": np.ascontiguousarray(xyz, dtype=np.float32),
        "normal": np.ascontiguousarray(normal, dtype=np.float32),
        "rgb": np.ascontiguousarray(rgb, dtype=np.uint8),
        "uv": np.ascontiguousarray(uv, dtype=np.int32),
    }


def _concat_entries(entries: list[dict[str, np.ndarray]]) -> dict[str, np.ndarray]:
    non_empty = [e for e in entries if e["xyz"].shape[0] > 0]
    if not non_empty:
        return _empty_cloud_entry()
    if len(non_empty) == 1:
        e = non_empty[0]
        return {
            "xyz": np.ascontiguousarray(e["xyz"], dtype=np.float32),
            "normal": np.ascontiguousarray(e["normal"], dtype=np.float32),
            "rgb": np.ascontiguousarray(e["rgb"], dtype=np.uint8),
            "uv": np.ascontiguousarray(e["uv"], dtype=np.int32),
        }
    out = {
        "xyz": np.ascontiguousarray(
            np.concatenate([e["xyz"] for e in non_empty], axis=0), dtype=np.float32
        ),
        "normal": np.ascontiguousarray(
            np.concatenate([e["normal"] for e in non_empty], axis=0), dtype=np.float32
        ),
        "rgb": np.ascontiguousarray(
            np.concatenate([e["rgb"] for e in non_empty], axis=0), dtype=np.uint8
        ),
        "uv": np.ascontiguousarray(
            np.concatenate([e["uv"] for e in non_empty], axis=0), dtype=np.int32
        ),
    }
    n_pts = out["xyz"].shape[0]
    if not (
        out["normal"].shape == (n_pts, 3)
        and out["rgb"].shape == (n_pts, 3)
        and out["uv"].shape == (n_pts, 2)
    ):
        raise ValueError(f"Invalid concatenated cloud entry shapes for n={n_pts}")
    return out


def _pivot_depth(g: dict[str, Any], part: str) -> float:
    parts = g.get("parts", {})
    entry = parts.get(part)
    if isinstance(entry, dict):
        pivot = entry.get("pivot")
        if isinstance(pivot, (list, tuple)) and len(pivot) >= 3:
            val = float(pivot[2])
            if np.isfinite(val):
                return val
    return 0.0


def _disk_footprint(radius: int) -> np.ndarray:
    r = max(1, int(radius))
    yy, xx = np.ogrid[-r : r + 1, -r : r + 1]
    return (xx * xx + yy * yy) <= (r * r)


def _eye_span(g: dict[str, Any], width: int) -> float:
    lm = g.get("landmarks", {})
    eye_l = lm.get("eye_l")
    eye_r = lm.get("eye_r")
    if (
        isinstance(eye_l, (list, tuple))
        and isinstance(eye_r, (list, tuple))
        and len(eye_l) >= 2
        and len(eye_r) >= 2
    ):
        span = float(np.hypot(float(eye_r[0]) - float(eye_l[0]), float(eye_r[1]) - float(eye_l[1])))
        if np.isfinite(span) and span > 1.0:
            return span
    bounds = g.get("bounds")
    if isinstance(bounds, (list, tuple)) and len(bounds) == 4:
        return max(4.0, 0.22 * float(bounds[2] - bounds[0]))
    return max(4.0, 0.20 * float(width))


def _blink_envelope(local_max_d: np.ndarray, fp: np.ndarray, pivot_y: float) -> np.ndarray:
    """Max local head depth along vertical blink compression path toward the eye pivot."""
    ys, xs = np.nonzero(fp)
    if ys.size == 0:
        return local_max_d
    y0, y1 = int(ys.min()), int(ys.max())
    x0, x1 = int(xs.min()), int(xs.max())
    sub = local_max_d[y0 : y1 + 1, x0 : x1 + 1]
    py_rel = int(np.clip(round(pivot_y) - y0, 0, sub.shape[0] - 1))
    env_sub = sub.copy()
    if py_rel > 0:
        env_sub[: py_rel + 1] = np.maximum.accumulate(sub[py_rel::-1], axis=0)[::-1]
    if py_rel < sub.shape[0] - 1:
        env_sub[py_rel:] = np.maximum.accumulate(sub[py_rel:], axis=0)
    out = local_max_d.copy()
    out[y0 : y1 + 1, x0 : x1 + 1] = env_sub
    return out


def _facial_feature_depth(
    base_d: np.ndarray,
    local_max_d: np.ndarray,
    fp: np.ndarray,
    base_offset: float,
    eye_span: float,
    is_eye: bool,
    pivot_y: float | None,
) -> np.ndarray:
    """Blend underlying head slope with a capped local maximum for motion/blink visibility."""
    if not np.any(fp):
        return np.full(base_d.shape, np.nan, dtype=np.float32)

    slide_extra = np.maximum(0.0, local_max_d - base_d)
    if is_eye:
        py = float(np.mean(np.nonzero(fp)[0])) if pivot_y is None else pivot_y
        blink_env = _blink_envelope(local_max_d, fp, py)
        blink_extra = np.maximum(0.0, blink_env - local_max_d)
        raw_extra = _EYE_SLIDE_BLEND * slide_extra + _EYE_BLINK_BLEND * blink_extra
        max_extra = min(_EYE_MAX_EXTRA, max(1.5, 0.10 * eye_span))
    else:
        raw_extra = _MOUTH_SLIDE_BLEND * slide_extra
        max_extra = min(_MOUTH_MAX_EXTRA, max(1.0, 0.07 * eye_span))

    capped = np.clip(raw_extra, 0.0, max_extra).astype(np.float32, copy=False)
    smooth = _normalized_gaussian_2d(capped, fp, sigma=1.0)
    extra = np.where(fp & np.isfinite(smooth), np.maximum(capped, smooth), capped)
    extra = np.clip(extra, 0.0, max_extra)
    return np.where(fp, base_d + base_offset + extra, np.nan).astype(np.float32, copy=False)


def solve(
    image: np.ndarray,
    g: dict[str, Any],
    masks: dict[str, np.ndarray],
    layers: dict[str, np.ndarray],
) -> dict[str, dict[str, np.ndarray]]:
    """Build per-part 3D particle cloud from source image, geometry model, masks, and layers."""
    img = np.asarray(image, dtype=np.uint8)
    if img.ndim != 3 or img.shape[2] != 4:
        raise ValueError(f"Expected HxWx4 RGBA uint8 image, got shape {img.shape}")
    h, w = img.shape[:2]
    source_opaque = img[..., 3] > 0

    part_order: list[str] = list(g.get("parts", {}).keys())
    for extra_name in list(masks.keys()) + list(layers.keys()):
        if extra_name not in part_order:
            part_order.append(extra_name)

    head_depth_raw, _head_back_raw, head_extra_raw = head_sections(img, g, layers)
    vol_map = volumes(img, g, layers)

    raw_depths: dict[str, np.ndarray] = {"head": np.asarray(head_depth_raw, dtype=np.float32)}
    raw_extras: dict[str, dict[str, Any] | None] = {"head": head_extra_raw}
    for name, item in vol_map.items():
        d_raw, _b_raw, e_raw = item
        raw_depths[name] = np.asarray(d_raw, dtype=np.float32)
        raw_extras[name] = e_raw

    owned: dict[str, np.ndarray] = {}
    layer_opaque: dict[str, np.ndarray] = {}
    footprints: dict[str, np.ndarray] = {}
    for name in part_order:
        raw_mask = masks.get(name)
        m = (
            np.asarray(raw_mask, dtype=bool)
            if raw_mask is not None
            else np.zeros((h, w), dtype=bool)
        )
        owned[name] = m & source_opaque
        layer_img = layers.get(name)
        l_op = (
            (np.asarray(layer_img, dtype=np.uint8)[..., 3] > 0)
            if layer_img is not None
            else np.zeros((h, w), dtype=bool)
        )
        layer_opaque[name] = l_op
        footprints[name] = owned[name] | l_op

    # Fill missing depths near silhouettes via nearest valid for all volumetric parts.
    filled_depths: dict[str, np.ndarray] = {}
    outside_dists: dict[str, np.ndarray] = {}
    part_depths: dict[str, np.ndarray] = {}
    for name, d_raw in raw_depths.items():
        filled, dist_out = _fill_nearest_2d(d_raw, fallback=_pivot_depth(g, name))
        filled_depths[name] = filled
        outside_dists[name] = dist_out
        fp = footprints.get(name, np.zeros((h, w), dtype=bool))
        part_depths[name] = np.where(fp, filled, np.nan).astype(np.float32, copy=False)

    # Ensure observed upper volumetric layers sit cleanly ahead of lower supports without
    # detaching from sibling side/back shells.
    support_d = np.full((h, w), -np.inf, dtype=np.float32)
    for name in part_order:
        if name not in part_depths:
            continue
        fp = footprints[name]
        if not np.any(fp):
            continue
        own = owned[name]
        overlap = own & np.isfinite(support_d)
        max_lift = _MAX_SUPPORT_LIFT.get(name, 0.8)
        if max_lift > 0.0 and np.any(overlap):
            deficit = np.zeros((h, w), dtype=np.float32)
            raw_def = support_d[overlap] + _SUPPORT_CLEARANCE - part_depths[name][overlap]
            deficit[overlap] = np.clip(raw_def, 0.0, max_lift)
            if np.any(deficit > 0.0):
                smooth_lift = _normalized_gaussian_2d(deficit, fp, sigma=1.2)
                lift = np.where(
                    fp & np.isfinite(smooth_lift), np.maximum(deficit, smooth_lift), 0.0
                )
                lift = np.clip(lift, 0.0, max_lift)
                part_depths[name] = np.where(fp, part_depths[name] + lift, np.nan).astype(
                    np.float32, copy=False
                )
                filled_depths[name] = np.where(fp, part_depths[name], filled_depths[name])

        support_d = np.where(fp, np.maximum(support_d, part_depths[name]), support_d)

    # Attach facial features and head accessories to underlying head curvature.
    head_filled = filled_depths["head"]
    head_dist_out = outside_dists["head"]
    eye_span = _eye_span(g, w)
    slide_fp = _disk_footprint(max(1, int(np.ceil(_EYE_SLIDE_FRAC * eye_span))))
    local_max_cache: dict[str, np.ndarray] = {}
    for name in part_order:
        if name in part_depths:
            continue
        fp = footprints[name]
        part_meta = g.get("parts", {}).get(name) or {}
        parent = part_meta.get("parent")
        parent_key = parent if parent in filled_depths else "head"
        base_d = filled_depths.get(parent_key, head_filled)
        base_dist = outside_dists.get(parent_key, head_dist_out)
        offset = _FEATURE_OFFSETS.get(name, 0.65)
        role = str(part_meta.get("role", ""))
        is_eye = name in ("eye_l", "eye_r") or role == "eye"
        is_mouth = name == "mouth" or role == "mouth"
        if name == "accent":
            d_feat = base_d + offset - 0.12 * np.minimum(base_dist, 4.0)
            part_depths[name] = np.where(fp, d_feat, np.nan).astype(np.float32, copy=False)
        elif is_eye or is_mouth:
            local_max_d = local_max_cache.get(parent_key)
            if local_max_d is None:
                local_max_d = ndimage.maximum_filter(
                    base_d, footprint=slide_fp, mode="nearest"
                ).astype(np.float32, copy=False)
                local_max_cache[parent_key] = local_max_d
            pivot = part_meta.get("pivot")
            pivot_y = (
                float(pivot[1])
                if isinstance(pivot, (list, tuple))
                and len(pivot) >= 2
                and np.isfinite(float(pivot[1]))
                else None
            )
            part_depths[name] = _facial_feature_depth(
                base_d,
                local_max_d,
                fp,
                offset,
                eye_span,
                is_eye=is_eye,
                pivot_y=pivot_y,
            )
        else:
            d_feat = base_d + offset
            part_depths[name] = np.where(fp, d_feat, np.nan).astype(np.float32, copy=False)

    # Prevent any hidden (underpainted / unowned) front pixel from leaking in front of the
    # owning part's observed pixel.
    owner_d = np.full((h, w), np.nan, dtype=np.float32)
    for name in part_order:
        own = owned[name]
        if np.any(own):
            owner_d[own] = part_depths[name][own]

    for name in part_order:
        hidden = footprints[name] & (~owned[name]) & np.isfinite(owner_d)
        if np.any(hidden):
            clamped = np.minimum(part_depths[name][hidden], owner_d[hidden] - _HIDE_CLEARANCE)
            part_depths[name][hidden] = clamped

    # Compute smooth unit normals for volumetric parts and inherit head curvature for attached parts.
    part_normals: dict[str, np.ndarray] = {}
    filled_normals: dict[str, np.ndarray] = {}
    for name in raw_depths:
        fp = footprints.get(name, np.zeros((h, w), dtype=bool))
        n_map = _compute_front_normals(part_depths[name], fp)
        part_normals[name] = n_map
        filled_normals[name] = _fill_nearest_normals(n_map, fp)

    head_normals_filled = filled_normals["head"]
    for name in part_order:
        if name in part_normals:
            continue
        parent = (g.get("parts", {}).get(name) or {}).get("parent")
        part_normals[name] = filled_normals.get(parent, head_normals_filled)

    # Assemble per-part cloud entries.
    cloud: dict[str, dict[str, np.ndarray]] = {}
    for name in part_order:
        fp = footprints[name]
        own = owned[name]
        layer_img = layers.get(name)
        layer_rgb = (
            np.asarray(layer_img, dtype=np.uint8)[..., :3]
            if layer_img is not None
            else np.zeros((h, w, 3), dtype=np.uint8)
        )
        rgb_grid = np.where(own[..., None], img[..., :3], layer_rgb)

        entries: list[dict[str, np.ndarray]] = []
        if np.any(fp):
            ys, xs = np.nonzero(fp)
            d_vals = part_depths[name][ys, xs]
            xyz_front = np.stack(
                (xs.astype(np.float32), ys.astype(np.float32), d_vals.astype(np.float32)),
                axis=1,
            )
            norm_front = _normalize_vectors(part_normals[name][ys, xs])
            rgb_front = rgb_grid[ys, xs]
            is_own = own[ys, xs]
            uv_front = np.full((ys.size, 2), -1, dtype=np.int32)
            uv_front[is_own, 0] = xs[is_own].astype(np.int32)
            uv_front[is_own, 1] = ys[is_own].astype(np.int32)
            entries.append(
                {
                    "xyz": xyz_front,
                    "normal": norm_front,
                    "rgb": rgb_front,
                    "uv": uv_front,
                }
            )

            dense = _densify_steep_front(part_depths[name], fp, part_normals[name], rgb_grid)
            if dense["xyz"].shape[0] > 0:
                entries.append(dense)

            if name == "accent":
                protruding = fp & (head_dist_out > 0.0)
                if np.any(protruding):
                    by, bx = np.nonzero(protruding)
                    b_xyz = np.stack(
                        (
                            bx.astype(np.float32),
                            by.astype(np.float32),
                            (part_depths[name][by, bx] - 1.2).astype(np.float32),
                        ),
                        axis=1,
                    )
                    b_norm = _normalize_vectors(
                        -part_normals[name][by, bx], fallback=(0.0, 0.0, -1.0)
                    )
                    b_rgb = np.clip(
                        np.rint(rgb_grid[by, bx].astype(np.float32) * 0.92), 0.0, 255.0
                    ).astype(np.uint8)
                    b_uv = np.full((by.size, 2), -1, dtype=np.int32)
                    entries.append({"xyz": b_xyz, "normal": b_norm, "rgb": b_rgb, "uv": b_uv})

        extra_entry = _sanitize_extra(raw_extras.get(name))
        if extra_entry["xyz"].shape[0] > 0:
            entries.append(extra_entry)

        cloud[name] = _concat_entries(entries)

    return cloud
