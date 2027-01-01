"""Motion specification and binary payload encoder for standalone .vxrig authoring."""

from __future__ import annotations

import json
import os
from pathlib import Path
import stat
from typing import Any, Optional

HEADER_LEN = 12
MAX_FILE_BYTES = 512 * 1024 * 1024
MAX_JSON_BYTES = 16 * 1024 * 1024
MAX_MOTION_JSON_FILE_BYTES = 32 * 1024 * 1024
MAX_DIM = 8192
MAX_PIXELS = 16 * 1024 * 1024
MAX_PARTS = 65536
DEFAULT_STEP = 3

_SPEC_KEYS = frozenset(
    {
        "asset",
        "size",
        "local",
        "step",
        "parts",
        "channels",
        "fields",
        "overlays",
        "presets",
        "visemes",
        "springs",
    }
)


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def _reject_non_finite_constant(token: str) -> Any:
    raise ValueError(f"Non-finite JSON constant is not allowed: {token!r}")


def _validate_base_inputs(
    asset: str,
    width: int,
    height: int,
    parts: list[str],
) -> None:
    if not isinstance(asset, str) or not asset.strip():
        raise ValueError("asset must be a non-empty string")
    if not (_is_int(width) and _is_int(height)):
        raise ValueError(f"canvas dimensions must be integers, got ({width!r}, {height!r})")
    if not (1 <= width <= MAX_DIM and 1 <= height <= MAX_DIM):
        raise ValueError(f"canvas size [{width}, {height}] out of allowed range 1..={MAX_DIM}")
    if width * height > MAX_PIXELS:
        raise ValueError(f"canvas pixel count {width * height} exceeds maximum {MAX_PIXELS}")
    if not isinstance(parts, list) or not parts:
        raise ValueError("parts must be a non-empty list starting with reserved empty slot 0")
    if len(parts) > MAX_PARTS:
        raise ValueError(f"parts length {len(parts)} exceeds maximum {MAX_PARTS}")
    if parts[0] != "":
        raise ValueError(f"parts[0] must be empty string, got {parts[0]!r}")
    seen: set[str] = set()
    for idx, part in enumerate(parts[1:], start=1):
        if not isinstance(part, str) or not part.strip():
            raise ValueError(f"parts[{idx}] must be a non-empty string")
        if part in seen:
            raise ValueError(f"duplicate part name {part!r} in parts")
        seen.add(part)


def _read_regular_file_bounded(path: Path, max_bytes: int, label: str) -> bytes:
    with path.open("rb") as fh:
        st = os.fstat(fh.fileno())
        if not stat.S_ISREG(st.st_mode):
            raise ValueError(f"{label} must be a regular file: {path}")
        if st.st_size > max_bytes:
            raise ValueError(
                f"{label} size {st.st_size} exceeds maximum budget of {max_bytes} bytes: {path}"
            )
        data = fh.read(max_bytes + 1)
    if len(data) > max_bytes:
        raise ValueError(f"{label} exceeds maximum budget of {max_bytes} bytes: {path}")
    return data


def _resolve_payload_path(base_dir: Path, payload_rel: Any) -> Path:
    if not isinstance(payload_rel, str) or not payload_rel or not payload_rel.strip():
        raise ValueError(
            f"motion.json 'payload' must be a non-empty relative path string, got {payload_rel!r}"
        )
    if "\x00" in payload_rel:
        raise ValueError("motion.json 'payload' path must not contain NUL bytes")
    if "\\" in payload_rel:
        raise ValueError(
            f"motion.json 'payload' must use POSIX relative path separators, got {payload_rel!r}"
        )
    if payload_rel.startswith("~"):
        raise ValueError(f"motion.json 'payload' must be a relative path, got {payload_rel!r}")

    rel_path = Path(payload_rel)
    if rel_path.is_absolute() or not rel_path.parts or ".." in rel_path.parts:
        raise ValueError(
            f"motion.json 'payload' must be a safe relative path without '..': {payload_rel!r}"
        )

    resolved_payload = (base_dir / rel_path).resolve(strict=False)
    try:
        resolved_payload.relative_to(base_dir)
    except ValueError as exc:
        raise ValueError(
            f"motion.json 'payload' escapes motion directory: {payload_rel!r}"
        ) from exc

    if resolved_payload == base_dir:
        raise ValueError(f"motion.json 'payload' must point to a file: {payload_rel!r}")
    if not resolved_payload.exists():
        raise FileNotFoundError(f"Missing motion payload file: {resolved_payload}")
    return resolved_payload


