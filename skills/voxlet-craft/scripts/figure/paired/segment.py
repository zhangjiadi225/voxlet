from __future__ import annotations

from collections.abc import Sequence
from typing import Any

import numpy as np
from scipy import ndimage

PARTS_ORDER: tuple[str, ...] = (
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

ESSENTIAL_PARTS: tuple[str, ...] = tuple(p for p in PARTS_ORDER if p != "accent")

REQUIRED_LANDMARKS: tuple[str, ...] = (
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

_STRUCT8 = np.ones((3, 3), dtype=np.int32)


def _rgb_to_hsv_lum(rgb: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    r, g, b = rgb[..., 0], rgb[..., 1], rgb[..., 2]
    cmax = np.maximum(np.maximum(r, g), b)
    cmin = np.minimum(np.minimum(r, g), b)
    delta = cmax - cmin

    hue = np.zeros_like(cmax)
    nz = delta > 1e-6
    rm = nz & (cmax == r)
    gm = nz & (cmax == g) & ~rm
    bm = nz & ~rm & ~gm
    hue[rm] = ((g[rm] - b[rm]) / delta[rm]) % 6.0
    hue[gm] = ((b[gm] - r[gm]) / delta[gm]) + 2.0
    hue[bm] = ((r[bm] - g[bm]) / delta[bm]) + 4.0
    hue = (hue / 6.0) % 1.0

    sat = np.where(cmax > 1e-6, delta / np.maximum(cmax, 1e-6), 0.0)
    lum = 0.299 * r + 0.587 * g + 0.114 * b
    return hue, sat, cmax, lum


def _hue_dist(h1: np.ndarray | float, h2: np.ndarray | float) -> np.ndarray:
    d = np.abs(np.asarray(h1, dtype=np.float32) - np.asarray(h2, dtype=np.float32))
    return np.minimum(d, 1.0 - d)


def _circular_mean_std(hues: np.ndarray, weights: np.ndarray) -> tuple[float, float]:
    w_sum = float(np.sum(weights))
    if w_sum <= 1e-6:
        return 0.0, 0.12
    ang = hues * (2.0 * np.pi)
    c = float(np.sum(weights * np.cos(ang))) / w_sum
    s = float(np.sum(weights * np.sin(ang))) / w_sum
    mean_h = float((np.arctan2(s, c) / (2.0 * np.pi)) % 1.0)
    r_len = float(np.clip(np.hypot(c, s), 1e-6, 1.0))
    std_h = float(np.sqrt(-2.0 * np.log(r_len)) / (2.0 * np.pi))
    return mean_h, float(np.clip(std_h, 0.04, 0.14))


def _extract_metrics(g: dict[str, Any], h: int, w: int) -> dict[str, Any]:
    lm_raw = g.get("landmarks")
    if not isinstance(lm_raw, dict):
        raise TypeError("g['landmarks'] must be a dict")
    missing_lm = [k for k in REQUIRED_LANDMARKS if k not in lm_raw]
    if missing_lm:
        raise ValueError(f"missing required landmarks: {', '.join(missing_lm)}")
    lm: dict[str, tuple[float, float]] = {
        k: (float(lm_raw[k][0]), float(lm_raw[k][1])) for k in REQUIRED_LANDMARKS
    }
    bounds = g.get("bounds")
    if isinstance(bounds, (list, tuple)) and len(bounds) == 4:
        b = tuple(float(v) for v in bounds)
    else:
        b = (0.0, 0.0, float(w - 1), float(h - 1))

    mid_x = 0.5 * (lm["eye_l"][0] + lm["eye_r"][0])
    eye_y = 0.5 * (lm["eye_l"][1] + lm["eye_r"][1])
    eye_span = max(abs(lm["eye_r"][0] - lm["eye_l"][0]), 4.0)
    head_h = max(lm["chin"][1] - lm["crown"][1], eye_span)
    face_h = max(lm["chin"][1] - eye_y, 0.15 * head_h)
    sh_cx = 0.5 * (lm["shoulder_l"][0] + lm["shoulder_r"][0])
    sh_y = 0.5 * (lm["shoulder_l"][1] + lm["shoulder_r"][1])
    sh_w = max(abs(lm["shoulder_r"][0] - lm["shoulder_l"][0]), 0.6 * eye_span)
    torso_h = max(lm["hem"][1] - sh_y, 0.4 * head_h)
    foot_cx = 0.5 * (lm["foot_l"][0] + lm["foot_r"][0])
    foot_y = 0.5 * (lm["foot_l"][1] + lm["foot_r"][1])
    foot_sep = max(abs(lm["foot_r"][0] - lm["foot_l"][0]), 0.35 * sh_w)

    return {
        "lm": lm,
        "bounds": b,
        "mid_x": mid_x,
        "eye_y": eye_y,
        "eye_span": eye_span,
        "head_h": head_h,
        "face_h": face_h,
        "sh_cx": sh_cx,
        "sh_y": sh_y,
        "sh_w": sh_w,
        "torso_h": torso_h,
        "foot_cx": foot_cx,
        "foot_y": foot_y,
        "foot_sep": foot_sep,
    }


def _estimate_color_models(
    rgb: np.ndarray,
    hue: np.ndarray,
    sat: np.ndarray,
    val: np.ndarray,
    lum: np.ndarray,
    opaque: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
) -> dict[str, Any]:
    lm = m["lm"]
    mid_x, eye_y, eye_span = m["mid_x"], m["eye_y"], m["eye_span"]
    head_h, face_h = m["head_h"], m["face_h"]
    sh_cx, sh_y, sh_w, torso_h = m["sh_cx"], m["sh_y"], m["sh_w"], m["torso_h"]
    mx, my = lm["mouth"]
    chin_y, crown_y = lm["chin"][1], lm["crown"][1]

    # Skin model from lower-center face avoiding mouth
    skin_roi = (
        opaque
        & (np.abs(xx - mid_x) <= 0.32 * eye_span)
        & (yy >= eye_y + 0.16 * face_h)
        & (yy <= chin_y - 0.10 * face_h)
        & (((xx - mx) ** 2 + (yy - my) ** 2) >= max(2.2, 0.12 * eye_span) ** 2)
    )
    if int(np.sum(skin_roi)) < 8:
        skin_roi = opaque & (np.abs(xx - mid_x) <= 0.45 * eye_span) & (yy >= eye_y) & (yy <= chin_y)
    if np.any(skin_roi):
        slum = lum[skin_roi]
        bright = slum >= np.percentile(slum, 30)
        srgb = rgb[skin_roi][bright] if np.any(bright) else rgb[skin_roi]
        skin_rgb = np.median(srgb, axis=0).astype(np.float32)
        sdist_sample = np.linalg.norm(srgb - skin_rgb[None, :], axis=-1)
        skin_thresh = float(np.clip(np.percentile(sdist_sample, 90) * 2.2 + 0.06, 0.12, 0.24))
        skin_lum = float(np.median(lum[skin_roi][bright] if np.any(bright) else slum))
        skin_sat = float(np.median(sat[skin_roi][bright] if np.any(bright) else sat[skin_roi]))
    else:
        skin_rgb = np.array([0.92, 0.84, 0.78], dtype=np.float32)
        skin_thresh, skin_lum, skin_sat = 0.18, 0.86, 0.15

    skin_dist = np.linalg.norm(rgb - skin_rgb[None, None, :], axis=-1)
    is_skin = opaque & (skin_dist <= skin_thresh) & (lum >= skin_lum - 0.28)

    # Hair model from upper-mid hair cap excluding bright low-saturation headwear & dark lineart
    hair_roi = (
        opaque
        & (np.abs(xx - mid_x) <= 0.85 * eye_span)
        & (yy >= crown_y + 0.15 * head_h)
        & (yy <= eye_y - 0.20 * head_h)
    )
    hair_chroma = hair_roi & (sat >= 0.18) & (val >= 0.16)
    hair_sample_mask = hair_chroma if int(np.sum(hair_chroma)) >= 20 else hair_roi
    if np.any(hair_sample_mask):
        hrgb = rgb[hair_sample_mask]
        hair_rgb = np.median(hrgb, axis=0).astype(np.float32)
        hair_sat = float(np.median(sat[hair_sample_mask]))
        hair_val = float(np.median(val[hair_sample_mask]))
        hair_hue, hair_hue_std = _circular_mean_std(
            hue[hair_sample_mask], sat[hair_sample_mask] + 1e-3
        )
    else:
        hair_rgb = np.array([0.25, 0.35, 0.60], dtype=np.float32)
        hair_hue, hair_hue_std, hair_sat, hair_val = 0.61, 0.08, 0.55, 0.55

    hair_dist = np.linalg.norm(rgb - hair_rgb[None, None, :], axis=-1)
    if hair_sat >= 0.18:
        is_hair_color = (
            opaque
            & (sat >= max(0.14, 0.35 * hair_sat))
            & (_hue_dist(hue, hair_hue) <= max(0.11, 2.3 * hair_hue_std))
            & (val <= min(0.96, hair_val + 0.36))
            & (val >= 0.14)
        )
    else:
        is_hair_color = opaque & (hair_dist <= 0.22)

    # Clothing dark core model from upper torso
    cloth_roi = (
        opaque
        & (np.abs(xx - sh_cx) <= 0.48 * sh_w)
        & (yy >= sh_y)
        & (yy <= lm["waist"][1] + 0.15 * torso_h)
        & ~is_skin
    )
    if np.any(cloth_roi):
        clum = lum[cloth_roi]
        dark_cut = float(np.percentile(clum, 40))
        dark_sel = cloth_roi & (lum <= max(dark_cut, 0.28))
        if int(np.sum(dark_sel)) < 8:
            dark_sel = cloth_roi
        cloth_dark_rgb = np.median(rgb[dark_sel], axis=0).astype(np.float32)
        cloth_dark_val = float(np.median(val[dark_sel]))
    else:
        cloth_dark_rgb = np.array([0.15, 0.16, 0.24], dtype=np.float32)
        cloth_dark_val = 0.22

    cloth_dark_dist = np.linalg.norm(rgb - cloth_dark_rgb[None, None, :], axis=-1)
    is_light_trim = opaque & (sat < 0.22) & (val > 0.58)
    is_dark_line = opaque & (lum < 0.26)

    # Hair background vs clothing discriminator in lower body
    hair_brighter = val > (cloth_dark_val + 0.08)
    is_hair_bg = (
        is_hair_color
        & ~is_skin
        & ~is_light_trim
        & ((hair_dist + 0.05 < cloth_dark_dist) | (hair_brighter & (sat > 0.32)))
    )

    return {
        "skin_rgb": skin_rgb,
        "skin_dist": skin_dist,
        "skin_thresh": skin_thresh,
        "skin_lum": skin_lum,
        "skin_sat": skin_sat,
        "is_skin": is_skin,
        "hair_rgb": hair_rgb,
        "hair_hue": hair_hue,
        "hair_hue_std": hair_hue_std,
        "hair_sat": hair_sat,
        "hair_val": hair_val,
        "hair_dist": hair_dist,
        "is_hair_color": is_hair_color,
        "cloth_dark_rgb": cloth_dark_rgb,
        "cloth_dark_val": cloth_dark_val,
        "cloth_dark_dist": cloth_dark_dist,
        "is_light_trim": is_light_trim,
        "is_dark_line": is_dark_line,
        "is_hair_bg": is_hair_bg,
    }


def _segment_head_region(
    opaque: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
    c: dict[str, Any],
) -> np.ndarray:
    h, _ = opaque.shape
    mid_x, eye_y, eye_span = m["mid_x"], m["eye_y"], m["eye_span"]
    face_h = m["face_h"]
    chin_y = m["lm"]["chin"][1]

    # Locate the lateral silhouette pinch right under the ear fins / cheeks
    y_lo = max(0, int(np.floor(eye_y + 0.15 * face_h)))
    y_hi = min(h - 1, int(np.ceil(chin_y + 0.12 * face_h)))
    ear_bottom_y = float(eye_y + 0.40 * face_h)
    if y_hi > y_lo:
        row_widths = np.zeros(y_hi - y_lo + 1, dtype=np.float32)
        for idx, y in enumerate(range(y_lo, y_hi + 1)):
            xs = np.flatnonzero(opaque[y])
            row_widths[idx] = float(xs[-1] - xs[0]) if xs.size >= 2 else 1e6
        if np.any(row_widths < 1e5):
            ear_bottom_y = float(y_lo + int(np.argmin(row_widths)))
    ear_bottom_y = float(np.clip(ear_bottom_y, eye_y + 0.18 * face_h, chin_y - 0.10 * face_h))

    face_half_w = 0.86 * eye_span
    u = np.clip(np.abs(xx - mid_x) / max(face_half_w, 1.0), 0.0, 1.0)
    head_bottom = chin_y - (chin_y - ear_bottom_y) * (u**2.2)

    head_mask = opaque & (
        (yy <= head_bottom)
        | (c["is_skin"] & (yy <= chin_y + 1.0) & (np.abs(xx - mid_x) <= 0.90 * eye_span))
    )
    # Keep connected component containing the face center so stray lower fragments are excluded
    labeled, ncomp = ndimage.label(head_mask, structure=_STRUCT8)
    if ncomp > 1:
        cy = int(np.clip(round(0.5 * (eye_y + chin_y)), 0, h - 1))
        cx = int(np.clip(round(mid_x), 0, opaque.shape[1] - 1))
        seed_lbl = int(labeled[cy, cx])
        if seed_lbl == 0:
            # Fallback to largest component in upper half
            upper = labeled[: max(1, int(chin_y) + 1), :]
            counts = np.bincount(upper.ravel())
            counts[0] = 0
            seed_lbl = int(np.argmax(counts)) if counts.size > 1 else 0
        if seed_lbl > 0:
            # Keep main head component plus any disconnected high curl above crown
            keep = (labeled == seed_lbl) | (
                head_mask & (yy <= m["lm"]["crown"][1] + 0.25 * m["head_h"])
            )
            head_mask = keep
    return head_mask


def _segment_eye(
    center: tuple[float, float],
    is_left: bool,
    head_mask: np.ndarray,
    sat: np.ndarray,
    lum: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
    c: dict[str, Any],
) -> np.ndarray:
    h, w = head_mask.shape
    ex, ey = center
    mid_x, eye_span, face_h = m["mid_x"], m["eye_span"], m["face_h"]

    rx_max = max(3.0, 0.34 * eye_span)
    ry_max = max(2.5, 0.45 * face_h)
    x0 = max(0, int(np.floor(ex - rx_max - 1)))
    x1 = min(w, int(np.ceil(ex + rx_max + 2)))
    y0 = max(0, int(np.floor(ey - ry_max - 2)))
    y1 = min(h, int(np.ceil(ey + ry_max + 2)))

    sub_head = head_mask[y0:y1, x0:x1]
    sub_xx = xx[y0:y1, x0:x1]
    sub_yy = yy[y0:y1, x0:x1]
    sub_lum = lum[y0:y1, x0:x1]
    sub_sat = sat[y0:y1, x0:x1]
    sub_skin = c["skin_dist"][y0:y1, x0:x1]
    sub_hair = c["is_hair_color"][y0:y1, x0:x1]

    side_ok = (sub_xx < mid_x - 0.06 * eye_span) if is_left else (sub_xx > mid_x + 0.06 * eye_span)
    ellipse = (((sub_xx - ex) / rx_max) ** 2 + ((sub_yy - ey) / ry_max) ** 2) <= 1.0
    sub_dark = sub_head & (sub_lum < 0.28)

    # Flood bangs from the top border of the search box through non-dark hair pixels
    # (4-connected and restricted above eye center so bangs cannot leak into blue/matching irises)
    bang_cand = sub_head & sub_hair & ~sub_dark & (sub_yy <= ey - 0.05 * face_h)
    bang_lbl, n_b = ndimage.label(bang_cand)
    bangs = np.zeros_like(sub_head)
    if n_b > 0 and bang_lbl.shape[0] > 0:
        top_labels = np.unique(bang_lbl[0, :])
        top_labels = top_labels[top_labels > 0]
        if top_labels.size > 0:
            bangs = np.isin(bang_lbl, top_labels)

    # Also exclude non-dark pixels strictly above the upper eyelash in each column
    above_lash = np.zeros_like(sub_head)
    lash_band = sub_dark & ellipse & side_ok & (sub_yy <= ey + 0.08 * face_h)
    for col in range(sub_head.shape[1]):
        ys = np.flatnonzero(lash_band[:, col])
        if ys.size > 0:
            top_lash = int(ys[0])
            if top_lash > 0:
                above_lash[:top_lash, col] = True
    bangs = bangs | (above_lash & ~sub_dark)

    non_skin = sub_skin > (c["skin_thresh"] * 0.82)
    sclera = (
        (sub_sat < max(0.14, c["skin_sat"] * 0.78))
        & (sub_lum > c["skin_lum"] - 0.14)
        & (sub_yy >= ey - 0.28 * face_h)
        & (sub_yy <= ey + 0.36 * face_h)
    )
    cand = sub_head & ellipse & side_ok & ~bangs & (sub_dark | non_skin | sclera)

    labeled, ncomp = ndimage.label(cand, structure=_STRUCT8)
    eye_sub = np.zeros_like(sub_head)
    if ncomp > 0:
        core = (
            ((sub_xx - ex) / (0.20 * eye_span)) ** 2 + ((sub_yy - ey) / (0.26 * face_h)) ** 2
        ) <= 1.0
        hit_labels = np.unique(labeled[core & (labeled > 0)])
        if hit_labels.size > 0:
            eye_sub = np.isin(labeled, hit_labels)
        else:
            counts = np.bincount(labeled.ravel())
            counts[0] = 0
            best = int(np.argmax(counts))
            if best > 0:
                eye_sub = labeled == best

    # Include immediately attached dark eyelash pixels and fill internal catchlight holes
    if np.any(eye_sub):
        lash_ext = (
            ndimage.binary_dilation(eye_sub, structure=_STRUCT8) & sub_dark & ellipse & side_ok
        )
        eye_sub = ndimage.binary_fill_holes(eye_sub | lash_ext) & sub_head & side_ok
    else:
        eye_sub = (
            sub_head
            & side_ok
            & (
                (((sub_xx - ex) / (0.18 * eye_span)) ** 2 + ((sub_yy - ey) / (0.22 * face_h)) ** 2)
                <= 1.0
            )
        )

    out = np.zeros((h, w), dtype=bool)
    out[y0:y1, x0:x1] = eye_sub
    return out


def _segment_mouth(
    head_mask: np.ndarray,
    eye_union: np.ndarray,
    lum: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
    c: dict[str, Any],
) -> np.ndarray:
    mx, my = m["lm"]["mouth"]
    rx = max(2.2, 0.14 * m["eye_span"])
    ry = max(1.6, 0.18 * m["face_h"])
    win = head_mask & ~eye_union & ((((xx - mx) / rx) ** 2 + ((yy - my) / ry) ** 2) <= 1.0)
    if not np.any(win):
        return win

    score = c["skin_dist"] + 0.5 * np.maximum(0.0, c["skin_lum"] - lum)
    win_scores = score[win]
    max_s = float(np.max(win_scores))
    cand = win & (score >= max(0.035, 0.45 * max_s))
    labeled, ncomp = ndimage.label(cand, structure=_STRUCT8)
    if ncomp > 0:
        best_lbl = 0
        best_dist = 1e9
        for lbl in range(1, ncomp + 1):
            ys, xs = np.nonzero(labeled == lbl)
            d = float(np.hypot(np.mean(xs) - mx, np.mean(ys) - my))
            if d < best_dist:
                best_dist = d
                best_lbl = lbl
        if best_lbl > 0:
            return labeled == best_lbl

    # Fallback: compact neighborhood around mouth landmark
    tiny = head_mask & ~eye_union & (np.abs(xx - mx) <= 1.5) & (np.abs(yy - my) <= 1.0)
    return tiny if np.any(tiny) else win


def _segment_accent(
    head_mask: np.ndarray,
    eye_union: np.ndarray,
    mouth_mask: np.ndarray,
    hue: np.ndarray,
    sat: np.ndarray,
    val: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
    c: dict[str, Any],
) -> tuple[np.ndarray, bool]:
    h, w = head_mask.shape
    mid_x, eye_y, eye_span = m["mid_x"], m["eye_y"], m["eye_span"]
    head_h, face_h = m["head_h"], m["face_h"]
    crown_y = m["lm"]["crown"][1]

    avail = head_mask & ~eye_union & ~mouth_mask
    temple_y = (yy >= crown_y + 0.32 * head_h) & (yy <= eye_y + 0.08 * face_h)
    temple_x = (np.abs(xx - mid_x) >= 0.90 * eye_span) & (np.abs(xx - mid_x) <= 2.15 * eye_span)
    temple = avail & temple_y & temple_x

    chromatic = (sat >= 0.22) & (val >= 0.20)
    h_shift = _hue_dist(hue, c["hair_hue"]) if c["hair_sat"] >= 0.18 else sat
    distinct = chromatic & (
        (h_shift >= max(0.042, 0.85 * c["hair_hue_std"]))
        | ((c["hair_dist"] >= 0.16) & (val >= c["hair_val"] + 0.05))
    )
    cand = temple & distinct

    min_area = max(10, int(0.002 * head_h * head_h))
    max_area = max(min_area + 20, int(0.12 * head_h * head_h))
    labeled, ncomp = ndimage.label(cand, structure=_STRUCT8)
    best_mask = np.zeros((h, w), dtype=bool)
    best_score = 0.0

    for lbl in range(1, ncomp + 1):
        comp = labeled == lbl
        area = int(np.sum(comp))
        if area < min_area or area > max_area:
            continue
        ys, xs = np.nonzero(comp)
        # Measure asymmetry against mirrored temple position
        mir_x = np.clip(np.rint(2.0 * mid_x - xs).astype(np.int32), 0, w - 1)
        mir_distinct = float(np.mean(distinct[ys, mir_x] & avail[ys, mir_x]))
        asym = 1.0 - mir_distinct
        chroma_score = float(np.mean(h_shift[comp] + 0.6 * c["hair_dist"][comp]))
        total_score = chroma_score * (0.4 + 1.2 * asym) * np.sqrt(float(area))
        if total_score > best_score:
            best_score = total_score
            best_mask = comp

    if np.any(best_mask):
        # Include immediate dark outline and fill internal knot/highlights
        outline = ndimage.binary_dilation(best_mask, structure=_STRUCT8) & c["is_dark_line"] & avail
        accent = ndimage.binary_fill_holes(best_mask | outline) & avail
        return accent, False

    # Fallback: consistent tiny head detail from screen-right temple
    ty = crown_y + 0.58 * head_h
    right_temple = avail & (xx > mid_x + 0.75 * eye_span) & (np.abs(yy - ty) <= 0.12 * head_h)
    if np.any(right_temple):
        ys, xs = np.nonzero(right_temple)
        cx = float(np.percentile(xs, 80))
        cy = float(np.median(ys))
    else:
        cx = mid_x + 0.95 * eye_span
        cy = ty
    rad = max(2.2, 0.045 * head_h)
    fallback = avail & (((xx - cx) ** 2 + (yy - cy) ** 2) <= rad * rad)
    if not np.any(fallback) and np.any(avail):
        ys, xs = np.nonzero(avail)
        idx = int(np.argmin((xs - cx) ** 2 + (ys - cy) ** 2))
        fallback[ys[idx], xs[idx]] = True
    return fallback, True


def _segment_feet(
    opaque: np.ndarray,
    head_mask: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
) -> tuple[np.ndarray, np.ndarray]:
    lm = m["lm"]
    foot_cx, foot_y, foot_sep = m["foot_cx"], m["foot_y"], m["foot_sep"]
    hem_y = lm["hem"][1]
    foot_top_y = min(hem_y + 0.5, foot_y - 1.0)
    max_half = 0.68 * foot_sep
    base = opaque & ~head_mask & (yy >= foot_top_y)

    foot_l = base & (xx < foot_cx) & (np.abs(xx - lm["foot_l"][0]) <= max_half)
    foot_r = base & (xx >= foot_cx) & (np.abs(xx - lm["foot_r"][0]) <= max_half)
    return foot_l, foot_r


def _segment_arm(
    shoulder: tuple[float, float],
    wrist: tuple[float, float],
    is_left: bool,
    avail: np.ndarray,
    rgb: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
    c: dict[str, Any],
) -> np.ndarray:
    sx, sy = shoulder
    wx, wy = wrist
    dx, dy = wx - sx, wy - sy
    length = max(float(np.hypot(dx, dy)), 4.0)
    ux, uy = dx / length, dy / length

    rx = xx - sx
    ry = yy - sy
    t = (rx * ux + ry * uy) / length
    t_clamped = np.clip(t, 0.0, 1.32)
    px = sx + t_clamped * length * ux
    py = sy + t_clamped * length * uy
    d_perp = np.hypot(xx - px, yy - py)

    # Sample sleeve color right along the shoulder-to-wrist midline
    midline = avail & (t >= 0.18) & (t <= 0.82) & (d_perp <= max(2.0, 0.11 * length))
    if np.any(midline):
        sleeve_rgb = np.median(rgb[midline], axis=0).astype(np.float32)
        sleeve_dist = np.linalg.norm(rgb - sleeve_rgb[None, None, :], axis=-1)
        hair_behind = c["is_hair_bg"] & (c["hair_dist"] + 0.05 < sleeve_dist)
    else:
        hair_behind = c["is_hair_bg"]

    r_sleeve = max(3.5, 0.24 * length)
    r_hand = max(3.0, 0.22 * length)
    rad = np.where(t <= 1.0, r_sleeve, r_hand)

    # Keep central apron/chest core clear of arm masks
    sh_cx, sh_w = m["sh_cx"], m["sh_w"]
    outside_core = (xx <= sh_cx - 0.34 * sh_w) if is_left else (xx >= sh_cx + 0.34 * sh_w)
    in_capsule = avail & (t >= -0.06) & (t <= 1.36) & (d_perp <= rad) & outside_core

    arm_cand = in_capsule & (~hair_behind | c["is_skin"] | c["is_light_trim"] | c["is_dark_line"])
    labeled, ncomp = ndimage.label(arm_cand, structure=_STRUCT8)
    if ncomp > 0:
        spine = in_capsule & (t >= 0.05) & (t <= 1.20) & (d_perp <= max(2.2, 0.12 * length))
        hit = np.unique(labeled[spine & (labeled > 0)])
        if hit.size > 0:
            arm_mask = np.isin(labeled, hit)
        else:
            counts = np.bincount(labeled.ravel())
            counts[0] = 0
            best = int(np.argmax(counts))
            arm_mask = labeled == best if best > 0 else arm_cand
        arm_mask = ndimage.binary_fill_holes(arm_mask) & in_capsule
        return arm_mask
    return arm_cand


def _segment_body(
    avail: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    m: dict[str, Any],
    c: dict[str, Any],
) -> np.ndarray:
    h, w = avail.shape
    lm = m["lm"]
    sh_cx, sh_y, sh_w = m["sh_cx"], m["sh_y"], m["sh_w"]
    chin_y = lm["chin"][1]
    hem_x, hem_y = lm["hem"]

    y_start = max(0, int(np.floor(sh_y)))
    y_end = min(h - 1, int(np.ceil(hem_y)))
    n_rows = max(1, y_end - y_start + 1)

    cloth_ok = avail & ~c["is_hair_bg"]
    max_gap = max(2, round(0.28 * sh_w))
    raw_wl = np.zeros(n_rows, dtype=np.float32)
    raw_wr = np.zeros(n_rows, dtype=np.float32)

    for i, y in enumerate(range(y_start, y_end + 1)):
        frac = i / max(1, n_rows - 1)
        cx = int(np.clip(round(sh_cx + frac * (hem_x - sh_cx)), 0, w - 1))
        # Scan left from center allowing narrow interior motifs (e.g., apron emblem)
        last_l = cx
        gap = 0
        for x in range(cx, -1, -1):
            if cloth_ok[y, x]:
                last_l = x
                gap = 0
            elif avail[y, x]:
                gap += 1
                if gap > max_gap:
                    break
            else:
                break
        # Scan right from center
        last_r = cx
        gap = 0
        for x in range(cx, w):
            if cloth_ok[y, x]:
                last_r = x
                gap = 0
            elif avail[y, x]:
                gap += 1
                if gap > max_gap:
                    break
            else:
                break
        raw_wl[i] = float(cx - last_l)
        raw_wr[i] = float(last_r - cx)

    # Symmetric, smooth, monotonically widening torso/skirt half-width profile
    sym_w = np.minimum(raw_wl, raw_wr)
    if n_rows >= 5:
        sym_w = ndimage.median_filter(sym_w, size=5, mode="nearest")

    fracs = np.linspace(0.0, 1.0, n_rows, dtype=np.float32)
    lo_bound = sh_w * (0.42 + 0.36 * fracs)
    hi_bound = sh_w * (0.72 + 0.85 * fracs)
    sym_w = np.clip(sym_w, lo_bound, hi_bound)

    # Enforce monotonic widening down to the lower skirt, allowing slight rounding at hem edge
    flare_end = max(1, round(0.88 * n_rows))
    sym_w[:flare_end] = np.maximum.accumulate(sym_w[:flare_end])
    if flare_end < n_rows:
        sym_w[flare_end:] = np.maximum(sym_w[flare_end:], 0.82 * sym_w[flare_end - 1])

    body = np.zeros((h, w), dtype=bool)
    for i, y in enumerate(range(y_start, y_end + 1)):
        frac = i / max(1, n_rows - 1)
        cx = sh_cx + frac * (hem_x - sh_cx)
        hw = float(sym_w[i])
        dx = np.abs(xx[y] - cx)
        in_row = avail[y] & (dx <= hw + 0.5) & ~(c["is_hair_bg"][y] & (dx > 0.82 * hw))
        body[y] = in_row

    # Neck / collar band between chin and shoulders (leaves narrow neck-side hair strands in hair_l/r)
    y_neck_lo = max(0, int(np.floor(chin_y)))
    y_neck_hi = min(h - 1, y_start)
    for y in range(y_neck_lo, y_neck_hi):
        frac = (y - chin_y) / max(sh_y - chin_y, 1.0)
        hw = sh_w * (0.36 + 0.18 * np.clip(frac, 0.0, 1.0))
        cx = m["mid_x"] + np.clip(frac, 0.0, 1.0) * (sh_cx - m["mid_x"])
        body[y] = cloth_ok[y] & (np.abs(xx[y] - cx) <= hw)

    # Keep interior holes (such as apron motifs) inside body
    body = ndimage.binary_fill_holes(body) & avail
    return body


def _rasterize_polygon(poly: Sequence[Sequence[float]], h: int, w: int) -> np.ndarray:
    pts = np.asarray(poly, dtype=np.float64)
    if pts.ndim != 2 or pts.shape[1] != 2 or pts.shape[0] < 3:
        raise ValueError("guide polygon must be an Nx2 sequence with at least 3 vertices")
    px = np.arange(w, dtype=np.float64)[None, :] + 0.5
    py = np.arange(h, dtype=np.float64)[:, None] + 0.5
    inside = np.zeros((h, w), dtype=bool)
    n = pts.shape[0]
    for i in range(n):
        x1, y1 = pts[i]
        x2, y2 = pts[(i + 1) % n]
        cond = (y1 > py) != (y2 > py)
        if not np.any(cond):
            continue
        x_int = x1 + (py - y1) * (x2 - x1) / (y2 - y1)
        inside ^= cond & (px < x_int)
    return inside


_GUIDE_FALLBACK_ROLES: dict[str, tuple[str, ...]] = {
    "eye_l": ("head",),
    "eye_r": ("head",),
    "mouth": ("head",),
    "accent": ("head",),
    "arm_l": ("body", "hair_l"),
    "arm_r": ("body", "hair_r"),
    "foot_l": ("body",),
    "foot_r": ("body",),
    "hair_l": ("body", "arm_l", "head"),
    "hair_r": ("body", "arm_r", "head"),
    "body": ("hair_l", "hair_r", "arm_l", "arm_r", "foot_l", "foot_r", "head"),
    "head": ("hair_l", "hair_r", "body"),
}


def _rasterize_guide(poly: Any, h: int, w: int) -> np.ndarray:
    if (
        isinstance(poly, (list, tuple))
        and poly
        and isinstance(poly[0], (list, tuple))
        and poly[0]
        and isinstance(poly[0][0], (list, tuple))
    ):
        poly_mask = np.zeros((h, w), dtype=bool)
        for sub_poly in poly:
            poly_mask |= _rasterize_polygon(sub_poly, h, w)
        return poly_mask
    return _rasterize_polygon(poly, h, w)


def _apply_guides(
    owner: np.ndarray,
    opaque: np.ndarray,
    guides: dict[str, Any],
) -> np.ndarray:
    h, w = opaque.shape
    part_to_id = {name: idx for idx, name in enumerate(PARTS_ORDER)}
    guide_owner = np.full((h, w), -1, dtype=np.int32)
    guided_ids: set[int] = set()
    for part_name, poly in guides.items():
        if part_name not in part_to_id:
            raise ValueError(f"unknown guide part name: {part_name}")
        pid = part_to_id[part_name]
        poly_mask = _rasterize_guide(poly, h, w) & opaque
        guided_ids.add(pid)
        guide_owner[poly_mask] = pid

    guided_union = guide_owner >= 0
    is_guided_owner = (
        np.isin(owner, list(guided_ids)) if guided_ids else np.zeros((h, w), dtype=bool)
    )
    non_guided_mask = opaque & ~guided_union & ~is_guided_owner & (owner >= 0)

    out = np.full((h, w), -1, dtype=np.int32)
    out[non_guided_mask] = owner[non_guided_mask]
    out[guided_union] = guide_owner[guided_union]

    for pid in sorted(guided_ids):
        obsolete = opaque & (out < 0) & (owner == pid)
        if not np.any(obsolete):
            continue
        pref_ids = [
            part_to_id[p]
            for p in _GUIDE_FALLBACK_ROLES[PARTS_ORDER[pid]]
            if part_to_id[p] not in guided_ids
        ]
        pool = (
            non_guided_mask & np.isin(owner, pref_ids) if pref_ids else np.zeros((h, w), dtype=bool)
        )
        if not np.any(pool):
            pool = non_guided_mask
        if np.any(pool):
            if len(pref_ids) == 1 and pool is not non_guided_mask:
                out[obsolete] = pref_ids[0]
            else:
                _, (iy, ix) = ndimage.distance_transform_edt(~pool, return_indices=True)
                out[obsolete] = owner[iy[obsolete], ix[obsolete]]
        elif np.any(guided_union):
            _, (iy, ix) = ndimage.distance_transform_edt(~guided_union, return_indices=True)
            out[obsolete] = guide_owner[iy[obsolete], ix[obsolete]]

    return out


def segment(image: np.ndarray, g: dict[str, Any]) -> dict[str, np.ndarray]:
    """Segment a frontal RGBA sprite into exclusive part masks partitioning alpha > 0."""
    arr = np.asarray(image)
    if arr.ndim != 3 or arr.shape[2] != 4:
        raise ValueError("image must be an HxWx4 RGBA array")
    h, w = arr.shape[:2]
    opaque = arr[..., 3] > 0
    if not np.any(opaque):
        raise ValueError("image has no opaque pixels")

    m = _extract_metrics(g, h, w)
    lm = m["lm"]
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    rgb = arr[..., :3].astype(np.float32) / 255.0
    hue, sat, val, lum = _rgb_to_hsv_lum(rgb)
    c = _estimate_color_models(rgb, hue, sat, val, lum, opaque, xx, yy, m)

    # 1. Head & facial features
    head_region = _segment_head_region(opaque, xx, yy, m, c)
    eye_l = _segment_eye(lm["eye_l"], True, head_region, sat, lum, xx, yy, m, c)
    eye_r = _segment_eye(lm["eye_r"], False, head_region, sat, lum, xx, yy, m, c)
    eye_union = eye_l | eye_r
    mouth = _segment_mouth(head_region, eye_union, lum, xx, yy, m, c)
    accent, accent_inferred = _segment_accent(
        head_region, eye_union, mouth, hue, sat, val, xx, yy, m, c
    )
    head = head_region & ~eye_union & ~mouth & ~accent

    # 2. Lower body: feet, arms, central torso, lateral hair
    foot_l, foot_r = _segment_feet(opaque, head_region, xx, yy, m)
    lower_avail = opaque & ~head_region & ~foot_l & ~foot_r

    arm_l = _segment_arm(lm["shoulder_l"], lm["wrist_l"], True, lower_avail, rgb, xx, yy, m, c)
    arm_r = _segment_arm(
        lm["shoulder_r"], lm["wrist_r"], False, lower_avail & ~arm_l, rgb, xx, yy, m, c
    )

    body_avail = lower_avail & ~arm_l & ~arm_r
    body = _segment_body(body_avail, xx, yy, m, c)

    rem = body_avail & ~body
    # Assign remaining lower-body pixels in the lateral hair zones to hair_l / hair_r
    foot_band = (yy >= min(lm["hem"][1] + 0.5, m["foot_y"] - 1.0)) & (
        np.abs(xx - m["foot_cx"]) <= 0.72 * m["foot_sep"]
    )
    hair_rem = rem & ~foot_band
    hair_l = hair_rem & (xx < m["mid_x"])
    hair_r = hair_rem & (xx >= m["mid_x"])

    # Assemble exclusive owner map (-1 = unassigned)
    part_masks_init: dict[str, np.ndarray] = {
        "hair_l": hair_l,
        "hair_r": hair_r,
        "foot_l": foot_l,
        "foot_r": foot_r,
        "body": body,
        "head": head,
        "eye_l": eye_l,
        "eye_r": eye_r,
        "mouth": mouth,
        "accent": accent,
        "arm_l": arm_l,
        "arm_r": arm_r,
    }
    owner = np.full((h, w), -1, dtype=np.int32)
    for idx, name in enumerate(PARTS_ORDER):
        owner[part_masks_init[name] & opaque] = idx

    # Assign any remaining unowned opaque pixels to nearest owned part
    unowned = opaque & (owner < 0)
    if np.any(unowned):
        assigned = owner >= 0
        if not np.any(assigned):
            raise ValueError("segmentation failed: no pixels assigned to any part")
        _, (iy, ix) = ndimage.distance_transform_edt(~assigned, return_indices=True)
        owner[unowned] = owner[iy[unowned], ix[unowned]]

    # 3. Optional guide polygon overrides (last guide wins)
    guides = g.get("guides")
    if guides:
        if not isinstance(guides, dict):
            raise TypeError("g['guides'] must be a dict mapping part names to polygons")
        owner = _apply_guides(owner, opaque, guides)
        if "accent" in guides:
            accent_inferred = False

    if accent_inferred and isinstance(g.get("inferred"), list):
        note = "accent: fallback temple detail"
        if note not in g["inferred"]:
            g["inferred"].append(note)

    # 4. Build ordered exclusive boolean masks & validate contract
    masks: dict[str, np.ndarray] = {name: (owner == idx) for idx, name in enumerate(PARTS_ORDER)}

    missing = [name for name in ESSENTIAL_PARTS if not np.any(masks[name])]
    if missing:
        raise ValueError(f"missing essential parts: {', '.join(missing)}")
    if not np.any(masks["accent"]):
        raise ValueError("missing part: accent")

    return masks
