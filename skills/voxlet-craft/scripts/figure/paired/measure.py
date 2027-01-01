"""Data-driven frontal chibi figure measurement for paired 2D/3D reconstruction."""

from __future__ import annotations

import math
from collections.abc import Sequence
from typing import Any

import numpy as np
from scipy import ndimage

PART_ORDER: tuple[str, ...] = (
    "hair_l",
    "hair_r",
    "foot_l",
    "foot_r",
    "body",
    "head",
    "eye_l",
    "eye_r",
    "mouth",
    "accent",
    "arm_l",
    "arm_r",
)

PART_PARENTS: dict[str, str | None] = {
    "hair_l": "head",
    "hair_r": "head",
    "foot_l": "body",
    "foot_r": "body",
    "body": None,
    "head": "body",
    "eye_l": "head",
    "eye_r": "head",
    "mouth": "head",
    "accent": "head",
    "arm_l": "body",
    "arm_r": "body",
}

LANDMARK_KEYS: tuple[str, ...] = (
    "crown",
    "chin",
    "eye_l",
    "eye_r",
    "mouth",
    "shoulder_l",
    "shoulder_r",
    "wrist_l",
    "wrist_r",
    "waist",
    "hem",
    "foot_l",
    "foot_r",
)

PARAM_KEYS: tuple[str, ...] = (
    "head_depth",
    "body_depth",
    "hair_depth",
    "arm_depth",
    "foot_depth",
    "chin_taper",
    "hair_ridge",
)


def _r(val: float) -> float:
    return round(float(val), 3)


def _clamp(val: float, lo: float, hi: float) -> float:
    return float(min(max(val, lo), hi))


def _row_runs(row: np.ndarray) -> list[tuple[int, int]]:
    if not row.size or not np.any(row):
        return []
    diff = np.diff(np.pad(row.astype(np.int8), (1, 1)))
    starts = np.flatnonzero(diff == 1)
    ends = np.flatnonzero(diff == -1)
    return [(int(a), int(b)) for a, b in zip(starts, ends)]


def _validate_image(image: Any) -> np.ndarray:
    arr = np.asarray(image)
    if arr.ndim != 3 or arr.shape[2] != 4:
        raise ValueError(f"Expected HxWx4 RGBA image, got shape {arr.shape}")
    if arr.dtype != np.uint8:
        raise ValueError(f"Expected uint8 RGBA image, got dtype {arr.dtype}")
    h, w = arr.shape[:2]
    if h < 16 or w < 16:
        raise ValueError(f"Image too small ({w}x{h}); minimum supported size is 16x16")
    return arr


def _extract_foreground(
    alpha: np.ndarray,
) -> tuple[list[int], np.ndarray, np.ndarray]:
    fg_any = alpha > 0
    if not np.any(fg_any):
        raise ValueError("Blank transparent image: no foreground pixels with alpha > 0")
    ys, xs = np.nonzero(fg_any)
    x0, y0, x1, y1 = int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())
    bw = x1 - x0 + 1
    bh = y1 - y0 + 1
    if bw < 12 or bh < 16 or int(fg_any.sum()) < 64:
        raise ValueError(
            f"Foreground too small ({bw}x{bh}, {int(fg_any.sum())} px) for anatomy measurement"
        )
    solid = alpha >= 128
    if int(solid.sum()) < 32:
        solid = fg_any
    labeled, count = ndimage.label(solid)
    if count > 1:
        sizes = np.bincount(labeled.ravel())
        sizes[0] = 0
        main_mask = labeled == int(np.argmax(sizes))
    else:
        main_mask = solid
    return [x0, y0, x1, y1], solid, main_mask


def _row_profile(
    mask: np.ndarray, y0: int, y1: int
) -> tuple[dict[int, list[tuple[int, int]]], np.ndarray, np.ndarray, np.ndarray]:
    h = mask.shape[0]
    left = np.full(h, -1, dtype=np.int32)
    right = np.full(h, -1, dtype=np.int32)
    width = np.zeros(h, dtype=np.int32)
    runs_by_row: dict[int, list[tuple[int, int]]] = {}
    for y in range(y0, y1 + 1):
        rs = _row_runs(mask[y])
        runs_by_row[y] = rs
        if rs:
            left[y] = rs[0][0]
            right[y] = rs[-1][1] - 1
            width[y] = right[y] - left[y] + 1
    return runs_by_row, left, right, width


def _estimate_axis(mask: np.ndarray, bounds: Sequence[int]) -> float:
    x0, y0, x1, y1 = bounds
    bh = y1 - y0 + 1
    band_top = y0 + round(0.15 * bh)
    band_bot = min(y1 + 1, y0 + round(0.85 * bh))
    _, xs = np.nonzero(mask[band_top:band_bot])
    if xs.size:
        return float(np.median(xs))
    return 0.5 * (x0 + x1)


def _detect_crown(
    runs_by_row: dict[int, list[tuple[int, int]]],
    width: np.ndarray,
    bounds: Sequence[int],
    axis_x: float,
) -> tuple[float, str, float, float]:
    x0, y0, x1, y1 = bounds
    bh = y1 - y0 + 1
    bw = x1 - x0 + 1
    upper_end = min(y1, y0 + round(0.45 * bh))
    upper_widths = width[y0 : upper_end + 1]
    nonzero_w = upper_widths[upper_widths > 0]
    ref_w = float(np.percentile(nonzero_w, 80)) if nonzero_w.size else float(bw)
    min_dome_w = max(4.0, 0.24 * ref_w)
    sustain = max(2, round(0.015 * bh))
    search_end = min(y1, y0 + round(0.22 * bh))

    def central_span(y: int) -> float:
        best = 0.0
        tol = max(3.0, 0.16 * ref_w)
        for a, b in runs_by_row.get(y, ()):
            if a <= axis_x + tol and (b - 1) >= axis_x - tol:
                best = max(best, float(b - a))
        return best

    for y in range(y0, search_end - sustain + 1):
        if all(central_span(y + k) >= min_dome_w for k in range(sustain)):
            # Step back one row if the dome edge starts smoothly above the threshold.
            cy = float(y)
            if y > y0 and central_span(y - 1) >= 0.65 * min_dome_w:
                cy = float(y - 1)
            return cy, "measured", 0.84, max(1.0, 0.015 * bh)

    return float(y0), "guessed", 0.55, max(2.0, 0.03 * bh)


def _detect_lower_skin_span(
    rgb: np.ndarray,
    luma: np.ndarray,
    solid: np.ndarray,
    bounds: Sequence[int],
    crown_y: float,
    sil_axis_x: float,
) -> dict[str, Any] | None:
    """Find the interior face skin region and its lower-span midline/color."""
    x0, y0, x1, y1 = bounds
    bw = float(x1 - x0 + 1)
    bh = float(y1 - y0 + 1)
    h, w = solid.shape

    ry0 = max(y0, math.floor(crown_y + 0.24 * bh))
    ry1 = min(y1 + 1, math.ceil(crown_y + 0.58 * bh))
    rx0, rx1 = max(0, x0), min(w, x1 + 1)
    if ry1 - ry0 < 6 or rx1 - rx0 < 8:
        return None

    roi_solid = solid[ry0:ry1, rx0:rx1]
    if int(roi_solid.sum()) < 32:
        return None
    roi_rgb = rgb[ry0:ry1, rx0:rx1]
    roi_luma = luma[ry0:ry1, rx0:rx1]
    dist_bg = ndimage.distance_transform_edt(solid)[ry0:ry1, rx0:rx1]

    gx = np.zeros_like(roi_luma)
    gy = np.zeros_like(roi_luma)
    if roi_luma.shape[1] >= 3:
        gx[:, 1:-1] = np.linalg.norm(roi_rgb[:, 2:] - roi_rgb[:, :-2], axis=2) * 0.5
    if roi_luma.shape[0] >= 3:
        gy[1:-1, :] = np.linalg.norm(roi_rgb[2:, :] - roi_rgb[:-2, :], axis=2) * 0.5
    smooth = roi_solid & (np.hypot(gx, gy) < 52.0)

    solid_luma = roi_luma[roi_solid]
    target_fy = crown_y + 0.45 * bh
    min_cw = max(6.0, 0.14 * bw)
    max_cw = max(12.0, 0.78 * bw)
    min_ch = max(4.0, 0.05 * bh)
    min_area = max(20, round(0.004 * bw * bh))
    min_dist_bg = max(3.0, 0.07 * bw)

    best_score: float | None = None
    best_comp: np.ndarray | None = None
    best_med: np.ndarray | None = None

    for q in (55, 65, 75):
        thr = float(np.percentile(solid_luma, q))
        cand = smooth & (roi_luma >= thr)
        if not np.any(cand):
            continue
        labeled, count = ndimage.label(cand)
        if count == 0:
            continue
        for idx, slc in enumerate(ndimage.find_objects(labeled), 1):
            if slc is None:
                continue
            sy, sx = slc
            cw = float(sx.stop - sx.start)
            ch = float(sy.stop - sy.start)
            if not (min_cw <= cw <= max_cw and ch >= min_ch):
                continue
            comp = labeled[sy, sx] == idx
            area = int(comp.sum())
            if area < min_area:
                continue
            max_d = float(dist_bg[sy, sx][comp].max())
            if max_d < min_dist_bg:
                continue
            comp_rgb = roi_rgb[sy, sx][comp]
            c_std = float(np.std(comp_rgb, axis=0).mean()) / 255.0
            if c_std > 0.16:
                continue
            ys_c, xs_c = np.nonzero(comp)
            cx_g = float(rx0 + sx.start + xs_c.mean())
            cy_g = float(ry0 + sy.start + ys_c.mean())
            mean_luma = float(roi_luma[sy, sx][comp].mean()) / 255.0
            score = (
                min(area / max(1.0, 0.08 * bw * bh), 1.5) * 1.1
                + min(max_d / max(bw, 1.0), 0.35) * 2.2
                + mean_luma * 0.8
                - c_std * 2.5
                - abs(cy_g - target_fy) / bh * 1.8
                - abs(cx_g - sil_axis_x) / bw * 0.55
            )
            if best_score is None or score > best_score:
                best_score = score
                full_comp = np.zeros_like(roi_solid, dtype=bool)
                full_comp[sy, sx] = comp
                best_comp = full_comp
                best_med = np.median(comp_rgb, axis=0)

    if best_comp is None or best_med is None:
        return None

    # Grow gently within the head ROI to include shaded cheek edges without leaking into hair/outlines.
    med_luma = float(0.299 * best_med[0] + 0.587 * best_med[1] + 0.114 * best_med[2])
    med_chr = best_med - med_luma
    med_chr_norm = float(np.linalg.norm(med_chr))
    rgb_d = np.linalg.norm(roi_rgb - best_med[None, None, :], axis=2)
    chr_d = np.linalg.norm((roi_rgb - roi_luma[:, :, None]) - med_chr[None, None, :], axis=2)
    chr_ok = (chr_d < max(18.0, 0.75 * med_chr_norm)) if med_chr_norm > 8.0 else True
    similar = roi_solid & (rgb_d < 36.0) & chr_ok
    grown_lbl, _ = ndimage.label(similar | best_comp)
    seed_labels = np.unique(grown_lbl[best_comp])
    seed_labels = seed_labels[seed_labels > 0]
    skin_roi = np.isin(grown_lbl, seed_labels) if seed_labels.size else best_comp

    # Compute midline from the lower half of the face skin span (below eyes and hanging bangs).
    ys_s, _xs_s = np.nonzero(skin_roi)
    if ys_s.size < min_area:
        return None
    y_min_s, y_max_s = int(ys_s.min()), int(ys_s.max())
    lower_y0 = y_min_s + round(0.42 * (y_max_s - y_min_s))
    lower_y1 = max(lower_y0, y_max_s - 1)

    row_info: list[tuple[int, float, float]] = []
    for y in range(lower_y0, lower_y1 + 1):
        xs = np.flatnonzero(skin_roi[y])
        if xs.size >= 4:
            span_w = float(xs[-1] - xs[0] + 1)
            mid_x = float(rx0 + 0.5 * (xs[0] + xs[-1]))
            row_info.append((y, mid_x, span_w))
    if len(row_info) < 2:
        row_info = []
        for y in range(y_min_s, y_max_s + 1):
            xs = np.flatnonzero(skin_roi[y])
            if xs.size >= 4:
                row_info.append((y, float(rx0 + 0.5 * (xs[0] + xs[-1])), float(xs[-1] - xs[0] + 1)))
    if not row_info:
        return None

    max_rw = max(r[2] for r in row_info)
    wide_rows = [r for r in row_info if r[2] >= 0.52 * max_rw]
    if not wide_rows:
        wide_rows = row_info

    skin_mid_x = float(np.median([r[1] for r in wide_rows]))
    skin_span_w = float(np.percentile([r[2] for r in wide_rows], 80))

    lower_mask = np.zeros_like(skin_roi, dtype=bool)
    for y, _, _ in wide_rows:
        lower_mask[y] = skin_roi[y]
    skin_rgb = np.median(roi_rgb[lower_mask], axis=0) if np.any(lower_mask) else best_med

    full_mask = np.zeros((h, w), dtype=bool)
    full_mask[ry0:ry1, rx0:rx1] = skin_roi
    return {
        "mid_x": skin_mid_x,
        "span_w": skin_span_w,
        "rgb": skin_rgb,
        "mask": full_mask,
        "y_bot": float(ry0 + y_max_s),
    }


