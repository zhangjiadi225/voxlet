from __future__ import annotations

import numpy as np
from scipy.ndimage import (
    binary_fill_holes,
    distance_transform_edt,
    gaussian_filter,
    gaussian_filter1d,
    maximum_filter1d,
)

from .params import axis, box, channel, integer, keys, number, part, point
from .sampling import bilinear_sample, trap_ramp

_RAMP_EPS = 0.12

_REQUIRED = ("box", "allow")
_GAZE_REQ = ("interior", "iris_center", "plateau_radii", "zero_radii", "gaze_amp")
_GAZE_OPT = ("plateau_center", "mask_ramp", "mask_aniso_y", "gaze_steps")
_LID_REQ = ("upper_curve", "lower_curve")
_LID_OPT = ("upper_span", "lid_amp")
_OPTIONAL = (
    "gaze_x",
    "gaze_y",
    "lid",
    "inner_wall",
    "samples",
    *_GAZE_REQ,
    *_GAZE_OPT,
    *_LID_REQ,
    *_LID_OPT,
)


def _smoothstep3(t: np.ndarray) -> np.ndarray:
    u = np.clip(t, 0.0, 1.0)
    return u * u * (3.0 - 2.0 * u)


def _smin_pos(a: np.ndarray, b: np.ndarray, p: float = 6.0) -> np.ndarray:
    a0 = np.maximum(a, 0.0)
    b0 = np.maximum(b, 0.0)
    denom = np.power(np.power(a0, p) + np.power(b0, p), 1.0 / p)
    return np.where(denom > 0.0, (a0 * b0) / np.where(denom > 0.0, denom, 1.0), 0.0)


def _asym_response(v: float, pos_amp: float, neg_amp: float) -> float:
    if v == 0.0:
        return 0.0
    avg = 0.5 * (pos_amp + neg_amp)
    half_diff = 0.5 * (pos_amp - neg_amp)
    norm = float(np.sqrt(1.0 + 0.08))
    return float(avg * v + half_diff * norm * v * v / np.sqrt(v * v + 0.08))


def _arch_curve(
    gx: np.ndarray,
    outer: tuple[float, float],
    peak: tuple[float, float],
    inner: tuple[float, float],
) -> np.ndarray:
    x_out, y_out = outer
    x_pk, y_pk = peak
    x_in, y_in = inner
    t_out = np.clip((gx - x_pk) / (x_out - x_pk), 0.0, 1.5)
    t_in = np.clip((gx - x_pk) / (x_in - x_pk), 0.0, 1.5)
    on_out = (gx <= x_pk) if (x_out < x_pk) else (gx >= x_pk)
    return np.where(
        on_out,
        y_pk + (y_out - y_pk) * (t_out * t_out),
        y_pk + (y_in - y_pk) * (t_in * t_in),
    )


def _part_ids(value: object, name: str, c) -> np.ndarray:
    if not isinstance(value, list) or not value:
        raise ValueError(f"{name} must be a non-empty list of part names")
    return np.array([c.ids[part(p, c)] for p in value], dtype=np.uint16)


def _pair(value: object, name: str, lo: float = 1e-3) -> tuple[float, float]:
    if not isinstance(value, (list, tuple)) or len(value) != 2:
        raise ValueError(f"{name} must be a 2-element sequence")
    return number(value[0], f"{name}[0]", lo=lo), number(value[1], f"{name}[1]", lo=lo)


def _parse_gaze_amp(value: object, has_gx: bool, has_gy: bool) -> tuple[float, float]:
    if has_gx and has_gy:
        return _pair(value, "gaze_amp")
    if isinstance(value, (list, tuple)):
        if len(value) != 2:
            raise ValueError("gaze_amp must be a number or 2-element sequence")
        ax = number(value[0], "gaze_amp[0]", lo=0.0)
        ay = number(value[1], "gaze_amp[1]", lo=0.0)
        if not has_gx and ax != 0.0:
            raise ValueError("gaze_amp[0] must be 0 when gaze_x is omitted")
        if not has_gy and ay != 0.0:
            raise ValueError("gaze_amp[1] must be 0 when gaze_y is omitted")
        if (has_gx and ax < 1e-3) or (has_gy and ay < 1e-3):
            raise ValueError("active gaze_amp component must be >= 1e-3")
        return ax, ay
    amp = number(value, "gaze_amp", lo=1e-3)
    return (amp, 0.0) if has_gx else (0.0, amp)


