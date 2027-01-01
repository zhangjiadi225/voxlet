# Voxlet 2D Particle Editor

A localhost-only interactive editor for **2D** Voxlet particle rigs (`.vxrig`), backed by `voxlet rig-edit`. The web UI is in Chinese; this editor supports **2D pixel-keyed particle layers only** (not 3D meshes or surfels).

## 1. Preparing a `.vxrig` Asset

Generate a `.vxrig` asset using the upstream particle-rig pipeline documented in [`docs/PARTICLE_RIG.md`](../../docs/PARTICLE_RIG.md).

## 2. Launching

Build `voxlet` beforehand (for example with `cargo build -p voxlet-cli`) and pass the asset, binary, and project output directory explicitly:

```bash
VOXLET_ASSET=/path/to/asset.vxrig \
VOXLET_BIN=/path/to/voxlet \
VOXLET_OUT=/path/to/projects \
./apps/particle-editor/launch.command
```

You can also start the Python server directly (Python 3.9+, standard library only):

```bash
python3 apps/particle-editor/server.py \
  /path/to/voxlet \
  /path/to/asset.vxrig \
  --out /path/to/projects \
  --port 0 \
  --title "Particle Editor"
```

Optional launcher variables: `VOXLET_PORT` (default `0` for an ephemeral port), `VOXLET_TITLE`, `VOXLET_PYTHON`, and `VOXLET_TMP`. The launcher does not auto-compile or install dependencies.

## 3. Localhost-Only Security Model

- The server binds strictly to `127.0.0.1` and prints `http://127.0.0.1:<port>/` for you to open locally.
- Every request checks the exact `Host` (`127.0.0.1:<port>`), same-origin `Origin`, and `Sec-Fetch-Site` headers to block DNS rebinding and cross-site requests.
- Only an explicit allowlist of editor assets and in-memory `/frame/<id>.png` renders are served; symlinks and path traversal are rejected.

## 4. Picking, Live Controls & Stale Handling

- **Frame-locked identity picking (`pick_frame`)**: Clicking the canvas sends `{op: "pick_frame", xy, render_id}` using the `render_id` of the frame actually drawn on screen. The backend resolves the original particle identity from that frame while preserving the current playback time and pose.
- **Stale frame rejection**: `voxlet rig-edit` retains snapshots (`base`, `time`, and controls) for the last 4 successfully rendered frames. Picks referencing an evicted `render_id` or a previous edit revision (`base`) are rejected rather than falling back to a mismatched particle. (Legacy `pick` remains supported for direct CLI callers.)
- **Non-destructive live adjustments (`adjust`)**: Wind and blink controls send `{op: "adjust", wind?, blink?}` (with `blink: 0` releasing the temporary blink override), preserving the active pose, transitions, and dynamics. Only explicit mood changes send `pose`.
- **Optimistic concurrency**: Mutating operations (`apply`, `remove`, `clear`, `undo`, `redo`, `load`) carry the current `base` revision; stale revisions are rejected server-side.

## 5. Saving & Restoring Projects

- Projects are saved as `<name>.vxedit` files inside `VOXLET_OUT` (`--out`). Filenames must match `[A-Za-z0-9_-]+.vxedit` (max 80 characters, single filename, no symlinks).
- Each `.vxedit` snapshot stores edit history, current selection, driver state, and playback time, and is verified against the loaded `.vxrig` asset ID and digest before restoring.
- Loading a project restores the saved state atomically and advances `base`; `Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z` (or `Ctrl/Cmd+Y`), and `Ctrl/Cmd+S` trigger undo, redo, and save.

## 6. AI Assistant (Offline & Optional Remote Model)

- **Offline default**: With no remote model configured, `/plan` runs built-in local Chinese rules for color, shape, and motion edits with zero network traffic.
- **Optional remote model**: Configure an OpenAI-compatible chat completions endpoint via:
  - `VOXLET_AI_URL` — endpoint URL (`https://` required for non-loopback hosts; HTTP redirects are blocked)
  - `VOXLET_AI_MODEL` — model name (default: `gpt-4o-mini`)
  - `VOXLET_AI_KEY` — optional Bearer token
- **Data sent remotely**: Only your instruction text and the active layer's editable parameters (`radius`, `color`, `shape`, `motion`) are sent to `VOXLET_AI_URL`. The local particle `key` (asset ID and pixel coordinates) is stripped before transmission and re-bound locally after strict parameter validation.
- **Review & expiration**: Generated proposals are never auto-applied. They must be explicitly accepted, and are automatically invalidated if the selected particle or edit revision (`base`) changes before acceptance.
