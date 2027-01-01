"""Thread-safe subprocess bridge between the local editor server and `voxlet rig-edit`."""

from __future__ import annotations

from collections import OrderedDict
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import threading
from typing import Any

_PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
_MAX_FRAMES = 4
_MAX_PROJECT_NAME_LEN = 80
_SAFE_PROJECT_RE = re.compile(r"^[A-Za-z0-9_-]+\.vxedit$")


def _read_png_frame(path: Path) -> bytes:
    """Read a regular PNG file from disk and verify its signature."""
    if path.is_symlink():
        raise RuntimeError("Refusing to read symlinked frame file")
    if not path.is_file():
        raise RuntimeError("GPU frame PNG was not produced")
    data = path.read_bytes()
    if not data.startswith(_PNG_SIGNATURE):
        raise RuntimeError("GPU frame PNG has invalid signature")
    return data


def _is_safe_project_name(name: str) -> bool:
    """Return True if `name` is a safe single-component `.vxedit` filename."""
    return len(name) <= _MAX_PROJECT_NAME_LEN and _SAFE_PROJECT_RE.match(name) is not None


class Bridge:
    """Single persistent `voxlet rig-edit` subprocess bridge with bounded frame memory."""

    def __init__(self, exe: Path, asset: Path, out: Path) -> None:
        self._exe = Path(exe).resolve()
        self._asset = Path(asset).resolve()
        self._out = Path(out).resolve()
        self._out.mkdir(parents=True, exist_ok=True)

        # Instance-isolated synchronization, temporary frame file, and bounded frame ring.
        self._lock = threading.Lock()
        self._frame_name = f"_voxlet_frame_{secrets.token_hex(8)}.png"
        self._frame_path = self._out / self._frame_name
        self._frames: OrderedDict[int, bytes] = OrderedDict()
        self._frame_seq = 0
        self._closed = False
        self._proc: subprocess.Popen[str] | None = None

        cmd = [
            str(self._exe),
            "rig-edit",
            str(self._asset),
            "--out",
            str(self._out),
        ]
        try:
            self._proc = subprocess.Popen(
                cmd,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                text=True,
                encoding="utf-8",
                bufsize=1,
            )
            # Verify the child process is ready before serving requests.
            reply = self.command({"op": "describe"})
            if reply.get("ok") is not True:
                raise RuntimeError(str(reply.get("error", "voxlet rig-edit failed initial describe")))
        except Exception:
            self.close()
            raise

    def __enter__(self) -> Bridge:
        return self

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.close()

    def command(self, req: dict[str, Any]) -> dict[str, Any]:
        """Send one JSONL command to `voxlet rig-edit` and optionally capture a PNG frame."""
        if not isinstance(req, dict):
            raise ValueError("Request must be a dict")
        if "frame" in req:
            raise ValueError("Request must not include 'frame'")

        payload = dict(req)
        want_frame = payload.pop("want_frame", False)
        if not isinstance(want_frame, bool):
            raise ValueError("'want_frame' must be a boolean")

        if want_frame:
            payload["frame"] = self._frame_name

        try:
            wire = json.dumps(payload, separators=(",", ":"), allow_nan=False) + "\n"
        except (TypeError, ValueError) as exc:
            raise ValueError(f"Request is not valid JSON: {exc}") from exc

        # Hold the lock across send, receive, and frame snapshot to keep the
        # single subprocess pipe and reused temporary PNG file consistent.
        with self._lock:
            if self._closed:
                raise RuntimeError("Bridge is closed")
            proc = self._proc
            if proc is None or proc.poll() is not None or proc.stdin is None or proc.stdout is None:
                raise RuntimeError("voxlet rig-edit process is not running")

            if want_frame:
                self._unlink_frame_file()

            try:
                proc.stdin.write(wire)
                proc.stdin.flush()
                line = proc.stdout.readline()
            except OSError as exc:
                raise RuntimeError(f"Failed communicating with voxlet rig-edit: {exc}") from exc

            if not line:
                code = proc.poll()
                raise RuntimeError(f"voxlet rig-edit exited unexpectedly (code={code})")

            try:
                reply = json.loads(line)
            except json.JSONDecodeError as exc:
                raise RuntimeError(f"Invalid JSON reply from voxlet rig-edit: {exc}") from exc

            if not isinstance(reply, dict):
                raise RuntimeError("Invalid reply object from voxlet rig-edit")

            if want_frame and reply.get("ok") is True:
                try:
                    png_bytes = _read_png_frame(self._frame_path)
                finally:
                    self._unlink_frame_file()

                self._frame_seq += 1
                frame_id = self._frame_seq
                self._frames[frame_id] = png_bytes
                while len(self._frames) > _MAX_FRAMES:
                    self._frames.popitem(last=False)
                reply["frame_url"] = f"/frame/{frame_id}.png"
            elif want_frame:
                self._unlink_frame_file()

            return reply

    def frame(self, n: int) -> bytes | None:
        """Return cached PNG bytes for frame sequence `n`, or None if evicted/missing."""
        if isinstance(n, bool) or not isinstance(n, int):
            return None
        with self._lock:
            return self._frames.get(n)

    def projects(self) -> list[str]:
        """List safe `.vxedit` project filenames in the output directory."""
        with self._lock:
            names: list[str] = []
            try:
                with os.scandir(self._out) as entries:
                    for entry in entries:
                        if not _is_safe_project_name(entry.name):
                            continue
                        try:
                            if entry.is_file(follow_symlinks=False):
                                names.append(entry.name)
                        except OSError:
                            continue
            except FileNotFoundError:
                return []
            names.sort()
            return names

    def close(self) -> None:
        """Terminate the child process, remove temporary frame file, and release memory."""
        with self._lock:
            self._closed = True
            proc = self._proc
            self._proc = None
            self._frames.clear()

            if proc is not None:
                try:
                    if proc.stdin is not None and not proc.stdin.closed:
                        proc.stdin.close()
                except OSError:
                    pass
                if proc.poll() is None:
                    try:
                        proc.wait(timeout=1.5)
                    except subprocess.TimeoutExpired:
                        proc.terminate()
                        try:
                            proc.wait(timeout=1.5)
                        except subprocess.TimeoutExpired:
                            proc.kill()
                            proc.wait()
                try:
                    if proc.stdout is not None and not proc.stdout.closed:
                        proc.stdout.close()
                except OSError:
                    pass

            self._unlink_frame_file()

    def _unlink_frame_file(self) -> None:
        """Best-effort removal of this instance's private temporary PNG file."""
        try:
            self._frame_path.unlink(missing_ok=True)
        except OSError:
            pass
