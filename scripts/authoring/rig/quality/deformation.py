"""Jacobian deformation and fold analysis for Voxlet particle rigs."""

from __future__ import annotations

import math
from collections.abc import Sequence
from typing import Any

import numpy as np

from .bilinear import active_cells, corner_dets

LOW_DET_THRESHOLD = 0.25
MAX_DET_THRESHOLD = 2.0
_CORNER_OFFSETS = ((0, 0), (1, 0), (0, 1), (1, 1))

_DET_INTERPRETATION = (
    "Reverse-sampling Jacobian det(I + grad D): "
    "<= 0 folds; 0 < det < 0.25 indicates potential local stretching risk; "
    "> 2.0 indicates potential local compression risk (may include low-alpha edges)."
)

_HINTS = {
    "fold": (
        "Reduce displacement amplitude or smooth neighboring grid vertices for "
        "the contributing channels so det(I + grad D) stays above 0."
    ),
    "low": (
        "Reduce local stretch (reverse-sampling det < 0.25) or soften field falloff "
        "for the contributing channels so det(I + grad D) stays at or above 0.25."
    ),
    "over_limit": (
        "Reduce local compression (reverse-sampling det > 2.0) or widen the transition "
        "zone for the contributing channels so det(I + grad D) stays at or below 2.0."
    ),
}

_CODES = {
    "fold": ("error", "deformation.fold"),
    "low": ("review", "deformation.low_det"),
    "over_limit": ("review", "deformation.over_limit"),
}


def _grid_axis(origin: int, span: int, step: int, limit: int) -> np.ndarray:
    """Build clamped pixel coordinates for a step-grid axis."""
    if span <= 0 or limit <= 0:
        return np.empty(0, dtype=np.int32)
    count = 1 if span == 1 else (span - 1 + step - 1) // step + 1
    coords = np.minimum(origin + np.arange(count, dtype=np.int32) * step, origin + span - 1)
    return np.clip(coords, 0, limit - 1)


def _build_layer(
    rgba: np.ndarray,
    ox: int,
    oy: int,
    sw: int,
    sh: int,
    step: int,
    w: int,
    h: int,
) -> tuple[np.ndarray, np.ndarray, np.ndarray | None, int]:
    """Precompute vertex pixel coordinates and active-cell mask for one layer."""
    xs = _grid_axis(ox, sw, step, w)
    ys = _grid_axis(oy, sh, step, h)
    if xs.size < 2 or ys.size < 2:
        return xs, ys, None, 0
    cell_mask = active_cells(rgba[..., 3], xs, ys)
    active = int(np.count_nonzero(cell_mask))
    return xs, ys, (cell_mask if active > 0 else None), active


def _cell_anchor(
    rgba: np.ndarray,
    owners: np.ndarray,
    parts: Sequence[str],
    xs: np.ndarray,
    ys: np.ndarray,
    gx: int,
    gy: int,
) -> tuple[list[int], list[int], int, str]:
    """Pick an aligned (xy, cell_xy, alpha, part) from corners or interior pixels."""
    x0, x1 = int(xs[gx]), int(xs[gx + 1])
    y0, y1 = int(ys[gy]), int(ys[gy + 1])
    cell_xy = [x0, y0]
    n_parts = len(parts)
    fallback: tuple[list[int], int] | None = None
    for px, py in ((x0, y0), (x1, y0), (x0, y1), (x1, y1)):
        alpha = int(rgba[py, px, 3])
        if alpha <= 0:
            continue
        pid = int(owners[py, px])
        if 0 < pid < n_parts and parts[pid]:
            return [px, py], cell_xy, alpha, str(parts[pid])
        if fallback is None:
            fallback = ([px, py], alpha)

    sub_a = rgba[y0 : y1 + 1, x0 : x1 + 1, 3]
    vis_y, vis_x = np.nonzero(sub_a > 0)
    if vis_y.size > 0:
        sub_o = owners[y0 : y1 + 1, x0 : x1 + 1]
        for iy, ix in zip(vis_y.tolist(), vis_x.tolist()):
            pid = int(sub_o[iy, ix])
            if 0 < pid < n_parts and parts[pid]:
                return [x0 + ix, y0 + iy], cell_xy, int(sub_a[iy, ix]), str(parts[pid])
        if fallback is None:
            iy, ix = int(vis_y[0]), int(vis_x[0])
            fallback = ([x0 + ix, y0 + iy], int(sub_a[iy, ix]))
    if fallback is not None:
        return fallback[0], cell_xy, fallback[1], ""
    return cell_xy, cell_xy, int(rgba[y0, x0, 3]), ""


