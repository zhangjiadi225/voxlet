from __future__ import annotations

import numpy as np
from scipy.ndimage import gaussian_filter

from .codec import MAX_AXIS_SAMPLES
from .params import box, channel, color, integer, keys, number, part, point

_REQUIRED = ("label", "box", "open", "center", "width", "max_open")
_OPTIONAL = (
    "round",
    "smile",
    "samples",
    "open_width",
    "round_width",
    "round_open",
    "upper_lift",
    "smile_expand",
    "curve",
    "smile_curve",
    "line_width",
    "cover",
    "cover_feather",
    "line_color",
    "cavity_color",
    "tongue_color",
    "tongue_height",
    "round_tongue_height",
    "teeth_color",
    "teeth",
    "skin_color",
    "skin_parts",
    "protect_parts",
)

_AXES = (
    ("open", False, 2, (0.0, 0.06, 0.14, 0.25, 0.36, 0.5, 0.65, 0.8, 0.9, 1.0)),
    ("round", False, 2, (0.0, 0.08, 0.2, 0.35, 0.55, 0.75, 0.9, 1.0)),
    ("smile", True, 3, (-1.0, -0.75, -0.45, -0.2, -0.06, 0.0, 0.06, 0.2, 0.45, 0.75, 1.0)),
)


def _smoothstep(edge0: float, edge1: float, x: np.ndarray | float) -> np.ndarray | float:
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def _parse_axis_samples(value, name: str, lo_n: int, signed: bool) -> int | list[float]:
    if isinstance(value, (list, tuple)):
        if len(value) < lo_n or len(value) > MAX_AXIS_SAMPLES:
            raise ValueError(f"{name} length must be in [{lo_n}, {MAX_AXIS_SAMPLES}]")
        u_lo = -1.0 if signed else 0.0
        knots: list[float] = []
        prev: float | None = None
        has_zero = False
        for i, item in enumerate(value):
            k = number(item, f"{name}[{i}]", lo=u_lo, hi=1.0)
            if prev is not None and k <= prev:
                raise ValueError(f"{name} must be strictly increasing")
            if k == 0.0:
                has_zero = True
            prev = k
            knots.append(k)
        if knots[0] != u_lo or knots[-1] != 1.0:
            raise ValueError(f"{name} must start at {u_lo:g} and end at 1")
        if signed and not has_zero:
            raise ValueError(f"{name} must include 0")
        return knots
    count = integer(value, name, lo=lo_n, hi=MAX_AXIS_SAMPLES)
    if signed and count % 2 == 0:
        raise ValueError(f"{name} must be odd")
    return count


def _axis_knots(
    lo: float, hi: float, unit_knots: tuple[float, ...], spec: int | list[float] | None, signed: bool
) -> list[float]:
    if isinstance(spec, int):
        if signed:
            half = (spec - 1) // 2
            neg = [float(lo * (half - i) / half) for i in range(half)]
            pos = [float(hi * i / half) for i in range(1, half + 1)]
            neg[0], pos[-1] = float(lo), float(hi)
            return neg + [0.0] + pos
        out = [float(hi * i / (spec - 1)) for i in range(spec)]
        out[0], out[-1] = float(lo), float(hi)
        return out
    knots = unit_knots if spec is None else spec
    out = [float(k * (-lo)) if (signed and k < 0.0) else float(k * hi) for k in knots]
    out[0], out[-1] = float(lo), float(hi)
    return out


def _pair(value, name: str, lo: float) -> tuple[float, float]:
    if not isinstance(value, (list, tuple)) or len(value) != 2:
        raise ValueError(f"{name} must be a 2-number array")
    return number(value[0], f"{name}[0]", lo=lo), number(value[1], f"{name}[1]", lo=lo)


def _part_ids(cfg: dict, key: str, c) -> list[int]:
    if key not in cfg:
        return []
    val = cfg[key]
    if not isinstance(val, list) or not val:
        raise ValueError(f"{key} must be a non-empty list of part names")
    return [c.ids[part(name, c)] for name in val]


