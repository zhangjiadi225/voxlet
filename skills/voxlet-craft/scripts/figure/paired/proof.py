"""Visual proof generator for paired 2D/3D Voxlet figure bundles.

CLI:
    python -m paired.proof OUT [--video] [--outdir DIR]
"""

from __future__ import annotations

import argparse
import math
import shutil
import subprocess
import sys
from collections.abc import Iterable, Sequence
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from . import bundle, kinematics, render

ACTION_ORDER: tuple[str, ...] = ("idle", "work", "think", "happy", "sad")

# Warm ivory / light neutral editorial palette
BG_COLOR: tuple[int, int, int] = (246, 242, 234)
CARD_BG: tuple[int, int, int] = (252, 249, 244)
CARD_BORDER: tuple[int, int, int] = (226, 219, 206)
TEXT_PRIMARY: tuple[int, int, int] = (34, 30, 26)
TEXT_MUTED: tuple[int, int, int] = (112, 103, 93)
TEXT_LABEL: tuple[int, int, int] = (58, 52, 46)
ACCENT_FILL: tuple[int, int, int] = (62, 54, 46)
ACCENT_TEXT: tuple[int, int, int] = (252, 249, 244)
TRACK_BG: tuple[int, int, int] = (232, 226, 215)
SHADOW_OUTER: tuple[int, int, int, int] = (138, 128, 116, 26)
SHADOW_INNER: tuple[int, int, int, int] = (118, 108, 96, 44)

_FONT_REGULAR_PATHS: tuple[str, ...] = (
    "/System/Library/Fonts/Supplemental/Avenir Next.ttc",
    "/System/Library/Fonts/HelveticaNeue.ttc",
    "/System/Library/Fonts/SFNS.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
)
_FONT_BOLD_PATHS: tuple[str, ...] = (
    "/System/Library/Fonts/Supplemental/Avenir Next.ttc",
    "/System/Library/Fonts/HelveticaNeue.ttc",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/System/Library/Fonts/SFNS.ttf",
)


def _load_font(size: int, bold: bool = False) -> ImageFont.ImageFont:
    candidates = _FONT_BOLD_PATHS if bold else _FONT_REGULAR_PATHS
    for path in candidates:
        if not Path(path).is_file():
            continue
        indices = (1, 2, 0) if (bold and path.endswith(".ttc")) else (0,)
        for idx in indices:
            try:
                return ImageFont.truetype(path, size=size, index=idx)
            except OSError:
                continue
    try:
        return ImageFont.load_default(size=size)
    except TypeError:
        return ImageFont.load_default()


def _as_rgba(arr: np.ndarray) -> np.ndarray:
    out = np.asarray(arr, dtype=np.uint8)
    if out.ndim != 3 or out.shape[2] != 4:
        raise ValueError(f"Expected HxWx4 RGBA array, got shape {out.shape}")
    return out


def _get_bounds(image: np.ndarray, g: dict[str, Any]) -> tuple[int, int, int, int]:
    h, w = image.shape[:2]
    raw = g.get("bounds")
    if isinstance(raw, (list, tuple)) and len(raw) == 4:
        x0, y0, x1, y1 = (round(v) for v in raw)
        x0 = max(0, min(w - 1, x0))
        y0 = max(0, min(h - 1, y0))
        x1 = max(x0, min(w - 1, x1))
        y1 = max(y0, min(h - 1, y1))
        return x0, y0, x1, y1
    ys, xs = np.nonzero(image[..., 3] > 0)
    if xs.size == 0:
        return 0, 0, w - 1, h - 1
    return int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())


def _union_crop_box(
    frames: Sequence[np.ndarray],
    bounds: tuple[int, int, int, int],
    pad: int = 8,
) -> tuple[int, int, int, int]:
    """Compute a shared crop box (x0, y0, x1_excl, y1_excl) with no clipping."""
    x0, y0, x1, y1 = bounds
    h, w = frames[0].shape[:2]
    for frame in frames:
        ys, xs = np.nonzero(frame[..., 3] > 0)
        if xs.size:
            x0 = min(x0, int(xs.min()))
            y0 = min(y0, int(ys.min()))
            x1 = max(x1, int(xs.max()))
            y1 = max(y1, int(ys.max()))
    return (
        max(0, x0 - pad),
        max(0, y0 - pad),
        min(w, x1 + 1 + pad),
        min(h, y1 + 1 + pad),
    )


