"""Self-consistency multiview triangulation check via Rust shape_math CLI."""

from __future__ import annotations

import argparse
import json
import math
import subprocess
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import numpy as np

from .bundle import load
from .kinematics import matrices, rest, sample

_CAVEAT = (
    "Self-consistency check ONLY: synthetic 0/+60/-45 deg projections are derived "
    "from the reconstructed 3D particle cloud and poses themselves. Low recovery "
    "and held-out reprojection errors verify coordinate, camera, and pose "
    "synchronization, and NEVER imply factual side or back evidence."
)
_FIT_YAWS: tuple[tuple[str, float], ...] = (("fit_0", 0.0), ("fit_p60", 60.0))
_VAL_VIEW: tuple[str, float] = ("val_m45", -45.0)
_ACTIONS: tuple[str, ...] = ("idle", "work", "think", "happy", "sad")


def _surface_bottom(g: dict[str, Any], cloud: dict[str, dict[str, np.ndarray]]) -> float:
    return max(
        [float(g["bounds"][3])]
        + [
            float(np.max(cloud[n]["xyz"][:, 1]))
            for n in g["parts"]
            if n in cloud and len(cloud[n]["xyz"])
        ]
    )


def _src_to_world(xyz: np.ndarray, half_w: float, bottom: float) -> np.ndarray:
    return np.array([xyz[0] - half_w, -xyz[2], bottom - xyz[1]], dtype=np.float64)


def _world_to_src(pos: Sequence[float], half_w: float, bottom: float) -> np.ndarray:
    return np.array(
        [float(pos[0]) + half_w, bottom - float(pos[2]), -float(pos[1])], dtype=np.float64
    )


def _frozen_camera(target: list[float], yaw_deg: float, side: int) -> dict[str, Any]:
    return {
        "target": target,
        "yaw_deg": float(yaw_deg),
        "pitch_deg": 0.0,
        "ortho_height": float(side),
        "size": [side, side],
        "parallax": 0.0,
        "pixel_snap": False,
    }


def _project_point(cam: dict[str, Any], point_world: np.ndarray) -> np.ndarray:
    """Match voxlet_sim::CameraState::ortho_basis and shape_math::multiview::Projection."""
    yaw, pitch = np.deg2rad(np.float32(cam["yaw_deg"])), np.deg2rad(np.float32(cam["pitch_deg"]))
    sy, cy, sp, cp = np.sin(yaw), np.cos(yaw), np.sin(pitch), np.cos(pitch)
    right = np.array([cy, sy, np.float32(0.0)], dtype=np.float32)
    right /= np.linalg.norm(right)
    fwd = np.array([-sy * cp, cy * cp, -sp], dtype=np.float32)
    fwd /= np.linalg.norm(fwd)
    down = -np.cross(right, fwd).astype(np.float32)
    down /= np.linalg.norm(down)
    w, h = float(cam["size"][0]), float(cam["size"][1])
    unit = float(np.float32(cam["ortho_height"]) / np.float32(h))
    tgt = np.asarray(cam["target"], dtype=np.float32)
    ox, oy = float(np.dot(tgt, right)) - 0.5 * w * unit, float(np.dot(tgt, down)) - 0.5 * h * unit
    p = np.asarray(point_world, dtype=np.float64)
    return np.array(
        [
            (float(np.dot(p, right.astype(np.float64))) - ox) / unit,
            (float(np.dot(p, down.astype(np.float64))) - oy) / unit,
        ],
        dtype=np.float64,
    )