def _detect_eyes(
    rgb: np.ndarray,
    luma: np.ndarray,
    solid: np.ndarray,
    bounds: Sequence[int],
    crown_y: float,
    axis_x: float,
    skin_info: dict[str, Any] | None = None,
) -> tuple[tuple[list[float], list[float]] | None, float, str, float]:
    x0, y0, x1, y1 = bounds
    bh = float(y1 - y0 + 1)
    bw = float(x1 - x0 + 1)
    h, w = luma.shape

    face_axis_x = float(skin_info["mid_x"]) if skin_info is not None else axis_x
    skin_rgb: np.ndarray | None = skin_info["rgb"] if skin_info is not None else None
    skin_span_w: float | None = float(skin_info["span_w"]) if skin_info is not None else None

    roi_y0 = max(0, math.floor(crown_y + 0.16 * bh))
    roi_y1 = min(h, math.ceil(crown_y + 0.62 * bh))
    roi_x0 = max(0, math.floor(face_axis_x - 0.44 * bw))
    roi_x1 = min(w, math.ceil(face_axis_x + 0.44 * bw))
    if roi_y1 - roi_y0 < 6 or roi_x1 - roi_x0 < 8:
        return None, 0.0, "guessed", max(3.0, 0.05 * bh)

    roi_solid = solid[roi_y0:roi_y1, roi_x0:roi_x1]
    if int(roi_solid.sum()) < 24:
        return None, 0.0, "guessed", max(3.0, 0.05 * bh)

    roi_luma = luma[roi_y0:roi_y1, roi_x0:roi_x1]
    roi_rgb = rgb[roi_y0:roi_y1, roi_x0:roi_x1]
    rh, rw = roi_luma.shape

    # Light skin mask inside ROI to detect light skin bordering eye islands.
    skin_mask_roi: np.ndarray | None = None
    skin_luma_ref: float | None = None
    if skin_rgb is not None:
        skin_luma_ref = float(0.299 * skin_rgb[0] + 0.587 * skin_rgb[1] + 0.114 * skin_rgb[2])
        skin_chr = skin_rgb - skin_luma_ref
        skin_chr_norm = float(np.linalg.norm(skin_chr))
        s_rgb_d = np.linalg.norm(roi_rgb - skin_rgb[None, None, :], axis=2)
        s_chr_d = np.linalg.norm((roi_rgb - roi_luma[:, :, None]) - skin_chr[None, None, :], axis=2)
        s_chr_ok = (s_chr_d < max(22.0, 0.85 * skin_chr_norm)) if skin_chr_norm > 8.0 else True
        skin_mask_roi = roi_solid & (s_rgb_d < 46.0) & s_chr_ok

    # Local background brightness to highlight dark eyelashes/pupils even under soft lighting.
    k_bg = max(5, round(0.08 * bh) | 1)
    local_bg = ndimage.percentile_filter(roi_luma, percentile=80, size=k_bg)
    darkness = np.where(roi_solid, local_bg - roi_luma, 0.0)

    solid_vals = roi_luma[roi_solid]
    luma_levels = sorted(
        {float(np.percentile(solid_vals, q)) for q in (6, 12, 20, 28, 36)}
        | {48.0, 72.0, 100.0, 130.0}
    )

    planes: list[np.ndarray] = [roi_solid & (roi_luma < lv) for lv in luma_levels]
    for d_thr in (30.0, 50.0, 75.0, 100.0):
        planes.append(roi_solid & (darkness > d_thr))

    min_cw = max(2.0, 0.022 * bh)
    max_cw = max(5.0, 0.17 * bh)
    min_ch = max(2.0, 0.018 * bh)
    max_ch = max(6.0, 0.21 * bh)
    target_ey = crown_y + 0.42 * bh

    best_score: float | None = None
    best_pair: tuple[list[float], list[float]] | None = None

    for plane in planes:
        if not np.any(plane):
            continue
        labeled, count = ndimage.label(plane)
        if count < 2:
            continue
        slices = ndimage.find_objects(labeled)
        left_cands: list[tuple[float, float, float, float, float, float, float, np.ndarray]] = []
        right_cands: list[tuple[float, float, float, float, float, float, float, np.ndarray]] = []

        for idx, slc in enumerate(slices, 1):
            if slc is None:
                continue
            sy, sx = slc
            cy0, cy1 = sy.start, sy.stop
            cx0, cx1 = sx.start, sx.stop
            cw = float(cx1 - cx0)
            ch = float(cy1 - cy0)
            if not (min_cw <= cw <= max_cw and min_ch <= ch <= max_ch):
                continue
            if cy0 <= 0 or cy1 >= rh or cx0 <= 0 or cx1 >= rw:
                continue
            if not (0.25 <= cw / ch <= 3.6):
                continue
            comp = labeled[sy, sx] == idx
            area = float(comp.sum())
            if area < 3.0 or area / (cw * ch) < 0.20:
                continue

            # Expand dark eyelash/upper-pupil downward through non-skin iris until light cheek skin.
            ey_top = cy0
            ey_bot = cy1
            if skin_mask_roi is not None:
                max_bot = min(rh, cy0 + max(int(ch), round(1.15 * cw)))
                for row_y in range(cy1, max_bot):
                    row_s = roi_solid[row_y, cx0:cx1]
                    if not np.any(row_s):
                        break
                    if float(skin_mask_roi[row_y, cx0:cx1][row_s].mean()) >= 0.55:
                        break
                    ey_bot = row_y + 1
            full_ch = float(ey_bot - ey_top)
            if full_ch > max_ch:
                continue
            aspect = cw / max(full_ch, 1.0)
            if not (0.28 <= aspect <= 3.0):
                continue

            pad = max(1, round(0.28 * max(cw, full_ch)))
            py0, py1 = max(0, ey_top - pad), min(rh, ey_bot + pad)
            px0, px1 = max(0, cx0 - pad), min(rw, cx1 + pad)
            ring_solid = roi_solid[py0:py1, px0:px1]
            # Eyes sit inside opaque face pixels, not on the outer silhouette.
            if float(ring_solid.mean()) < 0.85:
                continue

            # Check light skin bordering the lower & lower-lateral edges of the eye island
            # (robust to dark bangs hanging over the upper lid / upper bridge).
            lb_y0, lb_y1 = ey_bot, min(rh, ey_bot + max(2, pad))
            if lb_y1 <= lb_y0:
                continue
            lb_solid = roi_solid[lb_y0:lb_y1, cx0:cx1]
            if int(lb_solid.sum()) < 2:
                continue
            lash_luma = float(np.percentile(roi_luma[sy, sx][comp], 25))
            lower_luma = float(np.median(roi_luma[lb_y0:lb_y1, cx0:cx1][lb_solid]))
            contrast = (lower_luma - lash_luma) / 255.0
            if contrast < 0.14:
                continue

            if (
                skin_mask_roi is not None
                and skin_luma_ref is not None
                and skin_luma_ref > lash_luma + 28.0
            ):
                lower_skin_frac = float(skin_mask_roi[lb_y0:lb_y1, cx0:cx1][lb_solid].mean())
                if lower_skin_frac < 0.45:
                    continue
            else:
                outer_luma_mask = roi_luma[lb_y0:lb_y1, cx0:cx1][lb_solid] > lash_luma + 32.0
                lower_skin_frac = float(outer_luma_mask.mean())
                if lower_skin_frac < 0.45:
                    continue

            ys_c, xs_c = np.nonzero(comp)
            gx = float(roi_x0 + cx0 + xs_c.mean())
            if ey_bot > cy1:
                gy = float(roi_y0 + 0.5 * (ey_top + ey_bot - 1.0))
                island_rgb = roi_rgb[ey_top:ey_bot, cx0:cx1][
                    roi_solid[ey_top:ey_bot, cx0:cx1]
                ].mean(axis=0)
            else:
                gy = float(roi_y0 + cy0 + ys_c.mean())
                island_rgb = roi_rgb[sy, sx][comp].mean(axis=0)
            item = (gx, gy, area, aspect, contrast, lower_skin_frac, lash_luma, island_rgb)
            if gx < face_axis_x:
                left_cands.append(item)
            elif gx > face_axis_x:
                right_cands.append(item)

        if not left_cands or not right_cands:
            continue
        left_cands.sort(key=lambda c: -(c[4] + 0.35 * c[5]))
        right_cands.sort(key=lambda c: -(c[4] + 0.35 * c[5]))
        left_cands = left_cands[:16]
        right_cands = right_cands[:16]

        for lx, ly, la, lasp, lc, ls, llash, lrgb in left_cands:
            for rx, ry, ra, rasp, rc, rs, rlash, rrgb in right_cands:
                gap = rx - lx
                if not (0.10 * bh <= gap <= 0.36 * bh and 0.13 * bw <= gap <= 0.54 * bw):
                    continue
                if skin_span_w is not None and not (
                    0.36 * skin_span_w <= gap <= 0.94 * skin_span_w
                ):
                    continue
                if abs(ry - ly) > max(2.5, 0.13 * gap):
                    continue
                mid_x = 0.5 * (lx + rx)
                mid_y = 0.5 * (ly + ry)
                max_mid_err = 0.15 * bw
                if skin_span_w is not None:
                    max_mid_err = min(max_mid_err, max(4.0, 0.28 * skin_span_w))
                if abs(mid_x - face_axis_x) > max_mid_err:
                    continue
                area_ratio = min(la, ra) / max(la, ra)
                if area_ratio < 0.38:
                    continue
                aspect_diff = abs(math.log(lasp / rasp))
                if aspect_diff > 0.70:
                    continue
                color_diff = float(np.linalg.norm(lrgb - rrgb)) / 255.0
                if color_diff > 0.45:
                    continue

                # Lower-cheek skin bridge check below the eyes (robust to bangs between eyes).
                bx0 = max(0, round(lx + 0.16 * gap))
                bx1 = min(w, round(rx - 0.16 * gap) + 1)
                by0 = max(0, round(mid_y + 0.14 * gap))
                by1 = min(h, round(mid_y + 0.46 * gap) + 1)
                if bx1 <= bx0 or by1 <= by0:
                    continue
                b_solid = solid[by0:by1, bx0:bx1]
                if float(b_solid.mean()) < 0.85:
                    continue
                b_luma = luma[by0:by1, bx0:bx1][b_solid]
                b_rgb = rgb[by0:by1, bx0:bx1][b_solid]
                bridge_luma = float(np.percentile(b_luma, 75))
                eye_lash_luma = 0.5 * (llash + rlash)
                bridge_contrast = (bridge_luma - eye_lash_luma) / 255.0
                if bridge_contrast < 0.16:
                    continue

                # Evaluate uniformity on the bright cheek pixels in the lower bridge.
                bright_sel = b_luma >= float(np.percentile(b_luma, 35))
                b_bright_rgb = b_rgb[bright_sel] if np.any(bright_sel) else b_rgb
                bridge_std = float(np.std(b_bright_rgb, axis=0).mean()) / 255.0
                if bridge_std > 0.22:
                    continue

                skin_bridge_pen = 0.0
                if skin_rgb is not None:
                    b_skin_d = np.linalg.norm(b_rgb - skin_rgb[None, :], axis=1)
                    b_skin_frac = float((b_skin_d < 48.0).mean())
                    if b_skin_frac < 0.45:
                        continue
                    skin_bridge_pen = (1.0 - b_skin_frac) * 0.55

                gap_pen = (
                    abs(gap / skin_span_w - 0.62) * 0.75
                    if skin_span_w is not None
                    else abs(gap / bh - 0.19) * 0.9
                )

                # Lower energy is better.
                energy = (
                    abs(mid_x - face_axis_x) / max(bw, 1.0) * 1.8
                    + abs(ry - ly) / gap * 2.2
                    + abs(mid_y - target_ey) / bh * 0.55
                    + gap_pen
                    + (1.0 - area_ratio) * 0.35
                    + aspect_diff * 0.20
                    + color_diff * 0.40
                    + bridge_std * 1.2
                    + skin_bridge_pen
                    - min(lc, rc) * 0.85
                    - min(ls, rs) * 0.45
                    - min(bridge_contrast, 0.75) * 0.75
                )
                if best_score is None or energy < best_score:
                    best_score = energy
                    best_pair = ([lx, ly], [rx, ry])

    if best_pair is not None:
        conf = _clamp(0.90 - max(0.0, (best_score or 0.0) + 0.45) * 0.35, 0.65, 0.92)
        return best_pair, conf, "measured", max(1.0, 0.015 * bh)

    return None, 0.0, "guessed", max(3.0, 0.05 * bh)