def _nonzero_controls(controls: dict[str, Any]) -> dict[str, float]:
    """Return sorted non-zero control values as JSON-safe floats."""
    out: dict[str, float] = {}
    for name in sorted(controls):
        val = float(controls[name])
        if not math.isfinite(val):
            raise ValueError(f"non-finite control value for {name!r}")
        if val != 0.0:
            out[str(name)] = val
    return out


def _record_issue(
    groups: dict[tuple[str, str, str, int | None], dict[str, Any]],
    clip_name: str,
    layer_name: str,
    kind: str,
    frame_idx: int,
    det_val: float,
    cells: int,
    gx: int,
    gy: int,
    u: float,
    v: float,
    xs: np.ndarray,
    ys: np.ndarray,
    rgba: np.ndarray,
    owners: np.ndarray,
    parts: Sequence[str],
    fields: Any,
    controls: dict[str, Any],
    is_local: bool,
) -> None:
    """Merge a frame-level deformation issue into its compact group record."""
    contribs = fields.contributors(controls, is_local, gx, gy, u, v)
    dom_field = int(contribs[0]["field"]) if contribs else None
    key = (clip_name, layer_name, kind, dom_field)
    grp = groups.get(key)
    if grp is None:
        xy, cell_xy, alpha, part = _cell_anchor(rgba, owners, parts, xs, ys, gx, gy)
        groups[key] = {
            "clip": clip_name,
            "layer": layer_name,
            "kind": kind,
            "dom_field": dom_field,
            "first_frame": frame_idx,
            "last_frame": frame_idx,
            "frame_count": 1,
            "worst_frame": frame_idx,
            "worst_controls": _nonzero_controls(controls),
            "worst_det": det_val,
            "worst_cells": cells,
            "max_cells": cells,
            "xy": xy,
            "cell_xy": cell_xy,
            "sample_uv": [round(u, 6), round(v, 6)],
            "alpha": alpha,
            "part": part,
            "contributors": contribs,
        }
        return

    grp["last_frame"] = frame_idx
    grp["frame_count"] += 1
    if cells > grp["max_cells"]:
        grp["max_cells"] = cells
    is_worse = det_val > grp["worst_det"] if kind == "over_limit" else det_val < grp["worst_det"]
    if is_worse:
        xy, cell_xy, alpha, part = _cell_anchor(rgba, owners, parts, xs, ys, gx, gy)
        grp.update(
            {
                "worst_frame": frame_idx,
                "worst_controls": _nonzero_controls(controls),
                "worst_det": det_val,
                "worst_cells": cells,
                "xy": xy,
                "cell_xy": cell_xy,
                "sample_uv": [round(u, 6), round(v, 6)],
                "alpha": alpha,
                "part": part,
                "contributors": contribs,
            }
        )


