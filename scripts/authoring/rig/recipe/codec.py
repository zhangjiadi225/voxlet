"""Binary motion field and tile-deduplicated overlay encoder for `.vxrig`."""

from __future__ import annotations

import itertools
import warnings
from typing import Any, Callable, Sequence

import numpy as np

from .params import MAX_AXIS_SAMPLES
from .params import box as _validate_box
from .params import f32_number as _f32_number

HEADER_LEN = 12
MAX_FILE_BYTES = 512 * 1024 * 1024
MAX_FIELDS = 4096
MAX_OVERLAYS = 4096
MAX_OVERLAY_EVAL_PIXELS = 256 * 1024 * 1024
TILE_DIM = 8
TILE_BYTES = TILE_DIM * TILE_DIM * 4
ZERO_TILE = b"\x00" * TILE_BYTES


def _div_ceil(a: int, b: int) -> int:
    return (a + b - 1) // b


def _grid_size(w: int, h: int, step: int) -> tuple[int, int]:
    return _div_ceil(w - 1, step) + 1, _div_ceil(h - 1, step) + 1


def _axis_strides(knot_lists: Sequence[Sequence[float]]) -> list[int]:
    strides = [1] * len(knot_lists)
    for i in range(len(knot_lists) - 2, -1, -1):
        strides[i] = strides[i + 1] * len(knot_lists[i + 1])
    return strides


