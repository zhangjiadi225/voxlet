"""In-memory 2D figure partitioner for recipe-based Voxlet rigs."""

from __future__ import annotations

import hashlib
import math
import os
import re
import stat
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image
from scipy import ndimage

from .params import integer, keys, number

_CURVE_TOL = 0.1
_MAX_DIM = 8192
_MAX_PIXELS = 16_777_216
_PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
_HASH_CHUNK_BYTES = 1 << 20
_MAX_GROW_PX = 256
_MAX_PARTS = 65535
_MAX_COORD = 1e6
_MAX_PATHS_PER_PART = 4096
_MAX_TOKENS_PER_PATH = 65536
_MAX_POLY_POINTS = 131_072

_CHANNEL_OPS: dict[str, tuple[int, int | None]] = {
    "r": (0, None),
    "g": (1, None),
    "b": (2, None),
    "a": (3, None),
    "br": (2, 0),
    "rg": (0, 1),
    "rb": (0, 2),
    "bg": (2, 1),
}
_FILTER_BOUNDS: dict[str, tuple[int, int]] = {
    f"{ch}_{op}": (0, 255) if rhs is None else (-255, 255)
    for ch, (_, rhs) in _CHANNEL_OPS.items()
    for op in ("min", "max")
}
_SVG_CMDS = frozenset("MLQCZ")
_SVG_SEP_CHARS = frozenset(" \t\r\n,")
_SVG_TOKEN_RE = re.compile(r"[MLQCZ]|[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?")


def _sample_quad_bezier(
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    tol: float,
) -> list[tuple[float, float]]:
    err = math.hypot(p0[0] - 2.0 * p1[0] + p2[0], p0[1] - 2.0 * p1[1] + p2[1])
    steps = max(1, min(256, int(math.ceil(math.sqrt(err / (4.0 * tol))))))
    out: list[tuple[float, float]] = []
    for i in range(1, steps + 1):
        t = i / steps
        mt = 1.0 - t
        out.append(
            (
                mt * mt * p0[0] + 2.0 * mt * t * p1[0] + t * t * p2[0],
                mt * mt * p0[1] + 2.0 * mt * t * p1[1] + t * t * p2[1],
            )
        )
    return out


def _sample_cubic_bezier(
    p0: tuple[float, float],
    p1: tuple[float, float],
    p2: tuple[float, float],
    p3: tuple[float, float],
    tol: float,
) -> list[tuple[float, float]]:
    d1 = math.hypot(p0[0] - 2.0 * p1[0] + p2[0], p0[1] - 2.0 * p1[1] + p2[1])
    d2 = math.hypot(p1[0] - 2.0 * p2[0] + p3[0], p1[1] - 2.0 * p2[1] + p3[1])
    steps = max(1, min(512, int(math.ceil(math.sqrt(0.75 * max(d1, d2) / tol)))))
    out: list[tuple[float, float]] = []
    for i in range(1, steps + 1):
        t = i / steps
        mt = 1.0 - t
        mt2, t2 = mt * mt, t * t
        out.append(
            (
                mt2 * mt * p0[0] + 3.0 * mt2 * t * p1[0] + 3.0 * mt * t2 * p2[0] + t2 * t * p3[0],
                mt2 * mt * p0[1] + 3.0 * mt2 * t * p1[1] + 3.0 * mt * t2 * p2[1] + t2 * t * p3[1],
            )
        )
    return out


def _tokenize_svg(path_str: str, context: str) -> list[str]:
    if not isinstance(path_str, str) or not path_str.strip():
        raise ValueError(f"{context}: empty or non-string SVG path")
    tokens: list[str] = []
    pos = 0
    for match in _SVG_TOKEN_RE.finditer(path_str):
        gap = path_str[pos : match.start()]
        if gap and any(ch not in _SVG_SEP_CHARS for ch in gap):
            raise ValueError(f"{context}: unsupported syntax near offset {pos}: {gap!r}")
        tokens.append(match.group(0))
        if len(tokens) > _MAX_TOKENS_PER_PATH:
            raise ValueError(f"{context}: SVG path exceeds token limit ({_MAX_TOKENS_PER_PATH})")
        pos = match.end()
    tail = path_str[pos:]
    if tail and any(ch not in _SVG_SEP_CHARS for ch in tail):
        raise ValueError(f"{context}: unsupported trailing syntax near offset {pos}: {tail!r}")
    return tokens


