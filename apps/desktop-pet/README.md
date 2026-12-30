# Voxlet Desktop Pet

This Tauri v2 app opens as a transparent desktop companion. Use your preferred external AI client to design a resident, home, furniture and connected destinations. The desktop owns the saved world, playback, interactions and approval. It has no chat box or chat provider. The app stays outside the root Cargo workspace.

## Start locally

Install the workspace dependencies with `pnpm install` and have a current stable Rust toolchain available to build the icons. From the repository root choose one of the following commands.

| Command | What opens |
| --- | --- |
| `pnpm --filter @voxlet/desktop-pet dev` | Browser preview at `http://127.0.0.1:5174`, with a separate localStorage save |
| `pnpm --filter @voxlet/desktop-pet tauri:dev` | Native window, tray, SQLite save and authenticated agent access |

Native development requires the Tauri toolchain. A fresh checkout can use the CPU drawing path without a prebuilt player. For free creation, install the Rust wasm32-unknown-unknown target and the matching wasm-bindgen CLI, then prepare the desktop-specific module with `pnpm --filter @voxlet/desktop-pet build:wasm` before starting Vite. This uses the existing compiler-enabled Voxlet packaging command. The regular workspace app build expects the core SDK declarations from `pnpm run build:ts`. The Tauri packaging command includes the full desktop module. A player-only installation can still open existing playback bundles. Free creation needs the combined compiler/player and a WebGPU-capable webview. Check **作品** or `capabilities.creation.unavailable` for missing prerequisites.

Running the companion requires no source artwork or artwork directory. The [icon pack](src-tauri/icons/app.vxpack) holds nine lossless RGBA cards from 16 to 1024 pixels. Vite reads these through the [icon generator](src-tauri/icons/src/lib.rs) for the browser favicon. The native build uses the same cards for Windows ICO, macOS ICNS and the three PNG sizes Tauri needs. Generated files stay under the ignored `src-tauri/gen/icons/` directory. The browser preview can build its icon without Tauri or a WebAssembly player.

## Living on the desktop

On an empty save, the Starbridge Courier from the website stands, shifts her weight and watches the pointer. The [desktop visitor](src/art/visitor/) draws a [single 75-joint 3D model](artwork/star-courier/) through Voxlet. A tap sparks a greeting. Dragging takes over the current pose, lifts her, and lets her settle at release. Transient poses, locations and cursor targets never enter the world save. The visitor retains the existing `lamplighter` daily profile. Creating a room without specifying a new resident keeps her and the same profile. The compact desktop and authored rooms share her original 3D rig. Only an explicit character replacement changes identity.

- **Right-click → 小龙女的动作** requests an action. With **连接与设置 → 让伙伴有自己的日常** enabled she can pick a destination on the current monitor, walk, run, glance over her shoulder, turn around, take off, hover, land, hide at the right edge, peek back or curl up for the night. Requests and touches can interrupt an outing. Pointing at her head still works at the right edge. Select **回到屏幕中央** or use **召回到屏幕中央** in the tray to bring her back.
- The native window follows the path inside the current monitor's work area. Four hit regions follow the projected face, arms, lamp and boots of the displayed pose. Near its edges, the drawing moves within that window. Hand dragging, resizing and open sheets take priority. A chase samples only the horizontal cursor position inside the window. A restart restores needs and habits and discards unfinished paths.
- The [two pixel poses](src/art/visitor/poses.pixel.json) work without the 3D player. The first shows the courier at the opening camera angle while the model loads. If playback fails, the seated pose retains breathing, blinking, eye tracking and the lantern touch reaction. With reduced motion enabled, explicit gestures hold one pose and the window stays still. Paired clients can check `observe.visitor` for `model: starbridge-3d` and readiness, request a temporary `perform` action for actor `visitor`, and read `clip` and `peeking` without access to desktop coordinates.
- **Tap** for a reaction, **drag** to move the window, or **hover** for controls. Right-click for the menu. The transparent space outside the active regions passes clicks through to the desktop.
- **Drag the diagonal handle** at the right end of the hover controls, or **right-click → 大小** to adjust the companion from 50% to 200%. Click the percentage to restore 100%. The preview scales as you drag and the native window adjusts on release. The size is a local preference separate from the world save, exports and undo.
- **Double-click** to open a saved room. Choose **布置** to move, turn, resize, use or remove objects. Pick **出门** to visit a saved place. Doors and usable objects are also selectable in the scene. The minus button returns to the desktop without changing location.
- **Right-click → 作品** opens file import, export, the style note and authored actions. Use **记忆** to review, add, edit or forget local preferences. **撤销上一步** previews a return to the preceding design or location.

