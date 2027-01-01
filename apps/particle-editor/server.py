"""Localhost-only HTTP server for the Voxlet interactive particle editor."""

from __future__ import annotations

import argparse
from http.server import BaseHTTPRequestHandler, HTTPServer, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import signal
import sys
import threading
from typing import Any
from urllib.parse import urlsplit

try:
    from .bridge import Bridge
    from .planner import plan
except ImportError:
    from bridge import Bridge
    from planner import plan

# Maximum allowed HTTP POST request body size (256 KiB).
_MAX_BODY_BYTES = 256 * 1024

# Strict allowlist of static files served from the editor directory.
_STATIC_ALLOWLIST: dict[str, tuple[str, str]] = {
    "/": ("index.html", "text/html; charset=utf-8"),
    "/style.css": ("style.css", "text/css; charset=utf-8"),
    "/assistant.css": ("assistant.css", "text/css; charset=utf-8"),
    "/api.js": ("api.js", "text/javascript; charset=utf-8"),
    "/app.js": ("app.js", "text/javascript; charset=utf-8"),
    "/stage.js": ("stage.js", "text/javascript; charset=utf-8"),
    "/inspector.js": ("inspector.js", "text/javascript; charset=utf-8"),
    "/assistant.js": ("assistant.js", "text/javascript; charset=utf-8"),
    "/transport.js": ("transport.js", "text/javascript; charset=utf-8"),
}

_FRAME_PATH_RE = re.compile(r"^/frame/([0-9]{1,10})\.png$")
_PLAN_KEYS = frozenset({"text", "layer"})
_DEFAULT_STATIC_DIR = Path(__file__).resolve().parent
_DEFAULT_TITLE = "Particle Editor"


class _EditorHTTPServer(ThreadingHTTPServer):
    """Threaded localhost HTTP server with daemon worker threads."""

    allow_reuse_address = True
    daemon_threads = True


def _resolve_static_file(static_dir: Path, filename: str) -> Path | None:
    """Resolve an allowlisted static file while preventing symlink and traversal escapes."""
    root = static_dir.resolve()
    candidate = root / filename
    if candidate.is_symlink():
        return None
    try:
        resolved = candidate.resolve(strict=True)
    except OSError:
        return None
    if resolved.parent != root or not resolved.is_file():
        return None
    return resolved