def _finalize_findings(
    groups: dict[tuple[str, str, str, int | None], dict[str, Any]],
) -> list[dict[str, Any]]:
    """Build compact, JSON-safe finding dicts from merged issue groups."""
    findings: list[dict[str, Any]] = []
    for grp in groups.values():
        kind = grp["kind"]
        severity, code = _CODES[kind]
        contribs = grp["contributors"]
        if contribs:
            ch_desc = "+".join(sorted(contribs[0]["channels"])) or "none"
            driver = f"field {grp['dom_field']} ({ch_desc})"
        else:
            driver = "none"
        frame_span = (
            f"frame {grp['first_frame']}"
            if grp["first_frame"] == grp["last_frame"]
            else f"{grp['frame_count']} frames within {grp['first_frame']}..{grp['last_frame']}"
        )
        finding: dict[str, Any] = {
            "severity": severity,
            "code": code,
            "message": (
                f"{grp['clip']} ({grp['layer']}): {kind} on {frame_span}, "
                f"worst det={grp['worst_det']:.4f} ({grp['worst_cells']} cells) "
                f"at frame {grp['worst_frame']} driven by {driver}"
            ),
            "hint": _HINTS[kind],
            "clip": grp["clip"],
            "layer": grp["layer"],
            "first_frame": grp["first_frame"],
            "last_frame": grp["last_frame"],
            "worst_frame": grp["worst_frame"],
            "worst_controls": grp["worst_controls"],
            "frame_count": grp["frame_count"],
            "xy": grp["xy"],
            "cell_xy": grp["cell_xy"],
            "sample_uv": grp["sample_uv"],
            "alpha": grp["alpha"],
            "det": round(grp["worst_det"], 6),
            "cells": grp["worst_cells"],
            "max_cells": grp["max_cells"],
            "contributors": contribs,
        }
        if grp["part"]:
            finding["part"] = grp["part"]
        findings.append(finding)
    return findings


