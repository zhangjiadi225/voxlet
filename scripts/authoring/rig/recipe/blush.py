from __future__ import annotations

import math

import numpy as np

from .params import axis, box, channel, color, integer, keys, number, part, point


def _part_ids(value, name: str, c, *, allow_empty: bool) -> list[int]:
    if not isinstance(value, (list, tuple)):
        raise ValueError(f"{name} must be a list of part names")
    if not allow_empty and not value:
        raise ValueError(f"{name} must not be empty")
    return [c.ids[part(item, c)] for item in value]


def register(c, cfg: dict) -> None:
    keys(
        cfg,
        ("channel", "box", "color"),
        ("center", "radius", "label", "angle", "alpha", "power", "parts", "exclude", "samples"),
    )
    ch = channel(cfg["channel"], c)
    lo, hi = c.channels[ch]
    if lo < 0.0 or hi <= 0.0:
        raise ValueError(f"blush channel '{ch}' must have a non-negative range with positive max")

    x0, y0, x1, y1 = box(cfg["box"], c, local=True)
    h, w = y1 - y0, x1 - x0
    if w < 3 or h < 3:
        raise ValueError("blush box must be at least 3x3 pixels")

    cx, cy = point(cfg["center"], "center") if "center" in cfg else (x0 + w * 0.5, y0 + h * 0.5)
    rx, ry = point(cfg["radius"], "radius") if "radius" in cfg else (w * 0.45, h * 0.4)
    if rx <= 0.0 or ry <= 0.0:
        raise ValueError("radius must be positive")
    rgb = color(cfg["color"], "color")

    label = cfg.get("label", "blush")
    if not isinstance(label, str) or not label:
        raise ValueError("label must be a non-empty string")
    angle = math.radians(number(cfg.get("angle", 0.0), "angle", -180.0, 180.0))
    alpha = number(cfg.get("alpha", 0.42), "alpha", 0.0, 1.0)
    if alpha <= 0.0:
        raise ValueError("alpha must be positive")
    power = number(cfg.get("power", 1.6), "power", 0.25, 6.0)
    samples = integer(cfg.get("samples", 4), "samples", 2, 16)

    allow_ids = _part_ids(cfg["parts"], "parts", c, allow_empty=False) if "parts" in cfg else None
    deny_ids = _part_ids(cfg["exclude"], "exclude", c, allow_empty=True) if "exclude" in cfg else []

    xs = np.arange(x0, x1, dtype=np.float32) + 0.5
    ys = np.arange(y0, y1, dtype=np.float32) + 0.5
    dx = xs[None, :] - cx
    dy = ys[:, None] - cy
    ca, sa = math.cos(angle), math.sin(angle)
    u = (dx * ca + dy * sa) / rx
    v = (-dx * sa + dy * ca) / ry
    r2 = u * u + v * v
    weight = np.where(r2 < 1.0, np.power(np.clip(1.0 - r2, 0.0, 1.0), power), 0.0).astype(np.float32)

    feather = max(1.0, min(w, h) * 0.03)
    fx = np.minimum(np.arange(w, dtype=np.float32), np.arange(w - 1, -1, -1, dtype=np.float32))
    fy = np.minimum(np.arange(h, dtype=np.float32), np.arange(h - 1, -1, -1, dtype=np.float32))
    weight *= np.clip(np.minimum(fx[None, :], fy[:, None]) / feather, 0.0, 1.0)

    owner_patch = c.owner[y0:y1, x0:x1]
    mask = c.rgba[y0:y1, x0:x1, 3].astype(np.float32) / 255.0
    if allow_ids is not None:
        mask *= np.isin(owner_patch, allow_ids)
    if deny_ids:
        mask *= ~np.isin(owner_patch, deny_ids)

    base = weight * mask * alpha
    peak_u8 = np.rint(np.clip(base, 0.0, 1.0) * 255.0).astype(np.uint8)
    if not np.any(peak_u8):
        raise ValueError("blush produces no visible pixels in box")

    def sample(val: float):
        strength = float(val) / hi
        if strength <= 0.0:
            return None
        a_u8 = np.rint(np.clip(base * strength, 0.0, 1.0) * 255.0).astype(np.uint8)
        if not np.any(a_u8):
            return None
        out = np.zeros((h, w, 4), dtype=np.uint8)
        a_f = a_u8.astype(np.float32) / 255.0
        for i in range(3):
            out[..., i] = np.minimum(
                np.clip(np.rint(rgb[i] * a_f), 0.0, 255.0).astype(np.uint8),
                a_u8,
            )
        out[..., 3] = a_u8
        return out

    c.overlay(label, (x0, y0, x1, y1), [axis(c, ch, samples)], sample)
