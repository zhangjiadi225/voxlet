from __future__ import annotations

import numpy as np
from scipy import ndimage


def _empty_extra() -> dict[str, np.ndarray]:
    return {
        "xyz": np.zeros((0, 3), dtype=np.float32),
        "normal": np.zeros((0, 3), dtype=np.float32),
        "rgb": np.zeros((0, 3), dtype=np.uint8),
        "uv": np.zeros((0, 2), dtype=np.int32),
    }


def _disk(radius: int) -> np.ndarray:
    r = max(1, int(radius))
    yy, xx = np.ogrid[-r : r + 1, -r : r + 1]
    return (xx * xx + yy * yy) <= (r * r)


def _normalize(v: np.ndarray, fallback: tuple[float, float, float]) -> np.ndarray:
    norm = np.linalg.norm(v, axis=-1, keepdims=True)
    bad = (~np.isfinite(norm)) | (norm < 1e-6)
    safe_norm = np.where(bad, 1.0, norm)
    out = v / safe_norm
    if np.any(bad):
        fb = np.asarray(fallback, dtype=out.dtype)
        out = np.where(bad, fb, out)
    return out


def _cubic_smooth_curve(t: np.ndarray, knots_t: np.ndarray, knots_v: np.ndarray) -> np.ndarray:
    """Monotone-friendly smooth interpolation (PCHIP-style Hermite) in pure numpy."""
    kt = np.asarray(knots_t, dtype=np.float64)
    kv = np.asarray(knots_v, dtype=np.float64)
    h = np.diff(kt)
    delta = np.diff(kv) / np.maximum(h, 1e-9)
    n = len(kt)
    m = np.zeros(n, dtype=np.float64)
    if n == 2:
        m[:] = delta[0]
    else:
        for i in range(1, n - 1):
            if delta[i - 1] * delta[i] > 0.0:
                w1 = 2.0 * h[i] + h[i - 1]
                w2 = h[i] + 2.0 * h[i - 1]
                m[i] = (w1 + w2) / (w1 / delta[i - 1] + w2 / delta[i])
            else:
                m[i] = 0.0
        m[0] = ((2.0 * h[0] + h[1]) * delta[0] - h[0] * delta[1]) / (h[0] + h[1])
        if np.sign(m[0]) != np.sign(delta[0]):
            m[0] = 0.0
        elif abs(m[0]) > 3.0 * abs(delta[0]):
            m[0] = 3.0 * delta[0]
        m[-1] = ((2.0 * h[-1] + h[-2]) * delta[-1] - h[-1] * delta[-2]) / (h[-1] + h[-2])
        if np.sign(m[-1]) != np.sign(delta[-1]):
            m[-1] = 0.0
        elif abs(m[-1]) > 3.0 * abs(delta[-1]):
            m[-1] = 3.0 * delta[-1]

    tc = np.clip(np.asarray(t, dtype=np.float64), kt[0], kt[-1])
    idx = np.clip(np.searchsorted(kt, tc, side="right") - 1, 0, n - 2)
    hi = h[idx]
    s = (tc - kt[idx]) / np.maximum(hi, 1e-9)
    s2 = s * s
    s3 = s2 * s
    h00 = 2.0 * s3 - 3.0 * s2 + 1.0
    h10 = s3 - 2.0 * s2 + s
    h01 = -2.0 * s3 + 3.0 * s2
    h11 = s3 - s2
    return h00 * kv[idx] + h10 * hi * m[idx] + h01 * kv[idx + 1] + h11 * hi * m[idx + 1]