def _parse_svg_path(path_str: str, tol: float, context: str) -> list[list[tuple[float, float]]]:
    """Parse an absolute M/L/Q/C/Z SVG path into closed polylines."""
    tokens = _tokenize_svg(path_str, context)
    n, idx = len(tokens), 0
    cmd: str | None = None
    cur: tuple[float, float] | None = None
    start: tuple[float, float] | None = None
    subpaths: list[list[tuple[float, float]]] = []
    pts: list[tuple[float, float]] = []
    total_pts = 0

    def read_floats(count: int) -> list[float]:
        nonlocal idx
        if idx + count > n:
            raise ValueError(f"{context}: command {cmd!r} expected {count} coords, got {n - idx}")
        vals: list[float] = []
        for k in range(count):
            tok = tokens[idx + k]
            if tok in _SVG_CMDS:
                raise ValueError(f"{context}: unexpected command {tok!r} for {cmd!r}")
            val = float(tok)
            if not math.isfinite(val) or abs(val) > _MAX_COORD:
                raise ValueError(f"{context}: coordinate {tok!r} non-finite or > +/-{_MAX_COORD:g}")
            vals.append(val)
        idx += count
        return vals

    def append_pts(new_pts: list[tuple[float, float]]) -> None:
        nonlocal total_pts
        total_pts += len(new_pts)
        if total_pts > _MAX_POLY_POINTS:
            raise ValueError(f"{context}: expanded path exceeds point limit ({_MAX_POLY_POINTS})")
        pts.extend(new_pts)

    def finish_subpath() -> None:
        nonlocal pts
        if pts:
            if start is not None and pts[-1] != start:
                append_pts([start])
            if len(pts) >= 3:
                subpaths.append(pts)
            pts = []

    while idx < n:
        tok = tokens[idx]
        if tok in _SVG_CMDS:
            cmd = tok
            idx += 1
            if cmd == "Z":
                finish_subpath()
                cur, cmd = start, None
                continue
        elif cmd is None:
            raise ValueError(f"{context}: expected SVG command before {tok!r}")

        if cmd == "M":
            x, y = read_floats(2)
            finish_subpath()
            start = cur = (x, y)
            pts = []
            append_pts([cur])
            cmd = "L"
        elif cmd in ("L", "Q", "C"):
            if cur is None:
                raise ValueError(f"{context}: {cmd} command before M")
            if cmd == "L":
                x, y = read_floats(2)
                cur = (x, y)
                append_pts([cur])
            elif cmd == "Q":
                x1, y1, x2, y2 = read_floats(4)
                append_pts(_sample_quad_bezier(cur, (x1, y1), (x2, y2), tol))
                cur = (x2, y2)
            else:
                x1, y1, x2, y2, x3, y3 = read_floats(6)
                append_pts(_sample_cubic_bezier(cur, (x1, y1), (x2, y2), (x3, y3), tol))
                cur = (x3, y3)

    finish_subpath()
    if not subpaths:
        raise ValueError(f"{context}: SVG path produced no closed polygon")
    return subpaths


def _rasterize_polygon(
    pts: list[tuple[float, float]],
    height: int,
    width: int,
    out_mask: np.ndarray,
) -> None:
    """Scanline-fill a closed polygon aligned to integer pixel centers (x, y)."""
    if len(pts) < 3:
        return
    if pts[0] != pts[-1]:
        pts = pts + [pts[0]]

    ys_all = [p[1] for p in pts]
    y_min = max(0, math.ceil(min(ys_all)))
    y_max = min(height - 1, math.ceil(max(ys_all)) - 1)
    if y_min > y_max:
        return

    buckets: list[list[float]] = [[] for _ in range(y_max - y_min + 1)]
    for i in range(len(pts) - 1):
        x0, y0 = pts[i]
        x1, y1 = pts[i + 1]
        if y0 == y1:
            continue
        if y0 > y1:
            x0, y0, x1, y1 = x1, y1, x0, y0
        ys = max(y_min, math.ceil(y0))
        ye = min(y_max, math.ceil(y1) - 1)
        if ys > ye:
            continue
        inv_slope = (x1 - x0) / (y1 - y0)
        for y in range(ys, ye + 1):
            buckets[y - y_min].append(x0 + (y - y0) * inv_slope)

    for row_idx, xs in enumerate(buckets):
        if len(xs) < 2:
            continue
        xs.sort()
        y = y_min + row_idx
        for j in range(0, len(xs) - 1, 2):
            xa = max(0, math.ceil(xs[j]))
            xb = min(width - 1, math.floor(xs[j + 1]))
            if xa <= xb:
                out_mask[y, xa : xb + 1] = True


