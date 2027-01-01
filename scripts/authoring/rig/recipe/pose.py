from __future__ import annotations

import math

import numpy as np

from .params import axis, box, channel, integer, keys, number, point

_REQUIRED = ("box", "pivot", "head_y", "neck_y", "foot_y")
_OPTIONAL = (
    "yaw",
    "pitch",
    "roll",
    "breath",
    "yaw_knots",
    "pitch_knots",
    "roll_knots",
    "breath_knots",
    "body_y",
    "body_pivot",
    "face_center",
    "face_radius",
    "yaw_face_radius",
    "pitch_face_radius",
    "chest_center",
    "chest_radius",
    "breath_y",
    "breath_box",
    "breath_top",
    "hair_band",
    "exclude_plane",
    "back_regions",
    "margin",
    "yaw_shift",
    "yaw_parallax",
    "yaw_body",
    "pitch_shift",
    "pitch_up_shift",
    "pitch_parallax",
    "pitch_body",
    "roll_deg",
    "roll_body_deg",
    "roll_body_sway",
    "breath_lift",
    "breath_torso",
    "breath_expand",
    "breath_head",
)


def _smoothstep(edge0: float, edge1: float, x: np.ndarray) -> np.ndarray:
    if edge0 == edge1:
        return (x >= edge1).astype(np.float32)
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return (t * t * (3.0 - 2.0 * t)).astype(np.float32)


def _gauss2d(X: np.ndarray, Y: np.ndarray, cx: float, cy: float, rx: float, ry: float) -> np.ndarray:
    dx = (X - cx) / rx
    dy = (Y - cy) / ry
    return np.exp(-0.5 * (dx * dx + dy * dy)).astype(np.float32)


def _box_guards(
    X: np.ndarray,
    Y: np.ndarray,
    rect: tuple[int, int, int, int],
    margin: tuple[float, float, float, float],
) -> tuple[np.ndarray, np.ndarray]:
    x0, y0, x1, y1 = rect
    ml, mt, mr, mb = margin
    g = np.ones_like(X, dtype=np.float32)
    if ml > 0.0:
        g *= _smoothstep(float(x0), float(x0) + ml, X)
    if mr > 0.0:
        g *= _smoothstep(0.0, mr, float(x1 - 1) - X)
    if mb > 0.0:
        g *= _smoothstep(0.0, mb, float(y1 - 1) - Y)
    top = np.ones_like(X, dtype=np.float32)
    if mt > 0.0:
        t = _smoothstep(float(y0), float(y0) + mt, Y)
        if y0 > 0:
            g *= t
        else:
            top = t
    return g, top


def _apply_top_guard(uy: np.ndarray, top_guard: np.ndarray) -> np.ndarray:
    return np.where(uy < 0.0, uy * top_guard, uy).astype(np.float32)


def _parse_margin(cfg: dict, rect: tuple[int, int, int, int]) -> tuple[float, float, float, float]:
    x0, y0, x1, y1 = rect
    bw = float(x1 - x0)
    bh = float(y1 - y0)
    default_margin = [0.06 * bw, 0.12 * bh, 0.06 * bw, 0.06 * bh]
    raw = cfg.get("margin", default_margin)
    if not isinstance(raw, (list, tuple)) or len(raw) != 4:
        raise ValueError("margin must be a 4-element list [left, top, right, bottom]")
    return tuple(number(v, f"margin[{i}]", 0.0) for i, v in enumerate(raw))


def _parse_hair_band(cfg: dict, default_start_y: float) -> tuple[float, float, float, float, float] | None:
    raw = cfg.get("hair_band")
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ValueError("hair_band must be an object")
    keys(raw, ("inner_x", "outer_x", "end_y", "weight"), ("start_y",))
    inner_x = number(raw["inner_x"], "hair_band.inner_x", 0.0)
    outer_x = number(raw["outer_x"], "hair_band.outer_x")
    if outer_x <= inner_x:
        raise ValueError("hair_band.outer_x must be > hair_band.inner_x")
    start_y = number(raw.get("start_y", default_start_y), "hair_band.start_y", 0.0)
    end_y = number(raw["end_y"], "hair_band.end_y")
    if end_y <= start_y:
        raise ValueError("hair_band.end_y must be > hair_band.start_y")
    weight = number(raw["weight"], "hair_band.weight", 0.0, 1.0)
    return inner_x, outer_x, start_y, end_y, weight


