"""Run quality inspection on a validated .vxrig particle rig asset."""

from __future__ import annotations

import argparse
import contextlib
import json
import stat
import sys
from collections.abc import Sequence
from pathlib import Path
from typing import Any

import numpy as np

if __package__:
    from .export_motion import (
        MAX_JSON_BYTES,
        _parse_spec_and_layout,
        _prepare_dest_dir,
        _run_native_check,
    )
    from .inspect_parts import _validate_parts
    from .quality import (
        Fields,
        analyze_annotations,
        analyze_deformation,
        analyze_expression,
        diagnostic_image,
        interaction_controls,
        load_clip,
        sweep_controls,
    )
    from .quality.playback import load_json, read_regular_text
    from .quality.portrait import PROFILE as PORTRAIT_PROFILE
else:
    from export_motion import (
        MAX_JSON_BYTES,
        _parse_spec_and_layout,
        _prepare_dest_dir,
        _run_native_check,
    )
    from inspect_parts import _validate_parts
    from quality import (
        Fields,
        analyze_annotations,
        analyze_deformation,
        analyze_expression,
        diagnostic_image,
        interaction_controls,
        load_clip,
        sweep_controls,
    )
    from quality.playback import load_json, read_regular_text
    from quality.portrait import PROFILE as PORTRAIT_PROFILE

SCHEMA_VERSION, SUPPORTED_PROFILES = "voxlet.rig-quality.v1", (PORTRAIT_PROFILE,)
QUALITY_JSON_NAME, DIAGNOSTICS_PNG_NAME = "quality.json", "diagnostics.png"


def _split_section(result: dict[str, Any], name: str) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    if not isinstance(result, dict) or not isinstance(result.get("findings"), list):
        raise ValueError(f"{name} analyzer must return a dict with a findings list")
    section = {k: v for k, v in result.items() if k != "findings"}
    section.setdefault("checked", True)
    return section, list(result["findings"])


def _read_rig_payload(
    input_path: Path, check_report: dict[str, Any]
) -> tuple[dict[str, Any], np.ndarray, np.ndarray, memoryview]:
    with input_path.open("rb") as fh:
        spec, motion_start, motion_size = _parse_spec_and_layout(fh, input_path, check_report)
        parts = _validate_parts(spec, input_path)
        width, height = int(spec["size"][0]), int(spec["size"][1])
        pixels = width * height
        expected_len = pixels * 6 + motion_size
        fh.seek(motion_start - pixels * 6)
        payload_bytes = fh.read(expected_len + 1)
        if len(payload_bytes) != expected_len:
            raise ValueError(
                f"input '{input_path}' payload length mismatch (expected {expected_len} bytes, got {len(payload_bytes)})"
            )
    payload = memoryview(payload_bytes)
    rgba = np.frombuffer(payload[: pixels * 4], dtype=np.uint8).reshape((height, width, 4))
    owners = np.frombuffer(payload[pixels * 4 : pixels * 6], dtype="<u2").reshape((height, width))
    if owners.size and int(owners.max()) >= len(parts):
        raise ValueError(
            f"input '{input_path}' owner index {int(owners.max())} out of range 0..{len(parts) - 1}"
        )
    return spec, rgba, owners, payload


