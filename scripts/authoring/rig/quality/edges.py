"""Internal annotation boundary quality hints against real image edges."""

from __future__ import annotations

from collections import deque
from collections.abc import Sequence
from typing import Any

import numpy as np

ALPHA_MIN = 128
MAX_OFFSET = 6
EDGE_MIN = 42.0
ALIGNED_RATIO = 0.5
PEAK_RATIO = 0.75
MIN_RUN = 6
MAX_FINDINGS = 12
MAX_PER_PAIR = 2
ROW_CHUNK = 256
# Cap per-axis internal boundary pixels so pathological checkerboard partitions
# fail fast instead of materializing millions of Python coordinate objects.
MAX_BOUNDARY_PIXELS = 250_000


def _validate_inputs(
    rgba: np.ndarray, owners: np.ndarray, parts: Sequence[str]
) -> tuple[np.ndarray, np.ndarray, tuple[str, ...]]:
    rgba_arr = np.asarray(rgba)
    owners_arr = np.asarray(owners)
    if rgba_arr.ndim != 3 or rgba_arr.shape[2] != 4 or rgba_arr.dtype != np.uint8:
        raise ValueError("rgba must be a uint8 HxWx4 array")
    if owners_arr.ndim != 2 or owners_arr.shape != rgba_arr.shape[:2]:
        raise ValueError("owners must be a 2D array matching rgba height and width")
    if not np.issubdtype(owners_arr.dtype, np.integer):
        raise ValueError("owners must be an integer array")
    if isinstance(parts, (str, bytes)) or not isinstance(parts, Sequence):
        raise ValueError("parts must be a sequence of part names")
    part_names = tuple(parts)
    if not all(isinstance(p, str) for p in part_names):
        raise ValueError("parts must contain only strings")
    if owners_arr.size > 0:
        min_id = int(owners_arr.min())
        max_id = int(owners_arr.max())
        if min_id < 0 or max_id >= len(part_names):
            raise ValueError("owners contains part index out of range")
    return rgba_arr, owners_arr, part_names


def _find_normal_offset(
    grad: np.ndarray,
    alpha: np.ndarray,
    owners: np.ndarray,
    y: int,
    x: int,
    horizontal_normal: bool,
) -> tuple[int, float] | None:
    """Find nearest strong image edge along the boundary normal if misaligned."""
    h, w = alpha.shape
    g0 = float(grad[y, x])
    candidates: list[tuple[int, float]] = []
    for sign in (-1, 1):
        for dist in range(1, MAX_OFFSET + 1):
            d = sign * dist
            if horizontal_normal:
                nx = x + d
                if nx < 0 or nx >= w - 1:
                    break
                if not (alpha[y, nx] and alpha[y, nx + 1]):
                    break
                if owners[y, nx] != owners[y, nx + 1]:
                    break
                g = float(grad[y, nx])
            else:
                ny = y + d
                if ny < 0 or ny >= h - 1:
                    break
                if not (alpha[ny, x] and alpha[ny + 1, x]):
                    break
                if owners[ny, x] != owners[ny + 1, x]:
                    break
                g = float(grad[ny, x])
            candidates.append((d, g))

    if not candidates:
        return None
    peak = max(g for _, g in candidates)
    if peak < EDGE_MIN or g0 >= peak * ALIGNED_RATIO:
        return None
    threshold = max(EDGE_MIN, peak * PEAK_RATIO)
    best = min(
        ((d, g) for d, g in candidates if g >= threshold),
        key=lambda item: (abs(item[0]), -item[1], item[0]),
    )
    return best