def _infer_skin(
    patch: np.ndarray,
    r_cov: np.ndarray,
    skin_domain: np.ndarray | None,
    protect_mask: np.ndarray | None,
) -> np.ndarray:
    allow = patch[..., 3] >= 240
    if skin_domain is not None:
        allow &= skin_domain
    if protect_mask is not None:
        allow &= ~protect_mask
    ring = allow & (r_cov >= 1.2) & (r_cov <= 2.4)
    pts = patch[ring, :3].astype(np.float32)
    if pts.shape[0] < 16:
        pts = patch[allow & (r_cov >= 1.05), :3].astype(np.float32)
    if pts.shape[0] < 16:
        relaxed = patch[..., 3] >= 200
        if skin_domain is not None:
            relaxed &= skin_domain
        if protect_mask is not None:
            relaxed &= ~protect_mask
        pts = patch[relaxed, :3].astype(np.float32)
    if pts.shape[0] == 0:
        raise ValueError(
            "mouth: cannot infer skin_color from opaque pixels in box; "
            "provide skin_color or adjust skin_parts/box"
        )
    lum = 0.299 * pts[:, 0] + 0.587 * pts[:, 1] + 0.114 * pts[:, 2]
    bright = lum >= np.percentile(lum, 45.0)
    return np.median(pts[bright] if np.any(bright) else pts, axis=0).astype(np.float32)


def _infer_line_color(
    patch: np.ndarray,
    r_cov: np.ndarray,
    protect_mask: np.ndarray | None,
    skin_rgb: np.ndarray,
) -> np.ndarray:
    allow = (patch[..., 3] >= 200) & (r_cov <= 1.05)
    if protect_mask is not None:
        allow &= ~protect_mask
    pts = patch[allow, :3].astype(np.float32)
    if pts.shape[0] < 4:
        return np.clip(skin_rgb * 0.45, 0.0, 255.0).astype(np.float32)
    lum = 0.299 * pts[:, 0] + 0.587 * pts[:, 1] + 0.114 * pts[:, 2]
    dark = lum <= np.percentile(lum, 20.0)
    return np.median(pts[dark], axis=0).astype(np.float32)


def _over(
    dst_rgb: np.ndarray, dst_a: np.ndarray, src_rgb: np.ndarray, src_a: np.ndarray
) -> tuple[np.ndarray, np.ndarray]:
    inv = 1.0 - src_a
    return src_rgb * src_a[..., None] + dst_rgb * inv[..., None], src_a + dst_a * inv


