#!/usr/bin/env python3
"""
Nano Banana 3 -> Pixel-Wash ("洗像素") -> True-Color Multi-View Voxel Carver -> Voxlet Bundle.

Takes a 2x2 orthographic pixel-art sheet (Top-Left=Front, Top-Right=Side, Bottom-Left=Back,
Bottom-Right=Top-Down) plus an optional 1x2 reference-locked expression sheet (Left=Blink,
Right=Happy), removes chroma-key backgrounds with despill, snaps every view onto a clean unified
voxel grid via inner-core cell voting + joint median-cut palette quantization, carves a WxDxH
true-color rgba-slices stack with normal-based multi-view surface projection, splits into
animated body + head parts with blink/happy frames, and writes a portable .voxlet.json bundle.
"""

from __future__ import annotations

import argparse
import base64
import json
import math
from collections import Counter, deque
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageDraw


def _is_green_chroma(r: int, g: int, b: int, bg_rgb: tuple[int, int, int]) -> bool:
    dr = abs(r - bg_rgb[0])
    dg = abs(g - bg_rgb[1])
    db = abs(b - bg_rgb[2])
    if dr <= 55 and dg <= 55 and db <= 55:
        return True
    g_dom = g - max(r, b)
    if g > 130 and g_dom > 42:
        return True
    if g > 95 and g_dom > 55 and r < 110 and b < 110:
        return True
    return False


def chroma_key_and_despill(panel: Image.Image) -> Image.Image:
    """Remove green-screen background via border flood-fill + interior pocket clear + 1px despill."""
    rgba = np.array(panel.convert("RGBA"), dtype=np.int16)
    h, w, _ = rgba.shape

    corners = np.array([
        rgba[1, 1, :3],
        rgba[1, max(1, w - 2), :3],
        rgba[max(1, h - 2), 1, :3],
        rgba[max(1, h - 2), max(1, w - 2), :3],
    ])
    bg_med = np.median(corners, axis=0)
    bg_rgb = (int(bg_med[0]), int(bg_med[1]), int(bg_med[2]))

    is_bg = np.zeros((h, w), dtype=bool)
    q: deque[tuple[int, int]] = deque()

    def try_push(y: int, x: int) -> None:
        if is_bg[y, x]:
            return
        r, g, b = int(rgba[y, x, 0]), int(rgba[y, x, 1]), int(rgba[y, x, 2])
        if _is_green_chroma(r, g, b, bg_rgb):
            is_bg[y, x] = True
            q.append((y, x))

    for x in range(w):
        try_push(0, x)
        try_push(h - 1, x)
    for y in range(h):
        try_push(y, 0)
        try_push(y, w - 1)

    while q:
        cy, cx = q.popleft()
        for dy, dx in ((-1, 0), (1, 0), (0, -1), (0, 1)):
            ny, nx = cy + dy, cx + dx
            if 0 <= ny < h and 0 <= nx < w and not is_bg[ny, nx]:
                r, g, b = int(rgba[ny, nx, 0]), int(rgba[ny, nx, 1]), int(rgba[ny, nx, 2])
                if _is_green_chroma(r, g, b, bg_rgb):
                    is_bg[ny, nx] = True
                    q.append((ny, nx))

    # Clear enclosed green pockets (e.g. loop between tail and torso) safely
    g_dom = rgba[:, :, 1] - np.maximum(rgba[:, :, 0], rgba[:, :, 2])
    interior_green = (rgba[:, :, 1] > 125) & (g_dom > 58) & (rgba[:, :, 0] < 130) & (rgba[:, :, 2] < 130)
    is_bg |= interior_green

    rgba[is_bg, 3] = 0

    # Strip green-heavy semi-fringe adjacent to bg and despill remaining green excess on boundary
    fg = ~is_bg
    adj_bg = np.zeros((h, w), dtype=bool)
    adj_bg[1:, :] |= is_bg[:-1, :]
    adj_bg[:-1, :] |= is_bg[1:, :]
    adj_bg[:, 1:] |= is_bg[:, :-1]
    adj_bg[:, :-1] |= is_bg[:, 1:]
    boundary = fg & adj_bg

    fringe = boundary & ((rgba[:, :, 1] - np.maximum(rgba[:, :, 0], rgba[:, :, 2])) > 26) & (rgba[:, :, 1] > 95)
    rgba[fringe, 3] = 0

    # Despill green excess on remaining boundary pixels so dark outlines stay warm brown/clean
    rem_boundary = (rgba[:, :, 3] > 0) & adj_bg
    max_rb = np.maximum(rgba[:, :, 0], rgba[:, :, 2])
    excess = rem_boundary & (rgba[:, :, 1] > max_rb + 6)
    rgba[excess, 1] = max_rb[excess]

    return Image.fromarray(np.clip(rgba, 0, 255).astype(np.uint8))


