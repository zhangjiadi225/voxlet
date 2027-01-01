from __future__ import annotations

import math

import numpy as np
from scipy.ndimage import distance_transform_edt

from .params import axis, box, channel, integer, keys, number, part, point

_REQUIRED = ("channel", "box", "pivot")
_OPTIONAL = (
    "knots",
    "angle",
    "shift",
    "falloff",
    "power",
    "dir",
    "width",
    "edge",
    "protect",
    "protect_parts",
    "protect_edge",
    "planes",
    "top_guard",
    "arc",
    "asym",
    "steps",
    "lift_channel",
    "lift_knots",
    "lift_angle",
    "lift_shift",
)


def _smoothstep(t: np.ndarray) -> np.ndarray:
    return t * t * (3.0 - 2.0 * t)


def _pair(value, name: str, lo: float | None = None, hi: float | None = None) -> tuple[float, float]:
    if not isinstance(value, (list, tuple)) or len(value) != 2:
        raise ValueError(f"{name} must be a 2-element list")
    return number(value[0], f"{name}[0]", lo, hi), number(value[1], f"{name}[1]", lo, hi)


def _edges(value, max_dim: float) -> tuple[float, float, float, float]:
    if isinstance(value, (list, tuple)):
        if len(value) != 4:
            raise ValueError("edge must be a number or 4-element list [left, top, right, bottom]")
        return (
            number(value[0], "edge[0]", 0.0, max_dim),
            number(value[1], "edge[1]", 0.0, max_dim),
            number(value[2], "edge[2]", 0.0, max_dim),
            number(value[3], "edge[3]", 0.0, max_dim),
        )
    e = number(value, "edge", 0.0, max_dim)
    return e, e, e, e


def _sample_map(grid: np.ndarray, px: np.ndarray, py: np.ndarray, x0: int, y0: int) -> np.ndarray:
    h, w = grid.shape
    lx = np.clip(px - float(x0), 0.0, float(w - 1))
    ly = np.clip(py - float(y0), 0.0, float(h - 1))
    ix0 = lx.astype(np.int32)
    iy0 = ly.astype(np.int32)
    ix1 = np.minimum(ix0 + 1, w - 1)
    iy1 = np.minimum(iy0 + 1, h - 1)
    fx = lx - ix0
    fy = ly - iy0
    return (
        (1.0 - fx) * (1.0 - fy) * grid[iy0, ix0]
        + fx * (1.0 - fy) * grid[iy0, ix1]
        + (1.0 - fx) * fy * grid[iy1, ix0]
        + fx * fy * grid[iy1, ix1]
    )