def _sample_bridge_rgb(
    rgb: np.ndarray,
    luma: np.ndarray,
    solid: np.ndarray,
    eye_l: Sequence[float],
    eye_r: Sequence[float],
    skin_info: dict[str, Any] | None = None,
) -> np.ndarray:
    h, w = solid.shape
    cx = 0.5 * (eye_l[0] + eye_r[0])
    cy = 0.5 * (eye_l[1] + eye_r[1])
    gap = max(4.0, eye_r[0] - eye_l[0])
    # Sample below eye level on the lower cheek bridge to avoid hanging bangs between eyes.
    y0 = max(0, round(cy + 0.16 * gap))
    y1 = min(h, round(cy + 0.46 * gap) + 1)
    x0 = max(0, round(cx - 0.28 * gap))
    x1 = min(w, round(cx + 0.28 * gap) + 1)
    if y1 > y0 and x1 > x0:
        patch_solid = solid[y0:y1, x0:x1]
        if int(patch_solid.sum()) >= 4:
            p_rgb = rgb[y0:y1, x0:x1][patch_solid]
            p_luma = luma[y0:y1, x0:x1][patch_solid]
            bright = p_luma >= float(np.percentile(p_luma, 40))
            if np.any(bright):
                return np.median(p_rgb[bright], axis=0)
            return np.median(p_rgb, axis=0)
    if skin_info is not None:
        return np.asarray(skin_info["rgb"], dtype=np.float32)
    return np.median(rgb[solid], axis=0)


def _detect_chin_and_face(
    rgb: np.ndarray,
    alpha: np.ndarray,
    solid: np.ndarray,
    bounds: Sequence[int],
    eye_l: Sequence[float],
    eye_r: Sequence[float],
    bridge_rgb: np.ndarray,
) -> tuple[float, np.ndarray | None, str, float, float]:
    _, y0, _, y1 = bounds
    bh = float(y1 - y0 + 1)
    h, w = solid.shape
    cx = 0.5 * (eye_l[0] + eye_r[0])
    ey = 0.5 * (eye_l[1] + eye_r[1])
    gap = max(4.0, eye_r[0] - eye_l[0])

    chin_min = ey + max(3.0, 0.30 * gap)
    chin_max = min(float(y1) - 0.16 * bh, ey + max(1.65 * gap, 0.28 * bh))
    chin_prior = _clamp(ey + 0.58 * gap, chin_min, max(chin_min + 1.0, chin_max))

    # 1. Connected skin region seeded below the eye bridge (avoiding hanging bangs).
    skin_chin: float | None = None
    face_mask: np.ndarray | None = None
    dist = np.max(np.abs(rgb - bridge_rgb[None, None, :]), axis=2)
    similar = solid & (dist < 38.0)
    sx = round(_clamp(cx, 0, w - 1))
    sy_seed: int | None = None
    for y_try in range(
        round(_clamp(ey + 0.16 * gap, 0, h - 1)),
        min(h, round(chin_max) + 1),
    ):
        if similar[y_try, sx]:
            sy_seed = y_try
            break
    if sy_seed is None:
        sy_fallback = round(_clamp(ey, 0, h - 1))
        if similar[sy_fallback, sx]:
            sy_seed = sy_fallback
    if sy_seed is not None:
        labeled, _ = ndimage.label(similar)
        origin = int(labeled[sy_seed, sx])
        if origin > 0:
            face = labeled == origin
            face_mask = face
            x_lo = max(0, round(cx - 0.55 * gap))
            x_hi = min(w, round(cx + 0.55 * gap) + 1)
            if x_hi > x_lo:
                sub = face[: int(min(h, math.ceil(chin_max) + 4)), x_lo:x_hi]
                col_any = sub.any(axis=0)
                if np.any(col_any):
                    bottoms = sub.shape[0] - 1 - np.argmax(sub[::-1], axis=0)
                    cols = np.arange(x_lo, x_hi)
                    u = (cols - cx) / gap
                    center_sel = col_any & (np.abs(u) <= 0.26)
                    flank_sel = col_any & (np.abs(u) > 0.20) & (np.abs(u) <= 0.58)
                    if np.any(center_sel):
                        c_bot = float(np.median(bottoms[center_sel]))
                        # If a same-colored neck leaks downward at the midline, use cheek arc.
                        if (
                            c_bot >= chin_max
                            and int(flank_sel.sum()) >= 4
                            and float(np.max(bottoms[flank_sel])) < chin_max
                        ):
                            coef = np.polyfit(u[flank_sel], bottoms[flank_sel], 2)
                            if coef[0] < 0 and chin_min <= coef[2] <= chin_max:
                                skin_chin = float(coef[2] + 0.5)
                        elif chin_min <= c_bot <= chin_max:
                            skin_chin = c_bot + 0.5

    # 2. Transverse vertical color/alpha gradient strip through face midline.
    radius = max(1, round(0.26 * gap))
    ix = round(_clamp(cx, radius, w - 1 - radius))
    lo_y = max(1, math.floor(chin_min))
    hi_y = min(h - 2, math.ceil(chin_max))
    edge_chin: float | None = None
    edge_peak_val = 0.0
    if hi_y > lo_y and ix - radius >= 0 and ix + radius < w:
        step = max(1, round(0.045 * gap))
        ys = np.arange(lo_y, hi_y + 1)
        y_prev = np.maximum(0, ys - step)
        y_next = np.minimum(h - 1, ys + step)
        strip_rgb = rgb[:, ix - radius : ix + radius + 1]
        strip_a = alpha[:, ix - radius : ix + radius + 1].astype(np.float32)
        color_edge = np.linalg.norm(strip_rgb[y_next] - strip_rgb[y_prev], axis=2) / 380.0
        alpha_edge = np.maximum(0.0, strip_a[y_prev] - strip_a[y_next]) / 255.0
        strength = np.mean(np.maximum(color_edge, alpha_edge), axis=1)
        ref_y = skin_chin if skin_chin is not None else chin_prior
        utility = strength - np.abs(ys - ref_y) / gap * (1.2 if skin_chin is not None else 0.95)
        peak = int(np.argmax(utility))
        edge_peak_val = float(strength[peak])
        if edge_peak_val >= 0.18:
            edge_chin = float(ys[peak])

    if skin_chin is not None and edge_chin is not None:
        if abs(skin_chin - edge_chin) <= 0.25 * gap:
            return (
                0.55 * skin_chin + 0.45 * edge_chin,
                face_mask,
                "measured",
                0.88,
                max(1.0, 0.015 * bh),
            )
        return skin_chin, face_mask, "measured", 0.78, max(1.5, 0.02 * bh)
    if skin_chin is not None:
        return skin_chin, face_mask, "measured", 0.76, max(1.5, 0.022 * bh)
    if edge_chin is not None:
        return (
            edge_chin,
            face_mask,
            "measured",
            _clamp(0.55 + edge_peak_val * 0.5, 0.60, 0.82),
            max(1.5, 0.025 * bh),
        )
    return chin_prior, face_mask, "guessed", 0.42, max(2.5, 0.045 * bh)