def _validate_spec(
    spec: Any,
    asset: str,
    width: int,
    height: int,
    parts: list[str],
) -> dict[str, Any]:
    if not isinstance(spec, dict):
        raise ValueError("motion.json 'spec' must be a JSON object")

    spec_keys = set(spec.keys())
    missing = sorted(_SPEC_KEYS - spec_keys)
    if missing:
        raise ValueError(f"motion spec missing required fields: {missing}")
    unknown = sorted(spec_keys - _SPEC_KEYS)
    if unknown:
        raise ValueError(f"motion spec contains unknown fields: {unknown}")

    if not isinstance(spec["asset"], str) or spec["asset"] != asset:
        raise ValueError(
            f"motion spec asset mismatch: expected {asset!r}, got {spec['asset']!r}"
        )

    spec_size = spec["size"]
    if (
        not isinstance(spec_size, list)
        or len(spec_size) != 2
        or not all(_is_int(v) for v in spec_size)
        or spec_size != [width, height]
    ):
        raise ValueError(
            f"motion spec size mismatch: expected {[width, height]!r}, got {spec_size!r}"
        )

    spec_parts = spec["parts"]
    if (
        not isinstance(spec_parts, list)
        or not all(isinstance(p, str) for p in spec_parts)
        or spec_parts != parts
    ):
        raise ValueError(f"motion spec parts mismatch: expected {parts!r}, got {spec_parts!r}")

    spec_local = spec["local"]
    if (
        not isinstance(spec_local, list)
        or len(spec_local) != 4
        or not all(_is_int(v) for v in spec_local)
    ):
        raise ValueError(f"motion spec 'local' must be 4 integers, got {spec_local!r}")
    lx, ly, lw, lh = spec_local
    if lx < 0 or ly < 0 or lw <= 0 or lh <= 0 or lx + lw > width or ly + lh > height:
        raise ValueError(
            f"motion spec local [{lx}, {ly}, {lw}, {lh}] exceeds canvas [{width}, {height}]"
        )

    spec_step = spec["step"]
    if not _is_int(spec_step) or not (1 <= spec_step <= MAX_DIM):
        raise ValueError(f"motion spec step {spec_step!r} out of allowed range 1..={MAX_DIM}")

    for dict_field in ("channels", "presets", "visemes"):
        if not isinstance(spec[dict_field], dict):
            raise ValueError(f"motion spec '{dict_field}' must be a JSON object")
    for list_field in ("fields", "overlays", "springs"):
        if not isinstance(spec[list_field], list):
            raise ValueError(f"motion spec '{list_field}' must be a JSON array")

    # Return original dict untouched to preserve exact key order for byte-exact round-trips.
    return spec


def _serialize_spec(spec: dict[str, Any]) -> bytes:
    raw = json.dumps(
        spec,
        separators=(",", ":"),
        ensure_ascii=False,
        allow_nan=False,
    ).encode("utf-8")
    if not (1 <= len(raw) <= MAX_JSON_BYTES):
        raise ValueError(
            f"serialized motion spec length {len(raw)} out of allowed range 1..={MAX_JSON_BYTES}"
        )
    return raw


