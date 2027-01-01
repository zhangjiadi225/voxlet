"""Cross-section self-consistency check via native Rust shape_math section_fit."""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import subprocess
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import numpy as np

from .bundle import load as load_bundle

FIT_YAWS, HOLDOUT_YAWS, EXPONENT_RANGE = (30.0, 60.0), (45.0, -45.0), [1.0, 6.0]
ENDPOINT_TOLERANCE_PX, BAND_HALF_PX, MIN_BAND_POINTS, MIN_SPAN_PX = 1.5, 0.75, 12, 2.0
PART_BANDS = {"head": 5, "body": 5, "arm_l": 3, "arm_r": 3, "hair_l": 3, "hair_r": 3}


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def _project_range(pts: np.ndarray, yaw_deg: float) -> list[float]:
    rad = math.radians(yaw_deg)
    proj = pts[:, 0].astype(np.float64) * math.cos(rad) - pts[:, 2].astype(np.float64) * math.sin(
        rad
    )
    return [float(np.min(proj)), float(np.max(proj))]


def _query_section_fit(voxlet_exe: str, section_input: dict[str, Any]) -> dict[str, Any]:
    req = json.dumps(
        {"op": "shape_math", "task": {"kind": "section_fit", "input": section_input}},
        separators=(",", ":"),
        allow_nan=False,
    )
    proc = subprocess.run(
        [voxlet_exe, "entity", "query", "-", "--request", req],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"voxlet section_fit failed ({proc.returncode}): {(proc.stderr or proc.stdout).strip()}"
        )
    parsed = json.loads(proc.stdout)
    if not isinstance(parsed, dict) or "evidence" not in parsed:
        raise RuntimeError("Unexpected voxlet entity query response: missing 'evidence'")
    return parsed["evidence"]


def _select_bands(xyz: np.ndarray, height: int, count: int) -> list[tuple[int, np.ndarray]]:
    pts = xyz[np.all(np.isfinite(xyz), axis=1)] if xyz.size else np.empty((0, 3), dtype=np.float32)
    if pts.shape[0] < MIN_BAND_POINTS:
        return []
    y_lo = max(0, math.floor(float(np.min(pts[:, 1]))))
    y_hi = min(height - 1, math.ceil(float(np.max(pts[:, 1]))))
    cands: list[tuple[int, np.ndarray, int, float]] = []
    for y in range(y_lo, y_hi + 1):
        band = pts[np.abs(pts[:, 1] - float(y)) <= BAND_HALF_PX]
        if band.shape[0] < MIN_BAND_POINTS:
            continue
        x_span = float(np.max(band[:, 0]) - np.min(band[:, 0]))
        d_span = float(np.max(band[:, 2]) - np.min(band[:, 2]))
        if x_span >= MIN_SPAN_PX and d_span >= MIN_SPAN_PX:
            cands.append((y, band, int(band.shape[0]), x_span))
    if not cands:
        return []
    med_n, med_w = float(np.median([c[2] for c in cands])), float(np.median([c[3] for c in cands]))
    pop = [
        (y, b)
        for y, b, n, w in cands
        if n >= max(MIN_BAND_POINTS, int(0.25 * med_n)) and w >= max(MIN_SPAN_PX, 0.25 * med_w)
    ] or [(y, b) for y, b, _, _ in cands]
    if len(pop) <= count:
        return pop
    qs = np.linspace(0.15, 0.85, count) if count >= 4 else np.linspace(0.25, 0.75, count)
    idxs = list(dict.fromkeys(round(float(q) * (len(pop) - 1)) for q in qs))
    return [pop[i] for i in idxs]


def _row_span(mask_2d: np.ndarray | None, y: int) -> list[int] | None:
    if mask_2d is None or not (0 <= y < mask_2d.shape[0]):
        return None
    xs = np.flatnonzero(mask_2d[y])
    return [int(xs[0]), int(xs[-1])] if xs.size else None


def _summarize(sections: list[dict[str, Any]]) -> dict[str, Any]:
    statuses: dict[str, int] = {}
    for s in sections:
        statuses[s["status"]] = statuses.get(s["status"], 0) + 1
    fit_e = [
        s["fit_max_endpoint_error_px"]
        for s in sections
        if s["fit_max_endpoint_error_px"] is not None
    ]
    hold_e = [
        s["holdout_max_endpoint_error_px"]
        for s in sections
        if s["holdout_max_endpoint_error_px"] is not None
    ]
    wid_e = [
        abs(s["front_width_error_px"]) for s in sections if s["front_width_error_px"] is not None
    ]
    return {
        "section_count": len(sections),
        "statuses": statuses,
        "holdout_passed": sum(s["holdout_within_tolerance"] is True for s in sections),
        "holdout_failed": sum(s["holdout_within_tolerance"] is False for s in sections),
        "holdout_undecided": sum(s["holdout_within_tolerance"] is None for s in sections),
        "max_fit_endpoint_error_px": max(fit_e) if fit_e else None,
        "max_holdout_endpoint_error_px": max(hold_e) if hold_e else None,
        "median_holdout_endpoint_error_px": float(np.median(hold_e)) if hold_e else None,
        "max_abs_front_width_error_px": max(wid_e) if wid_e else None,
    }