def _rasterize_path_list(
    path_list: list[str],
    height: int,
    width: int,
    tol: float,
    context: str,
) -> np.ndarray:
    mask = np.zeros((height, width), dtype=bool)
    for idx, pstr in enumerate(path_list):
        for poly in _parse_svg_path(pstr, tol=tol, context=f"{context}[{idx}]"):
            _rasterize_polygon(poly, height, width, mask)
    return mask


def rasterize_paths_in_box(
    raw: Any,
    height: int,
    width: int,
    box: tuple[int, int, int, int],
    ctx: str,
) -> np.ndarray:
    paths = _validate_str_list(raw, ctx, non_empty=True)
    x0, y0, x1, y1 = box
    mask = _rasterize_path_list(paths, height, width, _CURVE_TOL, ctx)[y0:y1, x0:x1]
    if not mask.any():
        raise ValueError(f"{ctx} covers no pixels inside box {box}")
    return mask


def _apply_color_filter(
    base_mask: np.ndarray,
    flt: dict[str, int],
    rgba: np.ndarray,
) -> np.ndarray:
    """Apply integer closed-interval color filter (AND over all keys) within base_mask."""
    if not flt or not base_mask.any():
        return base_mask
    ys, xs = np.nonzero(base_mask)
    y0, y1 = int(ys.min()), int(ys.max()) + 1
    x0, x1 = int(xs.min()), int(xs.max()) + 1

    sub = base_mask[y0:y1, x0:x1].copy()
    rgba_sub = rgba[y0:y1, x0:x1]
    for key, bound in flt.items():
        ch_name, op = key.split("_", 1)
        lhs, rhs = _CHANNEL_OPS[ch_name]
        arr = rgba_sub[:, :, lhs].astype(np.int16)
        if rhs is not None:
            arr = arr - rgba_sub[:, :, rhs].astype(np.int16)
        sub &= (arr >= bound) if op == "min" else (arr <= bound)

    out = np.zeros_like(base_mask)
    out[y0:y1, x0:x1] = sub
    return out


def _check_keys(
    obj: dict[str, Any],
    required: tuple[str, ...],
    optional: Any,
    ctx: str,
) -> None:
    try:
        keys(obj, required, optional)
    except ValueError as exc:
        raise ValueError(f"{ctx}: {exc}") from None


def _load_source_rgba(
    assets_dir: Path,
    size: Any,
    used_paths: list[Path],
) -> tuple[str, int, int, np.ndarray]:
    if not isinstance(size, (list, tuple)) or len(size) != 2:
        raise ValueError("size must be a [width, height] pair")
    exp_w = integer(size[0], "size[0]", lo=1, hi=_MAX_DIM)
    exp_h = integer(size[1], "size[1]", lo=1, hi=_MAX_DIM)
    if exp_w * exp_h > _MAX_PIXELS:
        raise ValueError(f"image dimensions {exp_w}x{exp_h} exceed pixel limit {_MAX_PIXELS}")

    base_dir = Path(assets_dir).resolve(strict=True)
    if not base_dir.is_dir():
        raise ValueError(f"assets_dir is not a directory: {assets_dir}")

    src_path = base_dir / "source.png"
    src_resolved = src_path.resolve(strict=True)
    if src_resolved == base_dir or not src_resolved.is_relative_to(base_dir):
        raise ValueError(f"source image escapes assets_dir: {src_path}")

    with src_resolved.open("rb") as fh:
        st = os.fstat(fh.fileno())
        if not stat.S_ISREG(st.st_mode):
            raise ValueError(f"source image is not a regular file: {src_resolved}")
        header = fh.read(len(_PNG_SIGNATURE))
        if header != _PNG_SIGNATURE:
            raise ValueError(f"{src_resolved}: expected PNG format (invalid PNG signature)")
        digest = hashlib.sha256(header)
        for chunk in iter(lambda: fh.read(_HASH_CHUNK_BYTES), b""):
            digest.update(chunk)
        asset_sha256 = digest.hexdigest()

        fh.seek(0)
        with Image.open(fh) as im:
            if im.format != "PNG":
                raise ValueError(f"{src_resolved}: expected PNG format, got {im.format!r}")
            if im.mode != "RGBA":
                raise ValueError(f"{src_resolved}: expected RGBA mode, got {im.mode!r}")
            if im.size != (exp_w, exp_h):
                raise ValueError(f"{src_resolved}: expected size {(exp_w, exp_h)}, got {im.size}")
            rgba = np.array(im, dtype=np.uint8, copy=True)

    used_paths.append(src_resolved)
    rgba[rgba[:, :, 3] == 0, :3] = 0
    return asset_sha256, exp_w, exp_h, rgba


