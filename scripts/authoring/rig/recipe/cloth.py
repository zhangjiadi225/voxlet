from __future__ import annotations

import math

import numpy as np
from scipy.ndimage import distance_transform_edt, gaussian_filter

from .params import axis, box, channel, integer, keys, number, part, point

_REQUIRED = ("channel", "box", "parts", "pivot")
_OPTIONAL = (
    "knots",
    "mask_dilate",
    "mask_blur",
    "mask_gain",
    "exclude",
    "exclude_dilate",
    "exclude_fade",
    "pin_mode",
    "pin_y",
    "pin_span",
    "pin_power",
    "edge_fade",
    "top_fade",
    "bottom_fade",
    "shift",
    "lift",
    "angle",
    "flare",
)


def _part_list(value, name: str, c, *, allow_empty: bool) -> list[int]:
    if not isinstance(value, list) or (not allow_empty and not value):
        raise ValueError(f"{name} must be a {'non-empty ' if not allow_empty else ''}list of part names")
    return [c.ids[part(item, c)] for item in value]


def _smoothstep(edge0: float, edge1: float, x: np.ndarray) -> np.ndarray:
    if edge0 == edge1:
        return (x >= edge1).astype(np.float32)
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return (t * t * (3.0 - 2.0 * t)).astype(np.float32)


def _fade_pair(value, name: str) -> tuple[float, float]:
    a, b = point(value, name)
    if a == b:
        raise ValueError(f"{name} endpoints must be distinct")
    return a, b


def _build_weight_map(
    owner: np.ndarray,
    x0: int,
    y0: int,
    x1: int,
    y1: int,
    part_ids: list[int],
    exclude_ids: list[int],
    mask_dilate: float,
    mask_blur: float,
    mask_gain: float,
    exclude_dilate: float,
    exclude_fade: float,
    step: int,
) -> tuple[np.ndarray, int, int]:
    h, w = owner.shape
    pad = int(math.ceil(max(mask_dilate + 2.0, exclude_dilate + exclude_fade, mask_blur * 3.0))) + step + 2
    rx0 = max(0, x0 - pad)
    ry0 = max(0, y0 - pad)
    rx1 = min(w, x1 + pad)
    ry1 = min(h, y1 + pad)

    sub = owner[ry0:ry1, rx0:rx1]
    mask = np.isin(sub, part_ids)
    if not np.any(mask):
        return np.zeros(sub.shape, dtype=np.float32), rx0, ry0

    if mask_dilate > 0.0:
        dist = distance_transform_edt(~mask).astype(np.float32)
        core = _smoothstep(mask_dilate + 2.0, max(0.0, mask_dilate - 2.0), dist)
    else:
        core = mask.astype(np.float32)

    if mask_blur > 0.0:
        blurred = gaussian_filter(core, sigma=mask_blur, mode="constant", cval=0.0).astype(np.float32)
    else:
        blurred = core

    if mask_gain > 0.0:
        weight = (np.tanh(mask_gain * blurred) / math.tanh(mask_gain)).astype(np.float32)
    else:
        weight = blurred

    if exclude_ids:
        ex = np.isin(sub, exclude_ids)
        if np.any(ex):
            dist_ex = distance_transform_edt(~ex).astype(np.float32)
            if exclude_fade > 0.0:
                w_prot = _smoothstep(exclude_dilate, exclude_dilate + exclude_fade, dist_ex)
            else:
                w_prot = (dist_ex > exclude_dilate).astype(np.float32)
            weight *= w_prot

    return np.clip(weight, 0.0, 1.0).astype(np.float32), rx0, ry0


