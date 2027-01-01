from __future__ import annotations

import io
import json
import math
import os
import stat
import subprocess
import tempfile
from pathlib import Path
from typing import Any

_ALLOWED_OPS = frozenset({"pose", "step", "direct", "reset"})
_MAX_CLIP_BYTES, _MAX_REQUESTS = 16 * 1024 * 1024, 100_000
_MAX_REPLY_LINE_BYTES, _MAX_STDOUT_BYTES, _TIMEOUT_SECONDS = 1 * 1024 * 1024, 128 * 1024 * 1024, 120.0


def load_json(text: str, *, context: str = "JSON") -> Any:
    """Parse JSON while rejecting duplicate keys, non-finite numbers, and excessive nesting."""

    def _pairs(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
        obj: dict[str, Any] = {}
        for key, value in pairs:
            if key in obj:
                raise ValueError(f"{context}: duplicate JSON key {key!r}")
            obj[key] = value
        return obj

    def _float(token: str) -> float:
        value = float(token)
        if not math.isfinite(value):
            raise ValueError(f"{context}: non-finite JSON number {token!r}")
        return value

    def _const(token: str) -> Any:
        raise ValueError(f"{context}: non-finite JSON constant {token!r}")

    try:
        return json.loads(text, object_pairs_hook=_pairs, parse_float=_float, parse_constant=_const)
    except (json.JSONDecodeError, RecursionError) as exc:
        raise ValueError(f"{context}: invalid JSON: {exc}") from exc


def read_regular_text(path: Path, *, max_bytes: int = _MAX_CLIP_BYTES, label: str = "file") -> str:
    """Read a bounded UTF-8 regular file without blocking on pipes/FIFOs."""
    try:
        if not stat.S_ISREG(os.stat(path).st_mode):
            raise ValueError(f"{label} '{path}' must be a regular file")
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NONBLOCK", 0))
        try:
            st = os.fstat(fd)
            if not stat.S_ISREG(st.st_mode):
                raise ValueError(f"{label} '{path}' must be a regular file")
            if st.st_size > max_bytes:
                raise ValueError(f"{label} '{path}' exceeds {max_bytes} bytes")
            with os.fdopen(fd, "rb") as fh:
                fd = -1
                raw = fh.read(max_bytes + 1)
        finally:
            if fd >= 0:
                os.close(fd)
    except OSError as exc:
        raise ValueError(f"{label} '{path}' is not accessible: {exc}") from exc
    if len(raw) > max_bytes:
        raise ValueError(f"{label} '{path}' exceeds {max_bytes} bytes")
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ValueError(f"{label} '{path}' is not valid UTF-8: {exc}") from exc


def _validate_frame_name(name: str, label: str) -> None:
    stem, dot, ext = name.rpartition(".")
    if (
        not name
        or name in (".", "..")
        or "/" in name
        or "\\" in name
        or not dot
        or not stem
        or ext.lower() != "png"
        or any(ord(ch) <= 0x1F or 0x7F <= ord(ch) <= 0x9F for ch in name)
    ):
        raise ValueError(f"{label}: invalid 'frame' {name!r}: must be a single .png filename")


def _parse_controls(reply: Any, label: str) -> dict[str, float]:
    if not isinstance(reply, dict):
        raise ValueError(f"{label}: expected JSON object reply from rig-live")
    if reply.get("ok") is not True:
        raise ValueError(f"{label}: rig-live rejected request: {reply.get('error', 'unknown error')}")
    raw_controls = reply.get("controls")
    if not isinstance(raw_controls, dict):
        raise ValueError(f"{label}: rig-live reply missing 'controls' object")
    controls: dict[str, float] = {}
    for key, value in raw_controls.items():
        if not isinstance(key, str):
            raise ValueError(f"{label}: control channel name must be a string")
        if isinstance(value, bool) or not isinstance(value, (int, float)):
            raise ValueError(f"{label}: non-finite control value for {key!r}: {value!r}")
        try:
            fvalue = float(value)
        except OverflowError as exc:
            raise ValueError(f"{label}: non-finite control value for {key!r}: {value!r}") from exc
        if not math.isfinite(fvalue):
            raise ValueError(f"{label}: non-finite control value for {key!r}: {value!r}")
        controls[key] = fvalue
    return controls


def _check_op(obj: Any, label: str) -> str:
    if not isinstance(obj, dict):
        raise ValueError(f"{label}: request must be a JSON object")
    op = obj.get("op")
    if not isinstance(op, str) or op not in _ALLOWED_OPS:
        raise ValueError(f"{label}: unsupported or missing 'op': {op!r}")
    return op


def _run_session(
    voxlet: str, rig: Path, requests: list[dict[str, Any]], labels: list[str]
) -> list[dict[str, float]]:
    if not requests:
        return []
    if len(requests) > _MAX_REQUESTS:
        raise ValueError(f"too many rig-live requests ({len(requests)} > {_MAX_REQUESTS})")

    encoded: list[str] = []
    for req, label in zip(requests, labels):
        _check_op(req, label)
        if "frame" in req or "draw" in req:
            raise ValueError(f"{label}: 'frame' and 'draw' are not allowed in headless rig-live")
        try:
            encoded.append(json.dumps(req, allow_nan=False, separators=(",", ":")))
        except (TypeError, ValueError) as exc:
            raise ValueError(f"{label}: failed encoding request: {exc}") from exc
    payload = ("\n".join(encoded) + "\n").encode("utf-8")

    with tempfile.TemporaryFile() as fout:
        try:
            proc = subprocess.run(
                [voxlet, "rig-live", str(Path(rig).absolute())],
                input=payload,
                stdout=fout,
                stderr=subprocess.PIPE,
                timeout=_TIMEOUT_SECONDS,
                check=False,
            )
        except subprocess.TimeoutExpired as exc:
            raise ValueError(f"voxlet rig-live ({rig}) timed out after {_TIMEOUT_SECONDS:g}s") from exc
        except OSError as exc:
            raise ValueError(f"failed launching voxlet rig-live ({voxlet!r} {rig}): {exc}") from exc
        if proc.returncode != 0:
            stderr = (proc.stderr or b"")[:4096].decode("utf-8", errors="replace").strip()
            raise ValueError(f"voxlet rig-live ({rig}) exited with code {proc.returncode}: {stderr}")
        fout.seek(0)
        results: list[dict[str, float]] = []
        total_bytes = 0
        while raw_line := fout.readline(_MAX_REPLY_LINE_BYTES + 1):
            if len(raw_line) > _MAX_REPLY_LINE_BYTES:
                raise ValueError(f"voxlet rig-live ({rig}) reply line exceeds {_MAX_REPLY_LINE_BYTES} bytes")
            total_bytes += len(raw_line)
            if total_bytes > _MAX_STDOUT_BYTES:
                raise ValueError(f"voxlet rig-live ({rig}) output exceeds {_MAX_STDOUT_BYTES} bytes")
            try:
                line = raw_line.decode("utf-8").strip()
            except UnicodeDecodeError as exc:
                raise ValueError(f"voxlet rig-live ({rig}) emitted invalid UTF-8: {exc}") from exc
            if not line:
                continue
            if len(results) >= len(labels):
                raise ValueError(
                    f"voxlet rig-live ({rig}) reply count mismatch: expected {len(labels)}, got more"
                )
            label = labels[len(results)]
            results.append(_parse_controls(load_json(line, context=label), label))

    if len(results) != len(labels):
        raise ValueError(
            f"voxlet rig-live ({rig}) reply count mismatch: expected {len(labels)}, got {len(results)}"
        )
    return results


def run_native(voxlet: str, rig: Path, requests: list[dict[str, Any]]) -> list[dict[str, float]]:
    """Run a sequence of rig-live requests in one headless native process and return controls."""
    return _run_session(voxlet, rig, requests, [f"request {idx}" for idx in range(1, len(requests) + 1)])


def load_clip(path: Path, voxlet: str, rig: Path) -> list[dict[str, float]]:
    """Validate an NDJSON playback clip, execute it via native rig-live, and return sampled controls."""
    text = read_regular_text(path, max_bytes=_MAX_CLIP_BYTES, label="clip")
    requests, labels, sampled = [], [], []
    for line_no, raw_line in enumerate(io.StringIO(text, newline="\n"), 1):
        stripped = raw_line.strip()
        if not stripped:
            continue
        label = f"{path}:{line_no}"
        if len(requests) >= _MAX_REQUESTS:
            raise ValueError(f"{label}: clip exceeds maximum of {_MAX_REQUESTS} requests")
        obj = load_json(stripped, context=label)
        op = _check_op(obj, label)
        frame = obj.pop("frame", None)
        if frame is not None:
            if not isinstance(frame, str):
                raise ValueError(f"{label}: invalid 'frame' field: expected filename string")
            _validate_frame_name(frame, label)
        draw = obj.pop("draw", None)
        if draw is not None and not isinstance(draw, bool):
            raise ValueError(f"{label}: invalid 'draw' field: expected boolean")
        if op in ("step", "direct") or (op in ("pose", "reset") and (frame is not None or draw is True)):
            sampled.append(len(requests))
        requests.append(obj)
        labels.append(label)

    if not requests:
        raise ValueError(f"{path}: clip contains no requests")
    if not sampled and all(req["op"] in ("pose", "reset") for req in requests):
        sampled = [idx for idx, req in enumerate(requests) if req["op"] == "pose"]
    if not sampled:
        raise ValueError(f"{path}: clip produced no sampled frames")
    controls = _run_session(voxlet, rig, requests, labels)
    return [controls[idx] for idx in sampled]
