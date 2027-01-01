from __future__ import annotations

import math
import struct
from collections.abc import Iterable, Mapping
from typing import Any

__all__ = [
    "MAX_AXIS_SAMPLES",
    "keys",
    "number",
    "f32_number",
    "integer",
    "point",
    "box",
    "color",
    "part",
    "channel",
    "axis",
]

MAX_AXIS_SAMPLES = 4096


def keys(
    obj: Any,
    required: Iterable[str],
    optional: Iterable[str] = (),
) -> None:
    """Validate that obj is a mapping containing all required keys and no unknown keys."""
    if not isinstance(obj, Mapping):
        raise ValueError("expected a mapping object")
    req = set(required)
    opt = set(optional)
    allowed = req | opt
    present = set(obj.keys())
    missing = sorted(req - present)
    if missing:
        raise ValueError(f"missing required keys: {', '.join(missing)}")
    unknown = sorted(str(k) for k in present - allowed)
    if unknown:
        raise ValueError(f"unknown keys: {', '.join(unknown)}")


def number(
    value: Any,
    name: str,
    lo: float | None = None,
    hi: float | None = None,
) -> float:
    """Validate a finite numeric value (rejecting bool) within optional [lo, hi] bounds."""
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ValueError(f"{name} must be a finite number")
    try:
        out = float(value)
    except OverflowError as exc:
        raise ValueError(f"{name} must be a finite number") from exc
    if not math.isfinite(out):
        raise ValueError(f"{name} must be a finite number")
    if lo is not None and out < lo:
        raise ValueError(f"{name} must be >= {lo}")
    if hi is not None and out > hi:
        raise ValueError(f"{name} must be <= {hi}")
    return 0.0 if out == 0.0 else out


def f32_number(value: Any, name: str) -> float:
    """Validate a finite number representable in float32 without overflow or non-zero underflow."""
    out = number(value, name)
    if out == 0.0:
        return 0.0
    try:
        f32 = struct.unpack("<f", struct.pack("<f", out))[0]
    except OverflowError as exc:
        raise ValueError(f"{name} overflows float32") from exc
    if not math.isfinite(f32):
        raise ValueError(f"{name} overflows float32")
    if f32 == 0.0:
        raise ValueError(f"{name} underflows float32 to zero")
    return out


def integer(
    value: Any,
    name: str,
    lo: int | None = None,
    hi: int | None = None,
) -> int:
    """Validate a strict integer (rejecting bool and float) within optional [lo, hi] bounds."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError(f"{name} must be an integer")
    if lo is not None and value < lo:
        raise ValueError(f"{name} must be >= {lo}")
    if hi is not None and value > hi:
        raise ValueError(f"{name} must be <= {hi}")
    return value


def point(value: Any, name: str) -> tuple[float, float]:
    """Validate a 2D point [x, y] and return (x, y) as finite floats."""
    if not isinstance(value, (list, tuple)) or len(value) != 2:
        raise ValueError(f"{name} must be a 2-element [x, y] sequence")
    return (
        number(value[0], f"{name}[0]"),
        number(value[1], f"{name}[1]"),
    )


def box(value: Any, c: Any, local: bool = False) -> tuple[int, int, int, int]:
    """Validate an integer [x0, y0, x1, y1] half-open box inside canvas (and c.local if local=True)."""
    if not isinstance(value, (list, tuple)) or len(value) != 4:
        raise ValueError("box must be a 4-element [x0, y0, x1, y1] sequence")
    x0 = integer(value[0], "box[0]")
    y0 = integer(value[1], "box[1]")
    x1 = integer(value[2], "box[2]")
    y1 = integer(value[3], "box[3]")
    if x0 >= x1 or y0 >= y1:
        raise ValueError("box must be non-empty (x0 < x1 and y0 < y1)")
    width = integer(c.width, "c.width", lo=1)
    height = integer(c.height, "c.height", lo=1)
    if x0 < 0 or y0 < 0 or x1 > width or y1 > height:
        raise ValueError(f"box {[x0, y0, x1, y1]} is outside canvas [0, 0, {width}, {height}]")
    if local:
        loc = c.local
        if not isinstance(loc, (list, tuple)) or len(loc) != 4:
            raise ValueError("c.local must be a 4-element [x, y, w, h] sequence")
        lx = integer(loc[0], "c.local[0]")
        ly = integer(loc[1], "c.local[1]")
        lw = integer(loc[2], "c.local[2]", lo=1)
        lh = integer(loc[3], "c.local[3]", lo=1)
        lx1 = lx + lw
        ly1 = ly + lh
        if x0 < lx or y0 < ly or x1 > lx1 or y1 > ly1:
            raise ValueError(f"box {[x0, y0, x1, y1]} is outside local region {[lx, ly, lx1, ly1]}")
    return (x0, y0, x1, y1)


def color(value: Any, name: str) -> tuple[float, float, float]:
    """Validate an RGB color [r, g, b] with each channel in [0, 255]."""
    if not isinstance(value, (list, tuple)) or len(value) != 3:
        raise ValueError(f"{name} must be a 3-element [r, g, b] sequence")
    return (
        number(value[0], f"{name}[0]", lo=0.0, hi=255.0),
        number(value[1], f"{name}[1]", lo=0.0, hi=255.0),
        number(value[2], f"{name}[2]", lo=0.0, hi=255.0),
    )


def part(value: Any, c: Any) -> str:
    """Validate a single non-empty part name against c.ids and return it unchanged."""
    if not isinstance(value, str) or not value:
        raise ValueError("part must be a non-empty string")
    if value not in c.ids:
        raise ValueError(f"unknown part: {value!r}")
    return value


def channel(value: Any, c: Any) -> str:
    """Validate a single non-empty channel name against c.channels and return it unchanged."""
    if not isinstance(value, str) or not value:
        raise ValueError("channel must be a non-empty string")
    if value not in c.channels:
        raise ValueError(f"unknown channel: {value!r}")
    return value


def axis(c: Any, name: str, count: int = 3) -> tuple[str, list[float]]:
    """Build (channel_name, ascending_samples) covering channel endpoints and 0.0."""
    ch = channel(name, c)
    n = integer(count, "count", lo=2, hi=MAX_AXIS_SAMPLES)
    bounds = c.channels[ch]
    if not isinstance(bounds, (list, tuple)) or len(bounds) != 2:
        raise ValueError(f"channel {ch!r} bounds must be a 2-element [lo, hi] sequence")
    lo = f32_number(bounds[0], f"channel {ch!r} lo")
    hi = f32_number(bounds[1], f"channel {ch!r} hi")
    if lo >= hi:
        raise ValueError(f"channel {ch!r} must have lo < hi")
    if lo > 0.0 or hi < 0.0:
        raise ValueError(f"channel {ch!r} range [{lo}, {hi}] must contain 0.0")

    snap_eps = 1e-12 * (hi - lo) / (n - 1) if lo < 0.0 < hi else 0.0
    samples: list[float] = []
    has_zero = False
    for i in range(n):
        if i == 0:
            v = lo
        elif i == n - 1:
            v = hi
        else:
            t = i / (n - 1)
            v = lo * (1.0 - t) + hi * t
            if snap_eps > 0.0 and abs(v) <= snap_eps:
                v = 0.0
        if v == 0.0:
            v = 0.0
            has_zero = True
        samples.append(v)

    if not has_zero:
        if n == MAX_AXIS_SAMPLES:
            raise ValueError(f"axis {ch!r} sample count including zero must be <= {MAX_AXIS_SAMPLES}")
        samples.append(0.0)
        samples.sort()

    return (ch, samples)