def _padded_bounds_crop(
    image_shape: tuple[int, int],
    bounds: tuple[int, int, int, int],
    pad_ratio: float = 0.16,
    min_pad: int = 12,
) -> tuple[int, int, int, int]:
    h, w = image_shape
    x0, y0, x1, y1 = bounds
    bw = x1 - x0 + 1
    bh = y1 - y0 + 1
    px = max(min_pad, math.ceil(bw * pad_ratio))
    py = max(min_pad, math.ceil(bh * pad_ratio))
    return (
        max(0, x0 - px),
        max(0, y0 - py),
        min(w, x1 + 1 + px),
        min(h, y1 + 1 + py),
    )


def _choose_int_scale(crop_w: int, crop_h: int, target_h: int, max_scale: int = 4) -> int:
    dim = max(crop_h, round(crop_w * 0.9), 1)
    return max(1, min(max_scale, round(target_h / dim)))


def _crop_and_nearest_scale(
    rgba: np.ndarray,
    crop_box: tuple[int, int, int, int],
    scale: int,
) -> Image.Image:
    x0, y0, x1, y1 = crop_box
    cropped = rgba[y0:y1, x0:x1]
    if scale > 1:
        cropped = np.repeat(np.repeat(cropped, scale, axis=0), scale, axis=1)
    return Image.fromarray(cropped)


def _draw_floor_ellipse(
    canvas: Image.Image,
    origin_x: int,
    origin_y: int,
    crop_box: tuple[int, int, int, int],
    bounds: tuple[int, int, int, int],
    scale: int,
    pitch_deg: float = 0.0,
) -> None:
    cx0, cy0, _, _ = crop_box
    bx0, _, bx1, by1 = bounds
    bw = max(1, bx1 - bx0 + 1)
    cx = origin_x + ((bx0 + bx1) * 0.5 - cx0 + 0.5) * scale
    ground_y = origin_y + (by1 - cy0 + 1.0) * scale

    rx = max(12.0, bw * 0.30 * scale)
    pitch_factor = 1.0 + 0.55 * abs(math.sin(math.radians(pitch_deg)))
    ry = max(4.0, rx * 0.16 * pitch_factor)
    cy = ground_y - ry * 0.15

    ox = rx * 1.18
    oy = ry * 1.25
    px0 = max(0, math.floor(cx - ox) - 2)
    py0 = max(0, math.floor(cy - oy) - 2)
    px1 = min(canvas.width, math.ceil(cx + ox) + 2)
    py1 = min(canvas.height, math.ceil(cy + oy) + 2)
    if px1 <= px0 or py1 <= py0:
        return

    patch = Image.new("RGBA", (px1 - px0, py1 - py0), (0, 0, 0, 0))
    pdraw = ImageDraw.Draw(patch)
    lcx = cx - px0
    lcy = cy - py0
    pdraw.ellipse((lcx - ox, lcy - oy, lcx + ox, lcy + oy), fill=SHADOW_OUTER)
    pdraw.ellipse(
        (lcx - rx * 0.78, lcy - ry * 0.78, lcx + rx * 0.78, lcy + ry * 0.78),
        fill=SHADOW_INNER,
    )
    canvas.alpha_composite(patch, dest=(px0, py0))


def _draw_centered_text(
    draw: ImageDraw.ImageDraw,
    cx: float,
    y: float,
    text: str,
    font: ImageFont.ImageFont,
    fill: tuple[int, int, int],
) -> None:
    bbox = draw.textbbox((0, 0), text, font=font)
    tw = bbox[2] - bbox[0]
    draw.text((cx - tw * 0.5, y), text, font=font, fill=fill)


def _cloud_point_count(cloud: dict[str, dict[str, np.ndarray]]) -> int:
    total = 0
    for entry in cloud.values():
        xyz = entry.get("xyz")
        if xyz is not None:
            total += len(xyz)
    return total


def _ordered_actions(clips: dict[str, dict[str, Any]]) -> list[str]:
    ordered = [name for name in ACTION_ORDER if name in clips]
    extras = sorted(name for name in clips if name not in ACTION_ORDER)
    return ordered + extras


_EYE_PARTS: tuple[str, ...] = ("eye_l", "eye_r")
_EXCLUDED_ENERGY_PARTS: tuple[str, ...] = ("eye_l", "eye_r", "foot_l", "foot_r")
_PRIMARY_ROT_PARTS: tuple[str, ...] = ("body", "head")
_OPEN_EYE_MIN_SY: float = 0.58


def _credit_text(g: dict[str, Any]) -> str | None:
    raw = g.get("credit")
    if not isinstance(raw, str):
        return None
    text = " ".join(raw.split())
    return text if text else None