def _collect_axis_runs(
    rgba: np.ndarray, alpha: np.ndarray, owners: np.ndarray, parts: tuple[str, ...], horizontal_normal: bool
) -> list[dict[str, Any]]:
    h = owners.shape[0]
    row_limit = h if horizontal_normal else h - 1
    grouped: dict[tuple[int, int, int], dict[tuple[int, int], tuple[int, float]]] = {}
    boundary_count = 0

    # Process one row chunk at a time so we never hold full-image float32 RGB
    # slices or both axes' gradient buffers in memory simultaneously.
    for y0 in range(0, row_limit, ROW_CHUNK):
        y1 = min(row_limit, y0 + ROW_CHUNK)
        if horizontal_normal:
            a = owners[y0:y1, :-1]
            b = owners[y0:y1, 1:]
            mask = (a > 0) & (b > 0) & (a != b) & alpha[y0:y1, :-1] & alpha[y0:y1, 1:]
        else:
            a = owners[y0:y1, :]
            b = owners[y0 + 1 : y1 + 1, :]
            mask = (a > 0) & (b > 0) & (a != b) & alpha[y0:y1, :] & alpha[y0 + 1 : y1 + 1, :]

        chunk_hits = int(mask.sum())
        if chunk_hits == 0:
            continue
        boundary_count += chunk_hits
        if boundary_count > MAX_BOUNDARY_PIXELS:
            raise ValueError(f"owners has too many internal boundary pixels (>{MAX_BOUNDARY_PIXELS})")

        if horizontal_normal:
            chunk_rgb = rgba[y0:y1, :, :3].astype(np.float32)
            grad_chunk = np.linalg.norm(chunk_rgb[:, 1:] - chunk_rgb[:, :-1], axis=2)
            alpha_chunk = alpha[y0:y1]
            owners_chunk = owners[y0:y1]
            grad_y0 = y0
        else:
            grad_y0 = max(0, y0 - MAX_OFFSET)
            grad_y1 = min(h - 1, y1 + MAX_OFFSET)
            chunk_rgb = rgba[grad_y0 : grad_y1 + 1, :, :3].astype(np.float32)
            grad_chunk = np.linalg.norm(chunk_rgb[1:] - chunk_rgb[:-1], axis=2)
            alpha_chunk = alpha[grad_y0 : grad_y1 + 1]
            owners_chunk = owners[grad_y0 : grad_y1 + 1]

        ys, xs = np.nonzero(mask)
        for y_off, x_raw in zip(ys.tolist(), xs.tolist()):
            pa = int(a[y_off, x_raw])
            pb = int(b[y_off, x_raw])
            if not parts[pa] or not parts[pb]:
                continue
            y_global = y0 + y_off
            hit = _find_normal_offset(
                grad_chunk, alpha_chunk, owners_chunk, y_global - grad_y0, x_raw, horizontal_normal
            )
            if hit is None:
                continue
            d, g = hit
            key = (pa, pb, 1 if d > 0 else -1)
            grouped.setdefault(key, {})[(y_global, x_raw)] = (d, g)

    runs: list[dict[str, Any]] = []
    for (pa, pb, _sign), points in grouped.items():
        # `points` is inserted in ascending (y, x) order from row-major chunks,
        # so linear iteration visits each component's lexicographic minimum in O(n).
        unvisited = set(points)
        for start in points:
            if start not in unvisited:
                continue
            queue: deque[tuple[int, int]] = deque([start])
            unvisited.remove(start)
            comp: list[tuple[int, int, int, float]] = []
            while queue:
                cy, cx = queue.popleft()
                d, g = points[(cy, cx)]
                comp.append((cy, cx, d, g))
                for dy in (-1, 0, 1):
                    for dx in (-1, 0, 1):
                        if dy == 0 and dx == 0:
                            continue
                        nb = (cy + dy, cx + dx)
                        if nb in unvisited:
                            unvisited.remove(nb)
                            queue.append(nb)
            if len(comp) < MIN_RUN:
                continue
            med_d = float(np.median([item[2] for item in comp]))
            med_g = float(np.median([item[3] for item in comp]))
            mean_y = sum(item[0] for item in comp) / len(comp)
            mean_x = sum(item[1] for item in comp) / len(comp)
            ry, rx, rd, _ = min(
                comp,
                key=lambda it: (
                    abs(it[2] - med_d),
                    (it[0] - mean_y) ** 2 + (it[1] - mean_x) ** 2,
                    it[0],
                    it[1],
                ),
            )
            tx = rx + rd if horizontal_normal else rx
            ty = ry if horizontal_normal else ry + rd
            runs.append(
                {
                    "score": float(len(comp) * med_g),
                    "pair": tuple(sorted((parts[pa], parts[pb]))),
                    "finding": {
                        "severity": "review",
                        "code": "edge.boundary_offset",
                        "part": parts[pa],
                        "neighbor_part": parts[pb],
                        "xy": [int(rx), int(ry)],
                        "target_xy": [int(tx), int(ty)],
                        "distance": float(abs(rd)),
                        "length": int(len(comp)),
                        "message": (
                            f"Annotation boundary between '{parts[pa]}' and '{parts[pb]}' "
                            f"is offset by ~{abs(rd)}px from a nearby image edge over {len(comp)}px."
                        ),
                        "hint": (
                            f"Inspect boundary near ({rx}, {ry}) and align the seam between "
                            f"'{parts[pa]}' and '{parts[pb]}' toward ({tx}, {ty}) if intended."
                        ),
                    },
                }
            )
    return runs


def edge_reviews(rgba: np.ndarray, owners: np.ndarray, parts: Sequence[str]) -> list[dict[str, Any]]:
    """Return advisory findings for internal ownership boundaries offset from image edges."""
    rgba_arr, owners_arr, part_names = _validate_inputs(rgba, owners, parts)
    h, w = owners_arr.shape
    if h < 3 or w < 3:
        return []

    alpha = rgba_arr[..., 3] >= ALPHA_MIN
    runs = _collect_axis_runs(rgba_arr, alpha, owners_arr, part_names, horizontal_normal=True)
    runs.extend(_collect_axis_runs(rgba_arr, alpha, owners_arr, part_names, horizontal_normal=False))
    runs.sort(
        key=lambda r: (
            -r["score"],
            r["finding"]["xy"][1],
            r["finding"]["xy"][0],
            r["finding"]["part"],
            r["finding"]["neighbor_part"],
        )
    )

    selected: list[dict[str, Any]] = []
    pair_counts: dict[tuple[str, str], int] = {}
    for item in runs:
        pair = item["pair"]
        if pair_counts.get(pair, 0) >= MAX_PER_PAIR:
            continue
        pair_counts[pair] = pair_counts.get(pair, 0) + 1
        selected.append(item["finding"])
        if len(selected) >= MAX_FINDINGS:
            break
    return selected