def inspect_quality(
    input_path: Path,
    dest_dir: Path,
    voxlet_bin: Path | str = "voxlet",
    landmarks_path: Path | None = None,
    profile: str | None = None,
    play_paths: Sequence[Path] = (),
    sweep: bool = False,
    interactions: bool = False,
) -> tuple[dict[str, Any], Path, Path]:
    """Inspect a validated .vxrig asset and write quality.json and diagnostics.png."""
    voxlet_cmd = str(voxlet_bin)
    if not voxlet_cmd.strip():
        raise ValueError("--voxlet path must not be empty")
    if profile is not None and profile not in SUPPORTED_PROFILES:
        raise ValueError(f"unsupported profile: {profile!r}")
    if input_path.suffix.lower() != ".vxrig":
        raise ValueError(f"input asset '{input_path}' must have a .vxrig extension")
    if not input_path.exists():
        raise FileNotFoundError(f"input .vxrig file does not exist: {input_path}")
    if not stat.S_ISREG(input_path.stat().st_mode):
        raise ValueError(f"input '{input_path}' must be a regular file")

    check_report = _run_native_check(voxlet_cmd, input_path)
    spec, rgba, owners, payload = _read_rig_payload(input_path, check_report)
    landmarks: dict[str, Any] | None = None
    if landmarks_path is not None:
        text = read_regular_text(landmarks_path, max_bytes=MAX_JSON_BYTES, label="landmarks")
        landmarks = load_json(text, context=f"landmarks '{landmarks_path}'")
        if not isinstance(landmarks, dict) or not landmarks:
            raise ValueError(f"landmarks '{landmarks_path}' must be a non-empty JSON object")

    annotations, ann_findings = _split_section(
        analyze_annotations(spec, rgba, owners, landmarks=landmarks), "annotations"
    )
    expression, expr_findings = (
        _split_section(analyze_expression(spec, voxlet_cmd, input_path), "expression")
        if profile is not None
        else ({"checked": False, "profile": None, "reason": "not checked"}, [])
    )

    clips: list[tuple[str, list[dict[str, Any]]]] = []
    used_names: set[str] = set()
    if sweep:
        used_names.add("$sweep")
    if interactions:
        used_names.add("$interactions")
    for play_path in play_paths:
        base = play_path.name or "clip"
        clip_name, suffix = base, 2
        while clip_name in used_names:
            clip_name, suffix = f"{base}#{suffix}", suffix + 1
        used_names.add(clip_name)
        clips.append((clip_name, load_clip(play_path, voxlet_cmd, input_path)))
    if sweep:
        clips.append(("$sweep", sweep_controls(spec)))
    interaction_frames: int | None = None
    if interactions:
        interaction_controls_list = interaction_controls(spec)
        interaction_frames = len(interaction_controls_list)
        if interaction_controls_list:
            clips.append(("$interactions", interaction_controls_list))

    deformation, def_findings = (
        _split_section(analyze_deformation(spec, rgba, owners, Fields(spec, payload), clips), "deformation")
        if clips
        else (
            {
                "checked": False,
                "reason": "no eligible channel combinations" if interactions else "not checked",
            },
            [],
        )
    )
    if interaction_frames is not None:
        deformation["interaction_frames"] = interaction_frames

    findings = ann_findings + expr_findings + def_findings
    errors = sum(1 for item in findings if isinstance(item, dict) and item.get("severity") == "error")
    reviews = sum(1 for item in findings if isinstance(item, dict) and item.get("severity") == "review")
    report: dict[str, Any] = {
        "schema": SCHEMA_VERSION,
        "asset": spec.get("asset"),
        "size": [int(spec["size"][0]), int(spec["size"][1])],
        "ok": errors == 0,
        "summary": {"errors": errors, "reviews": reviews},
        "annotations": annotations,
        "expression": expression,
        "deformation": deformation,
        "findings": findings,
    }
    try:
        report_bytes = (
            json.dumps(report, indent=2, ensure_ascii=False, allow_nan=False).encode("utf-8") + b"\n"
        )
    except (TypeError, ValueError, RecursionError) as exc:
        raise ValueError(f"failed to serialize quality report: {exc}") from exc
    diag_image = diagnostic_image(rgba, owners, findings)

    created_dir = _prepare_dest_dir(dest_dir)
    json_path, png_path, created_files = dest_dir / QUALITY_JSON_NAME, dest_dir / DIAGNOSTICS_PNG_NAME, []
    try:
        with png_path.open("xb") as fh:
            created_files.append(png_path)
            diag_image.save(fh, format="PNG")
        with json_path.open("xb") as fh:
            created_files.append(json_path)
            fh.write(report_bytes)
    except BaseException:
        for path in reversed(created_files):
            with contextlib.suppress(OSError):
                path.unlink(missing_ok=True)
        if created_dir:
            with contextlib.suppress(OSError):
                dest_dir.rmdir()
        raise
    return report, json_path, png_path


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Inspect a validated .vxrig particle rig and emit quality.json and diagnostics.png."
    )
    parser.add_argument("input", type=Path, help="Input .vxrig file path")
    parser.add_argument("dest", type=Path, help="Output directory (must be new or empty)")
    parser.add_argument("--voxlet", default="voxlet", help="Native voxlet CLI binary (default: voxlet)")
    parser.add_argument("--landmarks", type=Path, default=None, help="Optional landmarks JSON file")
    parser.add_argument(
        "--profile", choices=SUPPORTED_PROFILES, default=None, help="Optional expression profile"
    )
    parser.add_argument(
        "--play", type=Path, action="append", default=[], help="Motion clip JSONL file (repeatable)"
    )
    parser.add_argument("--sweep", action="store_true", help="Include synthetic field-node sweep")
    parser.add_argument(
        "--interactions",
        action="store_true",
        help="Include synthetic 2- and 3-channel same-layer interaction poses",
    )
    args = parser.parse_args(argv)
    try:
        report, json_path, png_path = inspect_quality(
            args.input,
            args.dest,
            args.voxlet,
            args.landmarks,
            args.profile,
            args.play,
            args.sweep,
            args.interactions,
        )
    except (ValueError, OSError, RuntimeError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    summary = report["summary"]
    if report["ok"]:
        tail = f"{summary['reviews']} review(s) to inspect" if summary["reviews"] else "0 review(s)"
        print(f"OK: 0 error(s), {tail}; wrote {json_path} and {png_path}")
        return 0
    print(
        f"FAIL: {summary['errors']} error(s), {summary['reviews']} review(s); wrote {json_path} and {png_path}",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
