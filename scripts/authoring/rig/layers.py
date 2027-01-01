"""Generic layered 2D asset loader and validator for `.vxrig` authoring."""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import stat
from typing import Any, Optional

import numpy as np
from PIL import Image

# Limits aligned with `crates/voxlet-sim/src/particle_rig/decode.rs`.
MAX_DIM = 8192
MAX_PIXELS = 16 * 1024 * 1024
MAX_PARTS = 65535
MAX_MANIFEST_BYTES = 16 * 1024 * 1024

_REQUIRED_PART_KEYS = ("index", "id", "file", "origin", "size")
_HEX_DIGITS = frozenset("0123456789abcdefABCDEF")


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _parse_int_pair(value: Any, label: str) -> tuple[int, int]:
    if (
        not isinstance(value, (list, tuple))
        or len(value) != 2
        or not _is_int(value[0])
        or not _is_int(value[1])
    ):
        raise ValueError(f"{label} must be a pair of integers, got {value!r}")
    return int(value[0]), int(value[1])


def _read_bounded_bytes(path: Path, max_bytes: int, label: str) -> bytes:
    with path.open("rb") as fh:
        st = os.fstat(fh.fileno())
        if not stat.S_ISREG(st.st_mode):
            raise ValueError(f"{label} must be a regular file: {path}")
        if st.st_size > max_bytes:
            raise ValueError(
                f"{path}: size {st.st_size} exceeds limit of {max_bytes} bytes"
            )
        data = fh.read(max_bytes + 1)
    if len(data) > max_bytes:
        raise ValueError(f"{path}: size exceeds limit of {max_bytes} bytes")
    return data


def _sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _resolve_within(root: Path, rel_str: str, label: str) -> Path:
    if not isinstance(rel_str, str) or not rel_str:
        raise ValueError(f"{label}: path must be a non-empty string")
    if "\x00" in rel_str or "\\" in rel_str:
        raise ValueError(f"{label}: invalid path {rel_str!r}")
    rel = Path(rel_str)
    if rel.is_absolute() or ".." in rel.parts or not rel.parts:
        raise ValueError(f"{label}: path escapes asset root: {rel_str!r}")
    resolved = (root / rel).resolve()
    if resolved == root or not resolved.is_relative_to(root):
        raise ValueError(f"{label}: resolved path escapes asset root: {rel_str!r}")
    if not resolved.is_file():
        raise FileNotFoundError(f"{label}: missing file {root / rel}")
    return resolved


def _load_rgba_png(path: Path, expected_size: tuple[int, int]) -> np.ndarray:
    with Image.open(path) as im:
        if im.format != "PNG":
            raise ValueError(f"{path}: expected PNG format, got {im.format!r}")
        if im.mode != "RGBA":
            raise ValueError(f"{path}: expected RGBA mode, got {im.mode!r}")
        if im.size != expected_size:
            raise ValueError(f"{path}: expected size {expected_size}, got {im.size}")
        return np.array(im, dtype=np.uint8, copy=True)