def _detect_mouth(
    rgb: np.ndarray,
    luma: np.ndarray,
    solid: np.ndarray,
    eye_l: Sequence[float],
    eye_r: Sequence[float],
    chin_y: float,
    bridge_rgb: np.ndarray,
) -> tuple[list[float], str, float, float]:
    h, w = solid.shape
    cx = 0.5 * (eye_l[0] + eye_r[0])
    ey = 0.5 * (eye_l[1] + eye_r[1])
    gap = max(4.0, eye_r[0] - eye_l[0])
    face_h = max(3.0, chin_y - ey)
    target_my = ey + 0.65 * face_h

    # Search strictly below eye bottoms/bangs and above chin outline, tightly around midline.
    y_lo = max(0, round(ey + 0.40 * face_h))
    y_hi = min(h, round(chin_y - max(1.5, 0.14 * face_h)) + 1)
    x_lo = max(0, round(cx - 0.20 * gap))
    x_hi = min(w, round(cx + 0.20 * gap) + 1)
    if y_hi > y_lo and x_hi > x_lo:
        sub_solid = solid[y_lo:y_hi, x_lo:x_hi]
        sub_rgb = rgb[y_lo:y_hi, x_lo:x_hi]
        sub_luma = luma[y_lo:y_hi, x_lo:x_hi]
        rh, rw = sub_solid.shape
        if int(sub_solid.sum()) >= 6:
            s_luma = sub_luma[sub_solid]
            bright = s_luma >= float(np.percentile(s_luma, 40))
            local_skin = (
                np.median(sub_rgb[sub_solid][bright], axis=0) if np.any(bright) else bridge_rgb
            )
            local_skin_luma = float(
                0.299 * local_skin[0] + 0.587 * local_skin[1] + 0.114 * local_skin[2]
            )
            diff = np.linalg.norm(sub_rgb - local_skin[None, None, :], axis=2)
            dark = local_skin_luma - sub_luma
            max_area = max(4, round(0.35 * rh * rw))

            best_pt: list[float] | None = None
            best_score: float | None = None
            for d_thr, l_thr in ((28.0, 20.0), (14.0, 10.0)):
                mark = sub_solid & ((diff > d_thr) | (dark > l_thr))
                if not np.any(mark):
                    continue
                labeled, _ = ndimage.label(mark)
                for idx, slc in enumerate(ndimage.find_objects(labeled), 1):
                    if slc is None:
                        continue
                    sy, sx = slc
                    # Reject marks touching top/side ROI edges (e.g. hanging bangs or eye corners).
                    if sy.start == 0 or sx.start == 0 or sx.stop == rw:
                        continue
                    comp = labeled[sy, sx] == idx
                    area = int(comp.sum())
                    if area < 1 or area > max_area:
                        continue
                    ys, xs = np.nonzero(comp)
                    w_px = np.maximum(diff[sy, sx][comp], np.maximum(dark[sy, sx][comp], 1.0))
                    mx = float(x_lo + sx.start + np.sum(xs * w_px) / np.sum(w_px))
                    my = float(y_lo + sy.start + np.sum(ys * w_px) / np.sum(w_px))
                    if abs(mx - cx) > 0.16 * gap:
                        continue
                    strength = float(w_px.mean()) / 255.0
                    score = (
                        abs(mx - cx) / gap * 2.4
                        + abs(my - target_my) / face_h * 1.4
                        - min(strength, 0.5) * 1.2
                    )
                    if best_score is None or score < best_score:
                        best_score = score
                        best_pt = [mx, my]
                if best_pt is not None:
                    return best_pt, "measured", 0.78, max(1.0, 0.06 * face_h)

    return [cx, target_my], "guessed", 0.48, max(1.5, 0.15 * face_h)


def _detect_feet_and_hem(
    rgb: np.ndarray,
    luma: np.ndarray,
    mask: np.ndarray,
    runs_by_row: dict[int, list[tuple[int, int]]],
    bounds: Sequence[int],
    center_x: float,
    chin_y: float,
) -> tuple[list[float], list[float], list[float], float, str, float, str, float]:
    _x0, y0, _x1, y1 = bounds
    bh = float(y1 - y0 + 1)
    body_h = max(8.0, float(y1) - chin_y)
    start_y = max(round(chin_y + 0.58 * body_h), y1 - round(0.18 * bh))

    def find_pairs(row_mask: np.ndarray) -> list[tuple[int, int, int, int, int]]:
        pairs: list[tuple[int, int, int, int, int]] = []
        min_w = max(2, round(0.018 * bh))
        tol = max(1.5, 0.03 * bh)
        for y in range(start_y, y1 + 1):
            rs = [r for r in _row_runs(row_mask[y]) if r[1] - r[0] >= min_w]
            left = [r for r in rs if r[1] <= center_x + tol]
            right = [r for r in rs if r[0] >= center_x - tol]
            if not (left and right):
                continue
            (a, b), (c, d) = left[-1], right[0]
            if c <= b or (c - b) > 0.36 * bh:
                continue
            if abs(0.25 * (a + b + c + d) - center_x) > 0.14 * bh:
                continue
            if min(b - a, d - c) < 0.34 * max(b - a, d - c):
                continue
            pairs.append((y, a, b, c, d))
        return pairs

    pairs = find_pairs(mask)
    if not pairs or pairs[-1][0] < y1 - max(2.0, 0.05 * bh):
        # Try painted interior split if dark outlines touch between shoes.
        for shade in (32.0, 64.0, 96.0):
            cand = find_pairs(mask & (luma > shade))
            if len(cand) >= 2 and cand[-1][0] >= y1 - max(2.0, 0.04 * bh):
                pairs = cand
                break

    if len(pairs) >= 2 and pairs[-1][0] >= y1 - max(2.0, 0.05 * bh):
        # Keep the lowest contiguous group of paired rows (the actual feet/ankles).
        tail = [pairs[-1]]
        for row in reversed(pairs[:-1]):
            if tail[-1][0] - row[0] <= 2:
                tail.append(row)
            else:
                break
        tail.reverse()
        arr = np.array(tail, dtype=np.float64)
        sep_y = float(tail[0][0])
        fl_x = float(np.median(0.5 * (arr[:, 1] + arr[:, 2] - 1.0)))
        fr_x = float(np.median(0.5 * (arr[:, 3] + arr[:, 4] - 1.0)))
        foot_bot = float(tail[-1][0])
        foot_y = 0.5 * (sep_y + foot_bot)
        foot_h = _clamp(foot_bot - sep_y + 1.0, max(3.0, 0.04 * bh), 0.22 * bh)

        # Hem is right above foot separation.
        hem_y = _clamp(sep_y - 1.0, chin_y + 0.55 * body_h, foot_y - 1.0)
        hem_rs = runs_by_row.get(round(hem_y), [])
        hem_x = center_x
        if hem_rs:
            central = [r for r in hem_rs if r[0] <= center_x <= r[1]]
            if central:
                a, b = central[0]
                hem_x = 0.5 * (center_x + 0.5 * (a + b - 1.0))
        return (
            [fl_x, foot_y],
            [fr_x, foot_y],
            [hem_x, hem_y],
            foot_h,
            "measured",
            0.85,
            "measured",
            0.80,
        )

    # Fallback when shoes are fully merged into a single silhouette block.
    foot_h = _clamp(0.065 * bh, 3.0, 0.16 * bh)
    hem_y = _clamp(float(y1) - foot_h, chin_y + 0.65 * body_h, float(y1) - 2.0)
    foot_y = 0.5 * (hem_y + float(y1))
    bot_rs = runs_by_row.get(max(y0, y1 - 1), [])
    if bot_rs:
        span_l, span_r = bot_rs[0][0], bot_rs[-1][1] - 1
        half = _clamp(0.24 * (span_r - span_l), 0.05 * bh, 0.14 * bh)
    else:
        half = 0.07 * bh
    return (
        [center_x - half, foot_y],
        [center_x + half, foot_y],
        [center_x, hem_y],
        foot_h,
        "guessed",
        0.48,
        "guessed",
        0.46,
    )


def _detect_head_and_accent(
    rgb: np.ndarray,
    solid: np.ndarray,
    left: np.ndarray,
    right: np.ndarray,
    bounds: Sequence[int],
    crown_y: float,
    eye_y: float,
    chin_y: float,
    center_x: float,
    eye_gap: float,
    face_mask: np.ndarray | None,
) -> tuple[float, float, list[float], str, float, str]:
    x0, y0, x1, y1 = bounds
    bw = float(x1 - x0 + 1)
    head_h = max(6.0, chin_y - crown_y)

    band_y0 = max(y0, round(crown_y + 0.18 * head_h))
    band_y1 = min(y1, round(eye_y + 0.08 * head_h))
    sym_widths: list[float] = []
    l_exts: dict[int, float] = {}
    r_exts: dict[int, float] = {}
    for y in range(band_y0, band_y1 + 1):
        if left[y] >= 0 and right[y] >= 0:
            le = max(0.0, center_x - float(left[y]))
            re = max(0.0, float(right[y]) - center_x)
            l_exts[y] = le
            r_exts[y] = re
            sym_widths.append(2.0 * min(le, re))

    if sym_widths:
        head_w = float(np.percentile(sym_widths, 80))
    else:
        head_w = 2.6 * eye_gap
    head_w = _clamp(head_w, 1.8 * eye_gap, min(bw, 3.8 * eye_gap))

    # Chin taper from lower-face width relative to main head width.
    chin_taper = 0.72
    chin_taper_src = "guessed"
    if face_mask is not None:
        check_y0 = max(y0, round(eye_y + 0.35 * (chin_y - eye_y)))
        check_y1 = min(y1, round(chin_y - 0.10 * (chin_y - eye_y)))
        fw_list = []
        for y in range(check_y0, check_y1 + 1):
            xs = np.flatnonzero(face_mask[y])
            if xs.size >= 4:
                fw_list.append(float(xs[-1] - xs[0] + 1))
        if fw_list:
            lower_w = float(np.median(fw_list))
            chin_taper = _clamp(lower_w / max(head_w, 1.0), 0.52, 0.88)
            chin_taper_src = "measured"

    # Asymmetric temple accent: check one-sided excess protrusion in upper head band.
    acc_y0 = max(y0, round(crown_y + 0.08 * head_h))
    acc_y1 = min(y1, round(eye_y + 0.05 * head_h))
    excess_thr = max(3.0, 0.055 * head_w)
    right_pts: list[tuple[int, int]] = []
    left_pts: list[tuple[int, int]] = []
    for y in range(acc_y0, acc_y1 + 1):
        if y not in l_exts:
            continue
        le, re = l_exts[y], r_exts[y]
        if re - le >= excess_thr:
            x_cut = round(center_x + le)
            xs = np.flatnonzero(solid[y, x_cut : x1 + 1])
            for dx in xs:
                right_pts.append((x_cut + int(dx), y))
        elif le - re >= excess_thr:
            x_cut = round(center_x - re)
            xs = np.flatnonzero(solid[y, x0 : x_cut + 1])
            for dx in xs:
                left_pts.append((x0 + int(dx), y))

    min_accent_px = max(8, round(0.004 * head_w * head_h))
    if len(right_pts) >= min_accent_px or len(left_pts) >= min_accent_px:
        pts = right_pts if len(right_pts) >= len(left_pts) else left_pts
        arr = np.asarray(pts, dtype=np.float64)
        ax, ay = float(arr[:, 0].mean()), float(arr[:, 1].mean())
        return head_w, chin_taper, [ax, ay], "measured", 0.78, chin_taper_src

    # Secondary cue: color asymmetry on upper head flanks (vectorized).
    _h, w = solid.shape
    dx_lo = max(1, round(0.28 * head_w))
    dx_hi = max(dx_lo + 1, round(0.56 * head_w))
    dxs = np.arange(dx_lo, dx_hi)
    xl = np.rint(center_x - dxs).astype(np.int32)
    xr = np.rint(center_x + dxs).astype(np.int32)
    in_bounds = (xl >= 0) & (xl < w) & (xr >= 0) & (xr < w)
    if acc_y1 >= acc_y0 and np.any(in_bounds):
        xl_v, xr_v = xl[in_bounds], xr[in_bounds]
        ys_band = np.arange(acc_y0, acc_y1 + 1)
        both = solid[ys_band[:, None], xl_v[None, :]] & solid[ys_band[:, None], xr_v[None, :]]
        rgb_l = rgb[ys_band[:, None], xl_v[None, :]]
        rgb_r = rgb[ys_band[:, None], xr_v[None, :]]
        diff = np.linalg.norm(rgb_r - rgb_l, axis=2)
        c_l = rgb_l.max(axis=2) - rgb_l.min(axis=2)
        c_r = rgb_r.max(axis=2) - rgb_r.min(axis=2)
        mask_r = both & (diff > 65.0) & (c_r > c_l + 15.0)
        mask_l = both & (diff > 65.0) & (c_l > c_r + 15.0)
        cnt_r, cnt_l = int(mask_r.sum()), int(mask_l.sum())
        if cnt_r >= min_accent_px or cnt_l >= min_accent_px:
            if cnt_r >= cnt_l:
                ry, rx_i = np.nonzero(mask_r)
                return (
                    head_w,
                    chin_taper,
                    [float(xr_v[rx_i].mean()), float(ys_band[ry].mean())],
                    "measured",
                    0.62,
                    chin_taper_src,
                )
            ly, lx_i = np.nonzero(mask_l)
            return (
                head_w,
                chin_taper,
                [float(xl_v[lx_i].mean()), float(ys_band[ly].mean())],
                "measured",
                0.62,
                chin_taper_src,
            )

    # Default temple placement when symmetric.
    ax = _clamp(center_x + 0.42 * head_w, float(x0), float(x1))
    ay = crown_y + 0.58 * (eye_y - crown_y)
    return head_w, chin_taper, [ax, ay], "guessed", 0.30, chin_taper_src