def _parse_exclude_plane(cfg: dict) -> tuple[float, float, float, float, float] | None:
    raw = cfg.get("exclude_plane")
    if raw is None:
        return None
    if not isinstance(raw, dict):
        raise ValueError("exclude_plane must be an object")
    keys(raw, ("origin", "normal", "half_width"))
    ox, oy = point(raw["origin"], "exclude_plane.origin")
    nx, ny = point(raw["normal"], "exclude_plane.normal")
    if math.hypot(nx, ny) < 1e-6:
        raise ValueError("exclude_plane.normal must be non-zero")
    hw = number(raw["half_width"], "exclude_plane.half_width")
    if hw <= 0.0:
        raise ValueError("exclude_plane.half_width must be positive")
    return ox, oy, nx, ny, hw


def _parse_back_regions(cfg: dict) -> list[tuple[float, float, float, float, float, float]]:
    raw = cfg.get("back_regions")
    if raw is None:
        return []
    if not isinstance(raw, list):
        raise ValueError("back_regions must be a list")
    out: list[tuple[float, float, float, float, float, float]] = []
    for i, item in enumerate(raw):
        if not isinstance(item, dict):
            raise ValueError(f"back_regions[{i}] must be an object")
        keys(item, ("center", "radius"), ("yaw", "pitch"))
        cx, cy = point(item["center"], f"back_regions[{i}].center")
        rx, ry = point(item["radius"], f"back_regions[{i}].radius")
        if rx <= 0.0 or ry <= 0.0:
            raise ValueError(f"back_regions[{i}].radius must be positive")
        yw = number(item.get("yaw", 0.0), f"back_regions[{i}].yaw")
        pw = number(item.get("pitch", 0.0), f"back_regions[{i}].pitch")
        out.append((cx, cy, rx, ry, yw, pw))
    return out