def _fit_text(
    draw: ImageDraw.ImageDraw,
    text: str,
    font: ImageFont.ImageFont,
    max_w: float,
) -> str:
    bbox = draw.textbbox((0, 0), text, font=font)
    if bbox[2] - bbox[0] <= max_w:
        return text
    ellipsis = "…"
    lo, hi = 0, len(text)
    while lo < hi:
        mid = (lo + hi + 1) // 2
        cand = text[:mid].rstrip() + ellipsis
        cb = draw.textbbox((0, 0), cand, font=font)
        if cb[2] - cb[0] <= max_w:
            lo = mid
        else:
            hi = mid - 1
    return (text[:lo].rstrip() + ellipsis) if lo > 0 else ellipsis


def _draw_credit_footer(
    draw: ImageDraw.ImageDraw,
    board_w: int,
    outer_pad: int,
    y: float,
    credit: str,
) -> None:
    font = _load_font(12, bold=False)
    max_w = max(60.0, float(board_w - outer_pad * 2))
    fitted = _fit_text(draw, credit, font, max_w)
    draw.text((outer_pad, y), fitted, font=font, fill=TEXT_MUTED)


def _eye_openness(pose: dict[str, Sequence[float]]) -> float:
    vals: list[float] = []
    for part in _EYE_PARTS:
        row = pose.get(part)
        if row is not None and len(row) >= 8:
            vals.append(float(row[7]))
    return min(vals) if vals else 1.0


def _pose_energy(pose: dict[str, Sequence[float]]) -> float:
    energy = 0.0
    for part, vals in pose.items():
        if part in _EXCLUDED_ENERGY_PARTS or len(vals) < 9:
            continue
        tx, ty, td, roll, pitch, yaw, sx, sy, sd = vals[:9]
        rot_w = 2.0 if part in _PRIMARY_ROT_PARTS else 1.0
        energy += (abs(tx) + abs(ty) + abs(td)) * 1.5
        energy += (abs(roll) + abs(pitch) + abs(yaw)) * rot_w
        energy += (abs(sx - 1.0) + abs(sy - 1.0) + abs(sd - 1.0)) * 20.0
    return energy


def _pick_key_beat(clip: dict[str, Any], action: str = "") -> tuple[int, dict[str, Any]]:
    beats = clip.get("beats_ms") or [0]
    poses = clip.get("poses") or []
    duration = int(beats[-1]) if beats else 0
    if len(beats) <= 2 or len(poses) != len(beats):
        mid_ms = duration // 2
        return mid_ms, kinematics.sample(clip, mid_ms)

    indices = list(range(1, len(beats) - 1))
    if action.lower() != "happy":
        open_indices = [idx for idx in indices if _eye_openness(poses[idx]) >= _OPEN_EYE_MIN_SY]
        if open_indices:
            indices = open_indices
        else:
            max_open = max(_eye_openness(poses[idx]) for idx in indices)
            indices = [idx for idx in indices if _eye_openness(poses[idx]) >= max_open - 0.05]

    mid = duration * 0.5
    best_idx = indices[0]
    best_key = (-1.0, -float("inf"))
    for idx in indices:
        score = _pose_energy(poses[idx])
        closeness = -abs(float(beats[idx]) - mid)
        key = (round(score, 6), closeness)
        if key > best_key:
            best_key = key
            best_idx = idx
    ms = int(beats[best_idx])
    return ms, kinematics.sample(clip, ms)