def _detect_torso_and_arms(
    rgb: np.ndarray,
    luma: np.ndarray,
    solid: np.ndarray,
    bounds: Sequence[int],
    crown_y: float,
    eye_y: float,
    chin_y: float,
    hem_y: float,
    center_x: float,
    eye_gap: float,
    head_w: float,
    bridge_rgb: np.ndarray,
) -> tuple[
    list[float],
    list[float],
    list[float],
    list[float],
    list[float],
    float,
    str,
    float,
    str,
    float,
    str,
    float,
    str,
    float,
]:
    x0, _y0, x1, _y1 = bounds
    h, w = solid.shape
    torso_h = max(8.0, hem_y - chin_y)

    # Sample upper hair cap color to distinguish descending lateral hair from torso/arms.
    cap_y0 = max(0, round(crown_y + 0.08 * (eye_y - crown_y)))
    cap_y1 = max(cap_y0 + 1, round(crown_y + 0.55 * (eye_y - crown_y)))
    cap_x0 = max(0, round(center_x - 0.32 * head_w))
    cap_x1 = min(w, round(center_x + 0.32 * head_w))
    cap_solid = solid[cap_y0:cap_y1, cap_x0:cap_x1]
    hair_rgb = (
        np.median(rgb[cap_y0:cap_y1, cap_x0:cap_x1][cap_solid], axis=0)
        if np.any(cap_solid)
        else None
    )

    sh_y = _clamp(chin_y + 0.16 * torso_h, chin_y + 2.0, hem_y - 3.0)
    waist_y = _clamp(chin_y + 0.46 * torso_h, sh_y + 2.0, hem_y - 2.0)

    # Measure non-hair central body half-widths across torso rows.
    def body_span_at(y: int, max_half: float) -> tuple[int, int] | None:
        if not (0 <= y < h):
            return None
        row_s = solid[y]
        if hair_rgb is not None:
            not_hair = np.linalg.norm(rgb[y] - hair_rgb[None, :], axis=1) > 36.0
        else:
            not_hair = np.ones(w, dtype=bool)
        lo_x = max(0, round(center_x - max_half))
        hi_x = min(w, round(center_x + max_half) + 1)
        rs = _row_runs(row_s[lo_x:hi_x] & not_hair[lo_x:hi_x])
        if not rs:
            rs = _row_runs(row_s[lo_x:hi_x])
        for a, b in rs:
            ga, gb = lo_x + a, lo_x + b - 1
            if ga <= center_x <= gb:
                return ga, gb
        return None

    sh_spans: list[tuple[int, int]] = []
    for dy in (-2, -1, 0, 1, 2):
        sp = body_span_at(round(sh_y) + dy, 0.95 * eye_gap)
        if sp is not None:
            sh_spans.append(sp)

    if sh_spans:
        sh_lx = float(np.median([s[0] for s in sh_spans]))
        sh_rx = float(np.median([s[1] for s in sh_spans]))
        sh_half = _clamp(0.5 * (sh_rx - sh_lx), 0.38 * eye_gap, 0.72 * eye_gap)
        sh_cx = _clamp(0.5 * (sh_lx + sh_rx), center_x - 0.12 * eye_gap, center_x + 0.12 * eye_gap)
        shoulder_l = [sh_cx - sh_half, sh_y]
        shoulder_r = [sh_cx + sh_half, sh_y]
        sh_src, sh_conf = "measured", 0.72
    else:
        sh_half = 0.50 * eye_gap
        shoulder_l = [center_x - sh_half, sh_y]
        shoulder_r = [center_x + sh_half, sh_y]
        sh_src, sh_conf = "guessed", 0.45

    # Torso width and waist center.
    torso_widths: list[float] = []
    waist_centers: list[float] = []
    for frac in (0.25, 0.38, 0.50, 0.62, 0.72):
        sp = body_span_at(round(chin_y + frac * torso_h), 1.15 * eye_gap)
        if sp is not None:
            torso_widths.append(float(sp[1] - sp[0] + 1))
            if 0.35 <= frac <= 0.60:
                waist_centers.append(0.5 * (sp[0] + sp[1]))
    if torso_widths:
        torso_w = _clamp(float(np.median(torso_widths)), 0.90 * eye_gap, 2.20 * eye_gap)
    else:
        torso_w = 1.40 * eye_gap
    if waist_centers:
        waist_x = _clamp(
            float(np.median(waist_centers)), center_x - 0.15 * eye_gap, center_x + 0.15 * eye_gap
        )
        waist_src, waist_conf = "measured", 0.70
    else:
        waist_x = center_x
        waist_src, waist_conf = "guessed", 0.45
    waist = [waist_x, waist_y]

    # Wrists / hands: bilateral elbow-to-wrist detection using skin color + chromaticity,
    # rejecting central apron/hem components and pairing left/right hands jointly.
    wy_lo = max(0, round(sh_y + 0.14 * torso_h))
    wy_hi = min(h, round(hem_y - 0.22 * torso_h) + 1)
    if wy_hi <= wy_lo + 2:
        wy_hi = min(h, round(hem_y - 0.08 * torso_h) + 1)
    target_wy = sh_y + 0.40 * torso_h
    min_dx = max(0.55 * eye_gap, sh_half * 0.90)
    max_dx = 1.65 * eye_gap

    def arm_support(shoulder: Sequence[float], gx: float, gy: float) -> float:
        hits = 0
        total = 6
        for k in range(1, total + 1):
            t = k / float(total + 1)
            px = round(_clamp(shoulder[0] + t * (gx - shoulder[0]), 0, w - 1))
            py = round(_clamp(shoulder[1] + t * (gy - shoulder[1]), 0, h - 1))
            if solid[py, px] and (
                hair_rgb is None or float(np.linalg.norm(rgb[py, px] - hair_rgb)) > 32.0
            ):
                hits += 1
        return hits / float(total)

    left_skin: list[tuple[float, float, int, np.ndarray, float, float]] = []
    right_skin: list[tuple[float, float, int, np.ndarray, float, float]] = []
    left_cuff: list[tuple[float, float, float, np.ndarray, float, float, float]] = []
    right_cuff: list[tuple[float, float, float, np.ndarray, float, float, float]] = []
    left_sleeve: list[tuple[float, float, float]] = []
    right_sleeve: list[tuple[float, float, float]] = []

    if wy_hi > wy_lo:
        band_x0 = max(0, x0)
        band_x1 = min(w, x1 + 1)
        band_s = solid[wy_lo:wy_hi, band_x0:band_x1]
        band_rgb = rgb[wy_lo:wy_hi, band_x0:band_x1]
        band_luma = luma[wy_lo:wy_hi, band_x0:band_x1]

        skin_luma = float(0.299 * bridge_rgb[0] + 0.587 * bridge_rgb[1] + 0.114 * bridge_rgb[2])
        skin_chr = bridge_rgb - skin_luma
        skin_chr_norm = float(np.linalg.norm(skin_chr))
        rgb_d = np.linalg.norm(band_rgb - bridge_rgb[None, None, :], axis=2)
        chr_d = np.linalg.norm((band_rgb - band_luma[:, :, None]) - skin_chr[None, None, :], axis=2)
        chr_ok = (chr_d < max(16.0, 0.65 * skin_chr_norm)) if skin_chr_norm > 8.0 else True
        skin_band = band_s & (rgb_d < 38.0) & chr_ok

        max_hand_area = max(36, round(0.06 * torso_h * eye_gap))
        max_hand_w = max(5.0, 0.55 * eye_gap)
        max_hand_h = max(5.0, 0.40 * torso_h)
        center_excl = 0.18 * eye_gap

        if int(skin_band.sum()) >= 2:
            labeled, _ = ndimage.label(skin_band)
            for idx, slc in enumerate(ndimage.find_objects(labeled), 1):
                if slc is None:
                    continue
                sy, sx = slc
                gx0 = float(band_x0 + sx.start)
                gx1 = float(band_x0 + sx.stop - 1)
                # Exclude central components that cross/touch the torso midline (apron/collar/hem).
                if gx0 <= center_x + center_excl and gx1 >= center_x - center_excl:
                    continue
                cw = float(sx.stop - sx.start)
                ch = float(sy.stop - sy.start)
                if cw > max_hand_w or ch > max_hand_h:
                    continue
                comp = labeled[sy, sx] == idx
                area = int(comp.sum())
                if area < 2 or area > max_hand_area:
                    continue
                ys_c, xs_c = np.nonzero(comp)
                gx = float(band_x0 + sx.start + xs_c.mean())
                gy = float(wy_lo + sy.start + ys_c.mean())
                dx = abs(gx - center_x)
                if not (min_dx <= dx <= max_dx):
                    continue
                mean_rgb = band_rgb[sy, sx][comp].mean(axis=0)
                skin_err = float(np.linalg.norm(mean_rgb - bridge_rgb)) / 255.0
                if gx < center_x:
                    sup = arm_support(shoulder_l, gx, gy)
                    left_skin.append((gx, gy, area, mean_rgb, skin_err, sup))
                else:
                    sup = arm_support(shoulder_r, gx, gy)
                    right_skin.append((gx, gy, area, mean_rgb, skin_err, sup))

        # Secondary bright low-chroma cuff/glove candidates (prior to sleeve-tip fallback).
        sh_to_hem = max(4.0, hem_y - sh_y)
        cy_lo = max(0, round(sh_y + 0.25 * sh_to_hem))
        cy_hi = min(h, round(sh_y + 0.58 * sh_to_hem) + 1)
        if cy_hi > cy_lo + 1 and band_x1 > band_x0:
            cuff_s = solid[cy_lo:cy_hi, band_x0:band_x1]
            cuff_rgb = rgb[cy_lo:cy_hi, band_x0:band_x1]
            cuff_luma = luma[cy_lo:cy_hi, band_x0:band_x1]
            cuff_nh = (
                np.linalg.norm(cuff_rgb - hair_rgb[None, None, :], axis=2) > 36.0
                if hair_rgb is not None
                else np.ones_like(cuff_s)
            )
            cuff_valid = cuff_s & cuff_nh
            xs_band = np.arange(band_x0, band_x1, dtype=np.float32)
            dx_band = np.abs(xs_band - float(center_x))
            flank_mask = cuff_valid & ((dx_band >= min_dx * 0.75) & (dx_band <= max_dx))[None, :]
            if int(flank_mask.sum()) >= 8:
                flank_vals = cuff_luma[flank_mask]
                sleeve_luma = float(np.percentile(flank_vals, 45))
                flank_hi = float(np.percentile(flank_vals, 92))

                ay_lo = max(0, round(sh_y + 0.15 * sh_to_hem))
                ay_hi = min(h, round(hem_y) + 1)
                ax_lo = max(0, round(center_x - max(sh_half, 0.55 * eye_gap)))
                ax_hi = min(w, round(center_x + max(sh_half, 0.55 * eye_gap)) + 1)
                apron_luma = flank_hi
                if ay_hi > ay_lo and ax_hi > ax_lo:
                    ap_s = solid[ay_lo:ay_hi, ax_lo:ax_hi]
                    ap_rgb = rgb[ay_lo:ay_hi, ax_lo:ax_hi]
                    ap_luma = luma[ay_lo:ay_hi, ax_lo:ax_hi]
                    ap_nh = (
                        np.linalg.norm(ap_rgb - hair_rgb[None, None, :], axis=2) > 36.0
                        if hair_rgb is not None
                        else np.ones_like(ap_s)
                    )
                    ap_valid = ap_s & ap_nh
                    ap_spread = ap_rgb.max(axis=2) - ap_rgb.min(axis=2)
                    ap_low_c = ap_valid & (ap_spread <= 48.0)
                    if int(ap_low_c.sum()) >= 12:
                        apron_luma = float(np.percentile(ap_luma[ap_low_c], 85))
                    elif int(ap_valid.sum()) >= 12:
                        apron_luma = float(np.percentile(ap_luma[ap_valid], 85))

                ref_bright = max(apron_luma, flank_hi)
                if ref_bright - sleeve_luma >= 35.0:
                    cuff_spread = cuff_rgb.max(axis=2) - cuff_rgb.min(axis=2)
                    low_chroma = (cuff_spread <= 48.0) & (
                        cuff_spread <= 0.28 * np.maximum(cuff_luma, 1.0)
                    )
                    thr_hi = max(sleeve_luma + 55.0, 0.80 * ref_bright)
                    thr_lo = max(sleeve_luma + 40.0, 0.70 * ref_bright)
                    cuff_thrs = [thr_hi] if abs(thr_hi - thr_lo) < 8.0 else [thr_hi, thr_lo]

                    max_cuff_area = max(36, round(0.08 * torso_h * eye_gap))
                    max_cuff_w = max(5.0, 0.45 * eye_gap)
                    max_cuff_h = max(5.0, 0.32 * torso_h)
                    pad = max(2, round(0.06 * torso_h))

                    for thr in cuff_thrs:
                        cuff_mask = cuff_valid & low_chroma & (cuff_luma >= thr)
                        if int(cuff_mask.sum()) < 2:
                            continue
                        labeled, _ = ndimage.label(cuff_mask)
                        for idx, slc in enumerate(ndimage.find_objects(labeled), 1):
                            if slc is None:
                                continue
                            sy, sx = slc
                            gx0 = float(band_x0 + sx.start)
                            gx1 = float(band_x0 + sx.stop - 1)
                            if gx0 <= center_x + center_excl and gx1 >= center_x - center_excl:
                                continue
                            cw = float(sx.stop - sx.start)
                            ch = float(sy.stop - sy.start)
                            if cw > max_cuff_w or ch > max_cuff_h:
                                continue
                            comp = labeled[sy, sx] == idx
                            area = int(comp.sum())
                            if area < 2 or area > max_cuff_area:
                                continue
                            ys_c, xs_c = np.nonzero(comp)
                            gx = float(band_x0 + sx.start + xs_c.mean())
                            gy = float(cy_lo + sy.start + ys_c.mean())
                            dx = abs(gx - center_x)
                            if not (min_dx <= dx <= max_dx):
                                continue
                            shoulder = shoulder_l if gx < center_x else shoulder_r
                            arm_len = math.hypot(gx - shoulder[0], gy - shoulder[1]) / torso_h
                            if not (0.35 <= arm_len <= 0.70):
                                continue

                            gy0_p = max(0, cy_lo + sy.start - pad)
                            gy1_p = min(h, cy_lo + sy.stop + pad)
                            gx0_p = max(0, band_x0 + sx.start - pad)
                            gx1_p = min(w, band_x0 + sx.stop + pad)
                            loc_s = solid[gy0_p:gy1_p, gx0_p:gx1_p]
                            loc_rgb = rgb[gy0_p:gy1_p, gx0_p:gx1_p]
                            loc_luma = luma[gy0_p:gy1_p, gx0_p:gx1_p]
                            loc_nh = (
                                np.linalg.norm(loc_rgb - hair_rgb[None, None, :], axis=2) > 36.0
                                if hair_rgb is not None
                                else np.ones_like(loc_s)
                            )
                            comp_in_loc = np.zeros_like(loc_s, dtype=bool)
                            oy = cy_lo + sy.start - gy0_p
                            ox = band_x0 + sx.start - gx0_p
                            comp_in_loc[
                                oy : oy + (sy.stop - sy.start), ox : ox + (sx.stop - sx.start)
                            ] = comp
                            ring = (
                                ndimage.binary_dilation(comp_in_loc, iterations=pad)
                                & (~comp_in_loc)
                                & loc_s
                                & loc_nh
                                & (loc_luma < thr)
                            )
                            if int(ring.sum()) < 2:
                                continue
                            comp_luma = float(cuff_luma[sy, sx][comp].mean())
                            local_con = (comp_luma - float(np.median(loc_luma[ring]))) / 255.0
                            if local_con < 0.10:
                                continue
                            sup = arm_support(shoulder, gx, gy)
                            if sup < 0.30:
                                continue
                            mean_rgb = cuff_rgb[sy, sx][comp].mean(axis=0)
                            mean_spread = float(cuff_spread[sy, sx][comp].mean())
                            cand = (gx, gy, arm_len, mean_rgb, mean_spread, local_con, sup)
                            if gx < center_x:
                                left_cuff.append(cand)
                            else:
                                right_cuff.append(cand)

        # Tertiary non-hair outer sleeve-tip candidates per flank (for gloved/long-sleeved figures).
        for side, dest, shoulder in ((-1, left_sleeve, shoulder_l), (1, right_sleeve, shoulder_r)):
            if side < 0:
                hx0 = max(x0, round(center_x - max_dx))
                hx1 = min(w, round(center_x - min_dx) + 1)
            else:
                hx0 = max(0, round(center_x + min_dx))
                hx1 = min(x1 + 1, round(center_x + max_dx) + 1)
            if hx1 <= hx0:
                continue
            sub_s = solid[wy_lo:wy_hi, hx0:hx1]
            if hair_rgb is not None:
                sub_nh = sub_s & (
                    np.linalg.norm(rgb[wy_lo:wy_hi, hx0:hx1] - hair_rgb[None, None, :], axis=2)
                    > 36.0
                )
            else:
                sub_nh = sub_s
            if int(sub_nh.sum()) >= 6:
                ys_n, xs_n = np.nonzero(sub_nh)
                q_x = float(np.percentile(xs_n, 20 if side < 0 else 80))
                sel = (xs_n <= q_x + 2.0) if side < 0 else (xs_n >= q_x - 2.0)
                gx = float(hx0 + xs_n[sel].mean())
                gy = float(wy_lo + ys_n[sel].mean())
                dest.append((gx, gy, arm_support(shoulder, gx, gy)))

    wl: list[float] | None = None
    wr: list[float] | None = None
    wl_src, wl_conf = "guessed", 0.40
    wr_src, wr_conf = "guessed", 0.40

    if left_skin and right_skin:
        best_e: float | None = None
        best_pair_w: tuple[list[float], list[float]] | None = None
        for lx, ly, _, lrgb, lerr, lsup in left_skin:
            for rx, ry, _, rrgb, rerr, rsup in right_skin:
                if abs(ly - ry) > max(4.0, 0.35 * torso_h):
                    continue
                l_len = math.hypot(lx - shoulder_l[0], ly - shoulder_l[1]) / torso_h
                r_len = math.hypot(rx - shoulder_r[0], ry - shoulder_r[1]) / torso_h
                len_pen = (
                    max(0.0, 0.25 - l_len)
                    + max(0.0, l_len - 0.90)
                    + max(0.0, 0.25 - r_len)
                    + max(0.0, r_len - 0.90)
                ) * 2.0
                energy = (
                    abs(ly - ry) / torso_h * 3.0
                    + abs((center_x - lx) - (rx - center_x)) / eye_gap * 1.4
                    + (abs(ly - target_wy) + abs(ry - target_wy)) / (2.0 * torso_h) * 1.2
                    + float(np.linalg.norm(lrgb - rrgb)) / 255.0 * 1.5
                    + 0.5 * (lerr + rerr) * 1.5
                    + len_pen
                    + (2.0 - lsup - rsup) * 0.8
                )
                if best_e is None or energy < best_e:
                    best_e = energy
                    best_pair_w = ([lx, ly], [rx, ry])
        if best_pair_w is not None:
            wl, wr = best_pair_w
            wl_src, wl_conf = "measured", 0.84
            wr_src, wr_conf = "measured", 0.84

    if wl is None and left_skin:
        best_l = min(
            left_skin,
            key=lambda c: abs(c[1] - target_wy) / torso_h * 1.6 + c[4] * 1.5 + (1.0 - c[5]),
        )
        wl, wl_src, wl_conf = [best_l[0], best_l[1]], "measured", 0.74
    if wr is None and right_skin:
        best_r = min(
            right_skin,
            key=lambda c: abs(c[1] - target_wy) / torso_h * 1.6 + c[4] * 1.5 + (1.0 - c[5]),
        )
        wr, wr_src, wr_conf = [best_r[0], best_r[1]], "measured", 0.74

    if wl is None and wr is None and left_cuff and right_cuff:
        best_ce: float | None = None
        best_pair_c: tuple[list[float], list[float]] | None = None
        for lx, ly, l_len, lrgb, lspr, lcon, lsup in left_cuff:
            for rx, ry, r_len, rrgb, rspr, rcon, rsup in right_cuff:
                if abs(ly - ry) > max(4.0, 0.25 * torso_h):
                    continue
                energy = (
                    abs(ly - ry) / torso_h * 3.0
                    + abs((center_x - lx) - (rx - center_x)) / eye_gap * 2.2
                    + (abs(l_len - 0.50) + abs(r_len - 0.50)) * 2.2
                    + float(np.linalg.norm(lrgb - rrgb)) / 255.0 * 1.4
                    + 0.5 * (lspr + rspr) / 255.0 * 0.8
                    + (2.0 - lsup - rsup) * 0.9
                    - min(lcon, rcon) * 0.8
                )
                if best_ce is None or energy < best_ce:
                    best_ce = energy
                    best_pair_c = ([lx, ly], [rx, ry])
        if best_pair_c is not None:
            wl, wr = best_pair_c
            wl_src, wl_conf = "measured", 0.74
            wr_src, wr_conf = "measured", 0.74

    if wl is None and left_cuff:
        ref_y = wr[1] if wr is not None else target_wy
        ref_dx = (wr[0] - center_x) if wr is not None else None
        best_lc = min(
            left_cuff,
            key=lambda c: (
                abs(c[2] - 0.50) * 2.2
                + abs(c[1] - ref_y) / torso_h * 1.6
                + (abs((center_x - c[0]) - ref_dx) / eye_gap * 1.4 if ref_dx is not None else 0.0)
                + c[4] / 255.0 * 0.6
                + (1.0 - c[6]) * 0.9
                - c[5] * 0.6
            ),
        )
        wl, wl_src, wl_conf = [best_lc[0], best_lc[1]], "measured", 0.68
    if wr is None and right_cuff:
        ref_y = wl[1] if wl is not None else target_wy
        ref_dx = (center_x - wl[0]) if wl is not None else None
        best_rc = min(
            right_cuff,
            key=lambda c: (
                abs(c[2] - 0.50) * 2.2
                + abs(c[1] - ref_y) / torso_h * 1.6
                + (abs((c[0] - center_x) - ref_dx) / eye_gap * 1.4 if ref_dx is not None else 0.0)
                + c[4] / 255.0 * 0.6
                + (1.0 - c[6]) * 0.9
                - c[5] * 0.6
            ),
        )
        wr, wr_src, wr_conf = [best_rc[0], best_rc[1]], "measured", 0.68

    if wl is None and left_sleeve:
        ref_y = wr[1] if wr is not None else target_wy
        best_ls = min(left_sleeve, key=lambda c: abs(c[1] - ref_y) / torso_h + (1.0 - c[2]))
        wl, wl_src, wl_conf = [best_ls[0], best_ls[1]], "measured", 0.60
    if wr is None and right_sleeve:
        ref_y = wl[1] if wl is not None else target_wy
        best_rs = min(right_sleeve, key=lambda c: abs(c[1] - ref_y) / torso_h + (1.0 - c[2]))
        wr, wr_src, wr_conf = [best_rs[0], best_rs[1]], "measured", 0.60

    default_wy = chin_y + 0.50 * torso_h
    if wl is None:
        if wr is not None:
            wl = [_clamp(2.0 * center_x - wr[0], float(x0), shoulder_l[0] - 2.0), wr[1]]
        else:
            wl = [
                _clamp(shoulder_l[0] - 0.45 * eye_gap, float(x0), shoulder_l[0] - 2.0),
                default_wy,
            ]
    if wr is None:
        if wl is not None:
            wr = [_clamp(2.0 * center_x - wl[0], shoulder_r[0] + 2.0, float(x1)), wl[1]]
        else:
            wr = [
                _clamp(shoulder_r[0] + 0.45 * eye_gap, shoulder_r[0] + 2.0, float(x1)),
                default_wy,
            ]

    return (
        shoulder_l,
        shoulder_r,
        wl,
        wr,
        waist,
        torso_w,
        sh_src,
        sh_conf,
        wl_src,
        wl_conf,
        wr_src,
        wr_conf,
        waist_src,
        waist_conf,
    )


