# Voxlet Desktop Pet

Standalone **Tauri v2 + `@voxlet/web`** transparent, always-on-top desktop companion overlay for Voxlet pixel agents.

> Note: This app is intentionally **not** part of the root Cargo workspace so `cargo test --workspace` stays fast and requires zero Tauri native dependencies.

## Features

- Frameless transparent always-on-top `360×420` window (`skipTaskbar: true`, `decorations: false`).
- Automatic click-through outside the configured avatar hit-test region via Tauri commands `set_pet_hit_rect` and `set_ignore_cursor_events`.
- Cursor look-at tracking (`setLookAt`) and actor drag/toss spring physics (`pickActorAt` + `pointerInteract`).
- Pixel-bordered speech bubble overlay (automatic crisp HTML Unicode/CJK/Emoji rendering for non-ASCII text via `@voxlet/web`).
- Translucent hover toolbar (`Idle` / `Think` / `Code` / `Talk` / `Celebrate` / `Quit`) plus drag grip (`⋮⋮` or `Alt+Drag`).
- Drag-and-drop any `.vxc` bundle straight onto the window (or pass `?bundle=/url/to/pet.vxc`).

## Quickstart

### 1. Build WASM & Install Dependencies

From the repo root, build slim render-only WASM (`pnpm run build:wasm`) and install workspace dependencies with `pnpm`:

```bash
pnpm install
pnpm run build:wasm
```

### 2. Run in Browser Dev Mode or Tauri v2

Browser preview (Vite on `http://127.0.0.1:5174`):

```bash
pnpm --filter @voxlet/desktop-pet dev
```

Native transparent overlay (first-time Tauri setup: add standard `src-tauri/build.rs` calling `tauri_build::build()` and app icons via `npx tauri icon` if not already present):

```bash
pnpm --filter @voxlet/desktop-pet tauri:dev
```

## Live Agent Hook Bridge (`agent-hook-bridge.mjs`)

Zero-dependency local HTTP + SSE bridge on `http://127.0.0.1:4729`:

```bash
npm run bridge
# or: node apps/desktop-pet/agent-hook-bridge.mjs
```

Endpoints:

- `GET /health` — status, connected client count, and last event.
- `GET /events` — Server-Sent Events stream consumed automatically by `src/App.tsx` (override with `?bridge=http://127.0.0.1:4729`).
- `POST /event` — JSON body `{ actorId?, state?, text?, emoji?, durationMs?, packet?, packets? }` (forwards arbitrary `VoxletHostPacket` commands like `setSocketPart` and `spawnParticleBurst` alongside high-level `state`/`text`).

Allowed `state` values: `idle`, `thinking`, `coding`, `talking`, `celebrate`, `error`, `sleeping`.

### Example `curl` Hooks

```bash
# Claude Code / Codex thinking hook
curl -s http://127.0.0.1:4729/event \
  -H 'Content-Type: application/json' \
  -d '{"state":"thinking","text":"Inspecting crates/voxlet-ffi...","emoji":"🤔","durationMs":4000}'

# Editing / coding state
curl -s http://127.0.0.1:4729/event \
  -H 'Content-Type: application/json' \
  -d '{"state":"coding","text":"Patching multi-actor telemetry","emoji":"⌨️"}'

# Open-LLM-VTuber / TTS talking reply
curl -s http://127.0.0.1:4729/event \
  -H 'Content-Type: application/json' \
  -d '{"actorId":"hero","state":"talking","text":"All tests passed!","emoji":"✨","durationMs":5000}'

# Celebrate on CI green
curl -s http://127.0.0.1:4729/event \
  -H 'Content-Type: application/json' \
  -d '{"state":"celebrate","text":"Shipped!","emoji":"🎉"}'
```

## License

Code is licensed under the **MIT License** (see repo root `LICENSE`).
