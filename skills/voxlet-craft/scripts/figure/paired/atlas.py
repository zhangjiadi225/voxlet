"""Diagnostic anatomical parts atlas CLI (`python -m paired.atlas`)."""

from __future__ import annotations

import argparse
import colorsys
import math
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from .bundle import load
from .kinematics import rest
from .render import solid

_BG, _CARD, _WELL = (247, 244, 236), (252, 251, 247), (241, 238, 229)
_NAVY, _SLATE, _LINE, _SUB = (22, 36, 62), (74, 91, 120), (212, 206, 192), (186, 199, 222)
_CHK = (np.array([239, 236, 226], dtype=np.uint8), np.array([227, 223, 211], dtype=np.uint8))


def _font(size: int, bold: bool = False) -> ImageFont.ImageFont:
    for name in (
        ("DejaVuSans-Bold.ttf", "Arial Bold.ttf", "Helvetica.ttc")
        if bold
        else ("DejaVuSans.ttf", "Arial.ttf", "Helvetica.ttc")
    ):
        try:
            return ImageFont.truetype(name, size=size)
        except OSError:
            pass
    return ImageFont.load_default(size=size)


def _part_color(i: int) -> tuple[int, int, int]:
    r, g, b = colorsys.hsv_to_rgb(
        (0.04 + i * 0.61803398875) % 1.0, 0.68 if i % 2 == 0 else 0.78, 0.84 if i % 2 == 0 else 0.72
    )
    return round(r * 255), round(g * 255), round(b * 255)