def evaluate(
    bundle_dir: str | Path, voxlet_exe: str, tolerance_px: float = ENDPOINT_TOLERANCE_PX
) -> dict[str, Any]:
    root = Path(bundle_dir)
    image, g, masks, layers, cloud, _clips = load_bundle(root)
    height, width = int(image.shape[0]), int(image.shape[1])
    sections, skipped_parts = [], []
    for part, count in PART_BANDS.items():
        entry = cloud.get(part)
        bands = _select_bands(entry["xyz"], height, count) if entry is not None else []
        if not bands:
            skipped_parts.append(part)
            continue
        part_mask = masks.get(part)
        part_layer = layers[part][:, :, 3] > 0 if part in layers else None
        for y, pts in bands:
            x_range = [float(np.min(pts[:, 0])), float(np.max(pts[:, 0]))]
            d_range = [float(np.min(pts[:, 2])), float(np.max(pts[:, 2]))]
            fit_views = [{"yaw_deg": a, "range": _project_range(pts, a)} for a in FIT_YAWS]
            hold_views = [{"yaw_deg": a, "range": _project_range(pts, a)} for a in HOLDOUT_YAWS]
            if any(v["range"][1] <= v["range"][0] for v in fit_views + hold_views):
                continue
            req = {
                "id": f"{part}_y{y}",
                "station": float(y),
                "x_range": x_range,
                "depth_range": d_range,
                "exponent_range": EXPONENT_RANGE,
                "endpoint_tolerance": float(tolerance_px),
                "fit": fit_views,
                "holdout": hold_views,
            }
            ev = _query_section_fit(voxlet_exe, req)
            front_w = x_range[1] - x_range[0]
            m_span, l_span = _row_span(part_mask, y), _row_span(part_layer, y)
            mask_w = float(m_span[1] - m_span[0]) if m_span else None
            sections.append(
                {
                    "id": req["id"],
                    "part": part,
                    "row_y": y,
                    "band_half_px": BAND_HALF_PX,
                    "point_count": int(pts.shape[0]),
                    "x_range_px": x_range,
                    "depth_range_px": d_range,
                    "front_width_px": front_w,
                    "depth_thickness_px": d_range[1] - d_range[0],
                    "mask_x_range_px": m_span,
                    "mask_width_px": mask_w,
                    "front_width_error_px": (front_w - mask_w) if mask_w is not None else None,
                    "layer_width_px": float(l_span[1] - l_span[0]) if l_span else None,
                    "status": ev["status"],
                    "exponent": ev["exponent"],
                    "compatible_exponents": ev["compatible_exponents"],
                    "fit_max_endpoint_error_px": ev["fit"]["fitted_max_endpoint_error"],
                    "fit_baseline_max_endpoint_error_px": ev["fit"]["baseline_max_endpoint_error"],
                    "holdout_max_endpoint_error_px": ev["holdout"]["fitted_max_endpoint_error"],
                    "holdout_baseline_max_endpoint_error_px": ev["holdout"][
                        "baseline_max_endpoint_error"
                    ],
                    "holdout_within_tolerance": ev["holdout_within_tolerance"],
                    "loft_control_max_error_px": ev["loft_control_max_error"],
                    "loft_control_holdout_max_error_px": ev["loft_control_holdout_max_error"],
                    "native_evidence": ev,
                }
            )
    return {
        "validation_scope": "self_consistency_only",
        "independent_photo_evidence": False,
        "caveat": "Orthographic projections are synthesized from the reconstructed 3D cloud and measure internal cross-section self-consistency only, not agreement with independent multi-view photographs.",
        "provenance": {
            "bundle_dir": str(root),
            "voxlet_exe": str(voxlet_exe),
            "front_sha256": _sha256(root / "front.png"),
            "model_sha256": _sha256(root / "model.json"),
            "particles_sha256": _sha256(root / "particles.npz"),
            "source_provenance": g.get("provenance"),
            "size": [width, height],
            "bounds": g.get("bounds"),
        },
        "config": {
            "units": "source_pixels",
            "fit_yaw_deg": list(FIT_YAWS),
            "holdout_yaw_deg": list(HOLDOUT_YAWS),
            "exponent_range": EXPONENT_RANGE,
            "endpoint_tolerance_px": float(tolerance_px),
            "band_half_px": BAND_HALF_PX,
        },
        "summary": _summarize(sections),
        "by_part": {p: _summarize([s for s in sections if s["part"] == p]) for p in PART_BANDS},
        "skipped_parts": skipped_parts,
        "sections": sections,
    }


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="python -m paired.sections",
        description="Evaluate cross-section self-consistency via native Rust shape_math section_fit.",
    )
    parser.add_argument("bundle", help="Path to reconstructed project bundle directory.")
    parser.add_argument("--voxlet", required=True, help="Path to voxlet CLI executable.")
    parser.add_argument("--out", required=True, help="Fresh output JSON report path.")
    args = parser.parse_args(argv)
    out_path = Path(args.out)
    try:
        if out_path.exists():
            raise FileExistsError(f"Output file already exists: {out_path}")
        report = evaluate(args.bundle, args.voxlet)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    except (FileNotFoundError, FileExistsError, RuntimeError, ValueError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(json.dumps({"out": str(out_path), "summary": report["summary"]}, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