def render_static(
    image: np.ndarray,
    g: dict[str, Any],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    out_path: Path,
) -> Path:
    """Render static.png 3x3 warm-ivory contact board."""
    src = _as_rgba(image)
    bounds = _get_bounds(src, g)
    rest_pose = kinematics.rest(g)

    views: list[tuple[str, np.ndarray, float]] = [
        ("Source", src, 0.0),
        ("2D Neutral", _as_rgba(render.flat(layers, g, rest_pose)), 0.0),
        (
            "3D Front (0°)",
            _as_rgba(render.solid(cloud, g, rest_pose, yaw=0.0, pitch=0.0, scale=1)),
            0.0,
        ),
        (
            "3D 3/4 (-40°)",
            _as_rgba(render.solid(cloud, g, rest_pose, yaw=-40.0, pitch=0.0, scale=1)),
            0.0,
        ),
        (
            "3D 3/4 (+40°)",
            _as_rgba(render.solid(cloud, g, rest_pose, yaw=40.0, pitch=0.0, scale=1)),
            0.0,
        ),
        (
            "Overhead 3/4",
            _as_rgba(render.solid(cloud, g, rest_pose, yaw=30.0, pitch=-24.0, scale=1)),
            -24.0,
        ),
        (
            "Left Profile (-90°)",
            _as_rgba(render.solid(cloud, g, rest_pose, yaw=-90.0, pitch=0.0, scale=1)),
            0.0,
        ),
        (
            "Rear (180°)",
            _as_rgba(render.solid(cloud, g, rest_pose, yaw=180.0, pitch=0.0, scale=1)),
            0.0,
        ),
        (
            "Right Profile (+90°)",
            _as_rgba(render.solid(cloud, g, rest_pose, yaw=90.0, pitch=0.0, scale=1)),
            0.0,
        ),
    ]

    crop_box = _union_crop_box([v[1] for v in views], bounds, pad=8)
    crop_w = crop_box[2] - crop_box[0]
    crop_h = crop_box[3] - crop_box[1]
    scale = _choose_int_scale(crop_w, crop_h, target_h=300, max_scale=4)
    sprite_w = crop_w * scale
    sprite_h = crop_h * scale

    outer_pad = 44
    header_h = 84
    gap = 24
    card_pad_x = 24
    card_pad_top = 20
    label_band_h = 44
    card_w = sprite_w + card_pad_x * 2
    card_h = card_pad_top + sprite_h + label_band_h

    credit = _credit_text(g)
    credit_h = 30 if credit else 0

    cols, rows = 3, 3
    board_w = outer_pad * 2 + cols * card_w + (cols - 1) * gap
    cards_bottom = outer_pad + header_h + rows * card_h + (rows - 1) * gap
    board_h = cards_bottom + credit_h + outer_pad

    canvas = Image.new("RGBA", (board_w, board_h), (*BG_COLOR, 255))
    draw = ImageDraw.Draw(canvas)

    title_font = _load_font(26, bold=True)
    sub_font = _load_font(14, bold=False)
    label_font = _load_font(15, bold=True)

    draw.text(
        (outer_pad, outer_pad),
        "Paired 2D / 3D Reconstruction — Static Views",
        font=title_font,
        fill=TEXT_PRIMARY,
    )
    h_img, w_img = src.shape[:2]
    subtitle = (
        f"Source {w_img}×{h_img}  ·  {len(g.get('parts', {}))} parts  ·  "
        f"{_cloud_point_count(cloud):,} particles  ·  {scale}× nearest"
    )
    draw.text((outer_pad, outer_pad + 38), subtitle, font=sub_font, fill=TEXT_MUTED)

    for idx, (label, frame, pitch_deg) in enumerate(views):
        r, c = divmod(idx, cols)
        x = outer_pad + c * (card_w + gap)
        y = outer_pad + header_h + r * (card_h + gap)
        draw.rounded_rectangle(
            (x, y, x + card_w - 1, y + card_h - 1),
            radius=12,
            fill=(*CARD_BG, 255),
            outline=(*CARD_BORDER, 255),
            width=1,
        )
        sx = x + card_pad_x
        sy = y + card_pad_top
        _draw_floor_ellipse(canvas, sx, sy, crop_box, bounds, scale, pitch_deg=pitch_deg)
        sprite = _crop_and_nearest_scale(frame, crop_box, scale)
        canvas.alpha_composite(sprite, dest=(sx, sy))
        _draw_centered_text(
            draw, x + card_w * 0.5, y + card_pad_top + sprite_h + 12, label, label_font, TEXT_LABEL
        )

    if credit:
        _draw_credit_footer(draw, board_w, outer_pad, cards_bottom + 16, credit)

    canvas.convert("RGB").save(out_path, format="PNG")
    return out_path


