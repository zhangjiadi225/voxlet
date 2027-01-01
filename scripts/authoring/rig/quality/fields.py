"""Read-only displacement field evaluator and per-cell contributor attribution."""

from __future__ import annotations

import math
from bisect import bisect_left
from collections.abc import Mapping
from dataclasses import dataclass
from typing import Any

import numpy as np

_F32_ZERO = np.float32(0.0)
_F32_ONE = np.float32(1.0)
_INV_256 = np.float32(1.0 / 256.0)


def _as_int(value: Any, label: str) -> int:
    if isinstance(value, (bool, np.bool_)) or not isinstance(value, (int, np.integer)):
        raise ValueError(f"{label} must be an integer")
    return int(value)


def _as_f32(value: Any, label: str) -> np.float32:
    if isinstance(value, (bool, np.bool_)) or not isinstance(value, (int, float, np.integer, np.floating)):
        raise ValueError(f"{label} must be a finite number")
    raw = float(value)
    if not math.isfinite(raw):
        raise ValueError(f"{label} must be finite")
    val = np.float32(raw)
    if not np.isfinite(val):
        raise ValueError(f"{label} overflows float32")
    return val


def _as_unit(value: Any, label: str) -> float:
    if isinstance(value, (bool, np.bool_)) or not isinstance(value, (int, float, np.integer, np.floating)):
        raise ValueError(f"{label} must be a finite number")
    val = float(value)
    if not math.isfinite(val) or val < 0.0 or val > 1.0:
        raise ValueError(f"{label} must be in [0, 1]")
    return val