### Daily life

**Right-click → 日常** shows the current activity, its motivation, any follow-up, energy, mood, curiosity, closeness, completed readings and recent activity. The local planner uses the clock, these needs, recent variety and time-of-day habits. A finished reading lowers curiosity, adds knowledge and can lead to reflection. A walk costs energy. Fatigue can lead to a yawn and a nap. Returning after an absence allows rest without inventing events. A user interaction or manual gesture can interrupt a plan. An interrupted reading earns no knowledge.

**记忆** supplies preferences from the accepted journal. For example, try “我喜欢晚上看书，不喜欢跳舞”. Local matching recognizes common Chinese and English activity and time words. It never executes notes. Updates and deletions apply to the next decision. The planner also learns from completed gestures you select in the dragon's menu. Repeated choices in the same part of the day carry more weight, and old habits fade. External playback and bridge signals cannot teach a habit. No remote model or memory service is required.

In an expanded saved home, a resident can approach available furniture or visit a neighboring place and return. Authored rooms need reciprocal doors for an excursion. The display borrows the itinerary without committing a move, changing furniture or creating new places. Manual occupancy and pending proposals take precedence. Only the built-in visitor roams the desktop.

**连接与设置 → 让伙伴有自己的日常** pauses or resumes autonomous decisions and learning across launches. **日常 → 本机日常记录** lets you reset this companion's progress separately. The native app uses a separate `life.sqlite3` with conditional writes. Browser preview uses per-profile local storage. The built-in courier has a stable installation profile before and after the first publication. Custom residents use the world ID. Checkpoints contain the current needs, learned weights and up to 32 recent activities. They exclude journal text and stay outside world exports, sync, undo and the editor revision.

## Create an original world

1. Pair a client in **连接与设置**. Give the client your request directly. The [desktop skill](skills/voxlet-desktop/SKILL.md), also available through the MCP tool `guide`, describes how to inspect the current world and propose a change. It includes an animated paper light and a generator for a room, seat and grove with reciprocal doors.
2. The client reads `capabilities` and `observe`, then submits a proposal using the accepted revision. The desktop renders the preview. Drag to orbit and choose the camera control to return to a designed view. Choose the ellipsis beside the confirmation to see affected places, removed objects and attached generator text.
3. Choose **确认** to save, or cancel to restore the accepted view. The marked destination is where the resident will be after approval. A failed composition preview cannot be approved. An explicit memory request has a separate decision.

For a file handoff, import or drop a UTF-8 JSON file containing a single `compose` command. **导出世界源稿** saves the designs, style, object placements, environments, movement and daily rules, camera settings and generator text. It omits provider settings, memory, history, occupancy and credentials. Import merges matching IDs. Use a fresh world for a standalone copy.

