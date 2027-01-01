"""Inspect packed base pixel ownership from a validated .vxrig file."""

from __future__ import annotations

import argparse
import contextlib
import json
from pathlib import Path
import sys
from typing import Any, Sequence

import numpy as np
from PIL import Image

if __package__:
    from .export_motion import _parse_spec_and_layout, _prepare_dest_dir, _run_native_check
else:
    from export_motion import _parse_spec_and_layout, _prepare_dest_dir, _run_native_check

OWNERSHIP_PNG_NAME = "ownership.png"
PARTS_JSON_NAME = "parts.json"
COLOR_MULTIPLIER = 0x9E3779
ROW_CHUNK = 256


def _part_color(index: int) -> tuple[int, int, int]:
    # Odd multiplier is bijective mod 2^24, giving every uint16 part ID a unique,
    # invertible RGB color while reserving (0, 0, 0) for background index 0.
    code = (index * COLOR_MULTIPLIER) & 0xFFFFFF
    return (code >> 16) & 0xFF, (code >> 8) & 0xFF, code & 0xFF


def _validate_parts(spec: dict[str, Any], input_path: Path) -> list[str]:
    parts = spec.get("parts")
    if (
        not isinstance(parts, list)
        or not parts
        or parts[0] != ""
        or not all(isinstance(p, str) for p in parts)
    ):
        raise ValueError(f"input '{input_path}' has invalid spec.parts")
    return parts


def inspect_parts(input_path: Path, dest_dir: Path, voxlet_bin: Path | str = "voxlet") -> tuple[Path, Path]:
    """Write ownership.png and parts.json from a validated .vxrig file into dest_dir."""
    voxlet_cmd = str(voxlet_bin)
    if not voxlet_cmd.strip():
        raise ValueError("--voxlet path must not be empty")
    if input_path.suffix.lower() != ".vxrig":
        raise ValueError(f"input asset '{input_path}' must have a .vxrig extension")
    if not input_path.is_file():
        raise FileNotFoundError(f"input .vxrig file does not exist: {input_path}")

    check_report = _run_native_check(voxlet_cmd, input_path)
    with input_path.open("rb") as src_fh:
        spec, motion_start, _ = _parse_spec_and_layout(src_fh, input_path, check_report)
        parts = _validate_parts(spec, input_path)
        width, height = int(spec["size"][0]), int(spec["size"][1])
        owners_len = width * height * 2
        src_fh.seek(motion_start - owners_len)
        owners_bytes = src_fh.read(owners_len)
        if len(owners_bytes) != owners_len:
            raise ValueError(f"input '{input_path}' truncated while reading owners")

    owners = np.frombuffer(owners_bytes, dtype="<u2").reshape((height, width))
    n_parts = len(parts)
    if owners.size and int(owners.max()) >= n_parts:
        raise ValueError(
            f"input '{input_path}' owner index {int(owners.max())} out of range 0..{n_parts - 1}"
        )

    lut = np.zeros((n_parts, 4), dtype=np.uint8)
    for idx in range(1, n_parts):
        lut[idx, :3] = _part_color(idx)
        lut[idx, 3] = 255
    rgba = lut[owners]

    counts = np.bincount(owners.ravel(), minlength=n_parts)
    x0 = np.full(n_parts, width, dtype=np.int32)
    y0 = np.full(n_parts, height, dtype=np.int32)
    x1 = np.full(n_parts, -1, dtype=np.int32)
    y1 = np.full(n_parts, -1, dtype=np.int32)
    for row_start in range(0, height, ROW_CHUNK):
        chunk = owners[row_start : row_start + ROW_CHUNK]
        ys, xs = np.nonzero(chunk)
        if ys.size:
            nz = chunk[ys, xs]
            gy = ys + row_start
            np.minimum.at(x0, nz, xs)
            np.minimum.at(y0, nz, gy)
            np.maximum.at(x1, nz, xs)
            np.maximum.at(y1, nz, gy)

    report = {
        "asset": spec.get("asset"),
        "size": [width, height],
        "parts": [
            {
                "index": idx,
                "id": parts[idx],
                "color": [int(lut[idx, 0]), int(lut[idx, 1]), int(lut[idx, 2])],
                "count": int(counts[idx]),
                "box": None
                if counts[idx] == 0
                else [int(x0[idx]), int(y0[idx]), int(x1[idx]) + 1, int(y1[idx]) + 1],
            }
            for idx in range(1, n_parts)
        ],
    }

    created_dir = _prepare_dest_dir(dest_dir)
    png_path, json_path = dest_dir / OWNERSHIP_PNG_NAME, dest_dir / PARTS_JSON_NAME
    created_files: list[Path] = []
    try:
        with png_path.open("xb") as png_fh:
            created_files.append(png_path)
            Image.fromarray(rgba).save(png_fh, format="PNG")
        with json_path.open("xb") as json_fh:
            created_files.append(json_path)
            json_fh.write(json.dumps(report, indent=2, ensure_ascii=False).encode("utf-8") + b"\n")
    except BaseException:
        for path in reversed(created_files):
            with contextlib.suppress(OSError):
                path.unlink(missing_ok=True)
        if created_dir:
            with contextlib.suppress(OSError):
                dest_dir.rmdir()
        raise
    return png_path, json_path


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Inspect packed base pixel ownership from a validated .vxrig asset."
    )
    parser.add_argument("input", type=Path, help="Input .vxrig file path")
    parser.add_argument("dest", type=Path, help="Output directory (must be new or empty)")
    parser.add_argument("--voxlet", default="voxlet", help="Native voxlet CLI binary (default: voxlet)")
    args = parser.parse_args(argv)
    try:
        png_path, json_path = inspect_parts(args.input, args.dest, args.voxlet)
    except Exception as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    print(f"OK: wrote {png_path} and {json_path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