def render_motion(
    image: np.ndarray,
    g: dict[str, Any],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    clips: dict[str, dict[str, Any]],
    out_path: Path,
) -> Path:
    """Render motion.png 5-column (actions) x 3-row (2D, 3D front, 3D 3/4) key-beat sheet."""
    src = _as_rgba(image)
    bounds = _get_bounds(src, g)
    actions = _ordered_actions(clips)
    if not actions:
        raise ValueError("Bundle contains no motion clips")

    row_specs: tuple[tuple[str, float | None], ...] = (
        ("2D", None),
        ("3D Front", 0.0),
        ("3D 3/4 (+28°)", 28.0),
    )

    col_beats: list[tuple[str, int, dict[str, Any]]] = []
    for action in actions:
        ms, pose = _pick_key_beat(clips[action], action=action)
        col_beats.append((action, ms, pose))

    grid_frames: list[list[np.ndarray]] = []
    all_frames: list[np.ndarray] = []
    for _, yaw in row_specs:
        row_imgs: list[np.ndarray] = []
        for _, _, pose in col_beats:
            if yaw is None:
                fr = _as_rgba(render.flat(layers, g, pose))
            else:
                fr = _as_rgba(render.solid(cloud, g, pose, yaw=yaw, pitch=0.0, scale=1))
            row_imgs.append(fr)
            all_frames.append(fr)
        grid_frames.append(row_imgs)

    crop_box = _union_crop_box(all_frames, bounds, pad=8)
    crop_w = crop_box[2] - crop_box[0]
    crop_h = crop_box[3] - crop_box[1]
    scale = _choose_int_scale(crop_w, crop_h, target_h=240, max_scale=4)
    sprite_w = crop_w * scale
    sprite_h = crop_h * scale

    outer_pad = 40
    header_h = 78
    col_header_h = 46
    row_label_w = 118
    gap = 18
    card_pad_x = 18
    card_pad_y = 16
    card_w = sprite_w + card_pad_x * 2
    card_h = sprite_h + card_pad_y * 2

    credit = _credit_text(g)
    credit_h = 30 if credit else 0

    ncols = len(actions)
    nrows = len(row_specs)
    board_w = outer_pad * 2 + row_label_w + ncols * card_w + (ncols - 1) * gap
    cards_bottom = outer_pad + header_h + col_header_h + nrows * card_h + (nrows - 1) * gap
    board_h = cards_bottom + credit_h + outer_pad

    canvas = Image.new("RGBA", (board_w, board_h), (*BG_COLOR, 255))
    draw = ImageDraw.Draw(canvas)

    title_font = _load_font(24, bold=True)
    sub_font = _load_font(14, bold=False)
    col_font = _load_font(16, bold=True)
    beat_font = _load_font(13, bold=False)
    row_font = _load_font(15, bold=True)

    draw.text(
        (outer_pad, outer_pad),
        "Paired 2D / 3D Motion Proof — Key Beats",
        font=title_font,
        fill=TEXT_PRIMARY,
    )
    draw.text(
        (outer_pad, outer_pad + 34),
        f"Synchronized representative gesture per clip  ·  shared framing  ·  {scale}× nearest",
        font=sub_font,
        fill=TEXT_MUTED,
    )

    grid_x0 = outer_pad + row_label_w
    grid_y0 = outer_pad + header_h + col_header_h

    for c, (action, ms, _) in enumerate(col_beats):
        cx = grid_x0 + c * (card_w + gap) + card_w * 0.5
        _draw_centered_text(draw, cx, outer_pad + header_h, action.upper(), col_font, TEXT_PRIMARY)
        _draw_centered_text(
            draw, cx, outer_pad + header_h + 21, f"t = {ms} ms", beat_font, TEXT_MUTED
        )

    for r, (row_label, _) in enumerate(row_specs):
        ry = grid_y0 + r * (card_h + gap)
        bbox = draw.textbbox((0, 0), row_label, font=row_font)
        th = bbox[3] - bbox[1]
        draw.text((outer_pad, ry + (card_h - th) * 0.5), row_label, font=row_font, fill=TEXT_LABEL)

        for c in range(ncols):
            x = grid_x0 + c * (card_w + gap)
            draw.rounded_rectangle(
                (x, ry, x + card_w - 1, ry + card_h - 1),
                radius=10,
                fill=(*CARD_BG, 255),
                outline=(*CARD_BORDER, 255),
                width=1,
            )
            sx = x + card_pad_x
            sy = ry + card_pad_y
            _draw_floor_ellipse(canvas, sx, sy, crop_box, bounds, scale, pitch_deg=0.0)
            sprite = _crop_and_nearest_scale(grid_frames[r][c], crop_box, scale)
            canvas.alpha_composite(sprite, dest=(sx, sy))

    if credit:
        _draw_credit_footer(draw, board_w, outer_pad, cards_bottom + 16, credit)

    canvas.convert("RGB").save(out_path, format="PNG")
    return out_path


def _even(n: int) -> int:
    return n if n % 2 == 0 else n + 1


