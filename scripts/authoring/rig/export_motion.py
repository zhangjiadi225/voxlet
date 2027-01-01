"""Export motion specification and binary payload from a validated .vxrig file."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import stat
import struct
import subprocess
import sys
from typing import Any, Sequence

MAGIC = b"VXLRIG01"
HEADER_LEN = 12
MAX_FILE_BYTES = 512 * 1024 * 1024
MAX_JSON_BYTES = 16 * 1024 * 1024
MAX_DIM = 8192
MAX_PIXELS = 16 * 1024 * 1024
COPY_CHUNK_BYTES = 4 * 1024 * 1024
MOTION_JSON_NAME = "motion.json"
MOTION_BIN_NAME = "motion.bin"


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _run_native_check(voxlet_cmd: str, input_path: Path) -> dict[str, Any]:
    """Validate input_path with the native `voxlet check --json` command."""
    try:
        proc = subprocess.run(
            [voxlet_cmd, "check", "--json", str(input_path.absolute())],
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as exc:
        raise RuntimeError(f"failed to execute voxlet binary '{voxlet_cmd}': {exc}") from exc

    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout or "").strip()
        if detail:
            raise ValueError(f"voxlet check rejected '{input_path}': {detail}")
        raise ValueError(
            f"voxlet check rejected '{input_path}' with exit code {proc.returncode}"
        )

    try:
        report = json.loads(proc.stdout)
    except ValueError as exc:
        raise RuntimeError(
            f"voxlet check returned invalid JSON for '{input_path}': {exc}"
        ) from exc

    if (
        not isinstance(report, dict)
        or report.get("ok") is not True
        or report.get("kind") != "particle_rig"
    ):
        raise ValueError(
            f"voxlet check did not validate '{input_path}' as a particle_rig asset"
        )
    return report


def _prepare_dest_dir(dest_dir: Path) -> bool:
    """Validate and prepare dest_dir without overwriting non-empty targets.

    Returns True when dest_dir was newly created by this call.
    """
    if dest_dir.is_symlink():
        raise ValueError(f"destination '{dest_dir}' must not be a symlink")
    if dest_dir.exists():
        if not dest_dir.is_dir():
            raise ValueError(
                f"destination '{dest_dir}' already exists and is not a directory"
            )
        if next(dest_dir.iterdir(), None) is not None:
            raise FileExistsError(
                f"destination directory '{dest_dir}' is not empty; refusing to overwrite"
            )
        return False

    dest_dir.mkdir(parents=True, exist_ok=False)
    return True


def _parse_spec_and_layout(
    fh: Any,
    input_path: Path,
    check_report: dict[str, Any],
) -> tuple[dict[str, Any], int, int]:
    """Read and verify the .vxrig header and JSON spec, returning (spec, motion_start, motion_size)."""
    st = os.fstat(fh.fileno())
    if not stat.S_ISREG(st.st_mode):
        raise ValueError(f"input '{input_path}' must be a regular file")
    file_size = st.st_size
    if file_size < HEADER_LEN or file_size > MAX_FILE_BYTES:
        raise ValueError(
            f"input '{input_path}' size {file_size} out of allowed range {HEADER_LEN}..{MAX_FILE_BYTES}"
        )

    header = fh.read(HEADER_LEN)
    if len(header) != HEADER_LEN:
        raise ValueError(f"input '{input_path}' truncated while reading header")
    if header[:8] != MAGIC:
        raise ValueError(f"input '{input_path}' has invalid .vxrig magic header")

    (json_len,) = struct.unpack("<I", header[8:12])
    if json_len == 0 or json_len > MAX_JSON_BYTES:
        raise ValueError(
            f"input '{input_path}' JSON spec length {json_len} out of range 1..{MAX_JSON_BYTES}"
        )

    payload_start = HEADER_LEN + json_len
    if payload_start > file_size:
        raise ValueError(
            f"input '{input_path}' JSON spec truncated (need {payload_start} bytes, have {file_size})"
        )

    spec_bytes = fh.read(json_len)
    if len(spec_bytes) != json_len:
        raise ValueError(f"input '{input_path}' truncated while reading JSON spec")
    try:
        spec = json.loads(spec_bytes.decode("utf-8"))
    except (UnicodeDecodeError, ValueError) as exc:
        raise ValueError(f"input '{input_path}' has invalid JSON spec: {exc}") from exc

    if not isinstance(spec, dict):
        raise ValueError(f"input '{input_path}' JSON spec must be an object")

    size = spec.get("size")
    if (
        not isinstance(size, list)
        or len(size) != 2
        or not _is_int(size[0])
        or not _is_int(size[1])
    ):
        raise ValueError(f"input '{input_path}' has invalid spec.size: {size!r}")

    width, height = int(size[0]), int(size[1])
    if not (1 <= width <= MAX_DIM and 1 <= height <= MAX_DIM):
        raise ValueError(
            f"input '{input_path}' spec.size [{width}, {height}] out of allowed range 1..{MAX_DIM}"
        )
    pixel_count = width * height
    if pixel_count > MAX_PIXELS:
        raise ValueError(
            f"input '{input_path}' pixel count {pixel_count} exceeds maximum {MAX_PIXELS}"
        )

    # Guard against the file changing between `voxlet check` and opening it here.
    if check_report.get("asset") != spec.get("asset") or check_report.get("size") != [
        width,
        height,
    ]:
        raise ValueError(f"input '{input_path}' changed after voxlet check validation")

    # Payload begins with straight RGBA8 (4 bytes/px) followed by u16le owners (2 bytes/px).
    motion_start = payload_start + pixel_count * 6
    if motion_start > file_size:
        raise ValueError(
            f"input '{input_path}' payload too short for base RGBA and owners "
            f"(need {motion_start} bytes, have {file_size})"
        )

    return spec, motion_start, file_size - motion_start


def export_motion(
    input_path: Path,
    dest_dir: Path,
    voxlet_bin: Path | str = "voxlet",
) -> tuple[Path, Path]:
    """Extract motion.json and motion.bin from a validated .vxrig file into dest_dir."""
    voxlet_cmd = str(voxlet_bin)
    if not voxlet_cmd.strip():
        raise ValueError("--voxlet path must not be empty")
    if input_path.suffix.lower() != ".vxrig":
        raise ValueError(f"input asset '{input_path}' must have a .vxrig extension")
    if not input_path.is_file():
        raise FileNotFoundError(f"input .vxrig file does not exist: {input_path}")

    check_report = _run_native_check(voxlet_cmd, input_path)

    with input_path.open("rb") as src_fh:
        spec, motion_start, motion_size = _parse_spec_and_layout(
            src_fh, input_path, check_report
        )

        created_dir = _prepare_dest_dir(dest_dir)
        motion_bin_path = dest_dir / MOTION_BIN_NAME
        motion_json_path = dest_dir / MOTION_JSON_NAME
        created_files: list[Path] = []

        try:
            src_fh.seek(motion_start)
            written = 0
            with motion_bin_path.open("xb") as bin_fh:
                created_files.append(motion_bin_path)
                while True:
                    chunk = src_fh.read(COPY_CHUNK_BYTES)
                    if not chunk:
                        break
                    written += len(chunk)
                    if written > motion_size:
                        raise ValueError(
                            f"input '{input_path}' grew while reading motion payload"
                        )
                    bin_fh.write(chunk)

            if written != motion_size:
                raise ValueError(
                    f"input '{input_path}' truncated while reading motion payload "
                    f"(expected {motion_size} bytes, got {written})"
                )

            # Preserve spec key order and offsets relative to the full .vxrig payload.
            motion_json_bytes = json.dumps(
                {"spec": spec, "payload": MOTION_BIN_NAME},
                separators=(",", ":"),
                ensure_ascii=False,
            ).encode("utf-8")

            with motion_json_path.open("xb") as json_fh:
                created_files.append(motion_json_path)
                json_fh.write(motion_json_bytes)
        except BaseException:
            for path in reversed(created_files):
                try:
                    if path.exists():
                        path.unlink()
                except OSError:
                    pass
            if created_dir:
                try:
                    dest_dir.rmdir()
                except OSError:
                    pass
            raise

    return motion_json_path, motion_bin_path


def _parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Export motion.json and motion.bin from a validated .vxrig asset "
            "for byte-exact reconstruction with scripts/authoring/rig."
        )
    )
    parser.add_argument("input", type=Path, help="Input .vxrig file path")
    parser.add_argument(
        "dest",
        type=Path,
        help="Output directory (must not exist or must be empty)",
    )
    parser.add_argument(
        "--voxlet",
        default="voxlet",
        help="Path or command name for the native voxlet CLI binary (default: voxlet)",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = _parse_args(argv)
    try:
        motion_json, motion_bin = export_motion(
            input_path=args.input,
            dest_dir=args.dest,
            voxlet_bin=args.voxlet,
        )
    except Exception as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    print(f"OK: exported {motion_json} and {motion_bin}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
