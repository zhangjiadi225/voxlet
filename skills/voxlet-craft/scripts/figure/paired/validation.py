"""Read-only holdout control evaluation for paired 2D/3D figure bundles.

Never used for asset construction. Compares a compiled bundle against 128
original history frames (4 acts x 32 frames) and writes a JSON report only
to the caller-supplied ``--out`` path.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import re
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image

from . import bundle, kinematics, render

EXPECTED_FRAME_COUNT = 128
FRAMES_PER_ACT = 32
SOURCE_ACTS: tuple[tuple[str, int, int], ...] = (
    ("idle", 0, 32),
    ("coding", 32, 64),
    ("eat_rice", 64, 96),
    ("pout", 96, 128),
)
COMPARABLE_ACTS: tuple[tuple[str, str, tuple[int, ...], str], ...] = (
    (
        "idle",
        "idle",
        (0,),
        (
            "Comparable rest/idle cycle; frame 0 is the single observed training "
            "input and is excluded from held-out aggregates. Generated motion is "
            "synthesized without temporal supervision and is not expected to match "
            "exact source timing."
        ),
    ),
    (
        "coding",
        "work",
        (),
        (
            "Scope distinction: source 'coding' frames may contain unseen props or "
            "lower-body occlusions absent from front.png; generated 'work' animates "
            "only the reconstructed figure and does not target exact source motion "
            "or props. Upper face band is reported alongside full-frame metrics."
        ),
    ),
)
SOURCE_ONLY_ACTS: tuple[str, ...] = ("eat_rice", "pout")
SIDE_PROFILE_FRAME_INDEX = 112
SIDE_PROFILE_YAWS: tuple[float, float] = (90.0, -90.0)
FRAME_PATTERN = re.compile(r"^(?P<prefix>.+)_f(?P<index>\d+)\.png$", re.IGNORECASE)


def _sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _sha256_rgba(rgba: np.ndarray) -> str:
    return hashlib.sha256(np.ascontiguousarray(rgba, dtype=np.uint8).tobytes()).hexdigest()


def _discover_frames(frames_dir: Path) -> tuple[str, list[Path]]:
    if not frames_dir.is_dir():
        raise FileNotFoundError(f"Frames directory does not exist: {frames_dir}")

    prefixes: set[str] = set()
    by_index: dict[int, Path] = {}
    for entry in sorted(frames_dir.iterdir()):
        if not entry.is_file():
            continue
        match = FRAME_PATTERN.match(entry.name)
        if not match:
            continue
        prefix = match.group("prefix")
        idx = int(match.group("index"))
        prefixes.add(prefix)
        if idx in by_index:
            raise ValueError(f"Duplicate frame index {idx} in {frames_dir}")
        by_index[idx] = entry

    if len(prefixes) != 1:
        raise ValueError(
            f"Expected exactly 1 common frame prefix in {frames_dir}, found {sorted(prefixes)}"
        )
    expected = set(range(EXPECTED_FRAME_COUNT))
    found = set(by_index.keys())
    if found != expected:
        missing = sorted(expected - found)
        extra = sorted(found - expected)
        raise ValueError(
            f"Expected {EXPECTED_FRAME_COUNT} frames (0..{EXPECTED_FRAME_COUNT - 1}) "
            f"in {frames_dir}; found {len(found)} (missing={missing[:8]}, extra={extra[:8]})"
        )
    prefix = next(iter(prefixes))
    return prefix, [by_index[i] for i in range(EXPECTED_FRAME_COUNT)]


def _load_rgba(path: Path) -> np.ndarray:
    with Image.open(path) as im:
        return np.asarray(im.convert("RGBA"), dtype=np.uint8)


def _fg_mask(rgba: np.ndarray) -> np.ndarray:
    return np.asarray(rgba[:, :, 3] > 0, dtype=bool)


def _mask_stats(
    mask: np.ndarray,
    rest_center: tuple[float, float] | None = None,
) -> dict[str, Any]:
    ys, xs = np.nonzero(mask)
    area = int(xs.size)
    if area == 0:
        return {
            "area": 0,
            "bounds": None,
            "width": 0,
            "height": 0,
            "center": None,
            "center_drift": None,
        }
    x0, x1 = int(xs.min()), int(xs.max())
    y0, y1 = int(ys.min()), int(ys.max())
    cx, cy = float(xs.mean()), float(ys.mean())
    drift: dict[str, float] | None = None
    if rest_center is not None:
        dx = cx - rest_center[0]
        dy = cy - rest_center[1]
        drift = {"dx": dx, "dy": dy, "distance": float(math.hypot(dx, dy))}
    return {
        "area": area,
        "bounds": [x0, y0, x1, y1],
        "width": x1 - x0 + 1,
        "height": y1 - y0 + 1,
        "center": [cx, cy],
        "center_drift": drift,
    }


def _overlap_stats(
    src_mask: np.ndarray,
    gen_mask: np.ndarray,
    rest_center: tuple[float, float] | None = None,
) -> dict[str, Any]:
    src = _mask_stats(src_mask, rest_center)
    gen = _mask_stats(gen_mask, rest_center)
    inter = int(np.logical_and(src_mask, gen_mask).sum())
    union = int(np.logical_or(src_mask, gen_mask).sum())
    denom = src["area"] + gen["area"]
    iou = 1.0 if union == 0 else float(inter / union)
    dice = 1.0 if denom == 0 else float(2.0 * inter / denom)
    area_ratio = float(gen["area"] / src["area"]) if src["area"] > 0 else None

    bounds_diff: list[int] | None = None
    bounds_l1: int | None = None
    if src["bounds"] is not None and gen["bounds"] is not None:
        bounds_diff = [gen["bounds"][i] - src["bounds"][i] for i in range(4)]
        bounds_l1 = int(sum(abs(v) for v in bounds_diff))

    center_offset: list[float] | None = None
    center_distance: float | None = None
    if src["center"] is not None and gen["center"] is not None:
        dx = gen["center"][0] - src["center"][0]
        dy = gen["center"][1] - src["center"][1]
        center_offset = [float(dx), float(dy)]
        center_distance = float(math.hypot(dx, dy))

    return {
        "src": src,
        "gen": gen,
        "intersection": inter,
        "union": union,
        "iou": iou,
        "dice": dice,
        "area_diff": int(gen["area"] - src["area"]),
        "area_ratio": area_ratio,
        "bounds_diff": bounds_diff,
        "bounds_l1": bounds_l1,
        "center_offset": center_offset,
        "center_distance": center_distance,
    }


def _summarize_numbers(values: Sequence[float | None]) -> dict[str, float] | None:
    clean = [float(v) for v in values if v is not None and math.isfinite(float(v))]
    if not clean:
        return None
    arr = np.asarray(clean, dtype=np.float64)
    return {
        "count": int(arr.size),
        "min": float(arr.min()),
        "max": float(arr.max()),
        "mean": float(arr.mean()),
        "std": float(arr.std()),
    }


def _summarize_cycle(
    masks: Sequence[np.ndarray],
    rest_center: tuple[float, float] | None,
) -> dict[str, Any]:
    stats = [_mask_stats(m, rest_center) for m in masks]
    union_mask = np.zeros_like(masks[0], dtype=bool)
    for m in masks:
        union_mask |= m
    union_stats = _mask_stats(union_mask, rest_center)

    return {
        "frame_count": len(masks),
        "area": _summarize_numbers([s["area"] for s in stats]),
        "width": _summarize_numbers([s["width"] for s in stats]),
        "height": _summarize_numbers([s["height"] for s in stats]),
        "union_bounds": union_stats["bounds"],
        "union_area": union_stats["area"],
        "center_drift_distance": _summarize_numbers(
            [s["center_drift"]["distance"] if s["center_drift"] else None for s in stats]
        ),
        "center_drift_dx": _summarize_numbers(
            [s["center_drift"]["dx"] if s["center_drift"] else None for s in stats]
        ),
        "center_drift_dy": _summarize_numbers(
            [s["center_drift"]["dy"] if s["center_drift"] else None for s in stats]
        ),
    }


def _summarize_comparison(
    src_masks: Sequence[np.ndarray],
    gen_masks: Sequence[np.ndarray],
    rest_center: tuple[float, float] | None,
) -> dict[str, Any]:
    pairs = [_overlap_stats(s, g, rest_center) for s, g in zip(src_masks, gen_masks)]
    src_union = np.zeros_like(src_masks[0], dtype=bool)
    gen_union = np.zeros_like(gen_masks[0], dtype=bool)
    for s, g in zip(src_masks, gen_masks):
        src_union |= s
        gen_union |= g
    union_overlap = _overlap_stats(src_union, gen_union, rest_center)

    return {
        "evaluated_frames": len(pairs),
        "iou": _summarize_numbers([p["iou"] for p in pairs]),
        "dice": _summarize_numbers([p["dice"] for p in pairs]),
        "area_diff": _summarize_numbers([p["area_diff"] for p in pairs]),
        "area_ratio": _summarize_numbers([p["area_ratio"] for p in pairs]),
        "bounds_l1": _summarize_numbers([p["bounds_l1"] for p in pairs]),
        "center_distance": _summarize_numbers([p["center_distance"] for p in pairs]),
        "cycle_union_overlap": {
            "iou": union_overlap["iou"],
            "dice": union_overlap["dice"],
            "area_ratio": union_overlap["area_ratio"],
            "src_bounds": union_overlap["src"]["bounds"],
            "gen_bounds": union_overlap["gen"]["bounds"],
            "bounds_diff": union_overlap["bounds_diff"],
            "center_distance": union_overlap["center_distance"],
        },
        "gen_cycle": _summarize_cycle(gen_masks, rest_center),
    }


def _upper_face_band(g: dict[str, Any], height: int) -> tuple[int, int]:
    landmarks = g.get("landmarks") or {}
    bounds = g.get("bounds") or [0, 0, 0, max(0, height - 1)]
    crown_y = landmarks.get("crown", [0, bounds[1]])[1]
    chin_y = landmarks.get("chin", [0, bounds[3]])[1]
    y0 = max(0, min(height, round(float(crown_y))))
    y1 = max(y0, min(height, round(float(chin_y)) + 1))
    return y0, y1


def _crop_band_mask(mask: np.ndarray, band: tuple[int, int]) -> np.ndarray:
    y0, y1 = band
    out = np.zeros_like(mask, dtype=bool)
    out[y0:y1, :] = mask[y0:y1, :]
    return out


def _render_generated_phases(
    clip: dict[str, Any],
    layers: dict[str, np.ndarray],
    cloud: dict[str, dict[str, np.ndarray]],
    g: dict[str, Any],
    count: int,
) -> tuple[list[np.ndarray], list[np.ndarray]]:
    beats = clip.get("beats_ms") or [0]
    duration = float(beats[-1]) if beats else 0.0
    flat_masks: list[np.ndarray] = []
    solid_masks: list[np.ndarray] = []
    for k in range(count):
        ms = (float(k) / float(count)) * duration if duration > 0.0 else 0.0
        pose = kinematics.sample(clip, ms)
        flat_rgba = render.flat(layers, g, pose)
        solid_rgba = render.solid(cloud, g, pose, yaw=0.0, pitch=0.0, scale=1)
        flat_masks.append(_fg_mask(flat_rgba))
        solid_masks.append(_fg_mask(solid_rgba))
    return flat_masks, solid_masks


def evaluate(bundle_dir: Path, frames_dir: Path) -> dict[str, Any]:
    """Run read-only holdout evaluation and return a JSON-serializable report."""
    image, g, _masks, layers, cloud, clips = bundle.load(str(bundle_dir))
    height, width = int(image.shape[0]), int(image.shape[1])

    prefix, frame_paths = _discover_frames(frames_dir)
    frame_rgba: list[np.ndarray] = []
    frame_masks: list[np.ndarray] = []
    for idx, path in enumerate(frame_paths):
        rgba = _load_rgba(path)
        if rgba.shape != (height, width, 4):
            raise ValueError(
                f"Frame {idx} ({path.name}) has shape {rgba.shape}, expected {(height, width, 4)}"
            )
        frame_rgba.append(rgba)
        frame_masks.append(_fg_mask(rgba))

    front_path = bundle_dir / "front.png"
    front_file_sha256 = _sha256_file(front_path) if front_path.is_file() else None
    front_rgba_sha256 = _sha256_rgba(image)
    frame0_file_sha256 = _sha256_file(frame_paths[0])
    frame0_rgba_sha256 = _sha256_rgba(frame_rgba[0])

    matching_file_indices = [
        i
        for i, p in enumerate(frame_paths)
        if front_file_sha256 is not None and _sha256_file(p) == front_file_sha256
    ]
    matching_rgba_indices = [
        i for i, arr in enumerate(frame_rgba) if _sha256_rgba(arr) == front_rgba_sha256
    ]

    rest_mask = _fg_mask(image)
    rest_stats = _mask_stats(rest_mask)
    rest_center: tuple[float, float] | None = (
        (rest_stats["center"][0], rest_stats["center"][1])
        if rest_stats["center"] is not None
        else None
    )

    band = _upper_face_band(g, height)
    rest_band_stats = _mask_stats(_crop_band_mask(rest_mask, band))
    rest_band_center: tuple[float, float] | None = (
        (rest_band_stats["center"][0], rest_band_stats["center"][1])
        if rest_band_stats["center"] is not None
        else None
    )

    act_ranges = {name: (start, end) for name, start, end in SOURCE_ACTS}

    comparable_report: dict[str, Any] = {}
    for src_act, gen_action, excluded_local, scope_note in COMPARABLE_ACTS:
        if gen_action not in clips:
            raise ValueError(f"Bundle clips missing expected action '{gen_action}'")
        start, end = act_ranges[src_act]
        act_len = end - start
        src_full = frame_masks[start:end]
        gen_flat_full, gen_solid_full = _render_generated_phases(
            clips[gen_action], layers, cloud, g, act_len
        )

        excluded_set = set(excluded_local)
        eval_local = [i for i in range(act_len) if i not in excluded_set]
        src_eval_full = [src_full[i] for i in eval_local]
        gen_flat_eval_full = [gen_flat_full[i] for i in eval_local]
        gen_solid_eval_full = [gen_solid_full[i] for i in eval_local]

        src_eval_band = [_crop_band_mask(m, band) for m in src_eval_full]
        gen_flat_eval_band = [_crop_band_mask(m, band) for m in gen_flat_eval_full]
        gen_solid_eval_band = [_crop_band_mask(m, band) for m in gen_solid_eval_full]

        comparable_report[src_act] = {
            "source_act": src_act,
            "generated_action": gen_action,
            "frame_range": [start, end - 1],
            "total_frames": act_len,
            "excluded_training_indices": [start + i for i in sorted(excluded_set)],
            "evaluated_frame_count": len(eval_local),
            "scope": scope_note,
            "source_cycle": _summarize_cycle(src_eval_full, rest_center),
            "full_frame": {
                "flat_2d": _summarize_comparison(src_eval_full, gen_flat_eval_full, rest_center),
                "solid_3d": _summarize_comparison(src_eval_full, gen_solid_eval_full, rest_center),
            },
            "upper_face_band": {
                "y_range_exclusive": [band[0], band[1]],
                "source_cycle": _summarize_cycle(src_eval_band, rest_band_center),
                "flat_2d": _summarize_comparison(
                    src_eval_band, gen_flat_eval_band, rest_band_center
                ),
                "solid_3d": _summarize_comparison(
                    src_eval_band, gen_solid_eval_band, rest_band_center
                ),
            },
        }

    source_only_report: dict[str, Any] = {}
    for src_act in SOURCE_ONLY_ACTS:
        start, end = act_ranges[src_act]
        act_masks = frame_masks[start:end]
        source_only_report[src_act] = {
            "source_act": src_act,
            "frame_range": [start, end - 1],
            "length": end - start,
            "scope": "source_only_unpaired",
            "source_cycle": _summarize_cycle(act_masks, rest_center),
        }

    rest_pose = kinematics.rest(g)
    side_src_mask = frame_masks[SIDE_PROFILE_FRAME_INDEX]
    side_src_band = _crop_band_mask(side_src_mask, band)
    side_by_yaw: dict[str, Any] = {}
    for yaw in SIDE_PROFILE_YAWS:
        gen_side = render.solid(cloud, g, rest_pose, yaw=yaw, pitch=0.0, scale=1)
        gen_side_mask = _fg_mask(gen_side)
        gen_side_band = _crop_band_mask(gen_side_mask, band)
        key = f"yaw_{'+' if yaw > 0 else ''}{int(yaw)}"
        side_by_yaw[key] = {
            "yaw_deg": float(yaw),
            "pitch_deg": 0.0,
            "full_frame": _overlap_stats(side_src_mask, gen_side_mask, rest_center),
            "upper_face_band": _overlap_stats(side_src_band, gen_side_band, rest_band_center),
        }

    pout_start = act_ranges["pout"][0]
    side_profile_report = {
        "declared_frame_index": SIDE_PROFILE_FRAME_INDEX,
        "source_act": "pout",
        "act_local_index": SIDE_PROFILE_FRAME_INDEX - pout_start,
        "frame_name": frame_paths[SIDE_PROFILE_FRAME_INDEX].name,
        "selected_sign": None,
        "note": (
            "Untuned occupancy comparison of declared frame 112 against generated "
            "3D rest pose at both +90 and -90 yaw degrees. Both signs are reported "
            "without sign selection, alignment search, or semantic agreement claims."
        ),
        "comparisons": side_by_yaw,
    }

    return {
        "kind": "paired_holdout_validation",
        "read_only": True,
        "bundle_dir": str(bundle_dir),
        "frames_dir": str(frames_dir),
        "frame_prefix": prefix,
        "frame_count": len(frame_paths),
        "dimensions": [width, height],
        "rest_reference": {
            "bundle_front_file": str(front_path),
            "bundle_front_sha256": front_file_sha256,
            "bundle_front_rgba_sha256": front_rgba_sha256,
            "frame_0_name": frame_paths[0].name,
            "frame_0_sha256": frame0_file_sha256,
            "frame_0_rgba_sha256": frame0_rgba_sha256,
            "frame_0_file_sha256_match": (
                front_file_sha256 is not None and front_file_sha256 == frame0_file_sha256
            ),
            "frame_0_rgba_match": front_rgba_sha256 == frame0_rgba_sha256,
            "frame_0_training_excluded": True,
            "matching_file_sha256_indices": matching_file_indices,
            "matching_rgba_indices": matching_rgba_indices,
            "rest_stats": rest_stats,
        },
        "upper_face_band": {
            "y_range_exclusive": [band[0], band[1]],
            "source": "g.landmarks.crown..chin",
        },
        "comparable_acts": comparable_report,
        "source_only_acts": source_only_report,
        "side_profile": side_profile_report,
        "methodology_note": (
            "Descriptive control measurements only. No semantic agreement is claimed, "
            "no yaw sign or phase offset is tuned, and frame 0 is excluded from held-out "
            "idle aggregates."
        ),
    }


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m paired.validation",
        description="Read-only holdout control evaluation for a paired figure bundle.",
    )
    parser.add_argument("bundle", type=Path, help="Path to compiled bundle directory.")
    parser.add_argument(
        "--frames",
        type=Path,
        required=True,
        help="Directory containing 128 original history PNG frames (*_f000..*_f127).",
    )
    parser.add_argument(
        "--out",
        type=Path,
        required=True,
        help="Output JSON report path.",
    )
    args = parser.parse_args(argv)

    report = evaluate(args.bundle, args.frames)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