def _checker(size: int, cell: int = 6) -> Image.Image:
    yy, xx = np.indices((size, size))
    return Image.fromarray(
        np.where((((xx // cell) + (yy // cell)) & 1)[:, :, None], _CHK[1], _CHK[0])
    )


def _paste_fit(
    canvas: Image.Image, rgba: np.ndarray, rect: tuple[int, int, int, int], *, nearest: bool
) -> None:
    ys, xs = np.nonzero(rgba[:, :, 3] > 0)
    if ys.size == 0:
        return
    arr = rgba[
        max(0, int(ys.min()) - 2) : min(rgba.shape[0], int(ys.max()) + 3),
        max(0, int(xs.min()) - 2) : min(rgba.shape[1], int(xs.max()) + 3),
    ]
    x0, y0, x1, y1 = rect
    iw, ih, ch, cw = max(1, (x1 - x0) - 8), max(1, (y1 - y0) - 8), arr.shape[0], arr.shape[1]
    if nearest and cw <= iw and ch <= ih:
        k = max(1, min(iw // cw, ih // ch))
        nw, nh, mode = cw * k, ch * k, Image.Resampling.NEAREST
    else:
        s = min(iw / cw, ih / ch)
        nw, nh = max(1, round(cw * s)), max(1, round(ch * s))
        mode = Image.Resampling.NEAREST if (nearest or s >= 1.0) else Image.Resampling.LANCZOS
    im = Image.fromarray(arr).resize((nw, nh), resample=mode)
    canvas.paste(im, (x0 + (x1 - x0 - nw) // 2, y0 + (y1 - y0 - nh) // 2), im)


def _counts(entry: Mapping[str, np.ndarray] | None) -> tuple[int, int]:
    if not entry or "uv" not in entry:
        return 0, 0
    uv = np.asarray(entry["uv"], dtype=np.int32).reshape(-1, 2)
    obs = int(np.count_nonzero((uv[:, 0] >= 0) & (uv[:, 1] >= 0)))
    return obs, int(uv.shape[0]) - obs


def _mask_composite(
    image: np.ndarray, masks: Mapping[str, np.ndarray], parts: Sequence[str]
) -> tuple[np.ndarray, float]:
    h, w, alpha = image.shape[0], image.shape[1], image[:, :, 3]
    comp, claimed = np.zeros((h, w, 4), dtype=np.uint8), np.zeros((h, w), dtype=np.bool_)
    for idx, name in enumerate(parts):
        if name in masks:
            m = np.asarray(masks[name], dtype=np.bool_)
            comp[m, :3], comp[m, 3] = _part_color(idx), np.where(alpha[m] > 0, alpha[m], 255)
            claimed |= m
    opaque = alpha > 0
    comp[opaque & ~claimed] = (32, 32, 38, 255)
    return comp, 100.0 * float(np.count_nonzero(opaque & claimed)) / max(
        1, int(np.count_nonzero(opaque))
    )


def build_atlas(
    image: np.ndarray,
    g: Mapping[str, Any],
    masks: Mapping[str, np.ndarray],
    cloud: Mapping[str, Mapping[str, np.ndarray]],
) -> Image.Image:
    """Render a diagnostic anatomical parts chart for a reconstructed bundle."""
    parts = list(dict.fromkeys([*g.get("parts", {}).keys(), *masks.keys(), *cloud.keys()]))
    h, w, rest_pose, scale = (
        int(image.shape[0]),
        int(image.shape[1]),
        rest(g),
        (2 if max(image.shape[:2]) <= 320 else 1),
    )
    counts = {p: _counts(cloud.get(p)) for p in parts}
    tot_obs, tot_inf = sum(v[0] for v in counts.values()), sum(v[1] for v in counts.values())
    comp_rgba, cov_pct = _mask_composite(image, masks, parts)
    pad, hdr_h, gap, side_w, cols, well = 22, 62, 14, 206, 3, 114
    card_w, card_h, side_box = well * 2 + 28, well + 66, side_w - 20
    rows = max(1, math.ceil(max(1, len(parts)) / cols))
    cw = pad * 2 + side_w + gap + cols * card_w + (cols - 1) * gap
    ch = (
        hdr_h + pad * 2 + max(rows * card_h + (rows - 1) * gap, 2 * (side_box + 42) + 104 + 2 * gap)
    )
    canvas = Image.new("RGB", (cw, ch), _BG)
    draw = ImageDraw.Draw(canvas)
    f_title, f_head, f_lbl, f_meta = _font(17, True), _font(12, True), _font(10, True), _font(11)
    draw.rectangle((0, 0, cw, hdr_h), fill=_NAVY)
    draw.text((pad, 12), "ANATOMICAL PARTS ATLAS", fill=_BG, font=f_title)
    draw.text(
        (pad, 37),
        f"Source {w}x{h}  |  {len(parts)} parts  |  Obs {tot_obs:,}  |  Inf {tot_inf:,}",
        fill=_SUB,
        font=f_meta,
    )
    draw.text(
        (cw - pad, 24),
        "2D Claimed Mask (RGBA)   |   3D Isolated Shell (35° Yaw)",
        fill=_SUB,
        font=f_meta,
        anchor="ra",
    )
    chk_side, chk_well, sy = _checker(side_box), _checker(well), hdr_h + pad
    for title, sub, arr in (
        ("FULL SOURCE", f"{w}x{h} RGBA", image),
        ("MASK COMPOSITE", f"{cov_pct:.1f}% cov", comp_rgba),
    ):
        bh, wx, wy = side_box + 42, pad + 10, sy + 30
        draw.rounded_rectangle(
            (pad, sy, pad + side_w, sy + bh), radius=7, fill=_CARD, outline=_LINE
        )
        draw.text((pad + 10, sy + 8), title, fill=_NAVY, font=f_head)
        draw.text((pad + side_w - 10, sy + 9), sub, fill=_SLATE, font=f_lbl, anchor="ra")
        canvas.paste(chk_side, (wx, wy))
        _paste_fit(canvas, arr, (wx, wy, wx + side_box, wy + side_box), nearest=True)
        draw.rectangle((wx, wy, wx + side_box, wy + side_box), outline=_LINE)
        sy += bh + gap
    draw.rounded_rectangle((pad, sy, pad + side_w, sy + 104), radius=7, fill=_CARD, outline=_LINE)
    draw.text((pad + 10, sy + 9), "SUMMARY", fill=_NAVY, font=f_head)
    for i, line in enumerate(
        (
            f"Parts: {len(parts)}",
            f"Observed: {tot_obs:,}",
            f"Inferred: {tot_inf:,}",
            f"Total: {tot_obs + tot_inf:,} (35° rest)",
        )
    ):
        draw.text((pad + 10, sy + 29 + i * 17), line, fill=_SLATE, font=f_meta)

    gx0, gy0 = pad + side_w + gap, hdr_h + pad
    for idx, name in enumerate(parts):
        x, y = gx0 + (idx % cols) * (card_w + gap), gy0 + (idx // cols) * (card_h + gap)
        lx, rx, wy = x + 10, x + 18 + well, y + 40
        draw.rounded_rectangle((x, y, x + card_w, y + card_h), radius=7, fill=_CARD, outline=_LINE)
        draw.rectangle((x + 10, y + 10, x + 20, y + 20), fill=_part_color(idx), outline=_NAVY)
        draw.text((x + 26, y + 8), f"{idx + 1:02d}  {name}", fill=_NAVY, font=f_head)
        draw.text((lx + well // 2, y + 26), "2D MASK", fill=_SLATE, font=f_lbl, anchor="ma")
        draw.text((rx + well // 2, y + 26), "3D SHELL 35°", fill=_SLATE, font=f_lbl, anchor="ma")
        piece = (
            np.where(np.asarray(masks[name], dtype=np.bool_)[:, :, None], image, np.uint8(0))
            if name in masks
            else np.zeros_like(image)
        )
        canvas.paste(chk_well, (lx, wy))
        _paste_fit(canvas, piece, (lx, wy, lx + well, wy + well), nearest=True)
        draw.rectangle((lx, wy, lx + well, wy + well), outline=_LINE)
        draw.rectangle((rx, wy, rx + well, wy + well), fill=_WELL, outline=_LINE)
        if name in cloud:
            _paste_fit(
                canvas,
                solid({name: cloud[name]}, g, rest_pose, yaw=35.0, scale=scale),
                (rx, wy, rx + well, wy + well),
                nearest=False,
            )
        obs, inf = counts[name]
        draw.text((x + 10, y + card_h - 19), f"obs {obs:,}", fill=_NAVY, font=f_meta)
        draw.text(
            (x + card_w - 10, y + card_h - 19),
            f"inf {inf:,}",
            fill=_SLATE,
            font=f_meta,
            anchor="ra",
        )
    raw_credit = g.get("credit")
    credit = " ".join(raw_credit.split()) if isinstance(raw_credit, str) else ""
    if credit:
        f_cred = _font(10)
        if draw.textlength(credit, font=f_cred) <= cw - pad * 2:
            draw.text((cw - pad, ch - pad + 6), credit, fill=_SLATE, font=f_cred, anchor="ra")
    return canvas


def render_atlas(bundle_dir: str | Path, out_path: str | Path) -> Path:
    """Load a bundle and write its anatomical parts atlas PNG to out_path."""
    image, g, masks, _layers, cloud, _clips = load(bundle_dir)
    out = Path(out_path)
    out.parent.mkdir(parents=True, exist_ok=True)
    build_atlas(image, g, masks, cloud).save(out, format="PNG")
    return out


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m paired.atlas",
        description="Render an anatomical parts atlas PNG from a bundle.",
    )
    parser.add_argument("bundle", help="Path to the project bundle directory.")
    parser.add_argument("--out", required=True, help="Output PNG path.")
    args = parser.parse_args(argv)
    try:
        render_atlas(args.bundle, args.out)
    except (FileNotFoundError, ValueError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