def _find_fold(
    packed: np.ndarray,
    rect: tuple[int, int, int, int],
    region_dims: tuple[int, int],
    step: int,
) -> tuple[int, int, float] | None:
    """Scan padded cells in bounded row strips for negative bilinear Jacobian det.

    On a cell with normalized displacement (u, v) = (dx, dy) / step, the map
    (s, t) -> (s + u(s, t), t + v(s, t)) has dS/ds, dT/ds affine in t and
    dS/dt, dT/dt affine in s, so det(J) is bilinear in (s, t). Its minimum over
    the valid domain [0, s_max] x [0, t_max] (<= 1 on the last partial cell)
    is therefore attained at one of the four corners of that sub-rectangle.
    """
    ix0, iy0, nx, ny = rect
    rw, rh = region_dims
    grid_w, grid_h = _grid_size(rw, rh, step)
    if grid_w < 2 or grid_h < 2:
        return None

    pad_l = 1 if ix0 > 0 else 0
    pad_r = 1 if ix0 + nx < grid_w else 0
    pad_t = 1 if iy0 > 0 else 0
    pad_b = 1 if iy0 + ny < grid_h else 0
    pw, ph = nx + pad_l + pad_r, ny + pad_t + pad_b
    if pw < 2 or ph < 2:
        return None

    gx0, gy0 = ix0 - pad_l, iy0 - pad_t
    s_max = np.float32(((rw - 1) - (grid_w - 2) * step) / step)
    t_max = np.float32(((rh - 1) - (grid_h - 2) * step) / step)
    has_last_col = (gx0 + pw == grid_w) and s_max < np.float32(1.0)
    has_last_row = (gy0 + ph == grid_h) and t_max < np.float32(1.0)

    scale = np.float32(1.0 / (256.0 * step))
    one = np.float32(1.0)
    strip = max(1, (1 << 18) // pw)
    best: tuple[int, int, float] | None = None

    for r0 in range(0, ph - 1, strip):
        r1 = min(ph - 1, r0 + strip)
        rows = r1 - r0 + 1
        u = np.zeros((rows, pw), dtype=np.float32)
        v = np.zeros((rows, pw), dtype=np.float32)
        src_r0, src_r1 = max(r0, pad_t), min(r1 + 1, pad_t + ny)
        if src_r0 < src_r1:
            dst_s = slice(src_r0 - r0, src_r1 - r0)
            src_s = slice(src_r0 - pad_t, src_r1 - pad_t)
            u[dst_s, pad_l : pad_l + nx] = packed[src_s, :, 0].astype(np.float32) * scale
            v[dst_s, pad_l : pad_l + nx] = packed[src_s, :, 1].astype(np.float32) * scale

        du_top, dv_top = u[:-1, 1:] - u[:-1, :-1], v[:-1, 1:] - v[:-1, :-1]
        du_bot, dv_bot = u[1:, 1:] - u[1:, :-1], v[1:, 1:] - v[1:, :-1]
        du_left, dv_left = u[1:, :-1] - u[:-1, :-1], v[1:, :-1] - v[:-1, :-1]
        du_right, dv_right = u[1:, 1:] - u[:-1, 1:], v[1:, 1:] - v[:-1, 1:]
        if has_last_col:
            du_right[:, -1] = (one - s_max) * du_left[:, -1] + s_max * du_right[:, -1]
            dv_right[:, -1] = (one - s_max) * dv_left[:, -1] + s_max * dv_right[:, -1]
        if has_last_row and r1 == ph - 1:
            du_bot[-1, :] = (one - t_max) * du_top[-1, :] + t_max * du_bot[-1, :]
            dv_bot[-1, :] = (one - t_max) * dv_top[-1, :] + t_max * dv_bot[-1, :]

        min_det = np.minimum(
            np.minimum(
                (one + du_top) * (one + dv_left) - du_left * dv_top,
                (one + du_top) * (one + dv_right) - du_right * dv_top,
            ),
            np.minimum(
                (one + du_bot) * (one + dv_left) - du_left * dv_bot,
                (one + du_bot) * (one + dv_right) - du_right * dv_bot,
            ),
        )
        r, c = divmod(int(np.argmin(min_det)), pw - 1)
        det = float(min_det[r, c])
        if det <= 0.0 and (best is None or det < best[2]):
            best = (gx0 + c, gy0 + r0 + r, det)

    return best


def _validate_axes(
    axes: Sequence[tuple[str, Sequence[float]]],
    channels: dict[str, list[float]],
    context: str,
) -> tuple[list[tuple[str, list[float]]], int]:
    if isinstance(axes, (str, bytes)) or not isinstance(axes, Sequence) or not (1 <= len(axes) <= 3):
        raise ValueError(f"{context}: axes length must be 1..3")

    seen: set[str] = set()
    normalized: list[tuple[str, list[float]]] = []
    sample_count = 1

    for axis_idx, item in enumerate(axes):
        if isinstance(item, (str, bytes)) or not isinstance(item, Sequence) or len(item) != 2:
            raise ValueError(f"{context}: axis {axis_idx} must be (channel, knots)")
        ch, raw_knots = item
        if not isinstance(ch, str) or ch not in channels:
            raise ValueError(f"{context}: unknown channel {ch!r}")
        if ch in seen:
            raise ValueError(f"{context}: duplicate axis channel {ch!r}")
        seen.add(ch)

        if isinstance(raw_knots, (str, bytes)) or not isinstance(raw_knots, Sequence) or len(raw_knots) < 2:
            raise ValueError(f"{context}: axis {ch!r} needs at least 2 knots")

        knots: list[float] = []
        prev_f32: float | None = None
        first_f32: float = 0.0
        has_zero = False
        for i, raw_k in enumerate(raw_knots):
            k = _f32_number(raw_k, f"{context}: axis {ch!r} knot {i}")
            k32 = float(np.float32(k))
            if prev_f32 is not None and prev_f32 >= k32:
                raise ValueError(f"{context}: axis {ch!r} knots must be strictly increasing in float32")
            if i == 0:
                first_f32 = k32
            if k32 == 0.0:
                has_zero = True
            prev_f32 = k32
            knots.append(k)

        if not has_zero:
            raise ValueError(f"{context}: axis {ch!r} knots must include 0.0")
        lo, hi = channels[ch]
        lo_f32 = float(np.float32(_f32_number(lo, f"{context}: channel {ch!r} lo")))
        hi_f32 = float(np.float32(_f32_number(hi, f"{context}: channel {ch!r} hi")))
        if first_f32 != lo_f32 or prev_f32 != hi_f32:
            raise ValueError(f"{context}: axis {ch!r} knots [{knots[0]}, {knots[-1]}] must span [{lo}, {hi}]")

        sample_count *= len(knots)
        if sample_count > MAX_AXIS_SAMPLES:
            raise ValueError(f"{context}: axis sample count {sample_count} exceeds limit {MAX_AXIS_SAMPLES}")
        normalized.append((ch, knots))

    return normalized, sample_count


class Writer:
    """In-memory encoder collecting `.vxrig` fields, overlays, and motion payload."""

    def __init__(
        self,
        rgba: np.ndarray,
        owner: np.ndarray,
        parts: Sequence[str],
        channels: dict[str, Sequence[float]],
        local: Sequence[int],
        step: int,
    ) -> None:
        if not isinstance(rgba, np.ndarray) or rgba.dtype != np.uint8 or rgba.ndim != 3 or rgba.shape[2] != 4:
            raise ValueError("rgba must be a uint8 ndarray of shape (H, W, 4)")
        height, width = int(rgba.shape[0]), int(rgba.shape[1])
        if not isinstance(owner, np.ndarray) or owner.dtype != np.uint16 or owner.shape != (height, width):
            raise ValueError(f"owner must be a uint16 ndarray of shape ({height}, {width})")
        if isinstance(step, bool) or not isinstance(step, int) or step < 1:
            raise ValueError(f"step must be a positive integer, got {step!r}")

        base_end = width * height * 6
        if HEADER_LEN + base_end > MAX_FILE_BYTES:
            raise ValueError(f"base payload {base_end} exceeds file budget {MAX_FILE_BYTES}")

        rgba_view = rgba.view()
        rgba_view.setflags(write=False)
        owner_view = owner.view()
        owner_view.setflags(write=False)

        lx, ly, lw, lh = (int(v) for v in local)
        self.rgba = rgba_view
        self.owner = owner_view
        self.ids = {name: idx for idx, name in enumerate(parts[1:], start=1)}
        self.channels = {ch: [float(b[0]), float(b[1])] for ch, b in channels.items()}
        self.local = [lx, ly, lw, lh]
        self.step = step
        self.width = width
        self.height = height

        self.fields: list[dict[str, Any]] = []
        self.overlays: list[dict[str, Any]] = []
        self.payload = bytearray()

        self._base_end = base_end
        self._outer_grid = _grid_size(width, height, step)
        self._inner_grid = _grid_size(lw, lh, step)

    def _check_budget(self, extra_bytes: int, context: str) -> None:
        if extra_bytes < 0 or self._base_end + len(self.payload) + extra_bytes + HEADER_LEN > MAX_FILE_BYTES:
            raise ValueError(f"{context}: payload exceeds {MAX_FILE_BYTES} byte budget")

    def field(
        self,
        local: bool,
        box: Sequence[int],
        axes: Sequence[tuple[str, Sequence[float]]],
        fn: Callable[..., tuple[np.ndarray, np.ndarray]],
    ) -> None:
        if not isinstance(local, bool):
            raise ValueError("field 'local' must be bool")
        if len(self.fields) >= MAX_FIELDS:
            raise ValueError(f"field count exceeds maximum {MAX_FIELDS}")

        ctx = f"field[{len(self.fields)}]"
        x0, y0, x1, y1 = _validate_box(box, self, local=local)
        norm_axes, sample_count = _validate_axes(axes, self.channels, ctx)

        if local:
            ox, oy, rw, rh = self.local
            grid_w, grid_h = self._inner_grid
        else:
            ox, oy, rw, rh = 0, 0, self.width, self.height
            grid_w, grid_h = self._outer_grid

        ix0 = (x0 - ox) // self.step
        iy0 = (y0 - oy) // self.step
        ix1_inc = min(grid_w - 1, _div_ceil(x1 - 1 - ox, self.step))
        iy1_inc = min(grid_h - 1, _div_ceil(y1 - 1 - oy, self.step))
        nx = ix1_inc - ix0 + 1
        ny = iy1_inc - iy0 + 1

        field_bytes = sample_count * nx * ny * 4
        self._check_budget(field_bytes, ctx)

        xs = np.minimum(ox + (ix0 + np.arange(nx, dtype=np.int64)) * self.step, ox + rw - 1).astype(
            np.float32
        )
        ys = np.minimum(oy + (iy0 + np.arange(ny, dtype=np.int64)) * self.step, oy + rh - 1).astype(
            np.float32
        )
        X, Y = np.meshgrid(xs, ys, indexing="xy")
        X.setflags(write=False)
        Y.setflags(write=False)

        base_payload_len = len(self.payload)
        offset = self._base_end + base_payload_len
        sample_bytes = nx * ny * 4
        packed = np.empty((ny, nx, 2), dtype="<i2")
        packed_view = memoryview(packed).cast("B")
        knot_lists = [knots for _, knots in norm_axes]
        strides = _axis_strides(knot_lists)
        axis_changed = [False] * len(norm_axes)
        fold_hit: tuple[str, int, int, float] | None = None

        try:
            for s_idx, idx_tuple in enumerate(itertools.product(*(range(len(k)) for k in knot_lists))):
                vals = tuple(knot_lists[a][i] for a, i in enumerate(idx_tuple))
                try:
                    with np.errstate(divide="raise", over="raise", invalid="raise"):
                        res = fn(X, Y, *vals)
                except FloatingPointError as exc:
                    raise ValueError(f"{ctx}: numerical error at {vals}: {exc}") from exc
                if not isinstance(res, (tuple, list)) or len(res) != 2:
                    raise ValueError(f"{ctx}: fn must return (dx, dy)")
                dx = np.asarray(res[0], dtype=np.float64)
                dy = np.asarray(res[1], dtype=np.float64)
                if dx.shape != X.shape or dy.shape != X.shape:
                    raise ValueError(f"{ctx}: fn returned shapes {dx.shape}, {dy.shape}, expected {X.shape}")
                if not (np.all(np.isfinite(dx)) and np.all(np.isfinite(dy))):
                    raise ValueError(f"{ctx}: non-finite displacement at {vals}")
                if all(v == 0.0 for v in vals) and (np.any(dx != 0.0) or np.any(dy != 0.0)):
                    raise ValueError(f"{ctx}: all-zero input must produce exact zero displacement")

                qx = np.rint(dx * 256.0)
                qy = np.rint(dy * 256.0)
                if qx.min() < -32768.0 or qx.max() > 32767.0 or qy.min() < -32768.0 or qy.max() > 32767.0:
                    raise ValueError(f"{ctx}: displacement out of i16*256 range at {vals}")

                packed[..., 0] = qx.astype("<i2")
                packed[..., 1] = qy.astype("<i2")

                if fold_hit is None:
                    if any(v != 0.0 for v in vals) and all(
                        v == 0.0 or idx_tuple[a] in (0, len(knot_lists[a]) - 1) for a, v in enumerate(vals)
                    ):
                        hit = _find_fold(packed, (ix0, iy0, nx, ny), (rw, rh), self.step)
                        if hit is not None:
                            active = ", ".join(
                                f"{norm_axes[a][0]}={v:g}" for a, v in enumerate(vals) if v != 0.0
                            )
                            fold_hit = (active, hit[0], hit[1], hit[2])

                if not all(axis_changed):
                    with memoryview(self.payload) as mv:
                        for a, i_a in enumerate(idx_tuple):
                            if not axis_changed[a] and i_a > 0:
                                prev_start = base_payload_len + (s_idx - strides[a]) * sample_bytes
                                axis_changed[a] = mv[prev_start : prev_start + sample_bytes] != packed_view

                self.payload.extend(packed_view)

            dead = [ch for (ch, _), changed in zip(norm_axes, axis_changed) if not changed]
            if dead:
                raise ValueError(f"{ctx}: dead axis with no effect on quantized data: {', '.join(dead)}")
        except Exception:
            del self.payload[base_payload_len:]
            raise

        self.fields.append(
            {
                "local": local,
                "rect": [ix0, iy0, nx, ny],
                "axes": [{"channel": ch, "knots": knots} for ch, knots in norm_axes],
                "offset": offset,
            }
        )
        if fold_hit is not None:
            active, gx, gy, det = fold_hit
            px = min(ox + gx * self.step, ox + rw - 1)
            py = min(oy + gy * self.step, oy + rh - 1)
            warnings.warn(
                f"{ctx}: fold detected at ({px}, {py}) (grid ({gx}, {gy}), det={det:.4f}) "
                f"for {active} (includes transparent areas; reduce amplitude or increase edge margin)",
                UserWarning,
                stacklevel=2,
            )

    def overlay(
        self,
        label: str,
        box: Sequence[int],
        axes: Sequence[tuple[str, Sequence[float]]],
        fn: Callable[..., np.ndarray | None],
    ) -> None:
        if not isinstance(label, str) or not label.strip():
            raise ValueError("overlay label must be a non-empty string")
        if len(self.overlays) >= MAX_OVERLAYS:
            raise ValueError(f"overlay count exceeds maximum {MAX_OVERLAYS}")

        ctx = f"overlay[{len(self.overlays)}:{label}]"
        x0, y0, x1, y1 = _validate_box(box, self, local=True)
        norm_axes, sample_count = _validate_axes(axes, self.channels, ctx)

        w, h = x1 - x0, y1 - y0
        if sample_count * w * h > MAX_OVERLAY_EVAL_PIXELS:
            raise ValueError(
                f"{ctx}: overlay evaluation pixels {sample_count * w * h} exceeds limit {MAX_OVERLAY_EVAL_PIXELS}"
            )

        tx_count = _div_ceil(w, TILE_DIM)
        ty_count = _div_ceil(h, TILE_DIM)
        pad_w = tx_count * TILE_DIM
        pad_h = ty_count * TILE_DIM

        table_bytes = sample_count * ty_count * tx_count * 4
        self._check_budget(table_bytes + TILE_BYTES, ctx)

        tile_map: dict[bytes, int] = {ZERO_TILE: 0}
        tiles_list: list[bytes] = [ZERO_TILE]
        table = np.zeros((sample_count, ty_count, tx_count), dtype="<u4")
        padded = np.zeros((pad_h, pad_w, 4), dtype=np.uint8) if (pad_h != h or pad_w != w) else None
        knot_lists = [knots for _, knots in norm_axes]
        strides = _axis_strides(knot_lists)
        axis_changed = [False] * len(norm_axes)

        for s_idx, idx_tuple in enumerate(itertools.product(*(range(len(k)) for k in knot_lists))):
            vals = tuple(knot_lists[a][i] for a, i in enumerate(idx_tuple))
            out = fn(*vals)
            if out is not None:
                arr = np.asarray(out)
                if arr.dtype != np.uint8:
                    raise ValueError(f"{ctx}: fn must return uint8 RGBA or None, got {arr.dtype}")
                if arr.shape != (h, w, 4):
                    raise ValueError(f"{ctx}: fn returned shape {arr.shape}, expected {(h, w, 4)}")
                if np.any(arr[..., :3] > arr[..., 3:4]):
                    raise ValueError(f"{ctx}: non-premultiplied RGBA (RGB > A) at {vals}")
                if all(v == 0.0 for v in vals) and np.any(arr != 0):
                    raise ValueError(f"{ctx}: all-zero input must be fully transparent")
                if np.any(arr):
                    if padded is not None:
                        padded[:h, :w, :] = arr
                        src = padded
                    else:
                        src = np.ascontiguousarray(arr)

                    blocks = src.reshape(ty_count, TILE_DIM, tx_count, TILE_DIM, 4).transpose(0, 2, 1, 3, 4)
                    nz_ty, nz_tx = np.nonzero(blocks.any(axis=(2, 3, 4)))
                    for ty, tx in zip(nz_ty.tolist(), nz_tx.tolist()):
                        key = blocks[ty, tx].tobytes()
                        tid = tile_map.get(key)
                        if tid is None:
                            tid = len(tiles_list)
                            self._check_budget(table_bytes + (tid + 1) * TILE_BYTES, ctx)
                            tile_map[key] = tid
                            tiles_list.append(key)
                        table[s_idx, ty, tx] = tid

            for a, i_a in enumerate(idx_tuple):
                if not axis_changed[a] and i_a > 0:
                    axis_changed[a] = not np.array_equal(table[s_idx], table[s_idx - strides[a]])

        dead = [ch for (ch, _), changed in zip(norm_axes, axis_changed) if not changed]
        if dead:
            raise ValueError(f"{ctx}: dead axis with no effect on quantized data: {', '.join(dead)}")

        table_offset = self._base_end + len(self.payload)
        self.payload.extend(memoryview(table).cast("B"))
        tiles_offset = self._base_end + len(self.payload)
        for tile_bytes in tiles_list:
            self.payload.extend(tile_bytes)

        self.overlays.append(
            {
                "label": label,
                "rect": [x0, y0, w, h],
                "axes": [{"channel": ch, "knots": knots} for ch, knots in norm_axes],
                "offset": table_offset,
                "tiles": tiles_offset,
                "tile_count": len(tiles_list),
            }
        )