def find_clean_split(alpha_mask: np.ndarray, axis: int) -> int:
    """Find the cleanest empty line near midpoint along axis (0=row split, 1=col split)."""
    size = alpha_mask.shape[axis]
    mid = size // 2
    search_r = max(8, size // 6)
    fg_counts = alpha_mask.sum(axis=1 - axis)
    best_idx = mid
    best_score = float("inf")
    for idx in range(max(0, mid - search_r), min(size, mid + search_r)):
        score = float(fg_counts[idx]) * 1000.0 + abs(idx - mid) * 0.1
        if score < best_score:
            best_score = score
            best_idx = idx
    return best_idx


def tight_bbox(img: Image.Image) -> tuple[int, int, int, int]:
    alpha = np.array(img)[:, :, 3] > 0
    ys, xs = np.where(alpha)
    if len(ys) == 0:
        raise ValueError("Panel has no opaque pixels after chroma-keying.")
    return int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1


def detect_native_grid_height(front_trimmed: Image.Image) -> int:
    """Estimate native pixel-art vertical voxel count via edge-gradient autocorrelation."""
    arr = np.array(front_trimmed, dtype=np.float32)
    fg = arr[:, :, 3] > 0
    rgb = arr[:, :, :3]
    dy = np.abs(rgb[1:, :, :] - rgb[:-1, :, :]).mean(axis=2)
    mask_y = fg[1:, :] & fg[:-1, :]
    row_score = np.where(mask_y, dy, 0.0).sum(axis=1) / np.maximum(1, mask_y.sum(axis=1))
    best_k = 12
    best_corr = -1.0
    max_k = min(36, len(row_score) // 8)
    for k in range(4, max(5, max_k)):
        a = row_score[:-k]
        b = row_score[k:]
        if a.std() < 1e-5 or b.std() < 1e-5:
            continue
        c = float(np.corrcoef(a, b)[0, 1])
        if c > best_corr:
            best_corr = c
            best_k = k
    est = int(round(front_trimmed.height / max(1, best_k)))
    return max(24, min(64, est))


def compute_head_center_x(img: Image.Image, from_bottom: bool = False) -> float:
    """Compute horizontal symmetry center using only the head band (avoids side-tail bias)."""
    arr = np.array(img)[:, :, 3] > 0
    h, _ = arr.shape
    band_h = max(4, int(h * 0.42))
    band = arr[h - band_h : h, :] if from_bottom else arr[:band_h, :]
    _, xs = np.where(band)
    if len(xs) == 0:
        _, xs = np.where(arr)
    return float((xs.min() + xs.max()) / 2.0)


def resample_panel_washed(
    panel: Image.Image,
    target_w: int,
    target_h: int,
    cell_px: float,
    anchor_src_x: float,
    anchor_dst_x: float,
    anchor_src_y: float,
    anchor_dst_y: float,
) -> Image.Image:
    """
    Resample a trimmed RGBA image onto a discrete (target_w x target_h) voxel grid using
    inner-core cell voting + medoid color selection (zero bilinear color smearing).
    """
    src = np.array(panel, dtype=np.uint8)
    sh, sw, _ = src.shape
    out = np.zeros((target_h, target_w, 4), dtype=np.uint8)

    # Trim inner 60% of each voxel cell to dodge AI soft-edge transitions
    margin = 0.20 * cell_px

    for dy in range(target_h):
        sy0_f = anchor_src_y + (dy - anchor_dst_y) * cell_px
        sy1_f = sy0_f + cell_px
        cy0 = max(0, int(math.floor(sy0_f + margin)))
        cy1 = min(sh, int(math.ceil(sy1_f - margin)))
        if cy1 <= cy0:
            cy0 = max(0, min(sh - 1, int(round((sy0_f + sy1_f) * 0.5))))
            cy1 = min(sh, cy0 + 1)

        for dx in range(target_w):
            sx0_f = anchor_src_x + (dx - anchor_dst_x) * cell_px
            sx1_f = sx0_f + cell_px
            if sx1_f <= 0 or sx0_f >= sw or sy1_f <= 0 or sy0_f >= sh:
                continue
            cx0 = max(0, int(math.floor(sx0_f + margin)))
            cx1 = min(sw, int(math.ceil(sx1_f - margin)))
            if cx1 <= cx0:
                cx0 = max(0, min(sw - 1, int(round((sx0_f + sx1_f) * 0.5))))
                cx1 = min(sw, cx0 + 1)

            patch = src[cy0:cy1, cx0:cx1]
            if patch.size == 0:
                continue
            opaque_mask = patch[:, :, 3] >= 128
            total_px = patch.shape[0] * patch.shape[1]
            opaque_cnt = int(opaque_mask.sum())
            if opaque_cnt == 0 or opaque_cnt < 0.45 * total_px:
                continue

            pts = patch[opaque_mask][:, :3].astype(np.int32)
            # Crisp 32-level histogram mode per core, refined to closest original pixel (medoid)
            q_pts = (pts >> 3)
            keys = (q_pts[:, 0] << 10) | (q_pts[:, 1] << 5) | q_pts[:, 2]
            uniq, counts = np.unique(keys, return_counts=True)
            dom_key = uniq[int(np.argmax(counts))]
            cluster = pts[keys == dom_key]
            med = np.median(cluster, axis=0)
            dists = ((cluster - med) ** 2).sum(axis=1)
            chosen = cluster[int(np.argmin(dists))]
            out[dy, dx] = (int(chosen[0]), int(chosen[1]), int(chosen[2]), 255)

    return Image.fromarray(out)


def prune_stray_pixels(img: Image.Image) -> Image.Image:
    """Remove isolated 1-pixel speckles with zero 8-connected neighbors."""
    arr = np.array(img, dtype=np.uint8)
    h, w, _ = arr.shape
    a = arr[:, :, 3] > 0
    padded = np.pad(a, 1, mode="constant", constant_values=False)
    nbrs = np.zeros((h, w), dtype=np.int16)
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            if dy == 0 and dx == 0:
                continue
            nbrs += padded[1 + dy : 1 + dy + h, 1 + dx : 1 + dx + w]
    stray = a & (nbrs == 0)
    arr[stray] = (0, 0, 0, 0)
    return Image.fromarray(arr)


def joint_palette_quantize(views: dict[str, Image.Image], max_colors: int) -> tuple[dict[str, Image.Image], list[tuple[int, int, int]]]:
    """Quantize all washed views against one shared palette to unify shading across angles."""
    all_rgb: list[np.ndarray] = []
    for im in views.values():
        arr = np.array(im, dtype=np.uint8)
        fg = arr[arr[:, :, 3] > 0][:, :3]
        if len(fg) > 0:
            all_rgb.append(fg)
    combined = np.concatenate(all_rgb, axis=0)
    side = int(math.ceil(math.sqrt(len(combined))))
    pad_len = side * side - len(combined)
    if pad_len > 0:
        combined = np.vstack([combined, np.repeat(combined[:1], pad_len, axis=0)])
    strip_img = Image.fromarray(combined.reshape(side, side, 3))
    q_strip = strip_img.quantize(colors=max_colors, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    raw_pal = q_strip.getpalette() or []
    palette = [(raw_pal[i * 3], raw_pal[i * 3 + 1], raw_pal[i * 3 + 2]) for i in range(max_colors) if i * 3 + 2 < len(raw_pal)]
    pal_arr = np.array(palette, dtype=np.int32)

    out_views: dict[str, Image.Image] = {}
    used_colors: Counter[tuple[int, int, int]] = Counter()
    for name, im in views.items():
        arr = np.array(im, dtype=np.uint8)
        fg_mask = arr[:, :, 3] > 0
        if fg_mask.any():
            pts = arr[fg_mask][:, :3].astype(np.int32)
            dists = ((pts[:, None, :] - pal_arr[None, :, :]) ** 2).sum(axis=2)
            nearest = pal_arr[np.argmin(dists, axis=1)].astype(np.uint8)
            arr[fg_mask, :3] = nearest
            for c in nearest:
                used_colors[(int(c[0]), int(c[1]), int(c[2]))] += 1
        out_views[name] = prune_stray_pixels(Image.fromarray(arr))

    return out_views, [c for c, _ in used_colors.most_common()]


def dilate_1px(mask: np.ndarray) -> np.ndarray:
    p = np.pad(mask, 1, mode="constant", constant_values=False)
    h, w = mask.shape
    return (
        mask
        | p[0:h, 1 : 1 + w]
        | p[2 : 2 + h, 1 : 1 + w]
        | p[1 : 1 + h, 0:w]
        | p[1 : 1 + h, 2 : 2 + w]
    )


def carve_truecolor_stack(
    front: Image.Image,
    side: Image.Image,
    back: Image.Image,
    top: Image.Image,
    top_dilate: int = 1,
    carve_mode: str = "smart",
) -> tuple[int, int, int, np.ndarray]:
    """
    Carve (W x D x H) RGBA occupancy & normal-based multi-view surface colors.
    Voxel axis conventions matching @voxlet/core & @voxlet/web:
      z = 0..H-1 (bottom to top -> image row r = H - 1 - z)
      y = 0..D-1 (back to front -> side[r, y], top[y, x])
      x = 0..W-1 (left to right -> front[r, x], back[r, W - 1 - x], top[y, x])
    """
    f_arr = np.array(front, dtype=np.uint8)
    s_arr = np.array(side, dtype=np.uint8)
    b_arr = np.array(back, dtype=np.uint8)
    t_arr = np.array(top, dtype=np.uint8)

    H, W, _ = f_arr.shape
    D = s_arr.shape[1]

    f_a = f_arr[:, :, 3] > 0
    b_a = b_arr[:, ::-1, 3] > 0  # mirrored X so index x aligns with front
    b_rgb_aligned = b_arr[:, ::-1, :3]
    s_a = s_arr[:, :, 3] > 0
    t_a = t_arr[:, :, 3] > 0

    f_a_dil = dilate_1px(f_a)
    b_a_dil = dilate_1px(b_a)
    t_a_carve = dilate_1px(t_a) if top_dilate > 0 else t_a

    # Estimate core torso half-Y (where both front & back overlap strongly vs protruding back tail)
    occ = np.zeros((H, D, W), dtype=bool)
    mid_y = D // 2

    for z in range(H):
        r = H - 1 - z
        for y in range(D):
            for x in range(W):
                if not (s_a[r, y] and t_a_carve[y, x]):
                    continue
                if carve_mode == "strict":
                    solid = f_a[r, x] and b_a[r, x]
                else:
                    if y >= mid_y:
                        solid = f_a[r, x] and (b_a_dil[r, x] or True)
                    else:
                        solid = (b_a[r, x] or t_a[y, x]) and (f_a_dil[r, x] or y < int(D * 0.28))
                occ[z, y, x] = solid

    # Superellipse cross-section rounding per Z slice so front belly/cheeks curve cleanly into sides
    for z in range(H):
        row_xs = np.where(occ[z].any(axis=0))[0]
        if len(row_xs) < 8:
            continue
        # Group contiguous X runs on this slice
        breaks = np.where(np.diff(row_xs) > 2)[0]
        runs = np.split(row_xs, breaks + 1)
        for run in runs:
            if len(run) < 10:
                continue
            x0, x1 = int(run[0]), int(run[-1])
            cx = (x0 + x1) * 0.5
            hw = max(1.0, (x1 - x0) * 0.5)
            # Only round the main torso/head body spans, leaving outer X profile mostly intact
            for x in run:
                u = min(0.999, abs(x - cx) / hw)
                if u < 0.35:
                    continue
                ys_x = np.where(occ[z, :, x])[0]
                if len(ys_x) < 6:
                    continue
                yb, yf = int(ys_x[0]), int(ys_x[-1])
                cy = (yb + yf) * 0.5
                hy = max(1.0, (yf - yb) * 0.5)
                # p=2.8 superellipse preserves plump mascot silhouette while rounding sharp front brick corners
                y_scale = (max(0.0, 1.0 - (u ** 2.8))) ** (1.0 / 2.8)
                max_hy = max(1.5, hy * min(1.0, y_scale + 0.16))
                for y in ys_x:
                    if abs(y - cy) > max_hy:
                        occ[z, y, x] = False

    # Keep only the largest 6-connected component (eliminates tiny floating corner artifacts)
    visited = np.zeros_like(occ)
    components: list[list[tuple[int, int, int]]] = []
    for z in range(H):
        for y in range(D):
            for x in range(W):
                if not occ[z, y, x] or visited[z, y, x]:
                    continue
                comp: list[tuple[int, int, int]] = []
                dq: deque[tuple[int, int, int]] = deque([(z, y, x)])
                visited[z, y, x] = True
                while dq:
                    cz, cy, cx = dq.popleft()
                    comp.append((cz, cy, cx))
                    for dz, dy, dx in ((-1, 0, 0), (1, 0, 0), (0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1)):
                        nz, ny, nx = cz + dz, cy + dy, cx + dx
                        if 0 <= nz < H and 0 <= ny < D and 0 <= nx < W and occ[nz, ny, nx] and not visited[nz, ny, nx]:
                            visited[nz, ny, nx] = True
                            dq.append((nz, ny, nx))
                components.append(comp)
    if components:
        components.sort(key=len, reverse=True)
        main_occ = np.zeros_like(occ)
        for cz, cy, cx in components[0]:
            main_occ[cz, cy, cx] = True
        occ = main_occ

    # Precompute globally highest Z per (y, x) column + frontmost/backmost Y per (z, x)
    # Prevents overhead Top view pixels from leaking onto stair-stepped overhangs (eyes, cream belly)
    top_surface_z = np.full((D, W), -1, dtype=np.int32)
    frontmost_y = np.full((H, W), -1, dtype=np.int32)
    backmost_y = np.full((H, W), D, dtype=np.int32)
    for y in range(D):
        for x in range(W):
            zs = np.where(occ[:, y, x])[0]
            if len(zs) > 0:
                top_surface_z[y, x] = int(zs[-1])
    for z in range(H):
        for x in range(W):
            ys = np.where(occ[z, :, x])[0]
            if len(ys) > 0:
                backmost_y[z, x] = int(ys[0])
                frontmost_y[z, x] = int(ys[-1])

    # Compute interior fur fill color (warm brightest-mid orange/tan, avoiding dark outlines)
    f_pts = f_arr[f_a][:, :3]
    lum = 0.299 * f_pts[:, 0] + 0.587 * f_pts[:, 1] + 0.114 * f_pts[:, 2]
    mid_pts = f_pts[(lum > 95) & (lum < 225)]
    if len(mid_pts) == 0:
        mid_pts = f_pts
    interior_rgb = np.median(mid_pts, axis=0).astype(np.uint8)

    def sample_nearest_opaque(arr_rgb: np.ndarray, alpha_mask: np.ndarray, py: int, px: int) -> np.ndarray | None:
        if 0 <= py < alpha_mask.shape[0] and 0 <= px < alpha_mask.shape[1] and alpha_mask[py, px]:
            return arr_rgb[py, px]
        for rad in (1, 2):
            for oy in range(-rad, rad + 1):
                for ox in range(-rad, rad + 1):
                    ny, nx = py + oy, px + ox
                    if 0 <= ny < alpha_mask.shape[0] and 0 <= nx < alpha_mask.shape[1] and alpha_mask[ny, nx]:
                        return arr_rgb[ny, nx]
        return None

    # Normal-based multi-view surface projection + 3-voxel inward shell propagation
    vol = np.zeros((H, D, W, 4), dtype=np.uint8)
    painted = np.zeros((H, D, W), dtype=bool)
    occ_pad = np.pad(occ, 1, mode="constant", constant_values=False)
    shell_queue: deque[tuple[int, int, int, int]] = deque()

    for z in range(H):
        r = H - 1 - z
        for y in range(D):
            for x in range(W):
                if not occ[z, y, x]:
                    continue
                is_surface = not (
                    occ_pad[z, y + 1, x + 1]
                    and occ_pad[z + 2, y + 1, x + 1]
                    and occ_pad[z + 1, y, x + 1]
                    and occ_pad[z + 1, y + 2, x + 1]
                    and occ_pad[z + 1, y + 1, x]
                    and occ_pad[z + 1, y + 1, x + 2]
                )
                if not is_surface:
                    continue

                nx_s, ny_s, nz_s = 0.0, 0.0, 0.0
                for dz in (-1, 0, 1):
                    for dy in (-1, 0, 1):
                        for dx in (-1, 0, 1):
                            if dz == 0 and dy == 0 and dx == 0:
                                continue
                            if not occ_pad[z + 1 + dz, y + 1 + dy, x + 1 + dx]:
                                w_n = 1.0 / math.sqrt(dz * dz + dy * dy + dx * dx)
                                nx_s += dx * w_n
                                ny_s += dy * w_n
                                nz_s += dz * w_n

                is_top_exposed = (top_surface_z[y, x] - z) <= 1
                is_front_shell = (frontmost_y[z, x] - y) <= 1 and y >= int(D * 0.42)
                is_back_shell = (y - backmost_y[z, x]) <= 1 and y < int(D * 0.42)

                front_rgb = sample_nearest_opaque(f_arr[:, :, :3], f_a, r, x)
                side_rgb = sample_nearest_opaque(s_arr[:, :, :3], s_a, r, y)

                candidates: list[tuple[float, np.ndarray | None]] = []
                if ny_s >= -0.05 and (is_front_shell or ny_s > 0.15):
                    front_boost = 1.45 if is_front_shell else 1.15
                    candidates.append((max(0.25, ny_s) * front_boost, front_rgb))
                if ny_s < 0.05 and (is_back_shell or ny_s < -0.15):
                    back_boost = 1.35 if is_back_shell else 1.10
                    candidates.append((max(0.25, -ny_s) * back_boost, sample_nearest_opaque(b_rgb_aligned, b_a, r, x)))

                suppress_side = False
                if y >= int(D * 0.48) and front_rgb is not None and side_rgb is not None:
                    s_lum = 0.299 * float(side_rgb[0]) + 0.587 * float(side_rgb[1]) + 0.114 * float(side_rgb[2])
                    f_lum = 0.299 * float(front_rgb[0]) + 0.587 * float(front_rgb[1]) + 0.114 * float(front_rgb[2])
                    if s_lum > 215.0 and f_lum < 208.0:
                        suppress_side = True

                if not suppress_side and side_rgb is not None:
                    if z >= int(H * 0.52) and y >= int(D * 0.72) and abs(x - W * 0.5) < W * 0.34 and front_rgb is not None:
                        side_weight = abs(nx_s) * 0.45
                    else:
                        side_weight = abs(nx_s) * (0.75 if is_front_shell else 1.05)
                    candidates.append((side_weight, side_rgb))

                if nz_s > 0 and is_top_exposed and not (y >= int(D * 0.62) and z < int(H * 0.84)):
                    candidates.append((nz_s * 1.05, sample_nearest_opaque(t_arr[:, :, :3], t_a, y, x)))

                candidates.sort(key=lambda item: item[0], reverse=True)
                chosen_rgb = None
                for _, rgb in candidates:
                    if rgb is not None:
                        chosen_rgb = rgb
                        break
                if chosen_rgb is None:
                    chosen_rgb = interior_rgb

                vol[z, y, x, :3] = chosen_rgb
                vol[z, y, x, 3] = 255
                painted[z, y, x] = True
                shell_queue.append((z, y, x, 0))

    # Propagate surface colors 3 voxels inward (prevents interior_rgb bleed on sloped stairs & oblique rotation)
    while shell_queue:
        cz, cy, cx, dist = shell_queue.popleft()
        if dist >= 3:
            continue
        rgb = vol[cz, cy, cx, :3]
        # Prefer propagating along Y/X before Z so horizontal surface stripes/eyes extend cleanly backward
        for dz, dy, dx in ((0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0)):
            nz, ny, nx = cz + dz, cy + dy, cx + dx
            if 0 <= nz < H and 0 <= ny < D and 0 <= nx < W and occ[nz, ny, nx] and not painted[nz, ny, nx]:
                vol[nz, ny, nx, :3] = rgb
                vol[nz, ny, nx, 3] = 255
                painted[nz, ny, nx] = True
                shell_queue.append((nz, ny, nx, dist + 1))

    # Remaining deep-core interior voxels get median fur base color
    deep_core = occ & (~painted)
    vol[deep_core, :3] = interior_rgb
    vol[deep_core, 3] = 255

    return W, D, H, vol


def apply_expression_overlay(
    head_vol: np.ndarray,
    neck_overlap_z: int,
    base_front: Image.Image,
    expr_front: Image.Image,
) -> np.ndarray:
    """
    Create an expression frame by re-coloring frontmost exposed voxels of the head
    where the washed expression front view differs noticeably from the base front view.
    """
    out = head_vol.copy()
    hz, D, W, _ = out.shape
    bf = np.array(base_front, dtype=np.int32)
    ef = np.array(expr_front, dtype=np.int32)
    H = bf.shape[0]

    # Precompute diff mask on front view (ignore slight 1px lower-chin jitter; focus on upper face)
    diff = np.abs(ef[:, :, :3] - bf[:, :, :3]).sum(axis=2) > 36
    fg_expr = ef[:, :, 3] > 0

    for lz in range(hz):
        world_z = neck_overlap_z + lz
        r = H - 1 - world_z
        if r < 0 or r >= H:
            continue
        for x in range(W):
            if not fg_expr[r, x]:
                continue
            # Also paint neighbors if directly next to diff pixel for clean curve transfer
            is_changed = bool(diff[r, x])
            if not is_changed:
                continue
            # Find frontmost solid voxel along (lz, *, x) and color 4-deep surface band
            painted = 0
            for y in range(D - 1, -1, -1):
                if out[lz, y, x, 3] > 0:
                    out[lz, y, x, :3] = ef[r, x, :3].astype(np.uint8)
                    painted += 1
                    if painted >= 4:
                        break
    return out


def render_washed_contact_sheet(
    views: dict[str, Image.Image],
    palette: list[tuple[int, int, int]],
    out_path: Path,
    scale: int = 8,
) -> None:
    """Render 8x nearest-neighbor visual contact sheet for verifying crisp washed pixel art."""
    order = [("FRONT", "front"), ("SIDE", "side"), ("BACK", "back"), ("TOP", "top")]
    if "blink" in views:
        order.append(("BLINK", "blink"))
    if "happy" in views:
        order.append(("HAPPY", "happy"))

    pad = 24
    title_h = 26
    pal_h = 34
    cell_w = max(im.width for im in views.values()) * scale + pad
    cell_h = max(im.height for im in views.values()) * scale + title_h + pad

    cols = 3 if len(order) > 4 else 2
    rows = int(math.ceil(len(order) / cols))
    canvas_w = max(420, cols * cell_w + pad)
    canvas_h = rows * cell_h + pad + pal_h

    canvas = Image.new("RGBA", (canvas_w, canvas_h), (24, 24, 27, 255))
    draw = ImageDraw.Draw(canvas)

    # Checkerboard backdrop behind each washed sprite
    for idx, (label, key) in enumerate(order):
        im = views[key]
        gx = idx % cols
        gy = idx // cols
        bx = pad + gx * cell_w
        by = pad + gy * cell_h
        sw, sh = im.width * scale, im.height * scale
        draw.text((bx, by), f"{label} ({im.width}x{im.height})", fill=(228, 228, 231, 255))
        oy = by + title_h
        for ry in range(im.height):
            for rx in range(im.width):
                col = (44, 44, 52, 255) if (rx + ry) % 2 == 0 else (34, 34, 41, 255)
                draw.rectangle(
                    [bx + rx * scale, oy + ry * scale, bx + (rx + 1) * scale - 1, oy + (ry + 1) * scale - 1],
                    fill=col,
                )
        zoomed = im.resize((sw, sh), Image.Resampling.NEAREST)
        canvas.alpha_composite(zoomed, (bx, oy))

    # Palette strip at bottom
    py = canvas_h - pal_h + 6
    draw.text((pad, py + 3), f"Palette ({len(palette)}):", fill=(161, 161, 170, 255))
    sx0 = pad + 92
    for i, rgb in enumerate(palette):
        x0 = sx0 + i * 18
        if x0 + 16 > canvas_w - pad:
            break
        draw.rectangle([x0, py, x0 + 15, py + 18], fill=(*rgb, 255), outline=(63, 63, 70, 255))

    canvas.save(out_path)


def encode_volume_slices(vol: np.ndarray) -> dict[str, Any]:
    """Encode (H, D, W, 4) uint8 numpy volume into Voxlet rgba-slices JSON block."""
    H, D, W, _ = vol.shape
    raw_bytes = np.ascontiguousarray(vol, dtype=np.uint8).tobytes()
    return {
        "kind": "rgba-slices",
        "dimensions": {"width": int(W), "depth": int(D), "height": int(H)},
        "rgbaBase64": base64.b64encode(raw_bytes).decode("ascii"),
    }


def build_ginger_cat_clips(head_frames: list[str]) -> dict[str, Any]:
    has_blink = "blink" in head_frames
    has_happy = "happy" in head_frames
    clips: dict[str, Any] = {
        "idle": {
            "id": "idle",
            "name": "Idle",
            "mode": "loop",
            "durationMs": 2400,
            "blendInMs": 140,
            "blendOutMs": 140,
            "keyframes": [
                {"t": 0.0, "dx": 0, "dy": 0, "z": 0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.5, "dx": 0, "dy": 0, "z": 0.35, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.03, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 1.0, "dx": 0, "dy": 0, "z": 0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "partTracks": {
                "body": [
                    {"t": 0.0, "x": 0, "y": 0, "z": 0, "yaw": 0.0, "pitch": 0.0, "roll": 0.0, "stretchZ": 1.0, "ease": "easeInOutSine"},
                    {"t": 0.5, "x": 0, "y": 0, "z": 0, "yaw": 0.03, "pitch": 0.02, "roll": 0.0, "stretchZ": 1.02, "ease": "easeInOutSine"},
                    {"t": 1.0, "x": 0, "y": 0, "z": 0, "yaw": 0.0, "pitch": 0.0, "roll": 0.0, "stretchZ": 1.0, "ease": "easeInOutSine"},
                ],
                "head": [
                    {"t": 0.0, "x": 0, "y": 0, "z": 0, "yaw": 0.0, "pitch": 0.0, "roll": 0.0, "twistYaw": 0.0, "frameId": "default", "ease": "easeInOutSine"},
                    {"t": 0.25, "x": 0, "y": 0, "z": 0.15, "yaw": 0.05, "pitch": 0.04, "roll": 0.04, "twistYaw": 0.04, "frameId": "default", "ease": "easeInOutSine"},
                    {"t": 0.52, "x": 0, "y": 0, "z": 0.25, "yaw": 0.0, "pitch": 0.02, "roll": 0.0, "twistYaw": 0.0, "frameId": "blink" if has_blink else "default", "ease": "easeInOutSine"},
                    {"t": 0.60, "x": 0, "y": 0, "z": 0.20, "yaw": -0.02, "pitch": 0.0, "roll": -0.02, "twistYaw": -0.02, "frameId": "blink" if has_blink else "default", "ease": "easeInOutSine"},
                    {"t": 0.68, "x": 0, "y": 0, "z": 0.15, "yaw": -0.05, "pitch": -0.03, "roll": -0.04, "twistYaw": -0.04, "frameId": "default", "ease": "easeInOutSine"},
                    {"t": 1.0, "x": 0, "y": 0, "z": 0, "yaw": 0.0, "pitch": 0.0, "roll": 0.0, "twistYaw": 0.0, "frameId": "default", "ease": "easeInOutSine"},
                ],
            },
        },
        "happy": {
            "id": "happy",
            "name": "Happy",
            "mode": "loop",
            "durationMs": 1400,
            "blendInMs": 120,
            "blendOutMs": 120,
            "keyframes": [
                {"t": 0.0, "dx": 0, "dy": 0, "z": 0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.96, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.25, "dx": 0, "dy": 0, "z": 3.5, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.06, "yaw": 0.12, "ease": "easeOutCubic"},
                {"t": 0.5, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.94, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.75, "dx": 0, "dy": 0, "z": 3.5, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.06, "yaw": -0.12, "ease": "easeOutCubic"},
                {"t": 1.0, "dx": 0, "dy": 0, "z": 0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.96, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "partTracks": {
                "body": [
                    {"t": 0.0, "x": 0, "y": 0, "z": 0, "roll": 0.0, "pitch": 0.04, "twistYaw": -0.05, "ease": "easeInOutSine"},
                    {"t": 0.25, "x": 0, "y": 0, "z": 0.3, "roll": -0.08, "pitch": -0.05, "twistYaw": 0.08, "ease": "easeInOutSine"},
                    {"t": 0.5, "x": 0, "y": 0, "z": 0, "roll": 0.0, "pitch": 0.04, "twistYaw": 0.0, "ease": "easeInOutSine"},
                    {"t": 0.75, "x": 0, "y": 0, "z": 0.3, "roll": 0.08, "pitch": -0.05, "twistYaw": -0.08, "ease": "easeInOutSine"},
                    {"t": 1.0, "x": 0, "y": 0, "z": 0, "roll": 0.0, "pitch": 0.04, "twistYaw": -0.05, "ease": "easeInOutSine"},
                ],
                "head": [
                    {"t": 0.0, "x": 0, "y": 0, "z": 0, "yaw": 0.0, "roll": -0.08, "pitch": -0.06, "twistYaw": 0.0, "frameId": "happy" if has_happy else "default", "ease": "easeInOutSine"},
                    {"t": 0.25, "x": 0, "y": 0, "z": 0.4, "yaw": 0.08, "roll": 0.10, "pitch": 0.06, "twistYaw": 0.08, "frameId": "happy" if has_happy else "default", "ease": "easeInOutSine"},
                    {"t": 0.5, "x": 0, "y": 0, "z": 0, "yaw": 0.0, "roll": -0.08, "pitch": -0.06, "twistYaw": 0.0, "frameId": "happy" if has_happy else "default", "ease": "easeInOutSine"},
                    {"t": 0.75, "x": 0, "y": 0, "z": 0.4, "yaw": -0.08, "roll": -0.10, "pitch": 0.06, "twistYaw": -0.08, "frameId": "happy" if has_happy else "default", "ease": "easeInOutSine"},
                    {"t": 1.0, "x": 0, "y": 0, "z": 0, "yaw": 0.0, "roll": -0.08, "pitch": -0.06, "twistYaw": 0.0, "frameId": "happy" if has_happy else "default", "ease": "easeInOutSine"},
                ],
            },
        },
        "walk": {
            "id": "walk",
            "name": "Walk",
            "mode": "loop",
            "durationMs": 900,
            "blendInMs": 100,
            "blendOutMs": 100,
            "keyframes": [
                {"t": 0.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.0, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.25, "dx": 0, "dy": 0, "z": 1.4, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.03, "yaw": 0.08, "ease": "easeInOutSine"},
                {"t": 0.5, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 0.98, "yaw": 0.0, "ease": "easeInOutSine"},
                {"t": 0.75, "dx": 0, "dy": 0, "z": 1.4, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.03, "yaw": -0.08, "ease": "easeInOutSine"},
                {"t": 1.0, "dx": 0, "dy": 0, "z": 0.0, "tilt": 0, "scaleX": 1, "scaleY": 1, "stretchZ": 1.0, "yaw": 0.0, "ease": "easeInOutSine"},
            ],
            "partTracks": {
                "body": [
                    {"t": 0.0, "x": 0, "y": 0, "z": 0, "roll": 0.09, "pitch": 0.06, "twistYaw": -0.06, "ease": "easeInOutSine"},
                    {"t": 0.5, "x": 0, "y": 0, "z": 0, "roll": -0.09, "pitch": 0.06, "twistYaw": 0.06, "ease": "easeInOutSine"},
                    {"t": 1.0, "x": 0, "y": 0, "z": 0, "roll": 0.09, "pitch": 0.06, "twistYaw": -0.06, "ease": "easeInOutSine"},
                ],
                "head": [
                    {"t": 0.0, "x": 0, "y": 0, "z": 0, "roll": -0.06, "pitch": -0.04, "twistYaw": 0.08, "frameId": "default", "ease": "easeInOutSine"},
                    {"t": 0.5, "x": 0, "y": 0, "z": 0, "roll": 0.06, "pitch": -0.04, "twistYaw": -0.08, "frameId": "default", "ease": "easeInOutSine"},
                    {"t": 1.0, "x": 0, "y": 0, "z": 0, "roll": -0.06, "pitch": -0.04, "twistYaw": 0.08, "frameId": "default", "ease": "easeInOutSine"},
                ],
            },
        },
    }
    return clips


def main() -> None:
    parser = argparse.ArgumentParser(description="Pixel-wash 4-view + expression sheet and carve into Voxlet bundle.")
    parser.add_argument("sheet_4view", type=Path, help="Path to 2x2 orthographic turnaround sheet.")
    parser.add_argument("--expr", type=Path, default=None, help="Optional 1x2 expression sheet (Left=Blink, Right=Happy).")
    parser.add_argument("--out-bundle", type=Path, required=True, help="Output .voxlet.json bundle path.")
    parser.add_argument("--out-washed", type=Path, default=None, help="Output washed 4-view verification contact sheet PNG.")
    parser.add_argument("--id", default="ginger-cat", help="Asset ID.")
    parser.add_argument("--name", default="Ginger Tabby Cat", help="Display name.")
    parser.add_argument("--height", default="auto", help="Target voxel height H (integer or 'auto').")
    parser.add_argument("--colors", type=int, default=36, help="Joint palette color count (default 36).")
    parser.add_argument("--side-facing", choices=("right", "left"), default="right", help="Direction Side profile faces.")
    parser.add_argument("--top-rot", type=int, choices=(0, 90, 180, 270), default=0, help="CCW rotation to make Top nose point DOWN.")
    parser.add_argument("--top-dilate", type=int, choices=(0, 1), default=1, help="1px dilation on Top mask during carving.")
    parser.add_argument("--carve-mode", choices=("smart", "strict"), default="smart", help="Silhouette carving mode.")
    parser.add_argument("--neck-z", type=int, default=-1, help="Z slice split between body and head (-1 = auto ~47%).")
    args = parser.parse_args()

    sheet = Image.open(args.sheet_4view)
    clean_sheet = chroma_key_and_despill(sheet)
    s_alpha = np.array(clean_sheet)[:, :, 3] > 0
    split_x = find_clean_split(s_alpha, axis=1)
    split_y = find_clean_split(s_alpha, axis=0)

    raw_panels: dict[str, Image.Image] = {
        "front": clean_sheet.crop((0, 0, split_x, split_y)),
        "side": clean_sheet.crop((split_x, 0, clean_sheet.width, split_y)),
        "back": clean_sheet.crop((0, split_y, split_x, clean_sheet.height)),
        "top": clean_sheet.crop((split_x, split_y, clean_sheet.width, clean_sheet.height)),
    }

    if args.side_facing == "left":
        raw_panels["side"] = raw_panels["side"].transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    if args.top_rot != 0:
        raw_panels["top"] = raw_panels["top"].rotate(args.top_rot, expand=True, resample=Image.Resampling.NEAREST)

    trimmed: dict[str, Image.Image] = {k: v.crop(tight_bbox(v)) for k, v in raw_panels.items()}

    if args.expr and args.expr.exists():
        expr_clean = chroma_key_and_despill(Image.open(args.expr))
        e_alpha = np.array(expr_clean)[:, :, 3] > 0
        e_split_x = find_clean_split(e_alpha, axis=1)
        blink_raw = expr_clean.crop((0, 0, e_split_x, expr_clean.height))
        happy_raw = expr_clean.crop((e_split_x, 0, expr_clean.width, expr_clean.height))
        trimmed["blink"] = blink_raw.crop(tight_bbox(blink_raw))
        trimmed["happy"] = happy_raw.crop(tight_bbox(happy_raw))

    if args.height == "auto":
        H = detect_native_grid_height(trimmed["front"])
    else:
        H = int(args.height)
    if H % 2 == 1:
        H += 1

    # Compute uniform voxel cell size from front view height so scale stays consistent across views
    f_im = trimmed["front"]
    s_im = trimmed["side"]
    b_im = trimmed["back"]
    t_im = trimmed["top"]

    cell_f = f_im.height / float(H)
    cell_s = s_im.height / float(H)
    cell_b = b_im.height / float(H)

    # Align X by symmetry head center across front, back, and top so side tails don't shift the body
    f_cx = compute_head_center_x(f_im, from_bottom=False)
    b_cx = compute_head_center_x(b_im, from_bottom=False)
    t_cx = compute_head_center_x(t_im, from_bottom=True)

    # Side width gives depth D
    D = max(8, int(round(s_im.width / cell_s)))
    cell_t_y = t_im.height / float(D)
    cell_t_x = cell_t_y  # Keep Top isotropic XY

    left_vox = max(f_cx / cell_f, b_cx / cell_b, t_cx / cell_t_x)
    right_vox = max(
        (f_im.width - f_cx) / cell_f,
        (b_im.width - b_cx) / cell_b,
        (t_im.width - t_cx) / cell_t_x,
    )
    W = int(math.ceil(max(left_vox, right_vox) * 2.0))
    if W % 2 == 1:
        W += 1
    dst_cx = W / 2.0

    washed_raw: dict[str, Image.Image] = {
        "front": resample_panel_washed(f_im, W, H, cell_f, f_cx, dst_cx, float(f_im.height), float(H)),
        "back": resample_panel_washed(b_im, W, H, cell_b, b_cx, dst_cx, float(b_im.height), float(H)),
        "side": resample_panel_washed(s_im, D, H, cell_s, 0.0, 0.0, float(s_im.height), float(H)),
        "top": resample_panel_washed(t_im, W, D, cell_t_x, t_cx, dst_cx, 0.0, 0.0),
    }

    for key in ("blink", "happy"):
        if key in trimmed:
            e_im = trimmed[key]
            cell_e = e_im.height / float(H)
            e_cx = compute_head_center_x(e_im, from_bottom=False)
            washed_raw[key] = resample_panel_washed(e_im, W, H, cell_e, e_cx, dst_cx, float(e_im.height), float(H))

    washed, palette = joint_palette_quantize(washed_raw, max_colors=args.colors)

    if args.out_washed:
        args.out_washed.parent.mkdir(parents=True, exist_ok=True)
        render_washed_contact_sheet(washed, palette, args.out_washed)

    # Carve full WxDxH true-color volume
    W, D, H, vol = carve_truecolor_stack(
        washed["front"],
        washed["side"],
        washed["back"],
        washed["top"],
        top_dilate=args.top_dilate,
        carve_mode=args.carve_mode,
    )

    neck_z = args.neck_z if args.neck_z > 1 else max(2, min(H - 4, int(round(H * 0.50))))
    # 2-slice overlap so head pitch/roll never opens a neck gap
    head_base_z = max(0, neck_z - 2)
    body_vol = vol[: neck_z + 1]
    head_default_vol = vol[head_base_z:]

    head_frames: dict[str, Any] = {
        "default": encode_volume_slices(head_default_vol),
    }
    for expr_key in ("blink", "happy"):
        if expr_key in washed:
            expr_vol = apply_expression_overlay(head_default_vol, head_base_z, washed["front"], washed[expr_key])
            head_frames[expr_key] = encode_volume_slices(expr_vol)

    clips = build_ginger_cat_clips(list(head_frames.keys()))

    bundle = {
        "schemaVersion": 1,
        "kind": "voxlet-asset",
        "meta": {
            "id": args.id,
            "name": args.name,
            "author": "Voxlet x Nano Banana 3",
            "version": "1.0.0",
            "tags": ["nano-banana-3", "pixel-wash", "true-color", "sprite-stack"],
            "license": "CC-BY-4.0",
        },
        "rig": {
            "id": args.id,
            "name": args.name,
            "parts": [
                {
                    "id": "body",
                    "offset": {"x": 0, "y": 0, "z": 0},
                    "model": {
                        "id": f"{args.id}-body",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                        "source": encode_volume_slices(body_vol),
                    },
                },
                {
                    "id": "head",
                    "parentId": "body",
                    "offset": {"x": 0, "y": 0, "z": int(head_base_z)},
                    "model": {
                        "id": f"{args.id}-head",
                        "pivot": {"x": 0.5, "y": 0.5, "z": 0.0},
                        "defaultFrameId": "default",
                        "frames": head_frames,
                    },
                },
            ],
            "clips": clips,
            "stateMap": {
                "rest": "idle",
                "idle": "idle",
                "happy": "happy",
                "walk": "walk",
            },
            "supportsExpression": True,
        },
        "clips": clips,
        "defaultClipId": "idle",
    }

    args.out_bundle.parent.mkdir(parents=True, exist_ok=True)
    args.out_bundle.write_text(json.dumps(bundle, indent=2), encoding="utf-8")
    print(
        json.dumps(
            {
                "ok": True,
                "dimensions": {"width": W, "depth": D, "height": H},
                "neckZ": neck_z,
                "headBaseZ": head_base_z,
                "solidVoxels": int((vol[:, :, :, 3] > 0).sum()),
                "paletteColors": len(palette),
                "headFrames": list(head_frames.keys()),
                "outBundle": str(args.out_bundle),
                "outWashed": str(args.out_washed) if args.out_washed else None,
            },
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