def analyze_deformation(
    spec: dict[str, Any],
    rgba: np.ndarray,
    owners: np.ndarray,
    fields: Any,
    clips: Sequence[tuple[str, Sequence[dict[str, Any]]]],
) -> dict[str, Any]:
    """Evaluate Jacobian deformation and fold metrics across sampled clips."""
    w, h = int(spec["size"][0]), int(spec["size"][1])
    step = int(spec["step"])
    if w <= 0 or h <= 0 or step <= 0:
        raise ValueError("spec size and step must be positive integers")
    parts: Sequence[str] = spec.get("parts") or ()
    lx, ly, lw, lh = (int(v) for v in spec["local"])

    layers = (
        ("outer", False, *_build_layer(rgba, 0, 0, w, h, step, w, h)),
        ("local", True, *_build_layer(rgba, lx, ly, lw, lh, step, w, h)),
    )
    step_f = float(step)
    groups: dict[tuple[str, str, str, int | None], dict[str, Any]] = {}
    clip_reports: list[dict[str, Any]] = []
    tot_frames = tot_fold = tot_over = tot_low = 0

    for clip_name, frames in clips:
        name = str(clip_name)
        n_frames = len(frames)
        c_fold = c_over = c_low = 0
        layer_stats: dict[str, dict[str, Any]] = {
            lname: {
                "active_cells": active,
                "min_det": None,
                "max_det": None,
                "fold_frames": 0,
                "over_limit_frames": 0,
                "low_frames": 0,
            }
            for lname, _, _, _, _, active in layers
        }

        for frame_idx, controls in enumerate(frames):
            f_hits = {"fold": False, "over_limit": False, "low": False}
            for lname, is_local, xs, ys, cell_mask, _ in layers:
                if cell_mask is None:
                    continue
                disp = fields.evaluate(controls, is_local)
                expected_shape = (ys.size, xs.size, 2)
                if disp.shape != expected_shape:
                    raise ValueError(
                        f"{name} ({lname}) frame {frame_idx}: expected displacement shape "
                        f"{expected_shape}, got {disp.shape}"
                    )
                if not np.all(np.isfinite(disp)):
                    raise ValueError(f"{name} ({lname}) frame {frame_idx}: non-finite displacement")
                tl, tr, bl, br = corner_dets(disp, step, xs, ys)
                cell_min = np.minimum(tl, tr)
                np.minimum(cell_min, bl, out=cell_min)
                np.minimum(cell_min, br, out=cell_min)
                cell_max = np.maximum(tl, tr)
                np.maximum(cell_max, bl, out=cell_max)
                np.maximum(cell_max, br, out=cell_max)

                vmin = float(cell_min.min(where=cell_mask, initial=np.inf))
                vmax = float(cell_max.max(where=cell_mask, initial=-np.inf))
                if not (math.isfinite(vmin) and math.isfinite(vmax)):
                    raise ValueError(
                        f"{name} ({lname}) frame {frame_idx}: non-finite Jacobian determinant on active cells"
                    )

                st = layer_stats[lname]
                st["min_det"] = vmin if st["min_det"] is None else min(st["min_det"], vmin)
                st["max_det"] = vmax if st["max_det"] is None else max(st["max_det"], vmax)

                checks: list[tuple[str, np.ndarray, np.ndarray, bool]] = []
                if vmin <= 0.0:
                    checks.append(("fold", cell_mask & (cell_min <= 0.0), cell_min, False))
                if vmin < LOW_DET_THRESHOLD:
                    checks.append(
                        (
                            "low",
                            cell_mask & (cell_min > 0.0) & (cell_min < LOW_DET_THRESHOLD),
                            cell_min,
                            False,
                        )
                    )
                if vmax > MAX_DET_THRESHOLD:
                    checks.append(("over_limit", cell_mask & (cell_max > MAX_DET_THRESHOLD), cell_max, True))

                for kind, mask, metric, pick_max in checks:
                    cnt = int(np.count_nonzero(mask))
                    if cnt == 0:
                        continue
                    st[f"{kind}_frames"] += 1
                    f_hits[kind] = True
                    flat = (
                        int(np.argmax(np.where(mask, metric, -np.inf)))
                        if pick_max
                        else int(np.argmin(np.where(mask, metric, np.inf)))
                    )
                    gy, gx = divmod(flat, metric.shape[1])
                    c_vals = (float(tl[gy, gx]), float(tr[gy, gx]), float(bl[gy, gx]), float(br[gy, gx]))
                    ci = (
                        max(range(4), key=c_vals.__getitem__)
                        if pick_max
                        else min(range(4), key=c_vals.__getitem__)
                    )
                    dx, dy = _CORNER_OFFSETS[ci]
                    u = float(xs[gx + 1] - xs[gx]) / step_f if dx else 0.0
                    v = float(ys[gy + 1] - ys[gy]) / step_f if dy else 0.0
                    _record_issue(
                        groups,
                        name,
                        lname,
                        kind,
                        frame_idx,
                        c_vals[ci],
                        cnt,
                        gx,
                        gy,
                        u,
                        v,
                        xs,
                        ys,
                        rgba,
                        owners,
                        parts,
                        fields,
                        controls,
                        is_local,
                    )

            c_fold += int(f_hits["fold"])
            c_over += int(f_hits["over_limit"])
            c_low += int(f_hits["low"])

        for st in layer_stats.values():
            if st["min_det"] is not None:
                st["min_det"] = round(st["min_det"], 6)
            if st["max_det"] is not None:
                st["max_det"] = round(st["max_det"], 6)

        tot_frames += n_frames
        tot_fold += c_fold
        tot_over += c_over
        tot_low += c_low
        clip_reports.append(
            {
                "name": name,
                "frames": n_frames,
                "fold_frames": c_fold,
                "over_limit_frames": c_over,
                "low_frames": c_low,
                "outer": layer_stats["outer"],
                "local": layer_stats["local"],
            }
        )

    return {
        "frames": tot_frames,
        "fold_frames": tot_fold,
        "over_limit_frames": tot_over,
        "low_frames": tot_low,
        "det_interpretation": _DET_INTERPRETATION,
        "clips": clip_reports,
        "findings": _finalize_findings(groups),
    }