def encode_motion(
    path: Optional[Path],
    asset: str,
    width: int,
    height: int,
    parts: list[str],
    *,
    used_paths: Optional[list[Path]] = None,
) -> tuple[bytes, bytes]:
    """Build or load the UTF-8 .vxrig JSON header and motion-only binary payload.

    When ``path`` is ``None``, emits a static editable rig covering the full canvas
    with ``step = 3`` and empty channels, fields, overlays, presets, visemes, and springs.
    When ``path`` is provided, loads ``{"spec": ..., "payload": "motion.bin"}``, verifies
    that ``asset``, ``size``, and ``parts`` match the reconstructed layers, enforces safe
    relative payload resolution and container size limits, and returns the compact UTF-8
    spec header alongside the raw motion payload bytes (excluding base RGBA and owners).
    """
    _validate_base_inputs(asset, width, height, parts)
    base_payload_bytes = width * height * 6

    if path is None:
        # Preserve canonical key order for generic static .vxrig headers.
        spec: dict[str, Any] = {
            "asset": asset,
            "size": [width, height],
            "local": [0, 0, width, height],
            "step": DEFAULT_STEP,
            "parts": list(parts),
            "channels": {},
            "fields": [],
            "overlays": [],
            "presets": {},
            "visemes": {},
            "springs": [],
        }
        spec_bytes = _serialize_spec(spec)
        total = HEADER_LEN + len(spec_bytes) + base_payload_bytes
        if total > MAX_FILE_BYTES:
            raise ValueError(f"vxrig size {total} exceeds maximum budget of {MAX_FILE_BYTES} bytes")
        return spec_bytes, b""

    motion_resolved = Path(path).resolve(strict=True)
    if used_paths is not None:
        used_paths.append(motion_resolved)

    motion_raw = _read_regular_file_bounded(
        motion_resolved, MAX_MOTION_JSON_FILE_BYTES, "motion.json"
    )
    doc = json.loads(
        motion_raw.decode("utf-8"),
        parse_constant=_reject_non_finite_constant,
    )
    if not isinstance(doc, dict):
        raise ValueError(f"{motion_resolved}: root JSON must be an object")
    if "spec" not in doc:
        raise ValueError(f"{motion_resolved}: missing required 'spec' object")
    if "payload" not in doc:
        raise ValueError(f"{motion_resolved}: missing required 'payload' path")

    spec = _validate_spec(doc["spec"], asset, width, height, parts)
    spec_bytes = _serialize_spec(spec)

    max_motion_bytes = MAX_FILE_BYTES - HEADER_LEN - len(spec_bytes) - base_payload_bytes
    if max_motion_bytes < 0:
        raise ValueError(
            f"vxrig base header and pixel payload exceed maximum budget of {MAX_FILE_BYTES} bytes"
        )

    payload_path = _resolve_payload_path(motion_resolved.parent, doc["payload"])
    if used_paths is not None:
        used_paths.append(payload_path)
    motion_payload = _read_regular_file_bounded(payload_path, max_motion_bytes, "motion payload")
    return spec_bytes, motion_payload


def encode_compiled_motion(
    spec: dict[str, Any],
    motion_payload: bytes,
    asset: str,
    width: int,
    height: int,
    parts: list[str],
) -> tuple[bytes, bytes]:
    """Validate, serialize, and budget-check a compiled motion spec and payload."""
    _validate_base_inputs(asset, width, height, parts)
    if not isinstance(motion_payload, (bytes, bytearray)):
        raise ValueError("compiled motion payload must be bytes")
    payload_bytes = bytes(motion_payload)
    validated_spec = _validate_spec(spec, asset, width, height, parts)
    spec_bytes = _serialize_spec(validated_spec)
    total = HEADER_LEN + len(spec_bytes) + width * height * 6 + len(payload_bytes)
    if total > MAX_FILE_BYTES:
        raise ValueError(f"vxrig size {total} exceeds maximum budget of {MAX_FILE_BYTES} bytes")
    return spec_bytes, payload_bytes