def _grid_size(width: int, height: int, step: int) -> tuple[int, int]:
    if step <= 0 or width <= 0 or height <= 0:
        return (0, 0)
    return ((height + step - 2) // step + 1, (width + step - 2) // step + 1)


def _axis_weights(knots: tuple[np.float32, ...], value: np.float32) -> tuple[tuple[int, np.float32], ...]:
    last = len(knots) - 1
    if last == 0 or value <= knots[0] or np.isnan(value):
        return ((0, _F32_ONE),)
    if value >= knots[last]:
        return ((last, _F32_ONE),)

    hi = bisect_left(knots, value)
    if hi == 0:
        return ((0, _F32_ONE),)
    if hi > last:
        return ((last, _F32_ONE),)
    if knots[hi] == value:
        return ((hi, _F32_ONE),)

    lo = hi - 1
    span = np.float32(knots[hi] - knots[lo])
    if span <= _F32_ZERO:
        return ((lo, _F32_ONE),)

    t = np.float32((value - knots[lo]) / span)
    if t <= _F32_ZERO:
        return ((lo, _F32_ONE),)
    if t >= _F32_ONE:
        return ((hi, _F32_ONE),)
    return ((lo, np.float32(_F32_ONE - t)), (hi, t))


def _corners(
    axes: tuple[tuple[str, tuple[np.float32, ...]], ...],
    values: Mapping[str, np.float32],
) -> list[tuple[int, np.float32]]:
    if not axes or any(not knots for _, knots in axes):
        return []
    acc: list[tuple[int, np.float32]] = [(0, _F32_ONE)]
    for channel, knots in axes:
        stride = len(knots)
        terms = _axis_weights(knots, values.get(channel, _F32_ZERO))
        nxt: list[tuple[int, np.float32]] = []
        for base_idx, base_w in acc:
            for knot_idx, knot_w in terms:
                weight = np.float32(base_w * knot_w)
                if weight > _F32_ZERO:
                    nxt.append((base_idx * stride + knot_idx, weight))
        acc = nxt
    return acc


@dataclass(frozen=True)
class _Field:
    index: int
    local: bool
    ix: int
    iy: int
    nx: int
    ny: int
    axes: tuple[tuple[str, tuple[np.float32, ...]], ...]
    samples: np.ndarray


class Fields:
    """Zero-copy read-only evaluator for compiled particle rig displacement fields."""

    def __init__(self, spec: Mapping[str, Any], payload: bytes | bytearray | memoryview) -> None:
        buf = memoryview(payload).cast("B")
        step = _as_int(spec["step"], "spec.step")
        if step <= 0:
            raise ValueError("spec.step must be a positive integer")
        self._step = step

        size = spec["size"]
        if len(size) != 2:
            raise ValueError("spec.size must have 2 elements")
        w, h = _as_int(size[0], "spec.size[0]"), _as_int(size[1], "spec.size[1]")
        if w <= 0 or h <= 0:
            raise ValueError("spec.size dimensions must be positive")
        prefix_bytes = 6 * w * h
        if len(buf) < prefix_bytes:
            raise ValueError("payload shorter than 6*W*H header prefix")

        local_rect = spec["local"]
        if len(local_rect) != 4:
            raise ValueError("spec.local must have 4 elements")
        lx, ly, lw, lh = (_as_int(v, "spec.local") for v in local_rect)
        if lx < 0 or ly < 0 or lw < 0 or lh < 0 or lx + lw > w or ly + lh > h:
            raise ValueError("spec.local out of canvas bounds")

        self._outer_shape = _grid_size(w, h, self._step)
        self._local_shape = _grid_size(lw, lh, self._step)

        channels: dict[str, tuple[np.float32, np.float32]] = {}
        for name, bounds in spec["channels"].items():
            if len(bounds) != 2:
                raise ValueError(f"channel {name!r} bounds must have 2 elements")
            lo = _as_f32(bounds[0], f"channel {name!r} min")
            hi = _as_f32(bounds[1], f"channel {name!r} max")
            if lo > hi:
                raise ValueError(f"channel {name!r} has min > max")
            channels[str(name)] = (lo, hi)
        self._channels = channels

        fields: list[_Field] = []
        for idx, raw in enumerate(spec["fields"]):
            is_local = bool(raw["local"])
            rows, cols = self._local_shape if is_local else self._outer_shape
            rect = raw["rect"]
            if len(rect) != 4:
                raise ValueError(f"field {idx} rect must have 4 elements")
            ix, iy, nx, ny = (_as_int(v, f"field {idx} rect") for v in rect)
            if ix < 0 or iy < 0 or nx <= 0 or ny <= 0 or ix + nx > cols or iy + ny > rows:
                raise ValueError(f"field {idx} rect out of grid bounds")

            axes = tuple(
                (
                    str(axis["channel"]),
                    tuple(_as_f32(k, f"field {idx} knot") for k in axis["knots"]),
                )
                for axis in raw["axes"]
            )
            if not axes or any(not knots for _, knots in axes):
                raise ValueError(f"field {idx} must have non-empty axes and knots")

            num_samples = math.prod(len(knots) for _, knots in axes)
            offset = _as_int(raw["offset"], f"field {idx} offset")
            n_i16 = num_samples * ny * nx * 2
            byte_len = n_i16 * 2
            if offset < prefix_bytes or offset + byte_len > len(buf):
                raise ValueError(f"field {idx} payload slice out of bounds")

            flat = np.frombuffer(buf, dtype="<i2", count=n_i16, offset=offset)
            samples = flat.reshape((num_samples, ny, nx, 2))
            fields.append(_Field(idx, is_local, ix, iy, nx, ny, axes, samples))

        self._fields = tuple(fields)

    def _validate_controls(self, controls: Mapping[str, Any]) -> dict[str, np.float32]:
        if not isinstance(controls, Mapping):
            raise ValueError("controls must be a mapping")
        out: dict[str, np.float32] = {}
        for name, raw in controls.items():
            bounds = self._channels.get(name)
            if bounds is None:
                raise ValueError(f"unknown control channel {name!r}")
            val = _as_f32(raw, f"control channel {name!r}")
            if not (bounds[0] <= val <= bounds[1]):
                raise ValueError(
                    f"control channel {name!r} value {float(val)} out of range "
                    f"[{float(bounds[0])}, {float(bounds[1])}]"
                )
            out[name] = _F32_ZERO if val == _F32_ZERO else val
        return out

    def evaluate(self, controls: Mapping[str, Any], local: bool) -> np.ndarray:
        """Return the summed float32 displacement grid [rows, cols, 2]."""
        values = self._validate_controls(controls)
        target_local = bool(local)
        rows, cols = self._local_shape if target_local else self._outer_shape
        grid = np.zeros((rows, cols, 2), dtype=np.float32)

        for field in self._fields:
            if field.local != target_local:
                continue
            region = grid[field.iy : field.iy + field.ny, field.ix : field.ix + field.nx]
            for sample_idx, weight in _corners(field.axes, values):
                scale = np.float32(weight * _INV_256)
                region += field.samples[sample_idx].astype(np.float32) * scale
        return grid

    def contributors(
        self,
        controls: Mapping[str, Any],
        local: bool,
        gx: int,
        gy: int,
        u: float = 0.0,
        v: float = 0.0,
    ) -> list[dict[str, Any]]:
        """Return up to 3 fields ranked by bilinear gradient norm at cell (gx, gy, u, v)."""
        values = self._validate_controls(controls)
        gx = _as_int(gx, "gx")
        gy = _as_int(gy, "gy")
        uf = _as_unit(u, "u")
        vf = _as_unit(v, "v")
        target_local = bool(local)
        rows, cols = self._local_shape if target_local else self._outer_shape
        if gx < 0 or gy < 0 or gx + 1 >= cols or gy + 1 >= rows:
            raise ValueError(f"cell ({gx}, {gy}) out of bounds for grid ({rows}, {cols})")

        step = float(self._step)
        corners = ((gx, gy), (gx + 1, gy), (gx, gy + 1), (gx + 1, gy + 1))
        ranked: list[dict[str, Any]] = []

        for field in self._fields:
            if field.local != target_local:
                continue
            ix, iy, nx, ny = field.ix, field.iy, field.nx, field.ny
            inside = [
                (k, cy - iy, cx - ix)
                for k, (cx, cy) in enumerate(corners)
                if ix <= cx < ix + nx and iy <= cy < iy + ny
            ]
            if not inside:
                continue

            p = np.zeros((4, 2), dtype=np.float32)
            for sample_idx, weight in _corners(field.axes, values):
                sample = field.samples[sample_idx]
                scale = np.float32(weight * _INV_256)
                for k, ry, rx in inside:
                    p[k] += sample[ry, rx].astype(np.float32) * scale

            du_dx = ((1.0 - vf) * (p[1] - p[0]) + vf * (p[3] - p[2])) / step
            du_dy = ((1.0 - uf) * (p[2] - p[0]) + uf * (p[3] - p[1])) / step
            grad = math.hypot(float(du_dx[0]), float(du_dx[1]), float(du_dy[0]), float(du_dy[1]))
            if grad > 0.0:
                channels = {ch: float(values.get(ch, _F32_ZERO)) for ch, _ in field.axes}
                ranked.append({"field": field.index, "channels": channels, "gradient": grad})

        ranked.sort(key=lambda item: (-item["gradient"], item["field"]))
        return ranked[:3]