def _select_landmarks(
    g: dict[str, Any], cloud: dict[str, dict[str, np.ndarray]]
) -> list[dict[str, Any]]:
    lm, parts = g.get("landmarks", {}), g.get("parts", {})
    specs = (
        ("eye_l", "eye_l", lm.get("eye_l")),
        ("eye_r", "eye_r", lm.get("eye_r")),
        ("accent", "accent", parts.get("accent", {}).get("pivot")),
        ("wrist_l", "arm_l", lm.get("wrist_l")),
        ("wrist_r", "arm_r", lm.get("wrist_r")),
        ("head_crown", "head", lm.get("crown")),
        ("head_chin", "head", lm.get("chin")),
    )
    selected: list[dict[str, Any]] = []
    for label, part, target_xy in specs:
        entry = cloud.get(part)
        if not entry:
            continue
        uv = np.asarray(entry["uv"], dtype=np.int32).reshape(-1, 2)
        xyz = np.asarray(entry["xyz"], dtype=np.float64).reshape(-1, 3)
        obs = np.flatnonzero((uv[:, 0] >= 0) & (uv[:, 1] >= 0))
        if obs.size == 0:
            continue
        obs_uv = uv[obs].astype(np.float64)
        ref = (
            np.asarray(target_xy[:2], dtype=np.float64)
            if target_xy is not None
            else obs_uv.mean(axis=0)
        )
        d2 = np.sum((obs_uv - ref[None, :]) ** 2, axis=1)
        idx = int(obs[int(np.lexsort((obs, uv[obs, 1], uv[obs, 0], d2))[0])])
        u, v = int(uv[idx, 0]), int(uv[idx, 1])
        pid = f"p{u}_{v}"
        selected.append(
            {
                "id": f"{label}_{pid}",
                "label": label,
                "part": part,
                "point_id": pid,
                "index": idx,
                "uv": [u, v],
                "rest_xyz": [float(c) for c in xyz[idx]],
            }
        )
    if not selected:
        raise ValueError("No observed material landmarks found in bundle cloud")
    return selected


def _query_multiview(voxlet_exe: str | Path, views: list[dict[str, Any]]) -> dict[str, Any]:
    req = json.dumps(
        {
            "op": "shape_math",
            "task": {"kind": "multiview", "input": {"views": views, "sections": []}},
        },
        separators=(",", ":"),
        allow_nan=False,
    )
    proc = subprocess.run(
        [str(voxlet_exe), "entity", "query", "-", "--request", req],
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"voxlet multiview query failed ({proc.returncode}): {(proc.stderr or proc.stdout).strip()}"
        )
    return json.loads(proc.stdout)["evidence"]