def _curve3(value: object, name: str) -> tuple[tuple[float, float], tuple[float, float], tuple[float, float]]:
    if not isinstance(value, (list, tuple)) or len(value) != 3:
        raise ValueError(f"{name} must be [outer, peak, inner] points")
    pts = (
        point(value[0], f"{name}[0]"),
        point(value[1], f"{name}[1]"),
        point(value[2], f"{name}[2]"),
    )
    if (pts[0][0] - pts[1][0]) * (pts[2][0] - pts[1][0]) >= 0.0:
        raise ValueError(f"{name} peak x must lie strictly between outer and inner x")
    return pts


def register(c, cfg: dict) -> None:
    keys(cfg, _REQUIRED, _OPTIONAL)
    roi = box(cfg["box"], c, local=True)
    x0, y0, x1, y1 = roi
    w, h = x1 - x0, y1 - y0
    if w < 8 or h < 8:
        raise ValueError("look box must be at least 8x8 pixels")

    ch_gx = channel(cfg["gaze_x"], c) if "gaze_x" in cfg else None
    ch_gy = channel(cfg["gaze_y"], c) if "gaze_y" in cfg else None
    ch_lid = channel(cfg["lid"], c) if "lid" in cfg else None
    active_channels = [ch for ch in (ch_gx, ch_gy, ch_lid) if ch is not None]
    if not active_channels:
        raise ValueError("at least one of gaze_x, gaze_y, or lid must be provided")
    if len(set(active_channels)) != len(active_channels):
        raise ValueError("gaze_x, gaze_y, and lid must reference distinct channels")

    has_gx = ch_gx is not None
    has_gy = ch_gy is not None
    has_gaze = has_gx or has_gy
    has_lid = ch_lid is not None

    if not has_gaze:
        orphan = [k for k in (*_GAZE_REQ, *_GAZE_OPT) if k in cfg]
        if orphan:
            raise ValueError(f"gaze parameters not allowed without gaze_x or gaze_y: {', '.join(orphan)}")
    else:
        missing = [k for k in _GAZE_REQ if k not in cfg]
        if missing:
            raise ValueError(f"missing required gaze parameters: {', '.join(missing)}")

    if not has_lid:
        orphan = [k for k in (*_LID_REQ, *_LID_OPT) if k in cfg]
        if orphan:
            raise ValueError(f"lid parameters not allowed without lid: {', '.join(orphan)}")
    else:
        missing = [k for k in _LID_REQ if k not in cfg]
        if missing:
            raise ValueError(f"missing required lid parameters: {', '.join(missing)}")
        lid_lo, lid_hi = c.channels[ch_lid]
        if lid_lo < -1.0 or lid_hi > 1.0:
            raise ValueError(f"lid channel '{ch_lid}' range [{lid_lo}, {lid_hi}] must be within [-1, 1]")

    allow_ids = _part_ids(cfg["allow"], "allow", c)
    samples = integer(cfg["samples"], "samples", lo=3, hi=9) if "samples" in cfg else 5

    inner_wall: tuple[float, int] | None = None
    if "inner_wall" in cfg:
        iw = cfg["inner_wall"]
        if not isinstance(iw, (list, tuple)) or len(iw) != 2:
            raise ValueError("inner_wall must be [x, dir]")
        wx = number(iw[0], "inner_wall[0]")
        wd = integer(iw[1], "inner_wall[1]", lo=-1, hi=1)
        if wd == 0:
            raise ValueError("inner_wall[1] must be -1 or 1")
        inner_wall = (wx, wd)

    owner_win = c.owner[y0:y1, x0:x1]
    gx_1d = np.arange(x0, x1, dtype=np.float64)
    gy_col = np.arange(y0, y1, dtype=np.float64)[:, None]

    border = max(1, min(2, min(w, h) // 8))
    protected = ~np.isin(owner_win, allow_ids)
    protected[:border, :] = True
    protected[-border:, :] = True
    protected[:, :border] = True
    protected[:, -border:] = True
    if inner_wall is not None:
        wx, wd = inner_wall
        protected[:, gx_1d >= wx if wd > 0 else gx_1d <= wx] = True

    w_gaze: np.ndarray | None = None
    gaze_ds = 1
    amp_x = 0.0
    amp_y = 0.0
    gaze_steps = 4
    cy_iris: float | None = None

    if has_gaze:
        interior_ids = _part_ids(cfg["interior"], "interior", c)
        cx, cy = point(cfg["iris_center"], "iris_center")
        cy_iris = cy
        if not (x0 < cx < x1 - 1 and y0 < cy < y1 - 1):
            raise ValueError("iris_center must lie strictly inside box")
        px_c, py_c = point(cfg["plateau_center"], "plateau_center") if "plateau_center" in cfg else (cx, cy)
        if not (x0 < px_c < x1 - 1 and y0 < py_c < y1 - 1):
            raise ValueError("plateau_center must lie strictly inside box")
        plat_rx, plat_ry = _pair(cfg["plateau_radii"], "plateau_radii")
        zero_rx, zero_ry = _pair(cfg["zero_radii"], "zero_radii")
        if zero_rx <= plat_rx or zero_ry <= plat_ry:
            raise ValueError("zero_radii must be strictly greater than plateau_radii")
        amp_x, amp_y = _parse_gaze_amp(cfg["gaze_amp"], has_gx, has_gy)
        mask_ramp = number(cfg["mask_ramp"], "mask_ramp", lo=1.0) if "mask_ramp" in cfg else 21.0
        mask_aniso_y = (
            number(cfg["mask_aniso_y"], "mask_aniso_y", lo=0.2, hi=5.0) if "mask_aniso_y" in cfg else 1.25
        )
        gaze_steps = integer(cfg["gaze_steps"], "gaze_steps", lo=1, hi=12) if "gaze_steps" in cfg else 4

        allowed_eye = (~protected) & np.isin(owner_win, interior_ids)
        allowed_eye = binary_fill_holes(allowed_eye) & (~protected)
        if not np.any(allowed_eye):
            raise ValueError("look interior has no allowed pixels inside box")

        gaze_ds = 2 if (w * h > 160_000 and c.step >= 2) else 1
        if gaze_ds > 1:
            ae_s = allowed_eye[::gaze_ds, ::gaze_ds]
            gx_s = gx_1d[::gaze_ds]
            gy_s = gy_col[::gaze_ds, :]
        else:
            ae_s = allowed_eye
            gx_s = gx_1d
            gy_s = gy_col

        r_in = np.hypot((gx_s[None, :] - px_c) / plat_rx, (gy_s - py_c) / plat_ry)
        r_out = np.hypot((gx_s[None, :] - cx) / zero_rx, (gy_s - cy) / zero_ry)
        denom = np.maximum(r_in - r_out, 1e-6)
        t_geom = np.where(r_in <= 1.0, 1.0, np.where(r_out >= 1.0, 0.0, r_in * (1.0 - r_out) / denom))
        w_geom = trap_ramp(t_geom, _RAMP_EPS)

        d_raw = distance_transform_edt(ae_s, sampling=(mask_aniso_y * gaze_ds, float(gaze_ds)))
        d_eye = np.minimum(d_raw, gaussian_filter(d_raw, sigma=1.2 / gaze_ds, mode="constant", cval=0.0))
        w_gaze = np.minimum(w_geom, trap_ramp(d_eye / mask_ramp, _RAMP_EPS)).astype(np.float32)
        if float(w_gaze.max()) <= 0.0:
            raise ValueError("look gaze weight is empty inside box")

    y_top = y_lash = y_bot = y_lo = None
    h_up_pos = h_up_neg = h_lo_pos = h_lo_neg = None
    y_mid_up = y_mid_lo = 0.0
    up_close = up_open = lo_close = lo_open = 0.0

    if has_lid:
        up_out, up_pk, up_in = _curve3(cfg["upper_curve"], "upper_curve")
        lo_out, lo_pk, lo_in = _curve3(cfg["lower_curve"], "lower_curve")
        x_lo_in_lim = inner_wall[0] if inner_wall is not None else lo_in[0]
        lo_in_ok = (
            up_out[0] < lo_pk[0] < x_lo_in_lim
            if lo_out[0] < lo_pk[0]
            else x_lo_in_lim < lo_pk[0] < up_out[0]
        )
        if not lo_in_ok:
            raise ValueError(
                "upper_curve outer and lower inner limit must lie on opposite sides of lower_curve peak"
            )

        if "upper_span" in cfg:
            us = cfg["upper_span"]
            if not isinstance(us, (list, tuple)) or len(us) != 3:
                raise ValueError("upper_span must be [x_lo, x_peak, x_hi]")
            x_up_lo = number(us[0], "upper_span[0]")
            x_up_pk = number(us[1], "upper_span[1]")
            x_up_hi = number(us[2], "upper_span[2]")
            if not (x_up_lo < x_up_pk < x_up_hi):
                raise ValueError("upper_span must satisfy x_lo < x_peak < x_hi")
        else:
            xs = sorted((up_out[0], up_in[0]))
            x_up_lo, x_up_pk, x_up_hi = xs[0], up_pk[0], xs[1]

        if "lid_amp" in cfg:
            la = cfg["lid_amp"]
            if not isinstance(la, (list, tuple)) or len(la) != 4:
                raise ValueError("lid_amp must be [up_close, up_open, lo_close, lo_open]")
            up_close = number(la[0], "lid_amp[0]", lo=0.0)
            up_open = number(la[1], "lid_amp[1]", lo=0.0)
            lo_close = number(la[2], "lid_amp[2]", lo=0.0)
            lo_open = number(la[3], "lid_amp[3]", lo=0.0)
        else:
            up_close, up_open, lo_close, lo_open = 12.0, 6.0, 4.0, 1.5

        eye_h = lo_pk[1] - up_pk[1]
        if eye_h < 4.0:
            raise ValueError("lower_curve peak must lie at least 4px below upper_curve peak")
        cy_lid = cy_iris if cy_iris is not None else 0.5 * (up_pk[1] + lo_pk[1])
        y_mid_up = cy_lid - 0.08 * eye_h
        y_mid_lo = cy_lid + 0.09 * eye_h

        edge_pad = min(10.0, 0.15 * float(h))
        mid_pad = min(6.0, 0.12 * eye_h)
        if not (float(y0) + edge_pad < y_mid_up - mid_pad and y_mid_lo + mid_pad < float(y1) - edge_pad):
            raise ValueError("look box is too small for lid curves")

        y_lash = np.clip(_arch_curve(gx_1d, up_out, up_pk, up_in), float(y0) + edge_pad, y_mid_up - mid_pad)
        y_lo = np.clip(_arch_curve(gx_1d, lo_out, lo_pk, lo_in), y_mid_lo + mid_pad, float(y1) - edge_pad)

        scale_x = min(1.0, float(w) / 120.0)
        scale_y = min(1.0, eye_h / 60.0)
        dil_k = max(3, int(round(9.0 * scale_x)) | 1)
        sig_top = max(1.0, 5.0 * scale_x)
        sig_bot = max(1.0, 3.0 * scale_x)

        above_prot = protected & (gy_col < y_mid_up)
        y_top_raw = np.max(np.where(above_prot, gy_col, float(y0)), axis=0) + 1.0
        y_top_dil = maximum_filter1d(y_top_raw, size=dil_k, mode="nearest")
        y_top = np.maximum(y_top_raw, gaussian_filter1d(y_top_dil, sigma=sig_top, mode="nearest"))

        below_prot = protected & (gy_col > y_mid_lo)
        y_bot_raw = np.min(np.where(below_prot, gy_col, float(y1 - 1)), axis=0) - 1.0
        y_bot = np.minimum(y_bot_raw, gaussian_filter1d(y_bot_raw, sigma=sig_bot, mode="nearest"))

        u_up = np.where(
            gx_1d <= x_up_pk,
            0.5 * (gx_1d - x_up_lo) / max(x_up_pk - x_up_lo, 1.0),
            0.5 + 0.5 * (gx_1d - x_up_pk) / max(x_up_hi - x_up_pk, 1.0),
        )
        h_up_raw = np.sin(np.pi * np.clip(u_up, 0.0, 1.0)) ** 2

        if up_out[0] < lo_pk[0]:
            h_lo_raw = np.where(
                gx_1d <= lo_pk[0],
                _smoothstep3((gx_1d - up_out[0]) / max(lo_pk[0] - up_out[0], 1.0)),
                _smoothstep3((x_lo_in_lim - gx_1d) / max(x_lo_in_lim - lo_pk[0], 1.0)),
            )
        else:
            h_lo_raw = np.where(
                gx_1d >= lo_pk[0],
                _smoothstep3((up_out[0] - gx_1d) / max(up_out[0] - lo_pk[0], 1.0)),
                _smoothstep3((gx_1d - x_lo_in_lim) / max(lo_pk[0] - x_lo_in_lim, 1.0)),
            )

        d_top = np.maximum(y_lash - y_top, 0.0)
        d_up_in = np.maximum(y_mid_up - y_lash, 0.0)
        cap_up_pos = np.minimum(0.75 * d_top, np.maximum(d_up_in - 6.0 * scale_y, 0.0))
        cap_up_neg = np.minimum(np.maximum(d_top - 4.0 * scale_y, 0.0), 0.136 * d_up_in)

        d_bot = np.maximum(y_bot - y_lo, 0.0)
        d_lo_in = np.maximum(y_lo - y_mid_lo, 0.0)
        cap_lo_pos = np.minimum(0.66 * d_bot, np.maximum(d_lo_in - 6.0 * scale_y, 0.0))
        cap_lo_neg = np.minimum(np.maximum(d_bot - 2.0 * scale_y, 0.0), 0.136 * d_lo_in)

        def _cap(h_raw: np.ndarray, cap: np.ndarray, amp: float, smooth: bool) -> np.ndarray:
            if amp <= 0.0:
                return np.zeros_like(h_raw)
            n = cap / amp
            if smooth:
                n = np.minimum(n, gaussian_filter1d(n, sigma=sig_top, mode="nearest"))
            return _smin_pos(h_raw, n)

        h_up_pos = _cap(h_up_raw, cap_up_pos, up_close, True)
        h_up_neg = _cap(h_up_raw, cap_up_neg, up_open, True)
        h_lo_pos = _cap(h_lo_raw, cap_lo_pos, lo_close, False)
        h_lo_neg = _cap(h_lo_raw, cap_lo_neg, lo_open, False)

    x_idx = np.arange(w, dtype=np.float64)
    inv_ds = 1.0 / float(gaze_ds)
    grid_cache: dict[str, object] = {}

    def _get_grid(X: np.ndarray, Y: np.ndarray) -> dict[str, np.ndarray]:
        sig = (X.shape, float(X[0, 0]), float(Y[0, 0]), float(X[0, -1]), float(Y[-1, 0]))
        if grid_cache.get("sig") == sig:
            return grid_cache["data"]  # type: ignore[return-value]
        lx = X.astype(np.float64) - float(x0)
        ly = Y.astype(np.float64) - float(y0)
        data: dict[str, np.ndarray] = {
            "lx": lx,
            "ly": ly,
            "inside": (lx >= 0.0) & (lx <= float(w - 1)) & (ly >= 0.0) & (ly <= float(h - 1)),
        }
        if has_lid:
            lx_row = lx[0, :]
            data["gy"] = Y.astype(np.float64)
            data["yt"] = np.interp(lx_row, x_idx, y_top)[None, :]
            data["ylash"] = np.interp(lx_row, x_idx, y_lash)[None, :]
            data["yb"] = np.interp(lx_row, x_idx, y_bot)[None, :]
            data["ylo"] = np.interp(lx_row, x_idx, y_lo)[None, :]
            data["h_up_pos"] = np.interp(lx_row, x_idx, h_up_pos)[None, :]
            data["h_up_neg"] = np.interp(lx_row, x_idx, h_up_neg)[None, :]
            data["h_lo_pos"] = np.interp(lx_row, x_idx, h_lo_pos)[None, :]
            data["h_lo_neg"] = np.interp(lx_row, x_idx, h_lo_neg)[None, :]
        grid_cache["sig"] = sig
        grid_cache["data"] = data
        return data

    def fn(X: np.ndarray, Y: np.ndarray, *vals: float):
        idx = 0
        gaze_x = float(vals[idx]) if has_gx else 0.0
        idx += int(has_gx)
        gaze_y = float(vals[idx]) if has_gy else 0.0
        idx += int(has_gy)
        lid = float(vals[idx]) if has_lid else 0.0

        if gaze_x == 0.0 and gaze_y == 0.0 and lid == 0.0:
            z = np.zeros_like(X, dtype=np.float32)
            return z, z

        g = _get_grid(X, Y)
        lx = g["lx"]
        ly = g["ly"]
        inside = g["inside"]

        if lid != 0.0:
            gy = g["gy"]
            a_up = _asym_response(lid, up_close, up_open)
            a_lo = _asym_response(lid, lo_close, lo_open)
            s_up = a_up * (g["h_up_pos"] if a_up >= 0.0 else g["h_up_neg"])
            s_lo = a_lo * (g["h_lo_pos"] if a_lo >= 0.0 else g["h_lo_neg"])

            yt = g["yt"]
            ym_up = g["ylash"] + s_up
            w_up = np.where(
                gy <= ym_up,
                trap_ramp((gy - yt) / np.maximum(ym_up - yt, 1e-6), _RAMP_EPS),
                trap_ramp((y_mid_up - gy) / np.maximum(y_mid_up - ym_up, 1e-6), _RAMP_EPS),
            )

            yb = g["yb"]
            ym_lo = g["ylo"] - s_lo
            w_lo = np.where(
                gy <= ym_lo,
                trap_ramp((gy - y_mid_lo) / np.maximum(ym_lo - y_mid_lo, 1e-6), _RAMP_EPS),
                trap_ramp((yb - gy) / np.maximum(yb - ym_lo, 1e-6), _RAMP_EPS),
            )

            dy_lid = np.where(inside, -s_up * w_up + s_lo * w_lo, 0.0)
        else:
            dy_lid = None

        if gaze_x != 0.0 or gaze_y != 0.0:
            step_x = (-amp_x * gaze_x) / float(gaze_steps)
            step_y = (-amp_y * gaze_y) / float(gaze_steps)
            px = lx.copy()
            py = ly.copy() if dy_lid is None else (ly + dy_lid)
            for _ in range(gaze_steps):
                w_eval = bilinear_sample(w_gaze, px * inv_ds, py * inv_ds)
                px += step_x * w_eval
                py += step_y * w_eval
            dx = (px - lx).astype(np.float32)
            dy = (py - ly).astype(np.float32)
        else:
            dx = np.zeros_like(X, dtype=np.float32)
            dy = dy_lid.astype(np.float32)

        return dx, dy

    axes = [axis(c, ch, samples) for ch in active_channels]
    c.field(True, roi, axes, fn)