def _open_ffmpeg_writer(out_path: Path, width: int, height: int, fps: int) -> subprocess.Popen:
    ffmpeg_bin = shutil.which("ffmpeg") or "ffmpeg"
    cmd = [
        ffmpeg_bin,
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-vcodec",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{width}x{height}",
        "-r",
        str(fps),
        "-i",
        "-",
        "-an",
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-preset",
        "medium",
        "-crf",
        "18",
        "-movflags",
        "+faststart",
        str(out_path),
    ]
    return subprocess.Popen(cmd, stdin=subprocess.PIPE, stderr=subprocess.PIPE)


def _finish_ffmpeg_writer(proc: subprocess.Popen, out_path: Path) -> None:
    if proc.stdin is not None:
        proc.stdin.close()
    stderr_bytes = proc.stderr.read() if proc.stderr is not None else b""
    ret = proc.wait()
    if ret != 0:
        detail = stderr_bytes.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"ffmpeg failed writing {out_path} (exit {ret}): {detail}")


def render_performance_video(
    image: np.ndarray,
    g: dict[str, Any],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    clips: dict[str, dict[str, Any]],
    out_path: Path,
    fps: int = 24,
    yaw_3d: float = 25.0,
) -> Path:
    """Render performance.mp4: side-by-side synchronized 2D + 3D across all 5 full cycles."""
    src = _as_rgba(image)
    bounds = _get_bounds(src, g)
    actions = _ordered_actions(clips)
    if not actions:
        raise ValueError("Bundle contains no motion clips")

    crop_box = _padded_bounds_crop(src.shape[:2], bounds, pad_ratio=0.18, min_pad=12)
    crop_w = crop_box[2] - crop_box[0]
    crop_h = crop_box[3] - crop_box[1]
    scale = _choose_int_scale(crop_w, crop_h, target_h=360, max_scale=4)
    sprite_w = crop_w * scale
    sprite_h = crop_h * scale

    outer_pad = 36
    header_h = 84
    footer_h = 40
    gap = 28
    card_pad_x = 24
    card_pad_top = 20
    label_band_h = 42
    card_w = max(320, sprite_w + card_pad_x * 2)
    card_h = card_pad_top + sprite_h + label_band_h

    credit = _credit_text(g)
    credit_h = 24 if credit else 0

    width = _even(outer_pad * 2 + card_w * 2 + gap)
    height = _even(outer_pad * 2 + header_h + card_h + footer_h + credit_h)

    base = Image.new("RGBA", (width, height), (*BG_COLOR, 255))
    bdraw = ImageDraw.Draw(base)

    title_font = _load_font(22, bold=True)
    meta_font = _load_font(14, bold=False)
    label_font = _load_font(15, bold=True)
    pill_font = _load_font(13, bold=True)

    bdraw.text(
        (outer_pad, outer_pad), "Paired 2D + 3D Performance", font=title_font, fill=TEXT_PRIMARY
    )

    left_x = outer_pad
    right_x = outer_pad + card_w + gap
    card_y = outer_pad + header_h
    sprite_dx = (card_w - sprite_w) // 2
    for cx, card_label in (
        (left_x, "2D Layered"),
        (right_x, f"3D Particle Shell (+{round(yaw_3d)}°)"),
    ):
        bdraw.rounded_rectangle(
            (cx, card_y, cx + card_w - 1, card_y + card_h - 1),
            radius=12,
            fill=(*CARD_BG, 255),
            outline=(*CARD_BORDER, 255),
            width=1,
        )
        _draw_floor_ellipse(
            base, cx + sprite_dx, card_y + card_pad_top, crop_box, bounds, scale, pitch_deg=0.0
        )
        _draw_centered_text(
            bdraw,
            cx + card_w * 0.5,
            card_y + card_pad_top + sprite_h + 11,
            card_label,
            label_font,
            TEXT_LABEL,
        )

    bar_x0 = outer_pad
    bar_x1 = width - outer_pad
    bar_y = card_y + card_h + 18
    if credit:
        _draw_credit_footer(bdraw, width, outer_pad, bar_y + 18, credit)

    schedule: list[tuple[str, float, float, int]] = []
    total_ms = 0.0
    for action in actions:
        beats = clips[action].get("beats_ms") or [0, 1000]
        dur_ms = float(max(1, int(beats[-1])))
        n_frames = max(1, round(dur_ms * fps / 1000.0))
        for k in range(n_frames):
            local_ms = (k / n_frames) * dur_ms
            schedule.append((action, local_ms, total_ms + local_ms, int(dur_ms)))
        total_ms += dur_ms

    total_sec = total_ms / 1000.0

    proc = _open_ffmpeg_writer(out_path, width, height, fps)
    try:
        assert proc.stdin is not None
        for idx, (action, local_ms, global_ms, dur_ms) in enumerate(schedule):
            pose = kinematics.sample(clips[action], local_ms)
            f2d = _as_rgba(render.flat(layers, g, pose))
            f3d = _as_rgba(render.solid(cloud, g, pose, yaw=yaw_3d, pitch=0.0, scale=1))

            frame = base.copy()
            frame.alpha_composite(
                _crop_and_nearest_scale(f2d, crop_box, scale),
                dest=(left_x + sprite_dx, card_y + card_pad_top),
            )
            frame.alpha_composite(
                _crop_and_nearest_scale(f3d, crop_box, scale),
                dest=(right_x + sprite_dx, card_y + card_pad_top),
            )

            fdraw = ImageDraw.Draw(frame)

            # Action pills row
            px = outer_pad
            py = outer_pad + 36
            for act in actions:
                text = act.upper()
                tb = fdraw.textbbox((0, 0), text, font=pill_font)
                pw = (tb[2] - tb[0]) + 18
                ph = 24
                active = act == action
                fdraw.rounded_rectangle(
                    (px, py, px + pw, py + ph),
                    radius=12,
                    fill=(*ACCENT_FILL, 255) if active else (*TRACK_BG, 255),
                )
                _draw_centered_text(
                    fdraw,
                    px + pw * 0.5,
                    py + 4,
                    text,
                    pill_font,
                    ACCENT_TEXT if active else TEXT_MUTED,
                )
                px += pw + 8

            # Right-aligned total and active-clip time readouts
            total_text = f"Total {global_ms / 1000.0:05.2f}s / {total_sec:05.2f}s"
            tb = fdraw.textbbox((0, 0), total_text, font=meta_font)
            fdraw.text(
                (width - outer_pad - (tb[2] - tb[0]), outer_pad + 6),
                total_text,
                font=meta_font,
                fill=TEXT_MUTED,
            )

            clip_text = (
                f"{action.title()}  ·  {local_ms / 1000.0:04.2f}s / {dur_ms / 1000.0:04.2f}s"
            )
            cb = fdraw.textbbox((0, 0), clip_text, font=meta_font)
            fdraw.text(
                (width - outer_pad - (cb[2] - cb[0]), py + 3),
                clip_text,
                font=meta_font,
                fill=TEXT_LABEL,
            )

            # Subtle timeline bar
            fdraw.rounded_rectangle(
                (bar_x0, bar_y, bar_x1, bar_y + 6), radius=3, fill=(*TRACK_BG, 255)
            )
            frac = (idx + 1) / max(1, len(schedule))
            fill_x1 = bar_x0 + max(6, round((bar_x1 - bar_x0) * frac))
            fdraw.rounded_rectangle(
                (bar_x0, bar_y, fill_x1, bar_y + 6), radius=3, fill=(*ACCENT_FILL, 255)
            )

            proc.stdin.write(frame.convert("RGB").tobytes())
    except Exception:
        proc.kill()
        proc.wait()
        raise
    _finish_ffmpeg_writer(proc, out_path)
    return out_path