def register(c, cfg: dict) -> None:
    keys(cfg, _REQUIRED, _OPTIONAL)
    label = cfg["label"]
    if not isinstance(label, str) or not label.strip():
        raise ValueError("label must be a non-empty string")
    rect = box(cfg["box"], c, local=True)
    raw_samples = cfg["samples"] if "samples" in cfg else None
    if "samples" in cfg and not isinstance(raw_samples, dict):
        raise ValueError("samples must be an object")
    if raw_samples:
        valid_axes = {name for name, *_ in _AXES}
        for axis_name in raw_samples:
            if axis_name not in valid_axes:
                raise ValueError(f"samples.{axis_name}: unknown axis")
            if axis_name not in cfg:
                raise ValueError(f"samples.{axis_name}: axis '{axis_name}' is not enabled")

    axes: list[tuple[str, list[float]]] = []
    seen_channels: set[str] = set()
    bounds: dict[str, tuple[float, float]] = {"round": (0.0, 1.0), "smile": (-1.0, 1.0)}
    axis_index: dict[str, int] = {}
    for name, signed, lo_n, default_knots in _AXES:
        if name not in cfg:
            continue
        ch = channel(cfg[name], c)
        if ch in seen_channels:
            raise ValueError("enabled mouth axes must use distinct channels")
        seen_channels.add(ch)
        lo, hi = (float(v) for v in c.channels[ch])
        if signed:
            if not (lo < 0.0 < hi):
                raise ValueError(f"{name} channel '{ch}' must span negative and positive values")
        elif lo != 0.0 or hi <= 0.0:
            raise ValueError(f"{name} channel '{ch}' must have range [0, hi] with hi > 0")
        spec: int | list[float] | None = None
        if raw_samples and name in raw_samples:
            spec = _parse_axis_samples(raw_samples[name], f"samples.{name}", lo_n, signed)
        axis_index[name] = len(axes)
        bounds[name] = (lo, hi)
        axes.append((ch, _axis_knots(lo, hi, default_knots, spec, signed)))

    cx, cy = point(cfg["center"], "center")
    width = number(cfg["width"], "width", lo=2.0)
    max_open = number(cfg["max_open"], "max_open", lo=1.0)
    open_width = number(cfg.get("open_width", 1.25 * width), "open_width", lo=2.0)
    round_width = number(cfg.get("round_width", 0.78 * open_width), "round_width", lo=2.0)
    round_open = number(cfg.get("round_open", 1.15 * max_open), "round_open", lo=1.0)
    upper_lift = number(cfg.get("upper_lift", 0.32), "upper_lift", lo=0.0, hi=1.0)
    smile_expand = number(cfg.get("smile_expand", 0.35 * open_width), "smile_expand", lo=0.0)
    curve = number(cfg.get("curve", 0.0), "curve", lo=-max_open, hi=max_open)
    smile_curve = number(cfg.get("smile_curve", 0.25 * open_width), "smile_curve", lo=0.0)
    line_w = number(cfg.get("line_width", 2.2), "line_width", lo=0.5)
    cov_rx, cov_ry = (
        _pair(cfg["cover"], "cover", 1.0)
        if "cover" in cfg
        else (0.62 * width + line_w, 0.24 * max_open + line_w)
    )
    feather = number(cfg.get("cover_feather", 4.5), "cover_feather", lo=0.0)
    teeth = number(cfg.get("teeth", 0.55), "teeth", lo=0.0, hi=1.0)
    tongue_h_ratio = number(cfg.get("tongue_height", 0.48), "tongue_height", lo=0.1, hi=0.85)
    if "round_tongue_height" in cfg and "round" not in cfg:
        raise ValueError("round_tongue_height requires round")
    round_tongue_h = (
        number(cfg["round_tongue_height"], "round_tongue_height", lo=0.1, hi=0.85)
        if "round_tongue_height" in cfg
        else None
    )

    skin_ids = _part_ids(cfg, "skin_parts", c)
    protect_ids = _part_ids(cfg, "protect_parts", c)

    x0, y0, x1, y1 = rect
    patch = c.rgba[y0:y1, x0:x1]
    owner_roi = c.owner[y0:y1, x0:x1]
    yy, xx = np.mgrid[y0:y1, x0:x1].astype(np.float32)
    r_cov = np.hypot((xx - cx) / cov_rx, (yy - cy) / cov_ry)

    skin_domain = np.isin(owner_roi, skin_ids) if skin_ids else None
    protect_mask = np.isin(owner_roi, protect_ids) if protect_ids else None

    skin_rgb = (
        np.array(color(cfg["skin_color"], "skin_color"), dtype=np.float32)
        if "skin_color" in cfg
        else _infer_skin(patch, r_cov, skin_domain, protect_mask)
    )
    line_rgb = (
        np.array(color(cfg["line_color"], "line_color"), dtype=np.float32)
        if "line_color" in cfg
        else _infer_line_color(patch, r_cov, protect_mask, skin_rgb)
    )
    cav_rgb = (
        np.array(color(cfg["cavity_color"], "cavity_color"), dtype=np.float32)
        if "cavity_color" in cfg
        else np.clip(line_rgb * np.array([1.22, 0.80, 0.84], dtype=np.float32), 0.0, 255.0)
    )
    tng_rgb = (
        np.array(color(cfg["tongue_color"], "tongue_color"), dtype=np.float32)
        if "tongue_color" in cfg
        else np.clip(0.50 * cav_rgb + 0.50 * skin_rgb, 0.0, 255.0)
    )
    tth_rgb = (
        np.array(color(cfg["teeth_color"], "teeth_color"), dtype=np.float32)
        if "teeth_color" in cfg
        else np.clip(0.88 * 255.0 + 0.12 * skin_rgb, 0.0, 255.0)
    )
    cav_top_rgb = np.clip(cav_rgb * 0.66, 0.0, 255.0).astype(np.float32)
    tng_hi_rgb = np.clip(0.72 * tng_rgb + 0.28 * 255.0, 0.0, 255.0).astype(np.float32)
    tng_edge_rgb = np.clip(0.68 * tng_rgb + 0.32 * cav_top_rgb, 0.0, 255.0).astype(np.float32)
    tth_shade_rgb = np.clip(0.88 * tth_rgb + 0.12 * cav_rgb, 0.0, 255.0).astype(np.float32)
    tth_edge_rgb = np.clip(0.55 * line_rgb + 0.45 * tth_rgb, 0.0, 255.0).astype(np.float32)

    edge_pad = min(4.0, 0.15 * min(x1 - x0, y1 - y0))
    box_fade = (
        _smoothstep(float(x0), float(x0) + edge_pad, xx)
        * _smoothstep(float(x1 - 1), float(x1 - 1) - edge_pad, xx)
        * _smoothstep(float(y0), float(y0) + edge_pad, yy)
        * _smoothstep(float(y1 - 1), float(y1 - 1) - edge_pad, yy)
    )
    safe_mask = box_fade.astype(np.float32)
    if skin_domain is not None:
        safe_mask *= np.clip(gaussian_filter(skin_domain.astype(np.float32), sigma=1.2), 0.0, 1.0)
    if protect_mask is not None:
        prot_soft = np.clip(gaussian_filter(protect_mask.astype(np.float32), sigma=1.2) * 1.35, 0.0, 1.0)
        safe_mask *= 1.0 - prot_soft

    f_norm = feather / max(min(cov_rx, cov_ry), 1.0)
    cov_mask = (_smoothstep(1.0 + max(f_norm, 1e-4), 1.0, r_cov) * safe_mask).astype(np.float32)
    open_hi = bounds["open"][1]
    round_hi = bounds["round"][1]
    smile_lo, smile_hi = bounds["smile"]

    def render(*vals: float) -> np.ndarray | None:
        v_open = vals[axis_index["open"]]
        v_round = vals[axis_index["round"]] if "round" in axis_index else 0.0
        v_smile = vals[axis_index["smile"]] if "smile" in axis_index else 0.0
        op = float(np.clip(v_open / open_hi, 0.0, 1.0))
        rd = float(np.clip(v_round / round_hi, 0.0, 1.0))
        sm = (
            float(np.clip(v_smile / smile_hi, 0.0, 1.0))
            if v_smile >= 0.0
            else float(np.clip(-v_smile / smile_lo, -1.0, 0.0))
        )
        act = max(op, abs(sm), 0.5 * rd)
        if act < 1e-6:
            return None
        fade = float(_smoothstep(0.0, 0.08, act))
        sm_pos = max(sm, 0.0)
        sm_neg = max(-sm, 0.0)

        rd_damp = float(_smoothstep(0.08, 0.45, rd))
        round_w = float(_smoothstep(0.12, 0.72, rd) * _smoothstep(0.02, 0.16, op))

        base_curve = curve * (1.0 - 0.80 * rd_damp)
        if sm >= 0.0:
            bend = base_curve + sm_pos * smile_curve * (1.0 - 0.55 * rd_damp)
        else:
            neg_t = min(1.0, sm_neg / 0.20)
            bend = base_curve * (1.0 - neg_t) - sm_neg * smile_curve

        rx_closed = 0.5 * (width + smile_expand * sm_pos - 0.15 * width * sm_neg)
        rx_open = 0.5 * (open_width + smile_expand * sm_pos - 0.10 * open_width * sm_neg)
        d_rx = max(rx_closed + op * (rx_open - rx_closed), 2.5)
        d_open_h = max_open * (op**0.88) * (1.0 - 0.06 * sm_pos)
        d_cy = cy + (0.15 + 0.80 * (upper_lift - 0.32)) * d_open_h - 0.12 * bend

        dx = xx - cx
        u_d = np.clip(dx / d_rx, -1.0, 1.0)
        arch_d = np.clip(1.0 - u_d * u_d, 0.0, 1.0)
        top_r = upper_lift * (1.0 - 0.4375 * sm_pos)
        y_mid_d = d_cy + bend * (0.5 - u_d * u_d)
        y_top_d = y_mid_d - d_open_h * top_r * (arch_d**0.78)
        y_bot_d = y_top_d + d_open_h * (arch_d ** (0.58 - 0.10 * sm_pos))

        in_x = np.abs(dx) <= d_rx
        sd_in = np.maximum(y_top_d - yy, yy - y_bot_d)
        sd_out = np.hypot(np.abs(dx) - d_rx, yy - (d_cy - 0.5 * bend))
        sd_d = np.where(in_x, sd_in, sd_out)

        r_rx = max(0.5 * (width + (round_width - width) * (op**0.70)), 2.5)
        r_ry = max(0.5 * round_open * (op**0.95), 0.5)
        r_cy = cy + 0.32 * r_ry
        rdy = (yy - r_cy) / r_ry
        egg = 1.0 + 0.06 * np.clip(rdy, -1.0, 1.0)
        sd_r = (np.hypot(dx / (r_rx * egg), rdy) - 1.0) * min(r_rx, r_ry)

        sd = (1.0 - round_w) * sd_d + round_w * sd_r
        eff_rx = (1.0 - round_w) * d_rx + round_w * r_rx
        eff_open_h = (1.0 - round_w) * d_open_h + round_w * (2.0 * r_ry)
        eff_top = (1.0 - round_w) * y_top_d + round_w * (r_cy - r_ry)
        eff_bot = (1.0 - round_w) * y_bot_d + round_w * (r_cy + r_ry)
        eff_mid = 0.5 * (eff_top + eff_bot)
        eff_u = np.clip(dx / max(eff_rx, 1.0), -1.0, 1.0)
        eff_arch = np.clip(1.0 - eff_u * eff_u, 0.0, 1.0)

        out_a = cov_mask * fade
        out_rgb = skin_rgb * out_a[..., None]

        open_vis = float(_smoothstep(0.7, 3.0, eff_open_h))
        a_cav = _smoothstep(0.65, -0.55, sd) * open_vis * fade * safe_mask
        if open_vis > 1e-4:
            v_grad = np.clip((yy - eff_top) / np.maximum(eff_bot - eff_top, 1.0), 0.0, 1.0)
            cav_col = cav_top_rgb * (1.0 - v_grad[..., None]) + cav_rgb * v_grad[..., None]
            out_rgb, out_a = _over(out_rgb, out_a, cav_col, a_cav)

            tng_vis = float(_smoothstep(4.0, 10.0, eff_open_h))
            if tng_vis > 1e-4:
                t_rx = max(eff_rx * (0.72 - 0.08 * round_w), 2.0)
                eff_tongue_h = (
                    (1.0 - round_w) * tongue_h_ratio + round_w * round_tongue_h
                    if round_tongue_h is not None
                    else tongue_h_ratio - 0.06 * round_w
                )
                t_ry = max(eff_open_h * eff_tongue_h, 2.0)
                t_cy = eff_bot + 0.14 * t_ry
                tdx = dx / t_rx
                tdy = (yy - t_cy) / t_ry
                t_sd = (np.hypot(tdx, tdy) - 1.0) * min(t_rx, t_ry)
                a_tng = _smoothstep(0.8, -0.6, t_sd) * a_cav * tng_vis
                t_hi = np.clip(1.0 - (yy - (t_cy - t_ry)) / max(t_ry, 1.0), 0.0, 1.0) * 0.45
                t_col = tng_rgb * (1.0 - t_hi[..., None]) + tng_hi_rgb * t_hi[..., None]
                out_rgb, out_a = _over(out_rgb, out_a, t_col, a_tng)
                t_rim = _smoothstep(1.1, 0.0, np.abs(t_sd)) * (tdy < 0.0) * a_cav * tng_vis * 0.45
                out_rgb, out_a = _over(out_rgb, out_a, tng_edge_rgb, t_rim)

            tth_vis = (
                min(1.0, teeth * (0.85 + 0.50 * sm_pos))
                * float(_smoothstep(4.5, 9.5, eff_open_h))
                * float(_smoothstep(0.62, 0.22, rd + 0.20 * round_w))
            )
            if tth_vis > 1e-4:
                tth_h = min(eff_open_h * (0.18 + 0.12 * teeth + 0.08 * sm_pos), 0.36 * eff_open_h)
                tth_prof = tth_h * (np.clip(1.0 - (eff_u / 0.88) ** 2, 0.0, 1.0) ** 0.6)
                d_tth = (yy - eff_top) - tth_prof
                a_tth = _smoothstep(0.6, -0.6, d_tth) * _smoothstep(-0.4, 0.4, yy - eff_top) * a_cav * tth_vis
                tth_v = np.clip((yy - eff_top) / max(tth_h, 1.0), 0.0, 1.0)
                tth_col = tth_rgb * (1.0 - 0.5 * tth_v[..., None]) + tth_shade_rgb * (0.5 * tth_v[..., None])
                out_rgb, out_a = _over(out_rgb, out_a, tth_col, a_tth)
                tth_edge = _smoothstep(1.0, 0.15, np.abs(d_tth)) * a_cav * tth_vis * 0.55
                out_rgb, out_a = _over(out_rgb, out_a, tth_edge_rgb, tth_edge)

        taper = (0.52 + 0.48 * np.sqrt(eff_arch)) * (1.0 - 0.85 * round_w) + 0.85 * round_w
        upper_w = np.where(yy <= eff_mid, 1.12, 0.78 + 0.22 * (1.0 - open_vis + round_w * open_vis))
        half_lw = 0.5 * line_w * taper * upper_w
        a_line = _smoothstep(half_lw + 0.65, np.maximum(half_lw - 0.5, 0.0), np.abs(sd)) * fade * safe_mask
        out_rgb, out_a = _over(out_rgb, out_a, line_rgb, a_line)

        a_u8 = np.clip(np.round(out_a * 255.0), 0, 255).astype(np.uint8)
        rgb_u8 = np.clip(np.round(out_rgb), 0, 255).astype(np.uint8)
        rgb_u8 = np.minimum(rgb_u8, a_u8[..., None])
        return np.concatenate([rgb_u8, a_u8[..., None]], axis=-1)

    c.overlay(label, rect, axes, render)
