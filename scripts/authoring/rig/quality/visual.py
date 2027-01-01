from __future__ import annotations

import math
from collections.abc import Mapping, Sequence
from typing import Any

import numpy as np
from PIL import Image, ImageDraw, ImageFont

_BG_GRAY = np.array([236.0, 236.0, 236.0], dtype=np.float32)
_EDGE_COLOR = np.array([58.0, 70.0, 86.0], dtype=np.float32)
_ALPHA_CUTOFF = 16
_MAX_INPUT_PIXELS = 64_000_000
_MAX_OUT_DIM = 2048
_TILE = 512
_MAX_MARKERS = 256
_BADGE_RADIUS = 9
_DOT_RADIUS = 3
_COLORS = {"error": (214, 40, 40), "review": (36, 114, 214)}
_RINGS = ((2.4, 8), (3.8, 12), (5.4, 16), (7.0, 20), (8.6, 24), (10.4, 24))


def _parse_findings(
    findings: Sequence[Mapping[str, Any]], scale: float, out_w: int, out_h: int
) -> list[tuple[int, int, str, int, int]]:
    if isinstance(findings, (str, bytes)) or not isinstance(findings, Sequence):
        raise ValueError("findings must be a sequence of mappings")
    parsed: list[tuple[int, int, str, int, int]] = []
    for idx, item in enumerate(findings, 1):
        if not isinstance(item, Mapping):
            raise ValueError(f"finding #{idx} must be a mapping")
        sev = item.get("severity", "review")
        if sev not in _COLORS:
            raise ValueError(f"finding #{idx} has invalid severity: {sev!r}")
        xy = item.get("xy")
        if xy is None:
            continue
        if isinstance(xy, (str, bytes)) or not isinstance(xy, Sequence) or len(xy) != 2:
            raise ValueError(f"finding #{idx} xy must be a 2-item sequence")
        x, y = xy[0], xy[1]
        if (
            isinstance(x, bool)
            or isinstance(y, bool)
            or not (
                isinstance(x, (int, float))
                and isinstance(y, (int, float))
                and math.isfinite(x)
                and math.isfinite(y)
            )
        ):
            raise ValueError(f"finding #{idx} xy must contain finite numbers")
        ax = max(0, min(out_w - 1, int(round(x * scale))))
        ay = max(0, min(out_h - 1, int(round(y * scale))))
        parsed.append((0 if sev == "error" else 1, idx, sev, ax, ay))
    parsed.sort(key=lambda t: (t[0], t[1]))
    return parsed[:_MAX_MARKERS]


def _compose_base(rgba_arr: np.ndarray, owners_arr: np.ndarray) -> Image.Image:
    h, w = int(rgba_arr.shape[0]), int(rgba_arr.shape[1])
    img = Image.new("RGB", (w, h))
    for y0 in range(0, h, _TILE):
        y1, y1p = min(h, y0 + _TILE), min(h, y0 + _TILE + 1)
        for x0 in range(0, w, _TILE):
            x1, x1p = min(w, x0 + _TILE), min(w, x0 + _TILE + 1)
            th, tw = y1 - y0, x1 - x0
            tile = rgba_arr[y0:y1, x0:x1]
            alpha = tile[..., 3:4].astype(np.float32) * (1.0 / 255.0)
            comp = tile[..., :3].astype(np.float32) * alpha + _BG_GRAY * (1.0 - alpha)
            eff = np.where(rgba_arr[y0:y1p, x0:x1p, 3] >= _ALPHA_CUTOFF, owners_arr[y0:y1p, x0:x1p], 0)
            edge = np.zeros((th, tw), dtype=bool)
            edge[:, : tw - (x1 == w)] |= eff[:th, 1 : tw + (x1 < w)] != eff[:th, : tw - (x1 == w)]
            edge[: th - (y1 == h), :] |= eff[1 : th + (y1 < h), :tw] != eff[: th - (y1 == h), :tw]
            comp[edge] = comp[edge] * 0.45 + _EDGE_COLOR * 0.55
            img.paste(Image.fromarray(np.clip(np.rint(comp), 0, 255).astype(np.uint8)), (x0, y0))
    return img