def register(c, cfg: dict) -> None:
    keys(cfg, _REQUIRED, _OPTIONAL)

    yaw_ch = channel(cfg["yaw"], c) if "yaw" in cfg else None
    pitch_ch = channel(cfg["pitch"], c) if "pitch" in cfg else None
    roll_ch = channel(cfg["roll"], c) if "roll" in cfg else None
    breath_ch = channel(cfg["breath"], c) if "breath" in cfg else None
    if not any((yaw_ch, pitch_ch, roll_ch, breath_ch)):
        raise ValueError("pose requires at least one of yaw, pitch, roll, breath")

    fbox = box(cfg["box"], c, local=False)
    bbox = box(cfg["breath_box"], c, local=False) if "breath_box" in cfg else fbox
    bw = float(fbox[2] - fbox[0])
    bh = float(fbox[3] - fbox[1])

    px, py = point(cfg["pivot"], "pivot")
    bpx, bpy = point(cfg["body_pivot"], "body_pivot") if "body_pivot" in cfg else (px, py)
    head_y = number(cfg["head_y"], "head_y", 0.0, float(c.height))
    neck_y = number(cfg["neck_y"], "neck_y", 0.0, float(c.height))
    if neck_y <= head_y:
        raise ValueError("neck_y must be > head_y")
    foot_y = number(cfg["foot_y"], "foot_y", 0.0, float(c.height))
    if foot_y <= neck_y:
        raise ValueError("foot_y must be > neck_y")
    body_y = number(cfg.get("body_y", neck_y), "body_y", head_y)
    if body_y >= foot_y:
        raise ValueError("body_y must be < foot_y")

    head_span = max(head_y - float(fbox[1]), neck_y - head_y, 1.0)
    torso_span = max(foot_y - neck_y, 1.0)

    default_fy = head_y - 0.15 * max(head_y - float(fbox[1]), 0.0)
    fx, fy = point(cfg["face_center"], "face_center") if "face_center" in cfg else (px, default_fy)
    default_frx = max(0.18 * bw, 1.0)
    default_fry = max(0.25 * head_span, 1.0)
    frx, fry = (
        point(cfg["face_radius"], "face_radius") if "face_radius" in cfg else (default_frx, default_fry)
    )
    y_frx, y_fry = (
        point(cfg["yaw_face_radius"], "yaw_face_radius") if "yaw_face_radius" in cfg else (frx, fry)
    )
    p_frx, p_fry = (
        point(cfg["pitch_face_radius"], "pitch_face_radius") if "pitch_face_radius" in cfg else (frx, fry)
    )
    for name, val in (
        ("face_radius", (frx, fry)),
        ("yaw_face_radius", (y_frx, y_fry)),
        ("pitch_face_radius", (p_frx, p_fry)),
    ):
        if val[0] <= 0.0 or val[1] <= 0.0:
            raise ValueError(f"{name} components must be positive")

    default_cy = neck_y + 0.2 * (foot_y - neck_y)
    cx, cy = point(cfg["chest_center"], "chest_center") if "chest_center" in cfg else (px, default_cy)
    if cy >= foot_y:
        raise ValueError("chest_center[1] must be above foot_y")
    default_crx = max(0.18 * bw, 1.0)
    default_cry = max(0.30 * torso_span, 1.0)
    crx, cry = (
        point(cfg["chest_radius"], "chest_radius") if "chest_radius" in cfg else (default_crx, default_cry)
    )
    if crx <= 0.0 or cry <= 0.0:
        raise ValueError("chest_radius components must be positive")

    breath_y = number(cfg.get("breath_y", foot_y), "breath_y", hi=foot_y)
    if breath_y <= body_y:
        raise ValueError("breath_y must be > body_y")
    breath_top = point(cfg["breath_top"], "breath_top") if "breath_top" in cfg else None
    if breath_top is not None and breath_top[1] <= breath_top[0]:
        raise ValueError("breath_top must satisfy y0 < y1")

    hair_band = _parse_hair_band(cfg, head_y)
    exclude_plane = _parse_exclude_plane(cfg)
    back_regions = _parse_back_regions(cfg)
    margin = _parse_margin(cfg, fbox)

    yaw_shift = number(cfg.get("yaw_shift", 0.01 * bw), "yaw_shift")
    yaw_parallax = number(cfg.get("yaw_parallax", 0.02 * bw), "yaw_parallax")
    yaw_body = number(cfg.get("yaw_body", 0.0), "yaw_body")
    pitch_shift = number(cfg.get("pitch_shift", 0.008 * bh), "pitch_shift")
    pitch_up_shift = number(cfg.get("pitch_up_shift", pitch_shift), "pitch_up_shift")
    pitch_parallax = number(cfg.get("pitch_parallax", 0.012 * bh), "pitch_parallax")
    pitch_body = number(cfg.get("pitch_body", 0.0), "pitch_body")

    roll_deg = number(cfg.get("roll_deg", 5.0), "roll_deg", -90.0, 90.0)
    roll_body_deg = number(cfg.get("roll_body_deg", 0.0), "roll_body_deg", -90.0, 90.0)
    roll_body_sway = number(cfg.get("roll_body_sway", 0.0), "roll_body_sway")

    breath_lift = number(cfg.get("breath_lift", 0.005 * bh), "breath_lift")
    breath_torso = number(cfg.get("breath_torso", 0.0), "breath_torso")
    breath_expand = number(cfg.get("breath_expand", 0.0025 * bw), "breath_expand")
    breath_head = number(cfg.get("breath_head", 0.0), "breath_head")

    yaw_knots = integer(cfg.get("yaw_knots", 3), "yaw_knots", 2, 15)
    pitch_knots = integer(cfg.get("pitch_knots", 3), "pitch_knots", 2, 15)
    roll_knots = integer(cfg.get("roll_knots", 5), "roll_knots", 2, 15)
    breath_knots = integer(cfg.get("breath_knots", 3), "breath_knots", 2, 15)

    def region_weights(X: np.ndarray, Y: np.ndarray, rect: tuple[int, int, int, int]):
        guard, top_guard = _box_guards(X, Y, rect, margin)
        if exclude_plane is not None:
            ox, oy, nx, ny, hw = exclude_plane
            guard = (guard * _smoothstep(-hw, hw, nx * (X - ox) + ny * (Y - oy))).astype(np.float32)
        w_center = _smoothstep(neck_y, head_y, Y)
        if hair_band is not None:
            inner_x, outer_x, start_y, end_y, weight = hair_band
            s_side = _smoothstep(inner_x, outer_x, np.abs(X - px))
            eff_end_y = min(end_y, foot_y)
            if eff_end_y > start_y:
                w_side = weight * _smoothstep(eff_end_y, start_y, Y)
            else:
                w_side = np.zeros_like(X, dtype=np.float32)
            w_head = (w_center + s_side * (w_side - w_center)).astype(np.float32)
        else:
            w_head = w_center
        w_foot = _smoothstep(foot_y, body_y, Y)
        w_body = np.clip(w_foot - w_head, 0.0, 1.0).astype(np.float32)
        return w_head, w_body, guard, top_guard

    if yaw_ch is not None:

        def yaw_fn(X: np.ndarray, Y: np.ndarray, v: float):
            if v == 0.0:
                z = np.zeros_like(X, dtype=np.float32)
                return z, z
            w_head, w_body, guard, _ = region_weights(X, Y, fbox)
            w_face = _gauss2d(X, Y, fx, fy, y_frx, y_fry) * w_head
            ux = v * (yaw_shift * w_head + yaw_parallax * w_face + yaw_body * w_body)
            for rx, ry, rrx, rry, yw, _ in back_regions:
                if yw != 0.0:
                    ux += v * yw * _gauss2d(X, Y, rx, ry, rrx, rry) * w_head
            return (-ux * guard).astype(np.float32), np.zeros_like(X, dtype=np.float32)

        c.field(False, fbox, [axis(c, yaw_ch, yaw_knots)], yaw_fn)

    if pitch_ch is not None:

        def pitch_fn(X: np.ndarray, Y: np.ndarray, v: float):
            if v == 0.0:
                z = np.zeros_like(X, dtype=np.float32)
                return z, z
            w_head, w_body, guard, top_guard = region_weights(X, Y, fbox)
            w_face = _gauss2d(X, Y, fx, fy, p_frx, p_fry) * w_head
            gain = pitch_shift if v > 0.0 else pitch_up_shift
            uy = v * (gain * w_head + pitch_parallax * w_face + pitch_body * w_body)
            for rx, ry, rrx, rry, _, pw in back_regions:
                if pw != 0.0:
                    uy += v * pw * _gauss2d(X, Y, rx, ry, rrx, rry) * w_head
            uy = _apply_top_guard(uy * guard, top_guard)
            return np.zeros_like(X, dtype=np.float32), (-uy).astype(np.float32)

        c.field(False, fbox, [axis(c, pitch_ch, pitch_knots)], pitch_fn)

    if roll_ch is not None:

        def roll_fn(X: np.ndarray, Y: np.ndarray, v: float):
            if v == 0.0:
                z = np.zeros_like(X, dtype=np.float32)
                return z, z
            w_head, w_body, guard, top_guard = region_weights(X, Y, fbox)
            th = math.radians(v * roll_deg)
            ch, sh = math.cos(th), math.sin(th)
            dx_h = (X - px) * (ch - 1.0) + (Y - py) * sh
            dy_h = -(X - px) * sh + (Y - py) * (ch - 1.0)
            if roll_body_deg != 0.0 or roll_body_sway != 0.0:
                tb = math.radians(v * roll_body_deg)
                cb, sb = math.cos(tb), math.sin(tb)
                sway = -roll_body_sway * v
                dx_b = (X - bpx) * (cb - 1.0) + (Y - bpy) * sb + sway
                dy_b = -(X - bpx) * sb + (Y - bpy) * (cb - 1.0)
                dx_s = (px - bpx) * (cb - 1.0) + (py - bpy) * sb + sway
                dy_s = -(px - bpx) * sb + (py - bpy) * (cb - 1.0)
                dx = ((dx_h + dx_s) * w_head + dx_b * w_body) * guard
                dy_raw = ((dy_h + dy_s) * w_head + dy_b * w_body) * guard
            else:
                dx = dx_h * w_head * guard
                dy_raw = dy_h * w_head * guard
            uy = _apply_top_guard(-dy_raw, top_guard)
            return dx.astype(np.float32), (-uy).astype(np.float32)

        c.field(False, fbox, [axis(c, roll_ch, roll_knots)], roll_fn)

    if breath_ch is not None:

        def breath_fn(X: np.ndarray, Y: np.ndarray, v: float):
            if v == 0.0:
                z = np.zeros_like(X, dtype=np.float32)
                return z, z
            w_head, _, guard, top_guard = region_weights(X, Y, bbox)
            w_chest = _gauss2d(X, Y, cx, cy, crx, cry) * _smoothstep(foot_y, cy, Y)
            if breath_top is not None:
                w_chest = (w_chest * _smoothstep(breath_top[0], breath_top[1], Y)).astype(np.float32)
            w_torso = _smoothstep(breath_y, body_y, Y) * (1.0 - w_head)
            ux = v * breath_expand * w_chest * np.tanh((X - cx) / crx)
            uy = -v * (breath_lift * w_chest * (1.0 - w_head) + breath_torso * w_torso + breath_head * w_head)
            uy = _apply_top_guard(uy * guard, top_guard)
            return (-ux * guard).astype(np.float32), (-uy).astype(np.float32)

        c.field(False, bbox, [axis(c, breath_ch, breath_knots)], breath_fn)