def _parse_guide(
    guide: dict[str, Any] | None,
) -> tuple[dict[str, list[float]], dict[str, float], dict[str, list[list[float]]]]:
    if guide is None:
        return {}, {}, {}
    if not isinstance(guide, dict):
        raise TypeError("guide must be a dict or None")

    lm_out: dict[str, list[float]] = {}
    raw_lm = guide.get("landmarks")
    if raw_lm is not None:
        if not isinstance(raw_lm, dict):
            raise TypeError("guide['landmarks'] must be a dict")
        for key, val in raw_lm.items():
            if not isinstance(key, str) or not isinstance(val, (list, tuple)):
                raise TypeError(f"Invalid guide landmark for {key!r}")
            if len(val) != 2:
                raise ValueError(f"Invalid guide landmark for {key!r}")
            x, y = float(val[0]), float(val[1])
            if not (math.isfinite(x) and math.isfinite(y)):
                raise ValueError(f"Non-finite guide landmark for {key!r}")
            lm_out[key] = [x, y]

    params_out: dict[str, float] = {}
    raw_params = guide.get("params")
    if raw_params is not None:
        if not isinstance(raw_params, dict):
            raise TypeError("guide['params'] must be a dict")
        for key, val in raw_params.items():
            if not isinstance(key, str):
                raise TypeError(f"Invalid guide param key {key!r}")
            fval = float(val)
            if not math.isfinite(fval):
                raise ValueError(f"Non-finite guide param for {key!r}")
            params_out[key] = fval

    guides_out: dict[str, list[list[float]]] = {}
    raw_guides = guide.get("guides")
    if raw_guides is not None:
        if not isinstance(raw_guides, dict):
            raise TypeError("guide['guides'] must be a dict")
        for part, poly in raw_guides.items():
            if not isinstance(part, str) or not isinstance(poly, (list, tuple)):
                raise TypeError(f"Invalid guide polygon for {part!r}")
            if len(poly) < 3:
                raise ValueError(f"Invalid guide polygon for {part!r}")
            pts: list[list[float]] = []
            for pt in poly:
                if not isinstance(pt, (list, tuple)):
                    raise TypeError(f"Invalid polygon point for {part!r}")
                if len(pt) != 2:
                    raise ValueError(f"Invalid polygon point for {part!r}")
                px, py = float(pt[0]), float(pt[1])
                if not (math.isfinite(px) and math.isfinite(py)):
                    raise ValueError(f"Non-finite polygon point for {part!r}")
                pts.append([_r(px), _r(py)])
            guides_out[part] = pts

    return lm_out, params_out, guides_out


