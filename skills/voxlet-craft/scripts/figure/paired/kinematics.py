from __future__ import annotations

import math
from bisect import bisect_right
from collections.abc import Mapping, Sequence
from typing import Any

import numpy as np

_NEUTRAL: tuple[float, ...] = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0)


def _rx(deg: float) -> np.ndarray:
    if deg == 0.0:
        return np.eye(3, dtype=np.float64)
    rad = math.radians(deg)
    c, s = math.cos(rad), math.sin(rad)
    return np.array(
        [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]],
        dtype=np.float64,
    )


def _ry(deg: float) -> np.ndarray:
    if deg == 0.0:
        return np.eye(3, dtype=np.float64)
    rad = math.radians(deg)
    c, s = math.cos(rad), math.sin(rad)
    return np.array(
        [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]],
        dtype=np.float64,
    )


def _rz(deg: float) -> np.ndarray:
    if deg == 0.0:
        return np.eye(3, dtype=np.float64)
    rad = math.radians(deg)
    c, s = math.cos(rad), math.sin(rad)
    return np.array(
        [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
        dtype=np.float64,
    )


def rest(g: Mapping[str, Any]) -> dict[str, list[float]]:
    """Return the neutral identity pose for every part in g['parts']."""
    return {name: list(_NEUTRAL) for name in g["parts"]}


def rotation(pose_row: Sequence[float], flat: bool = False) -> np.ndarray:
    """Return the 3x3 float64 rotation matrix Rz(roll) @ Rx(pitch) @ Ry(yaw)."""
    roll = float(pose_row[3])
    if flat:
        return _rz(roll)
    pitch = float(pose_row[4])
    yaw = float(pose_row[5])
    if roll == 0.0 and pitch == 0.0 and yaw == 0.0:
        return np.eye(3, dtype=np.float64)
    return _rz(roll) @ _rx(pitch) @ _ry(yaw)


def _local_matrix(pivot: Sequence[float], pose_row: Sequence[float], flat: bool) -> np.ndarray:
    tx = float(pose_row[0])
    ty = float(pose_row[1])
    td = 0.0 if flat else float(pose_row[2])
    roll = float(pose_row[3])
    pitch = 0.0 if flat else float(pose_row[4])
    yaw = 0.0 if flat else float(pose_row[5])
    sx = float(pose_row[6])
    sy = float(pose_row[7])
    sd = 1.0 if flat else float(pose_row[8])

    if (
        tx == 0.0
        and ty == 0.0
        and td == 0.0
        and roll == 0.0
        and pitch == 0.0
        and yaw == 0.0
        and sx == 1.0
        and sy == 1.0
        and sd == 1.0
    ):
        return np.eye(4, dtype=np.float64)

    px = float(pivot[0])
    py = float(pivot[1])
    pd = float(pivot[2]) if len(pivot) > 2 else 0.0
    p = np.array([px, py, pd], dtype=np.float64)
    t = np.array([tx, ty, td], dtype=np.float64)
    linear = rotation(pose_row, flat=flat) * np.array([sx, sy, sd], dtype=np.float64)

    mat = np.eye(4, dtype=np.float64)
    mat[:3, :3] = linear
    mat[:3, 3] = p + t - linear @ p
    return mat


def matrices(
    g: Mapping[str, Any],
    pose: Mapping[str, Sequence[float]] | None,
    flat: bool = False,
) -> dict[str, np.ndarray]:
    """Compute absolute 4x4 float64 source-coordinate transforms for every part."""
    parts: Mapping[str, Mapping[str, Any]] = g["parts"]
    pose_map = pose or {}
    resolved: dict[str, np.ndarray] = {}
    visiting: set[str] = set()

    def resolve(name: str) -> np.ndarray:
        if name in resolved:
            return resolved[name]
        if name in visiting:
            raise ValueError(f"Cycle detected in part hierarchy involving {name!r}")
        if name not in parts:
            raise KeyError(f"Unknown part {name!r}")
        visiting.add(name)
        spec = parts[name]
        local = _local_matrix(spec["pivot"], pose_map.get(name, _NEUTRAL), flat=flat)
        parent = spec.get("parent")
        world = local if parent is None else resolve(parent) @ local
        visiting.remove(name)
        resolved[name] = world
        return world

    return {name: resolve(name) for name in parts}


def sample(clip: Mapping[str, Any], ms: float) -> dict[str, list[float]]:
    """Sample a looping motion clip at time ms using piecewise-linear interpolation."""
    beats = clip["beats_ms"]
    poses = clip["poses"]
    n = len(beats)
    if n == 0 or n != len(poses):
        raise ValueError("Clip must have non-empty matching beats_ms and poses")
    if n == 1:
        return {k: [float(v) for v in row] for k, row in poses[0].items()}

    start = float(beats[0])
    end = float(beats[-1])
    span = end - start
    if span <= 0.0:
        return {k: [float(v) for v in row] for k, row in poses[0].items()}

    t = start + ((float(ms) - start) % span)
    if t >= end or t < start:
        t = start

    idx = bisect_right(beats, t) - 1
    if idx < 0:
        idx = 0
    elif idx >= n - 1:
        return {k: [float(v) for v in row] for k, row in poses[-1].items()}

    t0 = float(beats[idx])
    t1 = float(beats[idx + 1])
    if t == t0 or t1 <= t0:
        return {k: [float(v) for v in row] for k, row in poses[idx].items()}

    alpha = (t - t0) / (t1 - t0)
    p0 = poses[idx]
    p1 = poses[idx + 1]
    return {
        name: [float(a) + (float(b) - float(a)) * alpha for a, b in zip(row0, p1[name])]
        for name, row0 in p0.items()
    }


def project(
    points: Any,
    yaw: float = 0.0,
    pitch: float = 0.0,
    center: Sequence[float] = (0.0, 0.0, 0.0),
) -> np.ndarray:
    """Rotate Nx3 points around center using Rx(pitch) @ Ry(yaw) in degrees."""
    pts = np.asarray(points, dtype=np.float64)
    if pts.size == 0:
        return np.empty((0, 3), dtype=np.float64)
    if pts.ndim == 1:
        pts = pts.reshape(-1, 3)
    if yaw == 0.0 and pitch == 0.0:
        return pts.copy()
    c = np.asarray(center, dtype=np.float64).reshape(1, 3)
    rot = _rx(float(pitch)) @ _ry(float(yaw))
    return (pts - c) @ rot.T + c