def render_turntable_video(
    image: np.ndarray,
    g: dict[str, Any],
    cloud: dict[str, dict[str, np.ndarray]],
    out_path: Path,
    duration_s: float = 5.0,
    fps: int = 24,
) -> Path:
    """Render turntable.mp4: smooth 5s 360-degree full orbit recomputed from cloud."""
    src = _as_rgba(image)
    bounds = _get_bounds(src, g)
    rest_pose = kinematics.rest(g)

    crop_box = _padded_bounds_crop(src.shape[:2], bounds, pad_ratio=0.18, min_pad=12)
    crop_w = crop_box[2] - crop_box[0]
    crop_h = crop_box[3] - crop_box[1]
    scale = _choose_int_scale(crop_w, crop_h, target_h=420, max_scale=4)
    sprite_w = crop_w * scale
    sprite_h = crop_h * scale

    outer_pad = 36
    header_h = 64
    footer_h = 38
    card_pad_x = 36
    card_pad_y = 24
    card_w = max(520, sprite_w + card_pad_x * 2)
    card_h = sprite_h + card_pad_y * 2

    credit = _credit_text(g)
    credit_h = 24 if credit else 0

    width = _even(outer_pad * 2 + card_w)
    height = _even(outer_pad * 2 + header_h + card_h + footer_h + credit_h)

    base = Image.new("RGBA", (width, height), (*BG_COLOR, 255))
    bdraw = ImageDraw.Draw(base)

    title_font = _load_font(22, bold=True)
    meta_font = _load_font(14, bold=False)

    bdraw.text(
        (outer_pad, outer_pad), "3D Particle Shell — Turntable", font=title_font, fill=TEXT_PRIMARY
    )

    card_x = outer_pad
    card_y = outer_pad + header_h
    bdraw.rounded_rectangle(
        (card_x, card_y, card_x + card_w - 1, card_y + card_h - 1),
        radius=12,
        fill=(*CARD_BG, 255),
        outline=(*CARD_BORDER, 255),
        width=1,
    )
    sprite_x = card_x + (card_w - sprite_w) // 2
    sprite_y = card_y + card_pad_y
    _draw_floor_ellipse(base, sprite_x, sprite_y, crop_box, bounds, scale, pitch_deg=0.0)

    n_frames = max(1, round(duration_s * fps))
    bar_x0 = outer_pad
    bar_x1 = width - outer_pad
    bar_y = card_y + card_h + 16
    if credit:
        _draw_credit_footer(bdraw, width, outer_pad, bar_y + 18, credit)

    proc = _open_ffmpeg_writer(out_path, width, height, fps)
    try:
        assert proc.stdin is not None
        for k in range(n_frames):
            yaw = (k / n_frames) * 360.0
            raw = _as_rgba(render.solid(cloud, g, rest_pose, yaw=yaw, pitch=0.0, scale=1))

            frame = base.copy()
            frame.alpha_composite(
                _crop_and_nearest_scale(raw, crop_box, scale), dest=(sprite_x, sprite_y)
            )

            fdraw = ImageDraw.Draw(frame)
            angle_text = f"Yaw {yaw:05.1f}°  ·  {scale}× nearest"
            tb = fdraw.textbbox((0, 0), angle_text, font=meta_font)
            fdraw.text(
                (width - outer_pad - (tb[2] - tb[0]), outer_pad + 6),
                angle_text,
                font=meta_font,
                fill=TEXT_MUTED,
            )

            fdraw.rounded_rectangle(
                (bar_x0, bar_y, bar_x1, bar_y + 6), radius=3, fill=(*TRACK_BG, 255)
            )
            frac = (k + 1) / n_frames
            fill_x1 = bar_x0 + max(6, round((bar_x1 - bar_x0) * frac))
            fdraw.rounded_rectangle(
                (bar_x0, bar_y, fill_x1, bar_y + 6), radius=3, fill=(*ACCENT_FILL, 255)
            )

            proc.stdin.write(frame.convert("RGB").tobytes())
    except Exception:
        proc.kill()
        proc.wait()
        raise
    _finish_ffmpeg_writer(proc, out_path)
    return out_path