def _fit_cranium_rows(
    head_mask: np.ndarray,
    y_crown: float,
    y_chin: float,
    cx_ref: float,
    t_eye: float,
    eye_span: float,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Recover row-by-row smoothed cranium center and half-width excluding flyaway & ear fins."""
    H, W = head_mask.shape
    h_head = max(8.0, y_chin - y_crown)
    filled = ndimage.binary_fill_holes(head_mask)

    # Restrict skull fitting vertically to [y_crown, y_chin] so top flyaway curls are excluded.
    yy_all = np.arange(H, dtype=np.float64)
    in_band = (yy_all >= np.floor(y_crown)) & (yy_all <= np.ceil(y_chin))
    band_mask = filled & in_band[:, None]

    # Morphological opening strips thin flyaway strands, ear fin tips, and detached locks.
    r_open = max(3, round(0.095 * h_head))
    opened = ndimage.binary_opening(band_mask, structure=_disk(r_open))
    if np.any(opened):
        labels, n_comp = ndimage.label(opened)
        if n_comp > 1:
            cy_seed = int(np.clip(round(y_crown + 0.55 * h_head), 0, H - 1))
            cx_seed = int(np.clip(round(cx_ref), 0, W - 1))
            seed_lbl = labels[cy_seed, cx_seed]
            if seed_lbl > 0:
                opened = labels == seed_lbl
            else:
                sizes = ndimage.sum(opened, labels, index=np.arange(1, n_comp + 1))
                opened = labels == (int(np.argmax(sizes)) + 1)
    else:
        opened = band_mask.copy()

    # Measure raw silhouette spans (full head_mask) and opened core spans per row.
    np.arange(W, dtype=np.float64)
    has_head = np.any(filled, axis=1)
    head_left = np.full(H, cx_ref, dtype=np.float64)
    head_right = np.full(H, cx_ref, dtype=np.float64)
    if np.any(has_head):
        first_idx = np.argmax(filled, axis=1)
        last_idx = W - 1 - np.argmax(filled[:, ::-1], axis=1)
        head_left[has_head] = first_idx[has_head].astype(np.float64)
        head_right[has_head] = last_idx[has_head].astype(np.float64)

    has_open = np.any(opened, axis=1)
    open_left = np.full(H, np.nan, dtype=np.float64)
    open_right = np.full(H, np.nan, dtype=np.float64)
    if np.any(has_open):
        o_first = np.argmax(opened, axis=1)
        o_last = W - 1 - np.argmax(opened[:, ::-1], axis=1)
        open_left[has_open] = o_first[has_open].astype(np.float64)
        open_right[has_open] = o_last[has_open].astype(np.float64)

    # Interpolate opened spans over [y_crown, y_chin] and smooth out any residual ear-fin flare.
    y0 = max(0, int(np.floor(y_crown)))
    y1 = min(H - 1, int(np.ceil(y_chin)))
    rows = np.arange(y0, y1 + 1, dtype=np.int32)
    t_rows = np.clip((rows.astype(np.float64) - y_crown) / h_head, 0.0, 1.0)

    valid = np.isfinite(open_left[rows]) & np.isfinite(open_right[rows])
    if np.count_nonzero(valid) >= 4:
        o_cx = 0.5 * (open_left[rows] + open_right[rows])
        o_rx = 0.5 * (open_right[rows] - open_left[rows])
        v_idx = np.where(valid)[0]
        cx_interp = np.interp(np.arange(len(rows)), v_idx, o_cx[v_idx])
        rx_interp = np.interp(np.arange(len(rows)), v_idx, o_rx[v_idx])
    else:
        cx_interp = np.full(len(rows), cx_ref, dtype=np.float64)
        rx_interp = 0.5 * (head_right[rows] - head_left[rows])

    # Keep skull axis anchored close to landmark center so asymmetric accents don't skew it.
    sig_cx = max(2.0, 0.14 * h_head)
    cx_smooth = 0.72 * cx_ref + 0.28 * ndimage.gaussian_filter1d(
        cx_interp, sigma=sig_cx, mode="nearest"
    )

    k_med = max(3, round(0.13 * h_head) | 1)
    rx_med = ndimage.median_filter(rx_interp, size=k_med, mode="nearest")
    rx_s = ndimage.gaussian_filter1d(rx_med, sigma=max(1.5, 0.055 * h_head), mode="nearest")

    # Suppress residual lateral ear-fin bulges below the upper dome peak.
    upper_sel = (t_rows >= 0.20) & (t_rows <= 0.58)
    if np.any(upper_sel):
        peak_local = int(np.argmax(rx_s[upper_sel]))
        peak_idx = int(np.where(upper_sel)[0][peak_local])
        rx_peak = float(rx_s[peak_idx])
    else:
        peak_idx = len(rows) // 2
        rx_peak = float(np.max(rx_s)) if len(rx_s) else 0.5 * h_head

    # Below peak, suppress outward spikes beyond gentle monotonic taper.
    if peak_idx < len(rows) - 2:
        taper_cap = np.minimum.accumulate(rx_s[peak_idx:])
        # Allow a tiny soft cheek fullness (+3% of peak) while rejecting ear-fin spikes.
        rx_s[peak_idx:] = np.minimum(rx_s[peak_idx:], taper_cap + 0.03 * rx_peak)
        rx_s = ndimage.gaussian_filter1d(rx_s, sigma=max(1.2, 0.045 * h_head), mode="nearest")

    # Ensure eye/cheek row supports the eyes without exceeding observed head bounds.
    eye_min_rx = 0.5 * eye_span + max(4.0, 0.22 * eye_span)
    eye_band = np.exp(-0.5 * ((t_rows - t_eye) / 0.11) ** 2)
    rx_s = np.maximum(rx_s, eye_min_rx * eye_band)

    # Smooth elliptical polar closure at crown (t -> 0) and chin (t -> 1).
    pole_env = 2.0 * np.sqrt(np.clip(t_rows * (1.0 - t_rows), 0.0, 0.25))
    rx_cap_poles = np.maximum(1.5, rx_peak * np.minimum(1.0, pole_env / 0.55))
    rx_s = np.minimum(rx_s, rx_cap_poles)

    # Clamp strictly inside observed head_mask horizontal bounds per row.
    max_left = np.maximum(0.0, cx_smooth - head_left[rows])
    max_right = np.maximum(0.0, head_right[rows] - cx_smooth)
    rx_bound = np.minimum(max_left, max_right)
    # Allow slight asymmetry recovery if head_mask is slightly shifted on a row.
    rx_clamped = np.minimum(rx_s, np.maximum(rx_bound, 0.5 * (head_right[rows] - head_left[rows])))
    cx_clamped = np.clip(
        cx_smooth,
        head_left[rows] + rx_clamped,
        np.maximum(head_left[rows] + rx_clamped, head_right[rows] - rx_clamped),
    )
    # Final safety clamp so [cx - rx, cx + rx] stays inside [head_left, head_right].
    rx_final = np.minimum(
        rx_clamped,
        np.maximum(0.0, np.minimum(cx_clamped - head_left[rows], head_right[rows] - cx_clamped)),
    )

    cx_full = np.full(H, cx_ref, dtype=np.float64)
    rx_full = np.zeros(H, dtype=np.float64)
    cx_full[rows] = cx_clamped
    rx_full[rows] = rx_final
    return cx_full, rx_full, head_left, head_right, opened


def _profile_eval(
    t: np.ndarray,
    head_depth: float,
    t_eye: float,
    t_mouth: float,
    chin_taper: float,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Evaluate smooth (d_mid, r_front, r_back, p_front, p_back) as functions of t in [0, 1]."""
    tc = np.clip(np.asarray(t, dtype=np.float64), 0.0, 1.0)
    R = 0.5 * head_depth

    t_brow = float(np.clip(t_eye - 0.16, 0.32, t_eye - 0.06))
    t_dome = float(np.clip(0.5 * (0.16 + t_brow), 0.24, t_brow - 0.06))
    t_upper = float(np.clip(0.45 * t_dome, 0.10, 0.20))
    knots = np.array([0.0, t_upper, t_dome, t_brow, t_eye, t_mouth, 1.0], dtype=np.float64)
    for i in range(1, len(knots)):
        if knots[i] <= knots[i - 1] + 0.015:
            knots[i] = min(0.995, knots[i - 1] + 0.015)
    knots[-1] = 1.0

    # Localized C1 polar closures: soft upper dome at crown, chin closure only below mouth.
    t_top_cap = float(np.clip(0.85 * t_dome, 0.22, 0.38))
    t_bot_cap = float(np.clip(1.12 * (1.0 - t_mouth), 0.055, 0.22))
    s_top = np.clip(tc / t_top_cap, 0.0, 1.0)
    c_top = np.sqrt(s_top * (2.0 - s_top))
    s_bot = np.clip((1.0 - tc) / t_bot_cap, 0.0, 1.0)
    c_bot = np.sqrt(s_bot * (2.0 - s_bot))
    pole_env = c_top * c_bot

    # Asymmetrical AP center: dome near 0, lower ring center shifts markedly forward toward chin/neck.
    d_mouth_mid = 0.30 + 0.12 * chin_taper
    d_chin_mid = 0.26 + 0.12 * chin_taper
    d_mid_k = R * np.array(
        [
            -0.06,
            -0.05,
            -0.03,
            0.03,
            0.20,
            d_mouth_mid,
            d_chin_mid,
        ],
        dtype=np.float64,
    )
    # Front half-depth: vertical brow-to-mouth frontal silhouette near 80-90% R, closing only under mouth.
    m_front_k = np.array(
        [
            0.94,
            0.97,
            0.98,
            0.87,
            0.68,
            0.40 + 0.10 * chin_taper,
            0.35 + 0.08 * chin_taper,
        ],
        dtype=np.float64,
    )
    # Back half-depth: full upper occiput, tapering earlier below brow into a clean nape tuck.
    m_back_k = np.array(
        [
            0.95,
            1.02,
            1.04,
            0.93,
            0.74,
            0.46,
            0.38,
        ],
        dtype=np.float64,
    )

    d_mid = _cubic_smooth_curve(tc, knots, d_mid_k)
    m_front = _cubic_smooth_curve(tc, knots, m_front_k)
    m_back = _cubic_smooth_curve(tc, knots, m_back_k)

    # Normalize peak total depth (r_front + r_back) to match head_depth accurately.
    t_probe = np.linspace(0.05, 0.95, 181)
    st_p = np.clip(t_probe / t_top_cap, 0.0, 1.0)
    sb_p = np.clip((1.0 - t_probe) / t_bot_cap, 0.0, 1.0)
    env_p = np.sqrt(st_p * (2.0 - st_p)) * np.sqrt(sb_p * (2.0 - sb_p))
    tot_p = env_p * (
        _cubic_smooth_curve(t_probe, knots, m_front_k)
        + _cubic_smooth_curve(t_probe, knots, m_back_k)
    )
    scale = 2.0 / max(float(np.max(tot_p)), 1e-6)

    r_front = R * scale * pole_env * m_front
    r_back = R * scale * pole_env * m_back

    # Broad convex cheek/eye front keeping the full eye region within less-sloped frontal width.
    s_lo = np.clip((tc - (t_brow - 0.14)) / 0.16, 0.0, 1.0)
    w_lo = s_lo * s_lo * (3.0 - 2.0 * s_lo)
    s_hi = np.clip((1.0 - tc) / max(0.04, 1.0 - t_mouth), 0.0, 1.0)
    w_hi = s_hi * s_hi * (3.0 - 2.0 * s_hi)
    face_plate = w_lo * (0.25 + 0.75 * w_hi)
    p_front = 2.06 + 0.86 * face_plate
    p_back = np.full_like(tc, 2.06)
    return d_mid, r_front, r_back, p_front, p_back


def _hair_ridge_field(theta: np.ndarray, t: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Return (ridge_height_unit, lock_tone_signal) along curved scalp strand paths."""
    # Gentle strand flow fanning from crown and curving smoothly down the back scalp.
    phi = theta + 0.09 * np.sin(np.pi * t) * np.cos(theta)
    # Multi-harmonic natural lock divisions (avoids mechanical uniform stripes).
    lock_primary = 0.66 * np.cos(9.0 * phi) + 0.34 * np.cos(14.0 * phi + 1.15)
    lock_fine = 0.18 * np.cos(27.0 * phi + 0.45 * np.sin(6.0 * t))

    # Fade ridges smoothly to 0 at crown pole, chin/nape bottom, and front face hemisphere.
    back_weight = np.clip((-np.sin(theta) + 0.12) / 0.42, 0.0, 1.0)
    back_weight = back_weight * back_weight * (3.0 - 2.0 * back_weight)
    vert_weight = np.sin(np.pi * np.clip(t, 0.0, 1.0)) ** 0.85

    # Positive ridge crests with softer narrow valleys.
    ridge_shape = 0.55 + 0.45 * np.tanh(1.35 * (lock_primary + 0.25 * lock_fine))
    ridge_unit = ridge_shape * back_weight * vert_weight
    tone_sig = lock_primary + lock_fine
    return ridge_unit, tone_sig


def _analyze_head_palette(
    head_rgba: np.ndarray,
    head_mask: np.ndarray,
    g: dict,
    y_crown: float,
    y_chin: float,
    cx_full: np.ndarray,
    rx_full: np.ndarray,
) -> dict:
    """Measure face, hair swatch ramp, borrowed hair streaks, and optional crown headband from artwork."""
    H, W = head_mask.shape
    rgb = head_rgba[..., :3].astype(np.float64)
    lum = 0.299 * rgb[..., 0] + 0.587 * rgb[..., 1] + 0.114 * rgb[..., 2]
    cmax = np.max(rgb, axis=-1)
    cmin = np.min(rgb, axis=-1)
    sat = (cmax - cmin) / np.maximum(cmax, 1.0)

    lm = g["landmarks"]
    eye_l = np.asarray(lm["eye_l"], dtype=np.float64)
    eye_r = np.asarray(lm["eye_r"], dtype=np.float64)
    mouth = np.asarray(lm["mouth"], dtype=np.float64)
    np.asarray(lm["chin"], dtype=np.float64)
    h_head = max(8.0, y_chin - y_crown)
    eye_mid = 0.5 * (eye_l + eye_r)
    t_eye = float(np.clip((eye_mid[1] - y_crown) / h_head, 0.45, 0.88))

    yy, xx = np.mgrid[0:H, 0:W]
    t_grid = (yy.astype(np.float64) - y_crown) / h_head
    rx_safe = np.maximum(rx_full[:, None], 1.0)
    u_grid = (xx.astype(np.float64) - cx_full[:, None]) / rx_safe

    # 1. Measure face/skin color from lower-face landmarks (mouth, mid-eye-chin, cheeks).
    r_sample = max(2.5, 0.065 * h_head)
    cheek_l = np.array([eye_l[0], min(y_chin - 2.0, eye_l[1] + 0.10 * h_head)])
    cheek_r = np.array([eye_r[0], min(y_chin - 2.0, eye_r[1] + 0.10 * h_head)])
    nose_pt = np.array([0.5 * (eye_mid[0] + mouth[0]), 0.55 * eye_mid[1] + 0.45 * mouth[1]])
    face_seed = np.zeros((H, W), dtype=bool)
    for pt in (mouth, cheek_l, cheek_r, nose_pt):
        face_seed |= ((xx - pt[0]) ** 2 + (yy - pt[1]) ** 2) <= (r_sample * r_sample)
    face_seed &= head_mask
    if np.count_nonzero(face_seed) >= 5:
        # Take brighter half of face seeds to avoid mouth/lash dark lines.
        f_cols = rgb[face_seed]
        f_lums = lum[face_seed]
        bright_sel = f_lums >= np.percentile(f_lums, 45.0)
        face_med = np.median(f_cols[bright_sel], axis=0)
    else:
        face_med = np.array([235.0, 215.0, 200.0], dtype=np.float64)

    dist_face = np.linalg.norm(rgb - face_med[None, None, :], axis=-1)
    # Geometric face zone around eyes/cheeks/mouth/chin.
    face_geom = (
        head_mask
        & (t_grid >= max(0.45, t_eye - 0.18))
        & (t_grid <= 1.03)
        & (np.abs(u_grid) <= 0.78)
    )
    is_face = face_geom & (dist_face < 58.0)
    # Also mark the eye/mouth core itself as face-side so eye pixels never leak to back.
    eye_r_rad = max(3.0, 0.16 * abs(eye_r[0] - eye_l[0]))
    for pt in (eye_l, eye_r, mouth):
        is_face |= head_mask & (((xx - pt[0]) ** 2 + (yy - pt[1]) ** 2) <= (eye_r_rad * eye_r_rad))

    # 2. Measure interior hair cap pixels (guaranteed hair, well inside silhouette and above eyes).
    edt_head = ndimage.distance_transform_edt(head_mask)
    cap_mask = (
        head_mask
        & (~is_face)
        & (edt_head >= 2.2)
        & (t_grid >= 0.16)
        & (t_grid <= min(0.62, t_eye - 0.08))
        & (np.abs(u_grid) <= 0.68)
        & (dist_face > 42.0)
    )
    if np.count_nonzero(cap_mask) < 25:
        cap_mask = (
            head_mask
            & (~is_face)
            & (edt_head >= 1.2)
            & (t_grid >= 0.10)
            & (t_grid <= 0.70)
            & (dist_face > 38.0)
        )
    if np.count_nonzero(cap_mask) < 10:
        cap_mask = head_mask & (~is_face)

    cap_rgb = rgb[cap_mask]
    cap_lum = lum[cap_mask]
    cap_sat = sat[cap_mask]
    cap_u = u_grid[cap_mask]
    if len(cap_rgb) >= 15:
        # Exclude bright desaturated headband/specular outliers and dark ink outline pixels.
        med_lum = float(np.median(cap_lum))
        med_sat = float(np.median(cap_sat))
        keep_hair = ~((cap_lum > med_lum + 42.0) & (cap_sat < max(0.22, 0.65 * med_sat))) & (
            cap_lum >= 0.42 * med_lum
        )
        if np.count_nonzero(keep_hair) >= 12:
            cap_rgb = cap_rgb[keep_hair]
            cap_lum = cap_lum[keep_hair]
            cap_u = cap_u[keep_hair]

    if len(cap_rgb) == 0:
        cap_rgb = np.array([[70.0, 80.0, 120.0]], dtype=np.float64)
        cap_lum = np.array([82.0], dtype=np.float64)
        cap_u = np.array([0.0], dtype=np.float64)

    def _band_mean(p_lo: float, p_hi: float) -> np.ndarray:
        lo = np.percentile(cap_lum, p_lo)
        hi = np.percentile(cap_lum, p_hi)
        sel = (cap_lum >= lo) & (cap_lum <= hi)
        if not np.any(sel):
            return np.median(cap_rgb, axis=0)
        return np.mean(cap_rgb[sel], axis=0)

    c_deep = _band_mean(10.0, 22.0)
    c_dark = _band_mean(24.0, 40.0)
    c_mid = _band_mean(46.0, 64.0)
    c_light = _band_mean(74.0, 88.0)
    c_spec = _band_mean(92.0, 98.5)
    hair_mid_lum = float(0.299 * c_mid[0] + 0.587 * c_mid[1] + 0.114 * c_mid[2])
    deep_lum = float(0.299 * c_deep[0] + 0.587 * c_deep[1] + 0.114 * c_deep[2])
    if hair_mid_lum > 1e-3 and deep_lum < 0.48 * hair_mid_lum:
        c_deep = 0.55 * c_deep + 0.45 * c_dark
    hair_ramp = np.stack([c_deep, c_dark, c_mid, c_light, c_spec], axis=0)

    # Build a 1D borrowed hair hue/tone streak strip from clean interior columns across the hair cap.
    n_streak = 48
    streak_rgb = np.tile(c_mid[None, :], (n_streak, 1))
    if len(cap_u) >= 20:
        d_hair = np.linalg.norm(cap_rgb - c_mid[None, :], axis=-1)
        valid_s = d_hair <= max(52.0, float(np.percentile(d_hair, 82.0)))
        if np.count_nonzero(valid_s) >= 12:
            su = cap_u[valid_s]
            sc = cap_rgb[valid_s]
            edges = np.linspace(-0.68, 0.68, n_streak + 1)
            for b in range(n_streak):
                m_b = (su >= edges[b]) & (su < edges[b + 1])
                if np.any(m_b):
                    streak_rgb[b] = np.median(sc[m_b], axis=0)
            streak_rgb = ndimage.gaussian_filter1d(streak_rgb, sigma=1.8, axis=0, mode="wrap")

    # 3. Detect optional bright crown headband / tiara ruffle along upper outer rim.
    dist_hair_mid = np.linalg.norm(rgb - c_mid[None, None, :], axis=-1)
    upper_rim = (
        head_mask
        & (~is_face)
        & (t_grid >= -0.02)
        & (t_grid <= min(0.58, t_eye - 0.14))
        & ((t_grid <= 0.19) | (np.abs(u_grid) >= 0.70))
    )
    is_band = (
        upper_rim & (dist_hair_mid > 52.0) & (lum > max(150.0, hair_mid_lum + 48.0)) & (sat < 0.35)
    )
    has_band = int(np.count_nonzero(is_band)) >= 18
    if has_band:
        b_rgb = rgb[is_band]
        b_lum = lum[is_band]
        band_med = np.median(b_rgb, axis=0)
        lo_b = b_lum <= np.percentile(b_lum, 30.0)
        band_dark = np.mean(b_rgb[lo_b], axis=0) if np.any(lo_b) else band_med * 0.85
        band_t_max = float(np.clip(np.percentile(t_grid[is_band], 95.0), 0.15, 0.56))
    else:
        band_med = c_light
        band_dark = c_mid
        band_t_max = 0.0

    # 4. Build fringe-free interior hair & face lookup maps so silhouette dark outlines never bleed.
    interior_hair_mask = (
        head_mask & (~is_face) & (~is_band) & (edt_head >= 2.2) & (lum >= 0.55 * hair_mid_lum)
    )
    if np.count_nonzero(interior_hair_mask) < 16:
        interior_hair_mask = head_mask & (~is_face) & (~is_band) & (edt_head >= 1.2)
    if np.count_nonzero(interior_hair_mask) < 8:
        interior_hair_mask = head_mask & (~is_face)
    if np.any(interior_hair_mask):
        _, idx_ih = ndimage.distance_transform_edt(~interior_hair_mask, return_indices=True)
        interior_hair_rgb = rgb[idx_ih[0], idx_ih[1]]
    else:
        interior_hair_rgb = np.broadcast_to(c_mid[None, None, :], (H, W, 3)).copy()

    face_med_lum = float(0.299 * face_med[0] + 0.587 * face_med[1] + 0.114 * face_med[2])
    interior_face_mask = head_mask & is_face & (edt_head >= 1.5) & (lum >= 0.65 * face_med_lum)
    if np.count_nonzero(interior_face_mask) < 10:
        interior_face_mask = head_mask & is_face
    if np.any(interior_face_mask):
        _, idx_if = ndimage.distance_transform_edt(~interior_face_mask, return_indices=True)
        interior_face_rgb = rgb[idx_if[0], idx_if[1]]
    else:
        interior_face_rgb = np.broadcast_to(face_med[None, None, :], (H, W, 3)).copy()

    return {
        "face_med": face_med,
        "is_face": is_face,
        "is_band": is_band,
        "has_band": has_band,
        "band_med": band_med,
        "band_dark": band_dark,
        "band_t_max": band_t_max,
        "hair_ramp": hair_ramp,
        "streak_rgb": streak_rgb,
        "interior_hair_rgb": interior_hair_rgb,
        "interior_face_rgb": interior_face_rgb,
    }


def _sample_ramp(ramp: np.ndarray, tone: np.ndarray) -> np.ndarray:
    """Piecewise-linear RGB interpolation across 5-stop hair tone ramp."""
    t_scaled = np.clip(tone, 0.0, 1.0) * (len(ramp) - 1)
    idx0 = np.clip(np.floor(t_scaled).astype(np.int32), 0, len(ramp) - 2)
    frac = (t_scaled - idx0)[..., None]
    return ramp[idx0] * (1.0 - frac) + ramp[idx0 + 1] * frac


def _color_core_points(
    xyz: np.ndarray,
    theta: np.ndarray,
    t: np.ndarray,
    d_mid_pt: np.ndarray,
    r_depth: float,
    t_mouth: float,
    head_rgba: np.ndarray,
    head_mask: np.ndarray,
    palette: dict,
) -> np.ndarray:
    """Synthesize coherent hair texture, curved locks, subtle highlight, and tapered crown headband."""
    H, W = head_mask.shape
    _, tone_sig = _hair_ridge_field(theta, t)

    # Vertical ambient shading: fuller upper scalp, deeper nape/bottom.
    v_tone = 0.57 - 0.26 * np.clip(t, 0.0, 1.0) ** 1.35

    # Subtle curved scalp highlight ribbon following crown curvature, broken by locks.
    t_hl = 0.28 + 0.04 * np.cos(2.0 * theta)
    hl_band = np.exp(-0.5 * ((t - t_hl) / 0.085) ** 2)
    hl_mod = hl_band * np.clip(0.45 + 0.55 * tone_sig, 0.0, 1.0)

    # Coherent slightly darkened bottom/nape hair edge.
    nape_ao = 0.12 * np.clip((t - 0.80) / 0.20, 0.0, 1.0) ** 1.4

    tone = np.clip(v_tone + 0.13 * tone_sig + 0.18 * hl_mod - nape_ao, 0.0, 1.0)
    rgb = _sample_ramp(palette["hair_ramp"], tone)

    # Blend 22% borrowed streak chromaticity wrapped smoothly around back azimuth.
    streak = palette["streak_rgb"]
    n_s = len(streak)
    phi_wrap = ((theta + 0.09 * np.sin(np.pi * t) * np.cos(theta)) / (2.0 * np.pi)) % 1.0
    s_pos = phi_wrap * n_s
    s0 = np.floor(s_pos).astype(np.int32) % n_s
    s1 = (s0 + 1) % n_s
    sf = (s_pos - np.floor(s_pos))[:, None]
    borrowed = streak[s0] * (1.0 - sf) + streak[s1] * sf
    rgb = 0.78 * rgb + 0.22 * borrowed

    # Fringe-free lateral transition on front-side bridge points (sin(theta) > 0.0):
    # sample nearby interior hair blue only (never dark outlines or white headband streaks).
    sin_all = np.sin(theta)
    ix_all = np.clip(np.round(xyz[:, 0]).astype(np.int32), 0, W - 1)
    iy_all = np.clip(np.round(xyz[:, 1]).astype(np.int32), 0, H - 1)
    front_side = sin_all > 0.0
    if np.any(front_side):
        ix = ix_all[front_side]
        iy = iy_all[front_side]
        obs_ok = head_mask[iy, ix] & (~palette["is_face"][iy, ix])
        if np.any(obs_ok):
            idx_fs = np.where(front_side)[0][obs_ok]
            obs_col = palette["interior_hair_rgb"][iy[obs_ok], ix[obs_ok]] * 0.97
            w_obs = np.clip((sin_all[idx_fs] / 0.45) ** 0.85, 0.0, 0.84)
            rgb[idx_fs] = rgb[idx_fs] * (1.0 - w_obs[:, None]) + obs_col * w_obs[:, None]

        # Clean skin tone on cheek & under-chin curves (never bleed hair color into chin underside).
        cheek_ok = head_mask[iy, ix] & palette["is_face"][iy, ix] & (sin_all[front_side] > 0.16)
        if np.any(cheek_ok):
            idx_ck = np.where(front_side)[0][cheek_ok]
            under_chin = np.clip((t[idx_ck] - t_mouth) / max(0.04, 1.0 - t_mouth), 0.0, 1.0)
            skin_shade = (0.90 + 0.08 * np.clip(sin_all[idx_ck], 0.0, 1.0)) * (
                1.0 - 0.10 * under_chin
            )
            obs_ck = palette["interior_face_rgb"][iy[cheek_ok], ix[cheek_ok]] * skin_shade[:, None]
            w_ck = np.clip((sin_all[idx_ck] - 0.16) / 0.24, 0.0, 1.0)[:, None]
            rgb[idx_ck] = rgb[idx_ck] * (1.0 - w_ck) + obs_ck * w_ck

    # Optional tapered crown headband as a gentle arch near the frontal crest (never duplicated on rear).
    if palette["has_band"]:
        band_t_max = palette["band_t_max"]
        t_norm = np.clip(t / max(band_t_max, 0.22), 0.0, 1.25)
        d_band_center = d_mid_pt + (0.09 - 0.11 * np.minimum(t_norm, 1.0)) * r_depth
        taper = np.clip(1.0 - 0.74 * (np.minimum(t_norm, 1.0) ** 1.3), 0.0, 1.0)
        arch_angle = np.arctan2(np.cos(theta), np.maximum(0.05, 1.0 - 1.8 * t))
        scallop = 0.015 * r_depth * taper * np.sin(18.0 * arch_angle)
        band_half_w = 0.125 * r_depth * taper + scallop

        d_rel = np.abs(xyz[:, 2] - d_band_center) / np.maximum(band_half_w, 0.6)
        w_d = np.clip((1.10 - d_rel) / 0.22, 0.0, 1.0)
        w_d = w_d * w_d * (3.0 - 2.0 * w_d)

        w_t = np.clip((band_t_max + 0.015 - t) / 0.06, 0.0, 1.0)
        w_t = w_t * w_t * (3.0 - 2.0 * w_t)

        # Keep band strictly along frontal-lateral crest; cut off cleanly before rear occiput.
        w_front = np.clip((0.52 - sin_all) / 0.24, 0.0, 1.0)
        w_front = w_front * w_front * (3.0 - 2.0 * w_front)
        w_rear = np.clip((sin_all + 0.26) / 0.22, 0.0, 1.0)
        w_rear = w_rear * w_rear * (3.0 - 2.0 * w_rear)

        w_band = w_d * w_t * w_front * w_rear * (~palette["is_face"][iy_all, ix_all])
        band_sel = w_band > 0.01
        if np.any(band_sel):
            ruffle_fold = 0.5 + 0.5 * np.cos(18.0 * arch_angle[band_sel])
            edge_dist = np.clip(d_rel[band_sel], 0.0, 1.0)
            edge_shade = 1.0 - 0.12 * (edge_dist**2)
            b_col = (
                palette["band_dark"][None, :] * (1.0 - 0.72 * ruffle_fold[:, None])
                + palette["band_med"][None, :] * (0.72 * ruffle_fold[:, None])
            ) * edge_shade[:, None]
            wb = w_band[band_sel, None]
            rgb[band_sel] = rgb[band_sel] * (1.0 - wb) + b_col * wb

    return np.clip(np.round(rgb), 0.0, 255.0).astype(np.uint8)


def head_sections(
    image: np.ndarray,
    g: dict,
    layers: dict[str, np.ndarray],
) -> tuple[np.ndarray, np.ndarray, dict[str, np.ndarray]]:
    """Reconstruct smooth 3D head depth/back maps and inferred side+rear particle shell."""
    H, W = image.shape[:2]
    head_rgba = layers["head"]
    head_mask = head_rgba[..., 3] > 0

    depth = np.full((H, W), np.nan, dtype=np.float32)
    back = np.full((H, W), np.nan, dtype=np.float32)
    if not np.any(head_mask):
        return depth, back, _empty_extra()

    lm = g["landmarks"]
    params = g.get("params", {})
    crown = np.asarray(lm["crown"], dtype=np.float64)
    chin = np.asarray(lm["chin"], dtype=np.float64)
    eye_l = np.asarray(lm["eye_l"], dtype=np.float64)
    eye_r = np.asarray(lm["eye_r"], dtype=np.float64)
    mouth = np.asarray(lm["mouth"], dtype=np.float64)

    y_crown = float(crown[1])
    y_chin = float(chin[1])
    h_head = max(8.0, y_chin - y_crown)
    eye_mid = 0.5 * (eye_l + eye_r)
    cx_ref = float(0.45 * eye_mid[0] + 0.30 * chin[0] + 0.15 * mouth[0] + 0.10 * crown[0])
    t_eye = float(np.clip((eye_mid[1] - y_crown) / h_head, 0.45, 0.88))
    t_mouth = float(np.clip((mouth[1] - y_crown) / h_head, t_eye + 0.05, 0.97))
    eye_span = float(max(4.0, abs(eye_r[0] - eye_l[0])))

    head_depth = float(params.get("head_depth", 0.98 * h_head))
    head_depth = float(np.clip(head_depth, 16.0, 2.2 * max(H, W)))
    chin_taper = float(np.clip(params.get("chin_taper", 0.65), 0.30, 0.98))
    hair_ridge = float(np.clip(params.get("hair_ridge", 2.0), 0.0, 8.0))

    # 1. Fit smoothed cranium cross-section bounds per row (excluding flyaway & ear fins).
    cx_full, rx_full, _, _, _ = _fit_cranium_rows(
        head_mask, y_crown, y_chin, cx_ref, t_eye, eye_span
    )

    # 2. Compute frontal & rear depth maps over the core cranium.
    yy, xx = np.mgrid[0:H, 0:W]
    y_f = yy.astype(np.float64)
    x_f = xx.astype(np.float64)
    t_grid = (y_f - y_crown) / h_head

    d_mid_row, r_front_row, r_back_row, p_front_row, p_back_row = _profile_eval(
        (np.arange(H, dtype=np.float64) - y_crown) / h_head,
        head_depth,
        t_eye,
        t_mouth,
        chin_taper,
    )

    core_valid = (
        head_mask
        & (y_f >= y_crown)
        & (y_f <= y_chin)
        & (rx_full[:, None] >= 1.0)
        & (np.abs(x_f - cx_full[:, None]) <= rx_full[:, None])
    )

    # Subpixel lateral scalp thickness near upper-side join only (0 on lower face & crown pole)
    # so the curved side shell joins observed outlines smoothly without steep dark-outline cliffs.
    t_row_all = np.clip((np.arange(H, dtype=np.float64) - y_crown) / h_head, 0.0, 1.0)
    s_top_p = np.clip((t_row_all - 0.03) / 0.11, 0.0, 1.0)
    w_top_p = s_top_p * s_top_p * (3.0 - 2.0 * s_top_p)
    s_bot_p = np.clip((t_eye + 0.04 - t_row_all) / 0.14, 0.0, 1.0)
    w_bot_p = s_bot_p * s_bot_p * (3.0 - 2.0 * s_bot_p)
    rx_eval_full = rx_full + np.minimum(0.55, 0.12 * rx_full) * w_top_p * w_bot_p

    depth_f64 = np.full((H, W), np.nan, dtype=np.float64)
    back_f64 = np.full((H, W), np.nan, dtype=np.float64)

    if np.any(core_valid):
        u_core = np.clip(
            (x_f[core_valid] - cx_full[yy[core_valid]])
            / np.maximum(rx_eval_full[yy[core_valid]], 1e-4),
            -1.0,
            1.0,
        )
        t_c = np.clip(t_grid[core_valid], 0.0, 1.0)
        pf_c = p_front_row[yy[core_valid]]
        pb_c = p_back_row[yy[core_valid]]
        dm_c = d_mid_row[yy[core_valid]]
        rf_c = r_front_row[yy[core_valid]]
        rb_c = r_back_row[yy[core_valid]]

        f_front = np.power(np.maximum(0.0, 1.0 - np.power(np.abs(u_core), pf_c)), 1.0 / pf_c)
        f_back = np.power(np.maximum(0.0, 1.0 - np.power(np.abs(u_core), pb_c)), 1.0 / pb_c)

        # Subtle nose/mid-face convexity so face reads organically convex from 3/4 views.
        nose_bump = (
            0.018
            * head_depth
            * np.exp(-0.5 * ((u_core / 0.30) ** 2 + ((t_c - (t_eye + 0.04)) / 0.09) ** 2))
            * f_front
        )
        # Back hair ridges consistent with the angular back shell.
        theta_back = 2.0 * np.pi - np.arccos(np.clip(u_core, -1.0, 1.0))
        ridge_u, _ = _hair_ridge_field(theta_back, t_c)
        ridge_d = hair_ridge * ridge_u * np.clip(f_back / 0.35, 0.0, 1.0)

        depth_f64[core_valid] = dm_c + rf_c * f_front + nose_bump
        back_f64[core_valid] = dm_c - rb_c * f_back - ridge_d

    # 3. Shallow, supported depth/back for appendages outside core (flyaway, ear fins, tufts).
    app_mask = head_mask & (~core_valid)
    if np.any(app_mask) and np.any(core_valid):
        dist_core, nearest_idx = ndimage.distance_transform_edt(~core_valid, return_indices=True)
        edt_head = ndimage.distance_transform_edt(head_mask)
        ny = nearest_idx[0][app_mask]
        nx = nearest_idx[1][app_mask]
        d_anchor = 0.5 * (depth_f64[ny, nx] + back_f64[ny, nx])
        dc = dist_core[app_mask]

        # Keep top flyaway near crown center and lateral tufts softly anchored without ear spurs.
        is_top_tuft = y_f[app_mask] < y_crown
        sweep = np.where(is_top_tuft, 0.02 * head_depth, -np.minimum(0.06 * head_depth, 0.07 * dc))
        d_app_mid = d_anchor + sweep

        h_max_app = min(2.8, 0.038 * head_depth)
        h_app = np.clip(1.05 * np.sqrt(np.maximum(edt_head[app_mask], 0.25)), 0.60, h_max_app)

        # Smooth C1 seam ramp to avoid ridged appendage lines at the core attachment.
        s_seam = np.clip(dc / 4.5, 0.0, 1.0)
        w_seam = s_seam * s_seam * (3.0 - 2.0 * s_seam)
        d_f_app = (1.0 - w_seam) * depth_f64[ny, nx] + w_seam * (d_app_mid + h_app)
        d_b_app = (1.0 - w_seam) * back_f64[ny, nx] + w_seam * (d_app_mid - h_app)
        d_f_app = np.maximum(d_f_app, d_b_app + 0.8)
        depth_f64[app_mask] = d_f_app
        back_f64[app_mask] = d_b_app
    elif np.any(app_mask):
        # Fallback if core_valid was somehow empty.
        edt_head = ndimage.distance_transform_edt(head_mask)
        h_app = np.clip(1.2 * np.sqrt(np.maximum(edt_head[app_mask], 0.25)), 0.75, 4.0)
        depth_f64[app_mask] = h_app
        back_f64[app_mask] = -h_app

    # Ensure strict ordering depth >= back everywhere on head_mask.
    valid_all = head_mask & np.isfinite(depth_f64) & np.isfinite(back_f64)
    depth_f64[valid_all] = np.maximum(depth_f64[valid_all], back_f64[valid_all] + 0.5)
    depth[valid_all] = depth_f64[valid_all].astype(np.float32)
    back[valid_all] = back_f64[valid_all].astype(np.float32)

    # 4. Analyze artwork palette (face, hair swatch ramp, streaks, optional narrow crown band).
    palette = _analyze_head_palette(head_rgba, head_mask, g, y_crown, y_chin, cx_full, rx_full)

    # 5. Generate dense, smooth, crack-free inferred side + rear points via arc-length angular sampling.
    step_s = 0.88
    # Cosine-spaced t_dense resolves the sqrt(t*(1-t)) pole curvature densely at crown & chin.
    t_dense = 0.5 * (1.0 - np.cos(np.linspace(0.0, np.pi, 512)))
    y_dense = y_crown + t_dense * h_head
    dm_d, rf_d, rb_d, _, _ = _profile_eval(t_dense, head_depth, t_eye, t_mouth, chin_taper)

    # Meridional arc length accounts for crown/chin depth curvature AND lateral rx/cx steps at temples.
    y_idx = np.arange(H, dtype=np.float64)
    rx_dense = np.interp(y_dense, y_idx, rx_eval_full)
    cx_dense = np.interp(y_dense, y_idx, cx_full)
    dy_d = np.diff(y_dense)
    dr_d = np.maximum(np.abs(np.diff(dm_d + rf_d)), np.abs(np.diff(dm_d - rb_d)))
    drx_d = np.abs(np.diff(rx_dense)) + np.abs(np.diff(cx_dense))
    s_merid = np.concatenate(
        [[0.0], np.cumsum(np.sqrt(dy_d * dy_d + np.maximum(dr_d, drx_d) ** 2))]
    )
    total_merid = float(s_merid[-1])
    n_rings = max(24, int(np.ceil(total_merid / step_s)))
    s_targets = np.linspace(0.15 * step_s, max(0.3 * step_s, total_merid - 0.15 * step_s), n_rings)
    t_rings = np.interp(s_targets, s_merid, t_dense)
    y_rings = y_crown + t_rings * h_head

    # Interpolate fitted row-by-row cranium center & half-width onto fractional ring heights.
    cx_rings = np.interp(y_rings, y_idx, cx_full)
    rx_rings = np.interp(y_rings, y_idx, rx_eval_full)
    dm_r, rf_r, rb_r, pf_r, pb_r = _profile_eval(t_rings, head_depth, t_eye, t_mouth, chin_taper)

    # Evaluate full closed cross-section grid (M rings x K angles) for exact smooth normals.
    K = 256
    theta_grid = np.linspace(0.0, 2.0 * np.pi, K, endpoint=False)
    cos_th = np.cos(theta_grid)[None, :]
    sin_th = np.sin(theta_grid)[None, :]
    is_front_th = sin_th >= 0.0

    p_grid = np.where(is_front_th, pf_r[:, None], pb_r[:, None])
    r_d_grid = np.where(is_front_th, rf_r[:, None], rb_r[:, None])
    inv_exp = 2.0 / p_grid

    u_grid_ang = np.sign(cos_th) * np.power(np.abs(cos_th), inv_exp)
    v_grid_ang = np.sign(sin_th) * np.power(np.abs(sin_th), inv_exp)

    X_grid = cx_rings[:, None] + rx_rings[:, None] * u_grid_ang
    Y_grid = np.broadcast_to(y_rings[:, None], (n_rings, K)).copy()
    D_grid = dm_r[:, None] + r_d_grid * v_grid_ang

    # Apply subtle front nose/cheek convexity and sculpted back hair ridges to the 3D mesh.
    t_mat = np.broadcast_to(t_rings[:, None], (n_rings, K))
    th_mat = np.broadcast_to(theta_grid[None, :], (n_rings, K))
    nose_ang = (
        0.018
        * head_depth
        * np.exp(-0.5 * ((u_grid_ang / 0.30) ** 2 + ((t_mat - (t_eye + 0.04)) / 0.09) ** 2))
        * np.maximum(0.0, v_grid_ang)
    )
    ridge_ang, _ = _hair_ridge_field(th_mat, t_mat)
    back_fade = np.clip(np.maximum(0.0, -v_grid_ang) / 0.35, 0.0, 1.0)
    D_grid = D_grid + nose_ang - hair_ridge * ridge_ang * back_fade

    # Exact outward normals via T_v x T_theta (verified outward in x-right, y-down, d-front).
    P_grid = np.stack([X_grid, Y_grid, D_grid], axis=-1)
    T_v = np.gradient(P_grid, axis=0)
    T_th = 0.5 * (np.roll(P_grid, -1, axis=1) - np.roll(P_grid, 1, axis=1))
    N_raw = np.cross(T_v, T_th)
    N_grid = _normalize(N_raw, (0.0, 0.0, -1.0))

    # Resample each ring by uniform circumferential arc length ~0.92 px.
    dX_ring = np.diff(np.concatenate([X_grid, X_grid[:, :1]], axis=1), axis=1)
    dD_ring = np.diff(np.concatenate([D_grid, D_grid[:, :1]], axis=1), axis=1)
    ds_ring = np.sqrt(dX_ring * dX_ring + dD_ring * dD_ring)
    S_ring = np.concatenate([np.zeros((n_rings, 1)), np.cumsum(ds_ring, axis=1)], axis=1)

    # Periodic wrap columns for interpolation.
    X_w = np.concatenate([X_grid, X_grid[:, :1]], axis=1)
    Y_w = np.concatenate([Y_grid, Y_grid[:, :1]], axis=1)
    D_w = np.concatenate([D_grid, D_grid[:, :1]], axis=1)
    Nx_w = np.concatenate([N_grid[..., 0], N_grid[:, :1, 0]], axis=1)
    Ny_w = np.concatenate([N_grid[..., 1], N_grid[:, :1, 1]], axis=1)
    Nd_w = np.concatenate([N_grid[..., 2], N_grid[:, :1, 2]], axis=1)
    th_w = np.concatenate([theta_grid, [2.0 * np.pi]])

    obs_sil = image[..., 3] > 0
    dist_out_head = ndimage.distance_transform_edt(~head_mask)

    core_xyz_list = []
    core_nrm_list = []
    core_th_list = []
    core_t_list = []
    core_dm_list = []

    for i in range(n_rings):
        perim = float(S_ring[i, -1])
        if perim < 1.0 or rx_rings[i] < 0.75:
            continue
        n_pts = max(8, int(np.ceil(perim / step_s)))
        # Half-step stagger on alternate rings improves isotropic point packing.
        offset = (0.5 if (i & 1) else 0.0) * (perim / n_pts)
        s_q = (np.linspace(0.0, perim, n_pts, endpoint=False) + offset) % perim
        si = S_ring[i]
        xq = np.interp(s_q, si, X_w[i])
        yq = np.interp(s_q, si, Y_w[i])
        dq = np.interp(s_q, si, D_w[i])
        nxq = np.interp(s_q, si, Nx_w[i])
        nyq = np.interp(s_q, si, Ny_w[i])
        ndq = np.interp(s_q, si, Nd_w[i])
        thq = np.interp(s_q, si, th_w)

        n_unit = _normalize(np.stack([nxq, nyq, ndq], axis=-1), (0.0, 0.0, -1.0))
        nxq, nyq, ndq = n_unit[:, 0], n_unit[:, 1], n_unit[:, 2]

        # Keep complete curved side/rear rings without trimming subpixel matte indents or
        # segments hidden by foreground appendages; inset front-side bridges slightly in depth.
        ix = np.clip(np.round(xq).astype(np.int32), 0, W - 1)
        iy = np.clip(np.round(yq).astype(np.int32), 0, H - 1)
        in_sil = head_mask[iy, ix] | obs_sil[iy, ix] | (dist_out_head[iy, ix] <= 1.15)

        sin_q = np.sin(thq)
        is_back = sin_q <= 0.02
        steep_front = (~is_back) & (ndq < 0.78)
        dq_use = np.where(is_back, dq, dq - 0.75 * np.clip(sin_q / 0.10, 0.0, 1.0))

        # Exact front-view splat safety: never paint neutral front background or overwrite front head.
        front_vis = ndq > -0.12
        front_ok = np.ones(len(xq), dtype=bool)
        if np.any(front_vis):
            fv_idx = np.where(front_vis)[0]
            xf, yf, df = xq[fv_idx], yq[fv_idx], dq_use[fv_idx]
            nxf, nyf, nzf = nxq[fv_idx], nyq[fv_idx], ndq[fv_idx]
            inv_ell = 1.0 / np.maximum(nzf, 0.35)
            inv_pln = 1.0 / np.maximum(nzf, 0.28)
            x0_f = np.floor(xf).astype(np.int32)
            y0_f = np.floor(yf).astype(np.int32)
            ok_fv = np.ones(len(fv_idx), dtype=bool)
            for dy_c in (0, 1):
                py = np.clip(y0_f + dy_c, 0, H - 1)
                uy = py.astype(np.float64) - yf
                for dx_c in (0, 1):
                    px = np.clip(x0_f + dx_c, 0, W - 1)
                    ux = px.astype(np.float64) - xf
                    dot_xy = nxf * ux + nyf * uy
                    uz_ell = -dot_xy * inv_ell
                    hits = (ux * ux + uy * uy + uz_ell * uz_ell) <= 0.75
                    if not np.any(hits):
                        continue
                    ok_fv &= ~(hits & (~obs_sil[py, px]))
                    on_head = hits & head_mask[py, px]
                    if np.any(on_head):
                        z_proj = df + np.clip(-dot_xy * inv_pln, -0.85, 0.85)
                        obs_d_c = depth_f64[py, px]
                        ok_fv &= ~(on_head & ((~np.isfinite(obs_d_c)) | (z_proj > obs_d_c - 0.45)))
            front_ok[fv_idx] = ok_fv

        keep = in_sil & (is_back | steep_front) & front_ok
        if not np.any(keep):
            continue

        core_xyz_list.append(np.stack([xq[keep], yq[keep], dq_use[keep]], axis=-1))
        core_nrm_list.append(n_unit[keep])
        core_th_list.append(thq[keep])
        core_t_list.append(np.full(int(np.count_nonzero(keep)), t_rings[i], dtype=np.float64))
        core_dm_list.append(np.full(int(np.count_nonzero(keep)), dm_r[i], dtype=np.float64))

    parts_xyz = []
    parts_nrm = []
    parts_rgb = []

    if core_xyz_list:
        c_xyz = np.concatenate(core_xyz_list, axis=0)
        c_nrm = np.concatenate(core_nrm_list, axis=0)
        c_th = np.concatenate(core_th_list, axis=0)
        c_t = np.concatenate(core_t_list, axis=0)
        c_dm = np.concatenate(core_dm_list, axis=0)
        c_rgb = _color_core_points(
            c_xyz, c_th, c_t, c_dm, 0.5 * head_depth, t_mouth, head_rgba, head_mask, palette
        )
        parts_xyz.append(c_xyz)
        parts_nrm.append(c_nrm)
        parts_rgb.append(c_rgb)

    # 6. Add shallow back surface & thin side-rim bridge points for appendages (flyaway, ear fins, tufts).
    if np.any(app_mask):
        # Smooth back map locally on appendages for clean finite-difference normals.
        back_fill = np.where(np.isfinite(back_f64), back_f64, 0.0)
        dby, dbx = np.gradient(back_fill)

        ay, ax = np.where(app_mask)
        ad = back_f64[ay, ax]
        app_xyz = np.stack([ax.astype(np.float64), ay.astype(np.float64), ad], axis=-1)
        app_nrm = _normalize(
            np.stack([dbx[ay, ax], dby[ay, ax], -np.ones_like(ad)], axis=-1),
            (0.0, 0.0, -1.0),
        )
        # Fringe-free appendage color from interior hair (clean band_med on headband pixels, never dark outlines).
        app_col = np.where(
            palette["is_band"][ay, ax, None],
            palette["band_med"][None, :] * 0.94,
            palette["interior_hair_rgb"][ay, ax] * 0.93,
        )
        app_rgb = np.clip(np.round(app_col), 0.0, 255.0).astype(np.uint8)
        parts_xyz.append(app_xyz)
        parts_nrm.append(app_nrm)
        parts_rgb.append(app_rgb)

        # Bridge steep rear-depth steps on appendages and across the appendage-core seam.
        app_or_core = head_mask & np.isfinite(back_f64)
        for dy_e, dx_e in ((0, 1), (1, 0)):
            if dx_e == 1:
                pair = (
                    app_or_core[:, :-1] & app_or_core[:, 1:] & (app_mask[:, :-1] | app_mask[:, 1:])
                )
            else:
                pair = (
                    app_or_core[:-1, :] & app_or_core[1:, :] & (app_mask[:-1, :] | app_mask[1:, :])
                )
            y0_e, x0_e = np.where(pair)
            if len(y0_e) == 0:
                continue
            y1_e, x1_e = y0_e + dy_e, x0_e + dx_e
            d0, d1 = back_f64[y0_e, x0_e], back_f64[y1_e, x1_e]
            dd = np.abs(d1 - d0)
            steep = dd > 1.15
            if not np.any(steep):
                continue
            y0_e, x0_e, y1_e, x1_e = y0_e[steep], x0_e[steep], y1_e[steep], x1_e[steep]
            d0, d1, dd = d0[steep], d1[steep], dd[steep]
            n_sub = np.clip(np.ceil(np.hypot(1.0, dd) / step_s).astype(np.int32) - 1, 1, 16)
            use_y = np.where(app_mask[y0_e, x0_e], y0_e, y1_e)
            use_x = np.where(app_mask[y0_e, x0_e], x0_e, x1_e)
            col_e = np.where(
                palette["is_band"][use_y, use_x, None],
                palette["band_med"][None, :] * 0.94,
                palette["interior_hair_rgb"][use_y, use_x] * 0.93,
            )
            n0 = _normalize(
                np.stack([dbx[y0_e, x0_e], dby[y0_e, x0_e], -np.ones_like(d0)], axis=-1),
                (0.0, 0.0, -1.0),
            )
            n1 = _normalize(
                np.stack([dbx[y1_e, x1_e], dby[y1_e, x1_e], -np.ones_like(d1)], axis=-1),
                (0.0, 0.0, -1.0),
            )
            for ns in np.unique(n_sub):
                sel = n_sub == ns
                ts = (np.arange(1, int(ns) + 1, dtype=np.float64) / float(int(ns) + 1))[None, :]
                om = 1.0 - ts
                bx = (x0_e[sel, None] + ts * dx_e).reshape(-1)
                by = (y0_e[sel, None] + ts * dy_e).reshape(-1)
                bd = (om * d0[sel, None] + ts * d1[sel, None]).reshape(-1)
                bn = (om[..., None] * n0[sel, None, :] + ts[..., None] * n1[sel, None, :]).reshape(
                    -1, 3
                )
                bc = np.repeat(col_e[sel], int(ns), axis=0)
                parts_xyz.append(np.stack([bx, by, bd], axis=-1))
                parts_nrm.append(_normalize(bn, (0.0, 0.0, -1.0)))
                parts_rgb.append(np.clip(np.round(bc), 0.0, 255.0).astype(np.uint8))

        # Thin side-rim bridge along outer silhouette of appendages.
        eroded = ndimage.binary_erosion(head_mask)
        app_rim = app_mask & (~eroded)
        if np.any(app_rim):
            edt_h = ndimage.distance_transform_edt(head_mask)
            gy, gx = np.gradient(edt_h)
            ry, rx_i = np.where(app_rim)
            df_r = depth_f64[ry, rx_i]
            db_r = back_f64[ry, rx_i]
            span = df_r - db_r
            need_rim = span > 1.15
            if np.any(need_rim):
                ry = ry[need_rim]
                rx_i = rx_i[need_rim]
                df_r = df_r[need_rim]
                db_r = db_r[need_rim]
                span = span[need_rim]
                nx2 = -gx[ry, rx_i]
                ny2 = -gy[ry, rx_i]
                rim_col = np.where(
                    palette["is_band"][ry, rx_i, None],
                    palette["band_med"][None, :] * 0.96,
                    palette["interior_hair_rgb"][ry, rx_i] * 0.95,
                )

                max_steps = int(np.clip(np.ceil(np.max(span) / step_s), 1, 10))
                fracs = np.linspace(0.25, 0.80, max_steps)
                # Broadcast (N_rim, max_steps) and filter valid intermediate depths.
                d_mat = db_r[:, None] + fracs[None, :] * span[:, None]
                ok_mat = d_mat <= (df_r[:, None] - 0.35)
                ri, si_idx = np.where(ok_mat)
                if len(ri) > 0:
                    r_xyz = np.stack(
                        [rx_i[ri].astype(np.float64), ry[ri].astype(np.float64), d_mat[ri, si_idx]],
                        axis=-1,
                    )
                    nd_rim = (fracs[si_idx] - 0.5) * 0.6
                    r_nrm = _normalize(
                        np.stack([nx2[ri], ny2[ri], nd_rim], axis=-1),
                        (1.0, 0.0, 0.0),
                    )
                    r_rgb = np.clip(np.round(rim_col[ri]), 0.0, 255.0).astype(np.uint8)
                    parts_xyz.append(r_xyz)
                    parts_nrm.append(r_nrm)
                    parts_rgb.append(r_rgb)

    if not parts_xyz:
        return depth, back, _empty_extra()

    all_xyz = np.concatenate(parts_xyz, axis=0)
    all_nrm = np.concatenate(parts_nrm, axis=0)
    all_rgb = np.concatenate(parts_rgb, axis=0)

    finite = np.all(np.isfinite(all_xyz), axis=-1) & np.all(np.isfinite(all_nrm), axis=-1)
    all_xyz = all_xyz[finite].astype(np.float32)
    all_nrm = _normalize(all_nrm[finite], (0.0, 0.0, -1.0)).astype(np.float32)
    all_rgb = all_rgb[finite].astype(np.uint8)
    all_uv = np.full((len(all_xyz), 2), -1, dtype=np.int32)

    extra = {
        "xyz": all_xyz,
        "normal": all_nrm,
        "rgb": all_rgb,
        "uv": all_uv,
    }
    return depth, back, extra