def _normalize_skeleton(
    lm: dict[str, list[float]],
    guided_keys: set,
    bounds: Sequence[int],
    w: int,
    h: int,
) -> None:
    _x0, y0, _x1, y1 = bounds
    bh = float(y1 - y0 + 1)

    # Ensure screen-left ordering for non-guided pairs.
    for left_k, right_k in (
        ("eye_l", "eye_r"),
        ("shoulder_l", "shoulder_r"),
        ("wrist_l", "wrist_r"),
        ("foot_l", "foot_r"),
    ):
        if left_k not in guided_keys and right_k not in guided_keys:
            if lm[left_k][0] > lm[right_k][0]:
                lm[left_k], lm[right_k] = lm[right_k], lm[left_k]
            if lm[right_k][0] - lm[left_k][0] < 2.0:
                mid = 0.5 * (lm[left_k][0] + lm[right_k][0])
                lm[left_k][0] = mid - 1.0
                lm[right_k][0] = mid + 1.0

    # Enforce vertical anatomical ordering for non-guided landmarks.
    eye_y = 0.5 * (lm["eye_l"][1] + lm["eye_r"][1])
    if "crown" not in guided_keys:
        lm["crown"][1] = min(lm["crown"][1], eye_y - max(4.0, 0.12 * bh))
    if "chin" not in guided_keys:
        lm["chin"][1] = _clamp(
            lm["chin"][1],
            eye_y + max(3.0, 0.05 * bh),
            float(y1) - max(6.0, 0.15 * bh),
        )
    if "mouth" not in guided_keys:
        lm["mouth"][1] = _clamp(
            lm["mouth"][1],
            eye_y + 1.0,
            lm["chin"][1] - 1.0,
        )
    chin_y = lm["chin"][1]
    if "hem" not in guided_keys:
        lm["hem"][1] = _clamp(lm["hem"][1], chin_y + max(4.0, 0.10 * bh), float(y1) - 1.0)
    hem_y = lm["hem"][1]
    for sk in ("shoulder_l", "shoulder_r"):
        if sk not in guided_keys:
            lm[sk][1] = _clamp(lm[sk][1], chin_y + 1.0, hem_y - 2.0)
    sh_y = 0.5 * (lm["shoulder_l"][1] + lm["shoulder_r"][1])
    if "waist" not in guided_keys:
        lm["waist"][1] = _clamp(lm["waist"][1], sh_y + 1.0, hem_y - 1.0)
    for fk in ("foot_l", "foot_r"):
        if fk not in guided_keys:
            lm[fk][1] = _clamp(lm[fk][1], hem_y, float(y1))

    # Clamp all landmarks to image coordinates.
    for key in LANDMARK_KEYS:
        lm[key][0] = _clamp(lm[key][0], 0.0, float(w - 1))
        lm[key][1] = _clamp(lm[key][1], 0.0, float(h - 1))