def make_server(
    exe: Path | str,
    asset: Path | str,
    out: Path | str,
    port: int = 0,
    title: str = _DEFAULT_TITLE,
    static_dir: Path | str = _DEFAULT_STATIC_DIR,
) -> tuple[HTTPServer, Bridge]:
    """Create a localhost-only HTTP server backed by Bridge and planner."""
    root_dir = Path(static_dir).resolve()
    bridge = Bridge(Path(exe), Path(asset), Path(out))

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, format: str, *args: Any) -> None:
            return

        def _send_bytes(self, code: int, content_type: str, data: bytes) -> None:
            self.send_response(code)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(data)

        def _send_json(self, code: int, payload: dict[str, Any]) -> None:
            encoded = json.dumps(payload, ensure_ascii=False).encode("utf-8")
            self._send_bytes(code, "application/json; charset=utf-8", encoded)

        def _check_request_origin(self, require_same_origin: bool) -> bool:
            """Guard against DNS rebinding and cross-site requests."""
            expected_host = f"127.0.0.1:{self.server.server_port}"
            host = self.headers.get("Host")
            if host != expected_host:
                self._send_json(403, {"ok": False, "error": "Invalid Host header"})
                return False

            origin = self.headers.get("Origin")
            if origin is not None and origin != f"http://{expected_host}":
                self._send_json(403, {"ok": False, "error": "Cross-origin request rejected"})
                return False

            if require_same_origin:
                fetch_site = self.headers.get("Sec-Fetch-Site")
                if fetch_site is not None and fetch_site not in ("same-origin", "none"):
                    self._send_json(403, {"ok": False, "error": "Cross-site request rejected"})
                    return False

            return True

        def _read_json_object(self) -> dict[str, Any] | None:
            """Read and parse a bounded JSON object body."""
            if self.headers.get_content_type() != "application/json":
                self._send_json(
                    400,
                    {"ok": False, "error": "Content-Type must be application/json"},
                )
                return None

            raw_length = self.headers.get("Content-Length")
            if raw_length is None:
                self._send_json(400, {"ok": False, "error": "Missing Content-Length header"})
                return None
            try:
                length = int(raw_length)
            except ValueError:
                self._send_json(400, {"ok": False, "error": "Invalid Content-Length header"})
                return None
            if length < 0:
                self._send_json(400, {"ok": False, "error": "Invalid Content-Length header"})
                return None
            if length > _MAX_BODY_BYTES:
                self._send_json(
                    413,
                    {"ok": False, "error": f"Request body exceeds {_MAX_BODY_BYTES} bytes"},
                )
                return None

            raw = self.rfile.read(length)
            if len(raw) != length:
                self._send_json(400, {"ok": False, "error": "Incomplete request body"})
                return None

            try:
                parsed = json.loads(raw.decode("utf-8"))
            except (UnicodeDecodeError, json.JSONDecodeError) as exc:
                self._send_json(400, {"ok": False, "error": f"Invalid JSON: {exc}"})
                return None

            if not isinstance(parsed, dict):
                self._send_json(400, {"ok": False, "error": "JSON body must be an object"})
                return None
            return parsed

        def do_GET(self) -> None:
            if not self._check_request_origin(require_same_origin=False):
                return

            path = urlsplit(self.path).path
            if ".." in path or "\\" in path or "%" in path:
                self._send_json(400, {"ok": False, "error": "Invalid request path"})
                return

            static_entry = _STATIC_ALLOWLIST.get(path)
            if static_entry is not None:
                filename, content_type = static_entry
                file_path = _resolve_static_file(root_dir, filename)
                if file_path is None:
                    self._send_json(404, {"ok": False, "error": f"Asset not found: {filename}"})
                    return
                try:
                    data = file_path.read_bytes()
                except OSError as exc:
                    self._send_json(500, {"ok": False, "error": f"Failed to read asset: {exc}"})
                    return
                self._send_bytes(200, content_type, data)
                return

            match = _FRAME_PATH_RE.match(path)
            if match is not None:
                frame_id = int(match.group(1))
                try:
                    png = bridge.frame(frame_id)
                except Exception as exc:
                    self._send_json(500, {"ok": False, "error": str(exc)})
                    return
                if png is None:
                    self._send_json(404, {"ok": False, "error": "Frame not found"})
                    return
                self._send_bytes(200, "image/png", png)
                return

            self._send_json(404, {"ok": False, "error": "Not found"})

        def do_POST(self) -> None:
            if not self._check_request_origin(require_same_origin=True):
                return

            path = urlsplit(self.path).path
            if path == "/api":
                self._handle_api()
                return
            if path == "/plan":
                self._handle_plan()
                return

            self._send_json(404, {"ok": False, "error": "Not found"})

        def _handle_api(self) -> None:
            body = self._read_json_object()
            if body is None:
                return

            if "frame" in body:
                self._send_json(
                    400,
                    {"ok": False, "error": "'frame' is forbidden on /api; use 'want_frame'"},
                )
                return

            if "want_frame" in body and not isinstance(body["want_frame"], bool):
                self._send_json(400, {"ok": False, "error": "'want_frame' must be a boolean"})
                return

            try:
                reply = bridge.command(body)
            except ValueError as exc:
                self._send_json(400, {"ok": False, "error": str(exc)})
                return
            except Exception as exc:
                self._send_json(500, {"ok": False, "error": str(exc)})
                return

            if not isinstance(reply, dict):
                self._send_json(500, {"ok": False, "error": "Invalid bridge response"})
                return

            if reply.get("ok") is not True:
                self._send_json(400, {"ok": False, "error": str(reply.get("error", "Command failed"))})
                return

            result = dict(reply)
            if "frame_url" not in result:
                frame_id = result.get("frame_id")
                if isinstance(frame_id, int) and not isinstance(frame_id, bool):
                    result["frame_url"] = f"/frame/{frame_id}.png"

            if body.get("op") == "describe":
                result["title"] = title
                result["model_enabled"] = bool(os.environ.get("VOXLET_AI_URL", "").strip())
                try:
                    result["projects"] = bridge.projects()
                except Exception as exc:
                    self._send_json(500, {"ok": False, "error": str(exc)})
                    return

            self._send_json(200, result)

        def _handle_plan(self) -> None:
            body = self._read_json_object()
            if body is None:
                return

            extra = set(body) - _PLAN_KEYS
            if extra:
                self._send_json(
                    400,
                    {"ok": False, "error": f"Unsupported fields: {sorted(extra)}"},
                )
                return

            text = body.get("text")
            if not isinstance(text, str):
                self._send_json(400, {"ok": False, "error": "'text' must be a string"})
                return

            layer = body.get("layer")
            if layer is not None and not isinstance(layer, dict):
                self._send_json(400, {"ok": False, "error": "'layer' must be an object or null"})
                return

            try:
                reply = plan(text, layer)
            except ValueError as exc:
                self._send_json(400, {"ok": False, "error": str(exc)})
                return
            except Exception as exc:
                self._send_json(500, {"ok": False, "error": str(exc)})
                return

            if not isinstance(reply, dict):
                self._send_json(500, {"ok": False, "error": "Invalid planner response"})
                return

            if reply.get("ok") is not True:
                self._send_json(400, {"ok": False, "error": str(reply.get("error", "Plan failed"))})
                return

            self._send_json(200, reply)

    try:
        server = _EditorHTTPServer(("127.0.0.1", int(port)), Handler)
    except Exception:
        bridge.close()
        raise
    return server, bridge


def _main() -> int:
    parser = argparse.ArgumentParser(
        description="Run the localhost-only HTTP server for the Voxlet particle editor."
    )
    parser.add_argument("EXE", type=Path, help="Path to voxlet executable")
    parser.add_argument("ASSET", type=Path, help="Path to .vxrig asset file")
    parser.add_argument("--out", type=Path, required=True, help="Directory for project files")
    parser.add_argument("--port", type=int, default=0, help="Port to bind on 127.0.0.1")
    parser.add_argument("--title", type=str, default=_DEFAULT_TITLE, help="Editor window title")
    args = parser.parse_args()

    server: HTTPServer | None = None
    bridge: Bridge | None = None

    def _request_shutdown(_signum: int, _frame: Any) -> None:
        if server is not None:
            threading.Thread(target=server.shutdown, daemon=True).start()

    try:
        server, bridge = make_server(
            args.EXE,
            args.ASSET,
            args.out,
            port=args.port,
            title=args.title,
        )
        signal.signal(signal.SIGTERM, _request_shutdown)
        signal.signal(signal.SIGINT, _request_shutdown)
        print(f"http://127.0.0.1:{server.server_port}/", flush=True)
        server.serve_forever()
    except KeyboardInterrupt:
        return 0
    except Exception as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1
    finally:
        if server is not None:
            server.server_close()
        if bridge is not None:
            bridge.close()
    return 0


if __name__ == "__main__":
    raise SystemExit(_main())