def _validate_str_list(value: Any, ctx: str, *, non_empty: bool) -> list[str]:
    if not isinstance(value, list) or (non_empty and not value):
        raise ValueError(f"{ctx} must be a {'non-empty ' if non_empty else ''}list of strings")
    if len(value) > _MAX_PATHS_PER_PART:
        raise ValueError(f"{ctx} exceeds path limit ({_MAX_PATHS_PER_PART})")
    for i, item in enumerate(value):
        if not isinstance(item, str):
            raise ValueError(f"{ctx}[{i}] must be a string")
    return value


def _validate_filter(raw_flt: Any, ctx: str) -> dict[str, int]:
    if not isinstance(raw_flt, dict):
        raise ValueError(f"{ctx}: filter must be an object")
    _check_keys(raw_flt, (), _FILTER_BOUNDS.keys(), f"{ctx}.filter")
    flt = {
        fk: integer(fv, f"{ctx}.filter.{fk}", lo=_FILTER_BOUNDS[fk][0], hi=_FILTER_BOUNDS[fk][1])
        for fk, fv in raw_flt.items()
    }
    for ch in _CHANNEL_OPS:
        lo_k, hi_k = f"{ch}_min", f"{ch}_max"
        if lo_k in flt and hi_k in flt and flt[lo_k] > flt[hi_k]:
            raise ValueError(f"{ctx}.filter: {lo_k} ({flt[lo_k]}) must be <= {hi_k} ({flt[hi_k]})")
    return flt


def _validate_parts(part_docs: Any) -> list[dict[str, Any]]:
    if not isinstance(part_docs, list) or not part_docs:
        raise ValueError("parts must be a non-empty list")
    if len(part_docs) > _MAX_PARTS:
        raise ValueError(f"too many parts ({len(part_docs)}) for uint16 owner map")

    validated: list[dict[str, Any]] = []
    seen_ids: set[str] = set()
    for idx, part in enumerate(part_docs):
        ctx = f"parts[{idx}]"
        if not isinstance(part, dict):
            raise ValueError(f"{ctx}: part entry must be an object")
        raw_id = part.get("id")
        key_ctx = f"{ctx} ({raw_id})" if isinstance(raw_id, str) and raw_id.strip() else ctx
        _check_keys(part, ("id", "z", "paths"), ("holes", "filter", "grow_px", "seed"), key_ctx)

        pid = part["id"]
        if not isinstance(pid, str) or not pid.strip():
            raise ValueError(f"{ctx}: invalid id {pid!r} (must be a non-empty string)")
        if pid in seen_ids:
            raise ValueError(f"{ctx}: duplicate part id {pid!r}")
        seen_ids.add(pid)

        pctx = f"{ctx} ({pid})"
        seed = part.get("seed", True)
        if not isinstance(seed, bool):
            raise ValueError(f"{pctx}: seed must be a boolean")

        validated.append(
            {
                "ctx": pctx,
                "id": pid,
                "z": number(part["z"], f"{pctx}.z"),
                "paths": _validate_str_list(part["paths"], f"{pctx}.paths", non_empty=True),
                "holes": (
                    _validate_str_list(part["holes"], f"{pctx}.holes", non_empty=False)
                    if "holes" in part
                    else None
                ),
                "filter": _validate_filter(part["filter"], pctx) if "filter" in part else None,
                "grow_px": (
                    integer(part["grow_px"], f"{pctx}.grow_px", lo=0, hi=_MAX_GROW_PX)
                    if "grow_px" in part
                    else 0
                ),
                "seed": seed,
            }
        )

    validated.sort(key=lambda p: (p["z"], p["id"]))
    return validated