def measure(image: np.ndarray, guide: dict[str, Any] | None = None) -> dict[str, Any]:
    """Measure frontal chibi silhouette, landmarks, depth params, and part pivots."""
    rgba = _validate_image(image)
    h, w = rgba.shape[:2]
    alpha = rgba[:, :, 3]
    rgb = rgba[:, :, :3].astype(np.float32)
    luma = 0.299 * rgb[:, :, 0] + 0.587 * rgb[:, :, 1] + 0.114 * rgb[:, :, 2]

    bounds, solid, main_mask = _extract_foreground(alpha)
    x0, y0, x1, y1 = bounds
    bh = float(y1 - y0 + 1)

    guide_lm, guide_params, guide_polys = _parse_guide(guide)
    guided_keys = set(guide_lm.keys())

    runs_by_row, row_left, row_right, row_width = _row_profile(main_mask, y0, y1)
    axis_x = _estimate_axis(main_mask, bounds)

    # 1. Crown & lower face skin span midline.
    crown_y, crown_src, crown_conf, crown_unc = _detect_crown(
        runs_by_row, row_width, bounds, axis_x
    )
    if "crown" in guide_lm:
        crown_y = guide_lm["crown"][1]

    skin_info = _detect_lower_skin_span(rgb, luma, solid, bounds, crown_y, axis_x)
    face_axis_x = float(skin_info["mid_x"]) if skin_info is not None else axis_x

    # 2. Eyes.
    if "eye_l" in guide_lm and "eye_r" in guide_lm:
        eye_l, eye_r = list(guide_lm["eye_l"]), list(guide_lm["eye_r"])
        eye_src, eye_conf, eye_unc = "guide", 1.0, 0.0
    else:
        pair, e_conf, e_src, e_unc = _detect_eyes(
            rgb, luma, solid, bounds, crown_y, face_axis_x, skin_info=skin_info
        )
        if pair is not None:
            eye_l, eye_r = pair
            eye_src, eye_conf, eye_unc = e_src, e_conf, e_unc
        else:
            est_ey = crown_y + 0.42 * bh
            est_gap = (
                _clamp(0.60 * float(skin_info["span_w"]), 0.12 * bh, 0.30 * bh)
                if skin_info is not None
                else 0.19 * bh
            )
            eye_l = [face_axis_x - 0.5 * est_gap, est_ey]
            eye_r = [face_axis_x + 0.5 * est_gap, est_ey]
            eye_src, eye_conf, eye_unc = "guessed", 0.35, max(3.0, 0.05 * bh)
        if "eye_l" in guide_lm:
            eye_l = list(guide_lm["eye_l"])
        if "eye_r" in guide_lm:
            eye_r = list(guide_lm["eye_r"])

    center_x = 0.5 * (eye_l[0] + eye_r[0])
    eye_y = 0.5 * (eye_l[1] + eye_r[1])
    eye_gap = max(4.0, abs(eye_r[0] - eye_l[0]))
    crown = [center_x, crown_y] if "crown" not in guide_lm else list(guide_lm["crown"])

    # 3. Chin & face skin region.
    bridge_rgb = _sample_bridge_rgb(rgb, luma, solid, eye_l, eye_r, skin_info=skin_info)
    chin_y, face_mask, chin_src, chin_conf, chin_unc = _detect_chin_and_face(
        rgb, alpha, solid, bounds, eye_l, eye_r, bridge_rgb
    )
    if face_mask is None and skin_info is not None:
        face_mask = skin_info["mask"]
    chin = [center_x, chin_y] if "chin" not in guide_lm else list(guide_lm["chin"])
    chin_y = chin[1]

    # 4. Mouth.
    mouth, mouth_src, mouth_conf, mouth_unc = _detect_mouth(
        rgb, luma, solid, eye_l, eye_r, chin_y, bridge_rgb
    )
    if "mouth" in guide_lm:
        mouth = list(guide_lm["mouth"])

    # 5. Feet & hem.
    (
        foot_l,
        foot_r,
        hem,
        foot_h,
        foot_src,
        foot_conf,
        hem_src,
        hem_conf,
    ) = _detect_feet_and_hem(rgb, luma, main_mask, runs_by_row, bounds, center_x, chin_y)
    if "foot_l" in guide_lm:
        foot_l = list(guide_lm["foot_l"])
    if "foot_r" in guide_lm:
        foot_r = list(guide_lm["foot_r"])
    if "hem" in guide_lm:
        hem = list(guide_lm["hem"])
        foot_h = _clamp(float(y1) - hem[1] + 1.0, max(3.0, 0.04 * bh), 0.22 * bh)

    # 6. Head width, chin taper, and temple accent.
    head_w, chin_taper, accent_xy, accent_src, accent_conf, chin_taper_src = (
        _detect_head_and_accent(
            rgb,
            solid,
            row_left,
            row_right,
            bounds,
            crown[1],
            eye_y,
            chin_y,
            center_x,
            eye_gap,
            face_mask,
        )
    )
    if "accent" in guide_lm:
        accent_xy = list(guide_lm["accent"])
        accent_src, accent_conf = "guide", 1.0
    elif "accent" in guide_polys:
        acc_poly = np.asarray(guide_polys["accent"], dtype=np.float64)
        accent_xy = [float(acc_poly[:, 0].mean()), float(acc_poly[:, 1].mean())]
        accent_src, accent_conf = "guide", 1.0
    accent_xy = [_clamp(accent_xy[0], 0.0, float(w - 1)), _clamp(accent_xy[1], 0.0, float(h - 1))]

    # 7. Torso, shoulders, waist, wrists.
    (
        shoulder_l,
        shoulder_r,
        wrist_l,
        wrist_r,
        waist,
        torso_w,
        sh_src,
        sh_conf,
        wl_src,
        wl_conf,
        wr_src,
        wr_conf,
        waist_src,
        waist_conf,
    ) = _detect_torso_and_arms(
        rgb,
        luma,
        solid,
        bounds,
        crown[1],
        eye_y,
        chin_y,
        hem[1],
        center_x,
        eye_gap,
        head_w,
        bridge_rgb,
    )

    landmarks: dict[str, list[float]] = {
        "crown": crown,
        "chin": chin,
        "eye_l": eye_l,
        "eye_r": eye_r,
        "mouth": mouth,
        "shoulder_l": list(guide_lm.get("shoulder_l", shoulder_l)),
        "shoulder_r": list(guide_lm.get("shoulder_r", shoulder_r)),
        "wrist_l": list(guide_lm.get("wrist_l", wrist_l)),
        "wrist_r": list(guide_lm.get("wrist_r", wrist_r)),
        "waist": list(guide_lm.get("waist", waist)),
        "hem": hem,
        "foot_l": foot_l,
        "foot_r": foot_r,
    }
    _normalize_skeleton(landmarks, guided_keys, bounds, w, h)

    # Recompute derived spans after normalization / guide overrides.
    center_x = 0.5 * (landmarks["eye_l"][0] + landmarks["eye_r"][0])
    eye_y = 0.5 * (landmarks["eye_l"][1] + landmarks["eye_r"][1])
    head_h = max(6.0, landmarks["chin"][1] - landmarks["crown"][1])

    # 8. Depth & shape parameters (full depths in pixels).
    head_depth_default = _clamp(
        0.5 * (0.90 * head_w + 0.99 * head_h),
        0.75 * head_w,
        1.15 * head_w,
    )
    params: dict[str, float] = {
        "head_depth": head_depth_default,
        "body_depth": max(4.0, 0.64 * torso_w),
        "hair_depth": max(3.0, 0.36 * head_w),
        "arm_depth": max(2.5, 0.17 * head_w),
        "foot_depth": max(3.0, 1.40 * foot_h),
        "chin_taper": chin_taper,
        "hair_ridge": max(1.5, 0.06 * head_w),
    }
    for key, val in guide_params.items():
        if key in params:
            if key == "chin_taper":
                params[key] = _clamp(val, 0.25, 1.0)
            else:
                params[key] = max(0.5, val)
        else:
            params[key] = val

    # 9. Part hierarchy & 3D pivots [x, y, d], ordered back to front.
    hd = params["head_depth"]
    bd = params["body_depth"]
    hair_pivot_y = eye_y + 0.15 * (landmarks["chin"][1] - eye_y)
    hair_l_x = _clamp(center_x - 0.38 * head_w, 0.0, landmarks["eye_l"][0])
    hair_r_x = _clamp(center_x + 0.38 * head_w, landmarks["eye_r"][0], float(w - 1))
    foot_pivot_l_y = min(landmarks["hem"][1], landmarks["foot_l"][1])
    foot_pivot_r_y = min(landmarks["hem"][1], landmarks["foot_r"][1])

    pivots: dict[str, list[float]] = {
        "hair_l": [hair_l_x, hair_pivot_y, -0.23 * hd],
        "hair_r": [hair_r_x, hair_pivot_y, -0.23 * hd],
        "foot_l": [landmarks["foot_l"][0], foot_pivot_l_y, 0.0],
        "foot_r": [landmarks["foot_r"][0], foot_pivot_r_y, 0.0],
        "body": [landmarks["waist"][0], landmarks["waist"][1], 0.0],
        "head": [landmarks["chin"][0], landmarks["chin"][1], 0.0],
        "eye_l": [landmarks["eye_l"][0], landmarks["eye_l"][1], 0.46 * hd],
        "eye_r": [landmarks["eye_r"][0], landmarks["eye_r"][1], 0.46 * hd],
        "mouth": [landmarks["mouth"][0], landmarks["mouth"][1], 0.46 * hd],
        "accent": [accent_xy[0], accent_xy[1], 0.20 * hd],
        "arm_l": [landmarks["shoulder_l"][0], landmarks["shoulder_l"][1], 0.25 * bd],
        "arm_r": [landmarks["shoulder_r"][0], landmarks["shoulder_r"][1], 0.25 * bd],
    }

    parts: dict[str, dict[str, Any]] = {}
    for name in PART_ORDER:
        role = name[:-2] if name.endswith(("_l", "_r")) else name
        p = pivots[name]
        parts[name] = {
            "parent": PART_PARENTS[name],
            "pivot": [_r(p[0]), _r(p[1]), _r(p[2])],
            "role": role,
        }

    # 10. Per-key evidence, confidence, uncertainty, and inferred list.
    lm_meta: dict[str, tuple[str, float, float]] = {
        "crown": (crown_src, crown_conf, crown_unc),
        "chin": (chin_src, chin_conf, chin_unc),
        "eye_l": (eye_src, eye_conf, eye_unc),
        "eye_r": (eye_src, eye_conf, eye_unc),
        "mouth": (mouth_src, mouth_conf, mouth_unc),
        "shoulder_l": (sh_src, sh_conf, max(1.5, 0.025 * bh)),
        "shoulder_r": (sh_src, sh_conf, max(1.5, 0.025 * bh)),
        "wrist_l": (wl_src, wl_conf, max(2.0, 0.035 * bh)),
        "wrist_r": (wr_src, wr_conf, max(2.0, 0.035 * bh)),
        "waist": (waist_src, waist_conf, max(2.0, 0.03 * bh)),
        "hem": (hem_src, hem_conf, max(1.5, 0.025 * bh)),
        "foot_l": (foot_src, foot_conf, max(1.5, 0.02 * bh)),
        "foot_r": (foot_src, foot_conf, max(1.5, 0.02 * bh)),
    }

    evidence: dict[str, dict[str, Any]] = {}
    confidence: dict[str, float] = {}
    uncertainty: dict[str, float] = {}
    inferred: list[str] = []

    for key in LANDMARK_KEYS:
        if key in guided_keys:
            src, conf, unc = "guide", 1.0, 0.0
        else:
            src, conf, unc = lm_meta[key]
        evidence[key] = {"source": src, "confidence": _r(conf), "uncertainty": _r(unc)}
        confidence[key] = _r(conf)
        uncertainty[key] = _r(unc)
        if src == "guessed":
            inferred.append(key)

    accent_unc = (
        0.0
        if accent_src == "guide"
        else (max(2.0, 0.03 * head_w) if accent_src == "measured" else max(4.0, 0.08 * head_w))
    )
    evidence["accent"] = {
        "source": accent_src,
        "confidence": _r(accent_conf),
        "uncertainty": _r(accent_unc),
    }
    confidence["accent"] = _r(accent_conf)
    uncertainty["accent"] = _r(accent_unc)
    if accent_src == "guessed":
        inferred.append("accent")

    for key in PARAM_KEYS:
        if key in guide_params:
            src, conf, unc = "guide", 1.0, 0.0
        elif key == "chin_taper" and chin_taper_src == "measured":
            src, conf, unc = "measured", 0.72, 0.06
        else:
            src, conf, unc = "guessed", 0.45, _r(0.18 * params[key])
            inferred.append(key)
        evidence[key] = {"source": src, "confidence": _r(conf), "uncertainty": _r(unc)}
        confidence[key] = _r(conf)
        uncertainty[key] = _r(unc)

    result: dict[str, Any] = {
        "size": [int(w), int(h)],
        "bounds": [int(x0), int(y0), int(x1), int(y1)],
        "landmarks": {k: [_r(landmarks[k][0]), _r(landmarks[k][1])] for k in LANDMARK_KEYS},
        "parts": parts,
        "params": {k: _r(v) for k, v in params.items()},
        "inferred": inferred,
        "evidence": evidence,
        "confidence": confidence,
        "uncertainty": uncertainty,
        "metrics": {
            "head_width": _r(head_w),
            "head_height": _r(head_h),
            "torso_width": _r(torso_w),
            "foot_height": _r(foot_h),
            "eye_gap": _r(eye_gap),
            "center_x": _r(center_x),
            "accent_center": [_r(accent_xy[0]), _r(accent_xy[1])],
        },
    }
    if guide_polys:
        result["guides"] = guide_polys
    return result