def register(c, cfg: dict) -> None:
    keys(cfg, _REQUIRED, _OPTIONAL)
    ch = channel(cfg["channel"], c)
    rect = box(cfg["box"], c)
    x0, y0, x1, y1 = rect
    px0, py0 = point(cfg["pivot"], "pivot")
    max_dim = float(max(c.width, c.height, 1))

    knots = integer(cfg.get("knots", 5), "knots", 3, 9)
    angle = number(cfg.get("angle", 0.0), "angle", -1.5, 1.5)
    sx, sy = _pair(cfg.get("shift", (0.0, 0.0)), "shift", -max_dim, max_dim)
    if angle == 0.0 and sx == 0.0 and sy == 0.0:
        raise ValueError("strand requires non-zero angle or shift")

    if "falloff" in cfg:
        r0, r1 = _pair(cfg["falloff"], "falloff", 0.0, max_dim * 2.0)
        if r1 <= r0:
            raise ValueError("falloff[1] must be greater than falloff[0]")
    else:
        r0, r1 = 0.0, max(1.0, math.hypot(x1 - x0, y1 - y0))

    power = number(cfg.get("power", 1.0), "power", 0.25, 4.0)
    default_edge = min(16.0, max_dim)
    e_left, e_top, e_right, e_bot = (
        _edges(cfg["edge"], max_dim)
        if "edge" in cfg
        else (
            default_edge,
            default_edge,
            default_edge,
            default_edge,
        )
    )

    direction = None
    if "dir" in cfg:
        dx_d, dy_d = _pair(cfg["dir"], "dir")
        norm = math.hypot(dx_d, dy_d)
        if norm <= 1e-6:
            raise ValueError("dir must be non-zero")
        direction = (dx_d / norm, dy_d / norm)

    width_spec = None
    if "width" in cfg:
        if direction is None:
            raise ValueError("width requires dir")
        w_half, w_fade = _pair(cfg["width"], "width", 0.0, max_dim * 2.0)
        if w_fade <= 0.0:
            raise ValueError("width[1] must be positive")
        width_spec = (w_half, 1.0 / w_fade)

    protect_raw = cfg.get("protect", ())
    if not isinstance(protect_raw, (list, tuple)):
        raise ValueError("protect must be a list of boxes")
    protect = [box(b, c) for b in protect_raw]

    part_ids: list[int] = []
    if "protect_parts" in cfg:
        raw_parts = cfg["protect_parts"]
        if not isinstance(raw_parts, (list, tuple)):
            raise ValueError("protect_parts must be a list of part names")
        part_ids = [c.ids[part(p, c)] for p in raw_parts]

    has_protect = bool(protect or part_ids)
    if "protect_edge" in cfg:
        protect_edge = number(cfg["protect_edge"], "protect_edge", 1.0, max_dim)
    elif has_protect:
        protect_edge = min(20.0, max_dim)
    else:
        protect_edge = 0.0

    planes: list[tuple[float, float, float, float, float]] = []
    if "planes" in cfg:
        raw_planes = cfg["planes"]
        if not isinstance(raw_planes, (list, tuple)):
            raise ValueError("planes must be a list of [px, py, nx, ny, fade]")
        for i, pl in enumerate(raw_planes):
            if not isinstance(pl, (list, tuple)) or len(pl) != 5:
                raise ValueError(f"planes[{i}] must be a 5-element list")
            pl_x = number(pl[0], f"planes[{i}][0]")
            pl_y = number(pl[1], f"planes[{i}][1]")
            nx = number(pl[2], f"planes[{i}][2]")
            ny = number(pl[3], f"planes[{i}][3]")
            fade = number(pl[4], f"planes[{i}][4]", 1.0, max_dim * 2.0)
            nlen = math.hypot(nx, ny)
            if nlen <= 1e-6:
                raise ValueError(f"planes[{i}] normal must be non-zero")
            planes.append((pl_x, pl_y, nx / nlen, ny / nlen, 1.0 / fade))

    top_guard = number(cfg["top_guard"], "top_guard", 0.0, max_dim) if "top_guard" in cfg else 0.0
    arc = number(cfg["arc"], "arc", -max_dim, max_dim) if "arc" in cfg else 0.0
    asym_neg, asym_pos = _pair(cfg["asym"], "asym", 0.0, 2.0) if "asym" in cfg else (1.0, 1.0)
    steps = integer(cfg.get("steps", 4), "steps", 1, 8)

    axes = [axis(c, ch, knots)]
    has_lift = "lift_channel" in cfg
    lift_angle = 0.0
    lx = ly = 0.0
    lch = ""
    if has_lift:
        lch = channel(cfg["lift_channel"], c)
        if lch == ch:
            raise ValueError("lift_channel must differ from channel")
        lknots = integer(cfg.get("lift_knots", 5), "lift_knots", 3, 9)
        lift_angle = number(cfg.get("lift_angle", 0.0), "lift_angle", -1.5, 1.5)
        lx, ly = _pair(cfg.get("lift_shift", (0.0, 0.0)), "lift_shift", -max_dim, max_dim)
        if lift_angle == 0.0 and lx == 0.0 and ly == 0.0:
            raise ValueError("lift_channel requires non-zero lift_angle or lift_shift")
        axes.append(axis(c, lch, lknots))
    elif any(k in cfg for k in ("lift_knots", "lift_angle", "lift_shift")):
        raise ValueError("lift parameters require lift_channel")

    prot_map = None
    prot_x0 = x0
    prot_y0 = y0
    if part_ids:
        ch_lo, ch_hi = c.channels[ch]
        v_max = max(abs(float(ch_lo)), abs(float(ch_hi))) * max(asym_neg, asym_pos)
        if has_lift:
            l_lo, l_hi = c.channels[lch]
            vl_max = max(abs(float(l_lo)), abs(float(l_hi)))
        else:
            vl_max = 0.0
        r_box = max(
            math.hypot(x0 - px0, y0 - py0),
            math.hypot(x1 - px0, y0 - py0),
            math.hypot(x0 - px0, y1 - py0),
            math.hypot(x1 - px0, y1 - py0),
        )
        max_disp = (abs(angle) * v_max + abs(lift_angle) * vl_max) * r_box + math.hypot(
            abs(sx) * v_max + abs(lx) * vl_max,
            abs(sy) * v_max + abs(ly) * vl_max + abs(arc) * (v_max * v_max),
        )
        if not math.isfinite(max_disp) or max_disp >= max_dim:
            pad = int(max_dim)
        else:
            sample_pad = max(int(c.step), 1) + int(math.ceil(max_disp))
            fade_pad = int(math.ceil(2.0 + protect_edge)) + 1
            pad = min(int(max_dim), sample_pad + fade_pad)
        prot_x0 = max(0, x0 - pad)
        prot_y0 = max(0, y0 - pad)
        prot_x1 = min(c.width, x1 + pad)
        prot_y1 = min(c.height, y1 + pad)
        mask = np.isin(c.owner[prot_y0:prot_y1, prot_x0:prot_x1], part_ids)
        if np.any(mask):
            dist = distance_transform_edt(~mask).astype(np.float32)
            prot_map = _smoothstep(np.clip((dist - 2.0) / protect_edge, 0.0, 1.0)).astype(np.float32)

    inv_span = 1.0 / (r1 - r0)
    fade_left, fade_top = x0 > 0 and e_left > 0.0, y0 > 0 and e_top > 0.0
    fade_right, fade_bottom = x1 < c.width and e_right > 0.0, y1 < c.height and e_bot > 0.0
    inv_el = 1.0 / e_left if fade_left else 0.0
    inv_et = 1.0 / e_top if fade_top else 0.0
    inv_er = 1.0 / e_right if fade_right else 0.0
    inv_eb = 1.0 / e_bot if fade_bottom else 0.0
    inv_pe = 1.0 / protect_edge if protect_edge > 0.0 else 0.0
    inv_tg = 1.0 / top_guard if top_guard > 0.0 else 0.0
    x_max = float(x1 - 1)
    y_max = float(y1 - 1)

    def _velocity(
        px: np.ndarray,
        py: np.ndarray,
        omega: float,
        tx: float,
        ty: float,
    ) -> tuple[np.ndarray, np.ndarray]:
        rx = px - px0
        ry = py - py0
        if direction is not None:
            proj = rx * direction[0] + ry * direction[1]
            dist = np.maximum(0.0, proj)
        else:
            dist = np.hypot(rx, ry)

        t = np.clip((dist - r0) * inv_span, 0.0, 1.0)
        w = _smoothstep(t)
        if power != 1.0:
            w = np.power(w, power)

        if width_spec is not None:
            perp = np.abs(-rx * direction[1] + ry * direction[0])
            w *= 1.0 - _smoothstep(np.clip((perp - width_spec[0]) * width_spec[1], 0.0, 1.0))

        if fade_left:
            w *= _smoothstep(np.clip((px - x0) * inv_el, 0.0, 1.0))
        if fade_right:
            w *= _smoothstep(np.clip((x_max - px) * inv_er, 0.0, 1.0))
        if fade_top:
            w *= _smoothstep(np.clip((py - y0) * inv_et, 0.0, 1.0))
        if fade_bottom:
            w *= _smoothstep(np.clip((y_max - py) * inv_eb, 0.0, 1.0))

        for bx0, by0, bx1, by1 in protect:
            ox = np.maximum(np.maximum(bx0 - px, px - (bx1 - 1)), 0.0)
            oy = np.maximum(np.maximum(by0 - py, py - (by1 - 1)), 0.0)
            w *= _smoothstep(np.clip(np.hypot(ox, oy) * inv_pe, 0.0, 1.0))

        if prot_map is not None:
            w *= _sample_map(prot_map, px, py, prot_x0, prot_y0)

        for pl_x, pl_y, nx, ny, inv_f in planes:
            s = (px - pl_x) * nx + (py - pl_y) * ny
            w *= _smoothstep(np.clip(-s * inv_f, 0.0, 1.0))

        vx = w * (-omega * ry + tx)
        vy = w * (omega * rx + ty)

        # Canvas-relative top guard: damps upward velocity (vy < 0) near y=0
        # so strands do not move past the top edge of the canvas.
        if inv_tg > 0.0:
            allow = _smoothstep(np.clip((py - 4.0) * inv_tg, 0.0, 1.0))
            vy = np.where(vy < 0.0, vy * allow, vy)

        return vx, vy

    def fn(X: np.ndarray, Y: np.ndarray, *values: float):
        v_raw = float(values[0])
        vl = float(values[1]) if has_lift else 0.0
        if v_raw == 0.0 and vl == 0.0:
            z = np.zeros_like(X, dtype=np.float32)
            return z, z

        v = v_raw * (asym_pos if v_raw > 0.0 else asym_neg)
        omega = angle * v + lift_angle * vl
        tx = sx * v + lx * vl
        ty = sy * v + ly * vl + arc * (v * v)

        px = X.astype(np.float32, copy=True)
        py = Y.astype(np.float32, copy=True)
        dt = 1.0 / steps
        half_dt = 0.5 * dt

        for _ in range(steps):
            vx1, vy1 = _velocity(px, py, omega, tx, ty)
            vx2, vy2 = _velocity(px - half_dt * vx1, py - half_dt * vy1, omega, tx, ty)
            px = px - dt * vx2
            py = py - dt * vy2

        return (px - X).astype(np.float32), (py - Y).astype(np.float32)

    c.field(False, rect, axes, fn)