The [desktop guide](skills/voxlet-desktop/SKILL.md#direct-movement-and-daily-life) shows how to change a gait, furniture sequence, automatic shot or routine without replacing any models. The accepted resident owns `locomotion`, the world owns `behavior`, and each place owns its `framing` and interaction points. Existing worlds use defaults. These optional sections share the usual proposal, approval, export and undo path.

Click a usable object during review to rehearse its approach and actions. Click the companion to go back. Rehearsals never publish a move. In a small room the courier gets a closer shot with extra rendering samples. Select **自动** to see the full room and cycle through its named views. Dragging or scrolling takes control until **归位**. Manual and autonomous trips share the same route clock for footfalls, height changes, turns and arrival.

The [creation module](src/creation/) composes editable entity documents in an isolated worker via the existing `authorEntity` API. All visible objects and the resident share a single `VoxletStage`. Authors generate their own assets externally. The optional program field is archival text only. No host command runs it. The app accepts layered pixels, live PNG tiles and 3D surface sources, including custom motion, instead of requiring one predefined species or furnishing type. The portable entity and scene formats, GPU capacity and transfer budgets still apply.

A first accepted composition over a traditional save converts the resident into an editable animated entity and snapshots the old scenery and individual furniture as separate static drawing layers. The original camera and positions use a front-facing coordinate mapping. The former weather and lamp drawing routines do not continue running on these layers. Author actions or replace layers to add motion. Undo restores the original recipes while that revision remains in history.

The accepted book owns the style, location IDs, the traveling resident and asset revision references. A shared asset update applies to every instance. Use a new ID and change just one placement to fork a design. Source bodies are held once per version across the active world and undo history. After restart the app rebuilds a real scene from those saved sources, with no model call. The worker validates affected locations on a shared edit. Playback success in the active viewport enables review. A visible approval still requires the user's judgment.

## Local editing

Right-click and choose **本地创建伙伴** to try the offline editor. After approval choose **本地创建小家**, then use **布置** to add a chair beside the window and **出门** to create a destination. Return through **回家**. Personal worlds created through `compose` use the open-ended creation tools and their own saved actors and scenes.

## Generation and persistence

The [world schema](src/world/schema.ts) stores versioned recipes, a stable world identity, one resident, one home, linked destinations, item placements, notes and operation receipts. [Changes](src/world/change.ts) preserve untouched properties. The [desktop controller](src/world/runtime.ts) previews a proposed edit before publication. A walk follows the aisle to an interaction point or the doorway. During travel the resident exits one view and enters the next. Reduced motion and hidden windows can complete the logical move without presenting every frame.

- In the offline editor, the [resident generator](src/art/resident.ts) produces a 40×40 Voxlet pixel grid with ten named clips. A compiler-enabled module uses `craftPixelToVxc` and `VoxletStage` on WebGPU. Other webviews draw the same frames on Canvas. The room, furnishings, weather and landscapes are procedural Canvas layers.
- The local generator supports six animal families, five interior palettes, three window and wall treatments each, nine furnishing kinds and six outdoor biomes. There are eight usable bays per location, two beside the window indoors and a reserved passage. New locations can be generated from any visited location. This version uses connected local views and predefined walking lanes.
- The older pixel override fields accept up to 160 ordered pixel rectangles per layer. Each run is `[x, y, width, height, "#rrggbb"]` in a 32×32 tile. Use `resident.sprite` for a custom body, `resident.accessory` for an overlay, `house.wallpaper` for a repeating tile and `furnish.motif` for a new object. Set the first three to `null` to remove the corresponding override. The two character layers share a limit of 224 custom colors. These limits apply only to those override fields. The creative compose path uses full editable documents.
- The native app stores `companion.sqlite3` in Tauri's app data directory for `dev.voxlet.desktop-pet`. A conditional SQLite write commits the world, receipt, undo history and journal together. Pending previews and interrupted walks do not replace the last publication. A failed read leaves the old data untouched. A conflicting writer must refresh before applying a change.
- The last 20 world operations can be undone. An undo removes its corresponding experience while preserving separately approved preferences. Deleting a journal entry leaves the object or place in the world. A mood or weather override expires after 30 minutes or on restart. Provider settings and manually generated temporary tokens expire with the session. The personal world rebinds saved grants after restart or return from the imported-bundle player.

## Optional memory provider

Open **连接与设置**. Remote endpoints require HTTPS. Plain HTTP is available on loopback. Browser preview also requires the provider to allow the browser origin. Preferences remain local unless you enable synchronization or explicitly grant a client memory access.

**Mem0 开源记忆** takes a separately running [Mem0 OSS REST service](https://github.com/mem0ai/mem0/tree/main/server) and its `X-API-Key`. Enabling it indexes confirmed preferences under the world ID with `infer: false`. Searches send the query to the configured server. Matches are joined to existing local notes by ID. Local text and world facts stay authoritative. If the service is offline, local search remains available. Reconnect the same provider to retry missing additions and deletions. Remote IDs are kept in the webview's localStorage. Clearing that storage loses the mapping. Deletion from a provider or its backups cannot be guaranteed by local deletion alone. Check the server's model and embedding configuration before sharing private data.

## Pair an external agent

On Mac, open Voxlet and talk to your AI in its own client. Try “给现在的小龙女造一间有靠窗长凳的书屋，门外通向小花园，留一条回家的路”. Confirm the rendered design on the desktop. Then try “让她坐到长凳上” and “带她去花园”. For an incremental change ask “只把长凳改为深蓝色，其他都保留”. A change of `look` can tint `coat`, `braids` or `wings` while preserving the current dragon. No Node runtime or memory download is needed by the installed app.

### Discovery on startup

Every native launch opens a loopback [Streamable HTTP MCP service](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) at `http://127.0.0.1:4730/mcp`. Launch does not modify client configurations. If the port is busy the settings panel reports an error and offers retry. Browser origins and non-loopback Host values are refused. Initialization, ping and listing tools are public. Tool execution requires an approved client.

1. A compatible external agent may GET `http://127.0.0.1:4730/.well-known/voxlet-desktop.json` to read the endpoint and pairing method. This discovery document and pairing are Voxlet-specific. Standard MCP hosts do not necessarily look for them.
2. On macOS, POST `{"name":"My agent"}` as JSON to `/v1/pair` on that host. Compare the six-character code with the prompt in Voxlet and choose **允许** within two minutes. Each client retains its own returned token privately. Do not paste it into chat. Send it as `Authorization: Bearer <token>` on subsequent MCP requests. Approval grants observation and interaction. Creative and memory access are separate.
3. Reuse that credential when the app restarts. The app keeps only its fingerprint and grant metadata in `connections.json` in the application data directory. Revocation removes the grant. For a short session use **连接与设置 → 临时连接 · 高级** instead. The copied HTTP configuration includes a private credential that expires on quit.

### One-click registration on macOS

Under **连接与设置** choose **连接** next to Codex, Claude Desktop or Cursor. This writes only the Voxlet entry in the client's configuration, retaining a private backup before the first edit. The app's own executable runs with `--mcp` over stdio. A client-specific reference selects the grant over a private local socket. Both endpoints check their peer's macOS user and executable. No HTTP bearer is stored in the client registration. The launcher stays available if the client starts first and reconnects on the next request after Voxlet opens.

Registration allows observing, interacting and proposing designs. Memory is off initially. Expand a row to adjust permissions, repair a moved installation or revoke it. **已授权** means the app has stored the grant. Recent contact is shown only after a request succeeds. Client applications may need to refresh tools, start a new conversation or restart once after registration. A client whose config was manually changed may need separate cleanup after revocation.

For an explicit Codex migration the installed executable also supports `--register-codex`. An optional one-launch `--pair-codex` flag makes an existing, memory-disabled Codex grant available to the legacy Node adapter for the active session. This compatibility mode trusts processes under the same macOS account. It ends on exit or grant change. New installations and normal launches use the native bridge.

### Tool flow

Check `observe` and `capabilities` first. Read `guide` for the installed authoring skill. `perform` plays a real action. `activity` accepts only a short work state such as `coding` or `done`. The client must send these signals. Voxlet does not read conversations. `remember` proposes a preference, and `recall` can find it after user approval with the memory grant. This works with the built-in local database. For MCP `act` encode `command` as a JSON string. The examples below are for direct transport, where `command` is an object.

### Direct client requests

Other clients can POST JSON to `http://127.0.0.1:4730/v1/world` with a Bearer token. Browser origins are rejected. The control request body must be at most 16 KiB including its envelope. For larger proposals use `POST http://127.0.0.1:4730/v1/compose`. That route accepts only an editor's authenticated `act` envelope with `command.op="compose"`, up to 16 MiB including the envelope. A client can generate the JSON outside the chat transcript and post it directly. Keep the credential separate from the document.

```sh
curl -sS http://127.0.0.1:4730/v1/world \
  -H "Authorization: Bearer $VOXLET_DESKTOP_TOKEN" \
  -H 'Content-Type: application/json' \
  -d '{"method":"observe"}'
```

| Method | Request and response |
| --- | --- |
| `capabilities` | Returns the action schema and scopes for this client |
| `observe` | Returns the accepted revision, phase, resident, place, items, free positions, operation flags, temporary ambience and a read-only `life` summary. Habit weights, notes and recent interactions are private. |
| `act` | Requires a globally unique `operationId`, the observed `baseRevision` and one `command` |
| `status` | Pass the original `operationId` to resolve a pending approval or a lost response |
| `source` | Creative permission. Pass the observed world `revision` and either `asset` or `place` to retrieve one accepted document. Includes inert program text when provided. |
| `frame` | Creative permission. Pass your own pending `operationId` once `status.preview.state` is `ready`. Returns a PNG image of the scene only. |
| `withdraw` | Creative permission. Dismiss only your own pending proposal before submitting a revision. |
| `recall` | Pass `query` to retrieve up to eight relevant notes with memory permission |

For the older offline recipe editor, after observing an occupied home at revision 2, propose a window chair.

```json
{
  "method": "act",
  "operationId": "fox-visit-01",
  "baseRevision": 2,
  "command": { "op": "furnish", "kind": "chair", "slot": 1, "color": "#9f5744", "use": true }
}
```

A pending operation needs a decision in the desktop window. Poll `{"method":"status","operationId":"fox-visit-01"}`. Report completion only after `applied`. This confirms the logical change was saved. It does not certify a GPU frame. Retry the same intent with the same ID and command. The last 128 committed agent receipts survive a restart. On `STALE_REVISION`, observe again before proposing a new intent. During a review or walk, other writes return `BUSY`.

Use `compose` for original designs. Send a new ID for each distinct intent. Check `status` for `preview.state` and `preview.place`. Wait while preparing. A failed preview includes a reason. After withdrawal or rejection observe again before a new proposal. `perform` takes a current actor ID and one of its own action IDs, needs interaction permission and changes only playback. Use `use`, `travel`, `atmosphere`, `undo` and `remember` across both kinds of world. A creative world accepts only `compose` for design changes.

In the older editor, use `resident`, `house`, `furnish`, `edit`, `remove`, `explore` and `undo` for user-reviewed changes. `remember` needs memory permission and approval. `atmosphere`, `use` and `travel` need interaction permission. `use` with `id: "stand"` leaves a seat. `travel` with `to: "home"` returns home.

## Imported bundles and compatibility

Drop a local `.vxc` file onto the window or supply `?bundle=/path/to/file.vxc` to open the original player. Its look-at, drag and toss, speech bubbles, packet bridge and hover toolbar remain available. Use **返回** to reopen the personal world. Playback requires a Voxlet WASM player and WebGPU. The legacy port below can trigger temporary expressions in the personal world. Text events only display in the imported-bundle player. It has no authority to change furniture or retrieve private memories.

The desktop regression sources are in [tests](tests/). The local command is `pnpm --filter @voxlet/desktop-pet test` on Node 22.18+.

## Live Agent Hook Bridge (`agent-hook-bridge.mjs`)

Zero-dependency local HTTP + SSE bridge on `http://127.0.0.1:4729`:

```bash
npm run bridge
# or: node apps/desktop-pet/agent-hook-bridge.mjs
```

Endpoints:

- `GET /health` — status, connected client count, and last event.
- `GET /events` — Server-Sent Events stream consumed by both views (override with `?bridge=http://127.0.0.1:4729`).
- `POST /event` — JSON body `{ actorId?, state?, text?, emoji?, durationMs?, packet?, packets? }` (the imported-bundle player forwards arbitrary `VoxletHostPacket` commands like `setSocketPart` and `spawnParticleBurst` alongside high-level `state`/`text`).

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