def generate_proof(
    bundle_dir: Path,
    outdir: Path | None = None,
    video: bool = False,
) -> dict[str, Path]:
    """Load bundle and emit static.png, motion.png, and optional MP4 proofs."""
    out_root = Path(outdir) if outdir is not None else Path(bundle_dir)
    out_root.mkdir(parents=True, exist_ok=True)

    image, g, _masks, layers, cloud, clips = bundle.load(str(bundle_dir))
    outputs: dict[str, Path] = {
        "static": render_static(image, g, layers, cloud, out_root / "static.png"),
        "motion": render_motion(image, g, layers, cloud, clips, out_root / "motion.png"),
    }
    if video:
        outputs["performance"] = render_performance_video(
            image, g, layers, cloud, clips, out_root / "performance.mp4"
        )
        outputs["turntable"] = render_turntable_video(image, g, cloud, out_root / "turntable.mp4")
    return outputs


def _parse_args(argv: Iterable[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        prog="python -m paired.proof",
        description="Render static, motion, and optional video proof sheets from a paired figure bundle.",
    )
    parser.add_argument(
        "bundle", metavar="OUT", help="Path to compiled paired figure bundle directory."
    )
    parser.add_argument(
        "--video",
        action="store_true",
        help="Also render performance.mp4 and turntable.mp4 via ffmpeg.",
    )
    parser.add_argument(
        "--outdir", metavar="DIR", default=None, help="Output directory (defaults to OUT)."
    )
    return parser.parse_args(list(argv) if argv is not None else None)


def main(argv: Iterable[str] | None = None) -> int:
    args = _parse_args(argv)
    outputs = generate_proof(
        Path(args.bundle), outdir=Path(args.outdir) if args.outdir else None, video=args.video
    )
    for name, path in outputs.items():
        print(f"{name}: {path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