def partition(
    assets_dir: Path,
    part_docs: list[dict[str, Any]],
    size: list[int] | tuple[int, int],
    used_paths: list[Path],
) -> tuple[str, int, int, list[str], bytes, bytes]:
    """Partition assets_dir/source.png into part ownerships in memory."""
    asset_sha256, width, height, rgba = _load_source_rgba(assets_dir, size, used_paths)
    parts = _validate_parts(part_docs)

    fg_mask = rgba[:, :, 3] > 0
    owner = np.zeros((height, width), dtype=np.uint16)
    excluded_seed_indices: list[int] = []

    for idx0, part in enumerate(parts):
        index = idx0 + 1
        pid, z_val, pctx = part["id"], part["z"], part["ctx"]
        if not part["seed"]:
            excluded_seed_indices.append(index)

        mask = _rasterize_path_list(part["paths"], height, width, _CURVE_TOL, f"{pctx}.paths")
        if part["holes"]:
            mask &= ~_rasterize_path_list(part["holes"], height, width, _CURVE_TOL, f"{pctx}.holes")
        if part["filter"]:
            mask = _apply_color_filter(mask, part["filter"], rgba)

        grow_px = part["grow_px"]
        if grow_px > 0 and mask.any():
            ys, xs = np.nonzero(mask)
            y0, y1 = max(0, int(ys.min()) - grow_px), min(height, int(ys.max()) + grow_px + 1)
            x0, x1 = max(0, int(xs.min()) - grow_px), min(width, int(xs.max()) + grow_px + 1)
            mask[y0:y1, x0:x1] = ndimage.distance_transform_edt(~mask[y0:y1, x0:x1]) <= grow_px

        shape_mask = mask & fg_mask
        prev_vals = owner[shape_mask]
        prev_nz = prev_vals[prev_vals > 0]
        if prev_nz.size > 0:
            for p_idx in np.unique(prev_nz).tolist():
                prev_part = parts[int(p_idx) - 1]
                if prev_part["z"] == z_val:
                    raise ValueError(f"same-z overlap at z={z_val}: {prev_part['id']!r} and {pid!r}")
        owner[shape_mask] = index

    uncovered_mask = fg_mask & (owner == 0)
    if uncovered_mask.any():
        if excluded_seed_indices:
            excluded_arr = np.array(excluded_seed_indices, dtype=owner.dtype)
            eligible_seeds = (owner > 0) & ~np.isin(owner, excluded_arr)
        else:
            eligible_seeds = owner > 0
        if not eligible_seeds.any():
            raise ValueError("no eligible fallback seed pixels available for uncovered foreground")
        indices = ndimage.distance_transform_edt(
            ~eligible_seeds,
            return_distances=False,
            return_indices=True,
        )
        uy, ux = np.nonzero(uncovered_mask)
        owner[uy, ux] = owner[indices[0, uy, ux], indices[1, uy, ux]]

    if not np.array_equal(owner > 0, fg_mask):
        raise ValueError("ownership invariant violated: (owner > 0) != (alpha > 0)")

    counts = np.bincount(owner.ravel(), minlength=len(parts) + 1)
    empty_parts = [parts[i - 1]["id"] for i in range(1, len(parts) + 1) if counts[i] == 0]
    if empty_parts:
        raise ValueError(f"empty visible part(s): {empty_parts}")

    parts_list = [""] + [p["id"] for p in parts]
    rgba_bytes = np.ascontiguousarray(rgba, dtype=np.uint8).tobytes()
    owners_bytes = np.ascontiguousarray(owner, dtype="<u2").tobytes()
    return asset_sha256, width, height, parts_list, rgba_bytes, owners_bytes