def _find_spot(
    ax: int, ay: int, r: int, out_w: int, out_h: int, placed: list[tuple[int, int, int]]
) -> tuple[int, int] | None:
    if r * 2 >= out_w or r * 2 >= out_h:
        return None
    candidates = [(ax, ay)] + [
        (
            int(round(ax + math.cos(2.0 * math.pi * k / cnt - math.pi / 4.0) * ring * r)),
            int(round(ay + math.sin(2.0 * math.pi * k / cnt - math.pi / 4.0) * ring * r)),
        )
        for ring, cnt in _RINGS
        for k in range(cnt)
    ]
    for cx, cy in candidates:
        if (
            r <= cx <= out_w - 1 - r
            and r <= cy <= out_h - 1 - r
            and all((cx - px) ** 2 + (cy - py) ** 2 >= (r + pr + 2) ** 2 for px, py, pr in placed)
        ):
            return cx, cy
    return None


def diagnostic_image(
    rgba: np.ndarray, owners: np.ndarray, findings: Sequence[Mapping[str, Any]]
) -> Image.Image:
    """Render a diagnostic RGB image with part boundaries and numbered finding markers."""
    rgba_arr, owners_arr = np.asarray(rgba), np.asarray(owners)
    if rgba_arr.ndim != 3 or rgba_arr.shape[2] != 4 or rgba_arr.dtype != np.uint8:
        raise ValueError("rgba must be a uint8 HxWx4 array")
    h, w = int(rgba_arr.shape[0]), int(rgba_arr.shape[1])
    if h <= 0 or w <= 0 or h * w > _MAX_INPUT_PIXELS:
        raise ValueError("rgba dimensions are empty or exceed limit")
    if owners_arr.ndim != 2 or owners_arr.shape != (h, w) or not np.issubdtype(owners_arr.dtype, np.integer):
        raise ValueError("owners must be an integer HxW array matching rgba")

    img = _compose_base(rgba_arr, owners_arr)
    scale = min(1.0, _MAX_OUT_DIM / max(w, h))
    out_w, out_h = max(1, int(round(w * scale))), max(1, int(round(h * scale)))
    if scale < 1.0:
        img = img.resize((out_w, out_h), Image.Resampling.BILINEAR)

    draw, font = ImageDraw.Draw(img), ImageFont.load_default()
    placed: list[tuple[int, int, int]] = []
    badges: list[tuple[int, int, int, str, tuple[int, int, int], float, float]] = []
    dots: list[tuple[int, int, tuple[int, int, int]]] = []
    for _, idx, sev, ax, ay in _parse_findings(findings, scale, out_w, out_h):
        color, label = _COLORS[sev], str(idx)
        x0, y0, x1, y1 = draw.textbbox((0, 0), label, font=font)
        r = max(_BADGE_RADIUS, int(math.ceil(math.hypot(x1 - x0, y1 - y0) * 0.5)) + 2)
        spot = _find_spot(ax, ay, r, out_w, out_h, placed)
        if spot is None:
            dots.append((ax, ay, color))
            continue
        cx, cy = spot
        if (cx, cy) != (ax, ay):
            draw.line([(ax, ay), (cx, cy)], fill=color, width=1)
            dots.append((ax, ay, color))
        placed.append((cx, cy, r))
        badges.append((cx, cy, r, label, color, (x0 + x1) / 2.0, (y0 + y1) / 2.0))
    dr = _DOT_RADIUS
    for x, y, color in dots:
        draw.ellipse((x - dr, y - dr, x + dr, y + dr), fill=color, outline=(255, 255, 255), width=1)
    for cx, cy, r, label, color, tx, ty in badges:
        draw.ellipse((cx - r, cy - r, cx + r, cy + r), fill=color, outline=(255, 255, 255), width=1)
        draw.text((cx - tx, cy - ty), label, fill=(255, 255, 255), font=font)
    return img