def register(c, cfg: dict) -> None:
    keys(cfg, _REQUIRED, _OPTIONAL)
    ch = channel(cfg["channel"], c)
    x0, y0, x1, y1 = box(cfg["box"], c, local=False)
    part_ids = _part_list(cfg["parts"], "parts", c, allow_empty=False)
    exclude_ids = _part_list(cfg.get("exclude", []), "exclude", c, allow_empty=True)
    px, py = point(cfg["pivot"], "pivot")

    max_dim = float(max(c.width, c.height, 1))
    max_blur = max(1.0, max_dim * 0.5)

    knots = integer(cfg.get("knots", 3), "knots", lo=3)
    mask_dilate = number(cfg.get("mask_dilate", min(10.0, max_dim)), "mask_dilate", lo=0.0, hi=max_dim)
    mask_blur = number(cfg.get("mask_blur", min(22.0, max_blur)), "mask_blur", lo=0.0, hi=max_blur)
    mask_gain = number(cfg.get("mask_gain", 1.45), "mask_gain", lo=0.0, hi=5.0)
    exclude_dilate = number(
        cfg.get("exclude_dilate", min(1.0, max_dim)), "exclude_dilate", lo=0.0, hi=max_dim
    )
    default_ex_fade = min(max(24.0, mask_blur * 1.5), max_dim * 2.0)
    exclude_fade = number(cfg.get("exclude_fade", default_ex_fade), "exclude_fade", lo=0.0, hi=max_dim * 2.0)

    pin_mode = cfg.get("pin_mode", "y")
    if pin_mode not in ("y", "radial", "none"):
        raise ValueError("pin_mode must be 'y', 'radial', or 'none'")
    pin_y = number(cfg.get("pin_y", py), "pin_y")
    default_span = (
        max(1.0, float(y1) - pin_y) if pin_mode == "y" else max(1.0, 0.5 * math.hypot(x1 - x0, y1 - y0))
    )
    pin_span = number(cfg.get("pin_span", default_span), "pin_span", lo=1e-3)
    pin_power = number(cfg.get("pin_power", 1.4), "pin_power", lo=1e-3)
    edge_fade = number(cfg.get("edge_fade", 36.0), "edge_fade", lo=0.0)

    top_fade = _fade_pair(cfg["top_fade"], "top_fade") if "top_fade" in cfg else None
    bottom_fade = _fade_pair(cfg["bottom_fade"], "bottom_fade") if "bottom_fade" in cfg else None

    sx, sy = point(cfg.get("shift", [0.0, 0.0]), "shift")
    lift = number(cfg.get("lift", 0.0), "lift")
    angle_rad = math.radians(number(cfg.get("angle", 0.0), "angle", lo=-45.0, hi=45.0))
    flare = number(cfg.get("flare", 0.0), "flare", lo=-0.5, hi=0.5)

    if sx == 0.0 and sy == 0.0 and lift == 0.0 and angle_rad == 0.0 and flare == 0.0:
        raise ValueError("cloth component has no active motion parameters")

    weight_map, rx0, ry0 = _build_weight_map(
        c.owner,
        x0,
        y0,
        x1,
        y1,
        part_ids,
        exclude_ids,
        mask_dilate,
        mask_blur,
        mask_gain,
        exclude_dilate,
        exclude_fade,
        c.step,
    )
    mh, mw = weight_map.shape

    def fn(X: np.ndarray, Y: np.ndarray, v: float):
        if v == 0.0:
            z = np.zeros_like(X, dtype=np.float32)
            return z, z

        ix = np.clip(np.rint(X).astype(np.int32) - rx0, 0, mw - 1)
        iy = np.clip(np.rint(Y).astype(np.int32) - ry0, 0, mh - 1)
        w = weight_map[iy, ix].copy()

        if pin_mode == "y":
            t = np.clip((Y - pin_y) / pin_span, 0.0, 1.0)
            w *= np.power(t, pin_power, dtype=np.float32)
        elif pin_mode == "radial":
            t = np.clip(np.hypot(X - px, Y - py) / pin_span, 0.0, 1.0)
            w *= np.power(t, pin_power, dtype=np.float32)

        if top_fade is not None:
            w *= _smoothstep(top_fade[0], top_fade[1], Y)
        if bottom_fade is not None:
            w *= _smoothstep(bottom_fade[1], bottom_fade[0], Y)

        if edge_fade > 0.0:
            if x0 > 0:
                w *= _smoothstep(float(x0), float(x0) + edge_fade, X)
            if x1 < c.width:
                w *= _smoothstep(float(x1 - 1), float(x1 - 1) - edge_fade, X)
            if y0 > 0:
                w *= _smoothstep(float(y0), float(y0) + edge_fade, Y)
            if y1 < c.height:
                w *= _smoothstep(float(y1 - 1), float(y1 - 1) - edge_fade, Y)

        av = abs(v)
        rx = X - px
        ry = Y - py

        # Forward linear/drape displacement, negated for backward sampling.
        dx = -(sx * v * w + flare * av * rx * w)
        dy = -((sy * v - lift * av) * w)

        # Exact inverse rotation (rotation by -theta) for backward sampling.
        if angle_rad != 0.0:
            theta = angle_rad * v * w
            ct = np.cos(theta)
            st = np.sin(theta)
            dx = dx + rx * (ct - 1.0) + ry * st
            dy = dy - rx * st + ry * (ct - 1.0)

        return dx.astype(np.float32), dy.astype(np.float32)

    c.field(False, (x0, y0, x1, y1), [axis(c, ch, count=knots)], fn)