def evaluate(bundle_dir: str | Path, voxlet_exe: str | Path) -> dict[str, Any]:
    _, g, _, _, cloud, clips = load(bundle_dir)
    landmarks = _select_landmarks(g, cloud)
    half_w, bottom = 0.5 * float(g["size"][0]), _surface_bottom(g, cloud)
    pose_items = [("rest", 0.0, rest(g))] + [
        (
            a,
            0.5 * (float(clips[a]["beats_ms"][0]) + float(clips[a]["beats_ms"][-1])),
            sample(
                clips[a], 0.5 * (float(clips[a]["beats_ms"][0]) + float(clips[a]["beats_ms"][-1]))
            ),
        )
        for a in _ACTIONS
        if a in clips
    ]

    posed_rows, all_world = [], []
    for name, ms, pose in pose_items:
        m3, m2 = matrices(g, pose, flat=False), matrices(g, pose, flat=True)
        pts: dict[str, tuple[np.ndarray, np.ndarray, float]] = {}
        for lm in landmarks:
            h = np.array([*lm["rest_xyz"], 1.0], dtype=np.float64)
            p3, p2 = (m3[lm["part"]] @ h)[:3], (m2[lm["part"]] @ h)[:2]
            pw = _src_to_world(p3, half_w, bottom)
            pts[lm["id"]] = (p3, pw, float(np.linalg.norm(p3[:2] - p2)))
            all_world.append(pw)
        posed_rows.append((name, ms, pts))

    pts_arr = np.vstack(all_world)
    target = [float(v) for v in np.round(0.5 * (pts_arr.min(axis=0) + pts_arr.max(axis=0)), 3)]
    max_r = float(np.max(np.linalg.norm(pts_arr - np.asarray(target)[None, :], axis=1)))
    side = max(64, math.ceil(max(float(g["size"][0]), float(g["size"][1]), 2.5 * max_r + 32.0)))
    cameras = {vid: _frozen_camera(target, yaw, side) for vid, yaw in (*_FIT_YAWS, _VAL_VIEW)}
    val_cam = cameras[_VAL_VIEW[0]]

    poses_out: dict[str, Any] = {}
    xyz_errs, val_errs, fit_res, sync_errs, all_estimated = [], [], [], [], True
    for name, ms, pts in posed_rows:
        views = [
            {
                "id": vid,
                "role": "fit",
                "camera": cameras[vid],
                "landmarks": [
                    {
                        "id": lm["id"],
                        "role": "fit",
                        "px": [float(v) for v in _project_point(cameras[vid], pts[lm["id"]][1])],
                        "sigma_px": 1.0,
                    }
                    for lm in landmarks
                ],
            }
            for vid, _ in _FIT_YAWS
        ]
        est_map = _query_multiview(voxlet_exe, views)["landmarks"]
        lm_out, p_xyz, p_val, p_fit = {}, [], [], []
        for lm in landmarks:
            lid, (p3, pw, sync_xy) = lm["id"], pts[lm["id"]]
            est = est_map[lid]
            all_estimated = all_estimated and (est["status"] == "estimated")
            val_true, rec_pos = _project_point(val_cam, pw), est.get("position")
            rec_src = _world_to_src(rec_pos, half_w, bottom) if rec_pos is not None else None
            val_reproj = (
                _project_point(val_cam, np.asarray(rec_pos, dtype=np.float64))
                if rec_pos is not None
                else None
            )
            xyz_err = float(np.linalg.norm(rec_src - p3)) if rec_src is not None else None
            val_err = (
                float(np.linalg.norm(val_reproj - val_true)) if val_reproj is not None else None
            )
            f_max = max((float(r["error_px"]) for r in est.get("residuals", [])), default=None)
            sync_errs.append(sync_xy)
            for val, g_acc, p_acc in (
                (xyz_err, xyz_errs, p_xyz),
                (val_err, val_errs, p_val),
                (f_max, fit_res, p_fit),
            ):
                if val is not None:
                    g_acc.append(val)
                    p_acc.append(val)
            lm_out[lid] = {
                "part": lm["part"],
                "uv": lm["uv"],
                "status": est["status"],
                "rank": est["conditioning"]["rank"],
                "condition": est["conditioning"]["condition"],
                "actual_xyz_src": [float(v) for v in p3],
                "recovered_xyz_src": [float(v) for v in rec_src] if rec_src is not None else None,
                "xyz_error_px": xyz_err,
                "fit_max_residual_px": f_max,
                "holdout_m45_actual_px": [float(v) for v in val_true],
                "holdout_m45_reproj_px": [float(v) for v in val_reproj]
                if val_reproj is not None
                else None,
                "holdout_m45_error_px": val_err,
                "sync_2d_3d_xy_px": sync_xy,
            }
        poses_out[name] = {
            "time_ms": ms,
            "max_xyz_error_px": max(p_xyz, default=None),
            "max_holdout_m45_error_px": max(p_val, default=None),
            "max_fit_residual_px": max(p_fit, default=None),
            "landmarks": lm_out,
        }

    return {
        "bundle": str(bundle_dir),
        "units": "source_px",
        "caveat": _CAVEAT,
        "convention": {
            "source_axes": "[x right, y down, d toward camera]",
            "native_axes": "[X=x-W/2, Y=-d, Z=bottom-y] (Z up, -Y front, scale 1.0)",
            "fit_yaws_deg": [y for _, y in _FIT_YAWS],
            "holdout_yaw_deg": _VAL_VIEW[1],
            "pixel_snap": False,
            "unit_px_per_source_px": 1.0,
        },
        "cameras": cameras,
        "landmarks": landmarks,
        "summary": {
            "poses_checked": len(poses_out),
            "landmarks_per_pose": len(landmarks),
            "all_estimated": all_estimated,
            "max_xyz_error_px": max(xyz_errs, default=None),
            "mean_xyz_error_px": float(np.mean(xyz_errs)) if xyz_errs else None,
            "max_holdout_m45_error_px": max(val_errs, default=None),
            "mean_holdout_m45_error_px": float(np.mean(val_errs)) if val_errs else None,
            "max_fit_residual_px": max(fit_res, default=None),
            "max_sync_2d_3d_xy_px": max(sync_errs, default=None),
        },
        "poses": poses_out,
    }


def main(argv: Sequence[str] | None = None) -> int:
    p = argparse.ArgumentParser(
        prog="python -m paired.multiview",
        description="Check posed 3D self-consistency via Rust shape_math multiview.",
    )
    p.add_argument("bundle", help="Path to reconstructed paired figure bundle directory.")
    p.add_argument("--voxlet", required=True, help="Path to voxlet CLI executable.")
    p.add_argument("--out", required=True, help="Fresh output JSON report path.")
    args = p.parse_args(argv)
    out_path = Path(args.out)
    try:
        if out_path.exists():
            raise FileExistsError(f"Output path already exists: {out_path}")
        report = evaluate(args.bundle, args.voxlet)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8")
    except (FileNotFoundError, FileExistsError, ValueError, RuntimeError, OSError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(json.dumps(report["summary"], separators=(",", ":"), allow_nan=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