def load_layers(
    root: Path,
    *,
    used_paths: Optional[list[Path]] = None,
) -> tuple[str, int, int, list[str], bytes, bytes]:
    """Load and validate a layered 2D asset directory for `.vxrig` compilation.

    Returns ``(sha256, width, height, parts, rgba_bytes, owners_bytes)`` where:
    - ``sha256`` is the lowercase hex SHA-256 digest of ``source.png``.
    - ``width`` and ``height`` are the canvas dimensions in native pixels.
    - ``parts`` starts with ``""`` at index 0 followed by part IDs in 1..N order.
    - ``rgba_bytes`` is row-major straight RGBA8 reconstructed from part layers
      (preserving recolored RGB with identical alpha to ``source.png``).
    - ``owners_bytes`` is row-major little-endian u16 part indices (0 = background).
    """
    root_path = Path(root).resolve()
    if not root_path.is_dir():
        raise FileNotFoundError(f"Asset root directory does not exist: {root_path}")

    manifest_path = _resolve_within(root_path, "manifest.json", "manifest.json")
    source_path = _resolve_within(root_path, "source.png", "source.png")
    if used_paths is not None:
        used_paths.extend((root_path, manifest_path, source_path))

    manifest_raw = _read_bounded_bytes(manifest_path, MAX_MANIFEST_BYTES, "manifest.json")
    manifest = json.loads(manifest_raw.decode("utf-8"))
    if not isinstance(manifest, dict):
        raise ValueError(f"{manifest_path}: root JSON must be an object")

    width, height = manifest.get("width"), manifest.get("height")
    if (
        not _is_int(width)
        or not _is_int(height)
        or not (1 <= width <= MAX_DIM and 1 <= height <= MAX_DIM)
    ):
        raise ValueError(
            f"{manifest_path}: canvas dimensions [{width!r}, {height!r}] "
            f"out of allowed range 1..={MAX_DIM}"
        )
    width, height = int(width), int(height)
    if width * height > MAX_PIXELS:
        raise ValueError(
            f"{manifest_path}: canvas pixel count {width * height} exceeds limit {MAX_PIXELS}"
        )

    actual_sha256 = _sha256_file(source_path)
    expected_sha256 = manifest.get("sha256")
    if expected_sha256 is not None:
        if (
            not isinstance(expected_sha256, str)
            or len(expected_sha256) != 64
            or not all(ch in _HEX_DIGITS for ch in expected_sha256)
        ):
            raise ValueError(f"{manifest_path}: invalid sha256 field: {expected_sha256!r}")
        if actual_sha256 != expected_sha256.lower():
            raise ValueError(
                f"{source_path}: sha256 mismatch "
                f"(expected {expected_sha256.lower()}, got {actual_sha256})"
            )

    parts_list = manifest.get("parts")
    if not isinstance(parts_list, list) or not parts_list:
        raise ValueError(f"{manifest_path}: 'parts' must be a non-empty list")
    if len(parts_list) > MAX_PARTS:
        raise ValueError(
            f"{manifest_path}: part count {len(parts_list)} exceeds u16 limit {MAX_PARTS}"
        )

    source_rgba = _load_rgba_png(source_path, (width, height))
    seen_ids: set[str] = set()
    names: dict[int, str] = {}
    rebuilt_rgba = np.zeros((height, width, 4), dtype=np.uint8)
    rebuilt_owner = np.zeros((height, width), dtype=np.uint16)

    for entry_idx, entry in enumerate(parts_list):
        if not isinstance(entry, dict):
            raise ValueError(f"{manifest_path}: parts[{entry_idx}] must be an object")
        missing = [k for k in _REQUIRED_PART_KEYS if k not in entry]
        if missing:
            raise ValueError(
                f"{manifest_path}: parts[{entry_idx}] ({entry.get('id')!r}) "
                f"missing required keys {missing}"
            )

        part_id = entry["id"]
        if not isinstance(part_id, str) or not part_id.strip():
            raise ValueError(f"{manifest_path}: parts[{entry_idx}] has invalid id {part_id!r}")
        if part_id in seen_ids:
            raise ValueError(f"{manifest_path}: duplicate part id {part_id!r}")
        seen_ids.add(part_id)

        index = entry["index"]
        if not _is_int(index) or not (1 <= index <= MAX_PARTS):
            raise ValueError(f"{manifest_path}: part {part_id!r} has invalid index {index!r}")
        index = int(index)
        if index in names:
            raise ValueError(
                f"{manifest_path}: duplicate part index {index} for "
                f"{part_id!r} and {names[index]!r}"
            )

        ox, oy = _parse_int_pair(entry["origin"], f"{manifest_path}: part {part_id!r} origin")
        pw, ph = _parse_int_pair(entry["size"], f"{manifest_path}: part {part_id!r} size")
        if ox < 0 or oy < 0 or pw <= 0 or ph <= 0 or ox + pw > width or oy + ph > height:
            raise ValueError(
                f"{manifest_path}: part {part_id!r} rect origin=({ox},{oy}) "
                f"size=({pw},{ph}) out of canvas bounds ({width},{height})"
            )

        rel_file = entry["file"]
        layer_path = _resolve_within(root_path, rel_file, f"{manifest_path}: part {part_id!r} file")
        if layer_path.suffix.lower() != ".png":
            raise ValueError(
                f"{manifest_path}: part {part_id!r} file must be a PNG, got {rel_file!r}"
            )
        if used_paths is not None:
            used_paths.append(layer_path)

        layer_rgba = _load_rgba_png(layer_path, (pw, ph))
        layer_mask = layer_rgba[..., 3] > 0
        actual_count = int(np.count_nonzero(layer_mask))
        if actual_count == 0:
            raise ValueError(
                f"{layer_path}: part {part_id!r} layer is empty (0 non-transparent pixels)"
            )

        expected_count = entry.get("count")
        if expected_count is not None:
            if not _is_int(expected_count) or expected_count <= 0:
                raise ValueError(
                    f"{manifest_path}: part {part_id!r} has invalid count {expected_count!r}"
                )
            if actual_count != expected_count:
                raise ValueError(
                    f"{layer_path}: non-transparent pixel count mismatch "
                    f"(expected {expected_count}, got {actual_count})"
                )

        dst_owner = rebuilt_owner[oy : oy + ph, ox : ox + pw]
        overlap = layer_mask & (dst_owner != 0)
        if overlap.any():
            first_conflict = int(dst_owner[overlap][0])
            raise ValueError(
                f"{layer_path}: overlaps {int(np.count_nonzero(overlap))} pixels "
                f"with part {names[first_conflict]!r} (index {first_conflict})"
            )

        dst_owner[layer_mask] = index
        rebuilt_rgba[oy : oy + ph, ox : ox + pw][layer_mask] = layer_rgba[layer_mask]
        names[index] = part_id

    if set(names.keys()) != set(range(1, len(parts_list) + 1)):
        raise ValueError(
            f"{manifest_path}: part indices must be contiguous 1..{len(parts_list)}"
        )

    if not np.array_equal(rebuilt_rgba[..., 3], source_rgba[..., 3]):
        diff_count = int(np.count_nonzero(rebuilt_rgba[..., 3] != source_rgba[..., 3]))
        raise ValueError(
            f"{source_path}: reconstructed layer alpha does not match source.png "
            f"({diff_count} mismatched pixels)"
        )

    parts = [""] + [names[i] for i in range(1, len(names) + 1)]
    rgba_bytes = np.ascontiguousarray(rebuilt_rgba, dtype=np.uint8).tobytes()
    owners_bytes = np.ascontiguousarray(rebuilt_owner, dtype="<u2").tobytes()
    return actual_sha256, width, height, parts, rgba_bytes, owners_bytes
