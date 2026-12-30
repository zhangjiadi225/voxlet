# Directing actors with agents

This guide follows the repository sources. Use matching Rust and TypeScript builds. The [two-seat example](../packages/web/examples/agent-runtime/) decodes the first four frames of the [Jiuwei pack](../examples/packs/shanhai-dex/creatures/jiuwei/pack.vxpack) from the [MIT collection](../examples/packs/shanhai-dex/NOTICE.md). It does not load a service, game, model or key from outside the checkout.

## Run the example from source

Use Node 22, pnpm, a Rust toolchain with the `wasm32-unknown-unknown` target, and a `wasm-bindgen` CLI matching [Cargo.lock](../Cargo.lock) (0.2.130 in this revision). From the repository root, the development build and local file server use the following commands.

```sh
pnpm install --frozen-lockfile
pnpm --filter @voxlet/protocol build
pnpm --filter @voxlet/web build
cargo build --locked -p voxlet-ffi --target wasm32-unknown-unknown --features web-compiler
wasm-bindgen --target web --out-dir target/wasm-compiler target/wasm32-unknown-unknown/debug/voxlet_ffi.wasm
node packages/web/examples/agent-runtime/serve.mjs
```

Open [the local page](http://127.0.0.1:4174/) in a WebGPU browser. The example uses a local import map and the compiler-enabled module under `target/wasm-compiler` so it can create a scene in the browser. A bare WebAssembly binary does not include the JS bindings. The default render-only package cannot import a sprite sheet. The file server lists missing artifacts on startup, binds only to loopback and has no RPC endpoint. Stop it with Ctrl+C.

Choose who initiates the **next** round. You can pause, advance 20 ms at a time or save the editable source. The default players are deterministic local policies. They deliberately submit in reverse order to exercise simultaneous decisions. Changing the instruction does not rewrite an ongoing turn. With reduced motion enabled the page begins paused.

The [relay code](../packages/web/examples/agent-runtime/relay.mjs) is a worked example of the complete flow.

1. A temporary canvas joins the four original images for import. The [sprite planner](SPRITE_PLAN.md) proposes regions. The example knows this sheet's order and confirms one complete drawing per cell. The browser compiler builds one actor. A second instance shares the same assets.
2. The host selects a sender and offers both seats one snapshot. Each policy requests one destination and one action sequence. The host commits once and inspects the live action before scheduling its effect.
3. Voxlet advances the movement over 480 ms, emits the sender's markers at 400 and 640 ms and renders the native effect tracks. The visual times and the marker subscriptions share the same constants. The event log never schedules the effect again. The relay keeps each of the four pixel drawings crisp by disabling cross-clip morphing and subframe interpolation for this example. Timed placement remains smooth. The relay has no combat rules.
4. A full turn lasts 1,600 ms of simulation time. The scene uses the native renderer. The page owns instructions, scheduling, labels and the event log. Saving source exports the character definition, not a recording of the live session.

## Record and replay a round

Choose **从头录制** to start a fresh match. Change the next sender or press **蓝方轻晃** for a host-controlled spring, then choose **结束录制**. **重播场次** plays the confirmed turns on a new engine and stops at the end. Save both **导出记录** (`jiuwei-relay.session.json`) and **导出场景 .vxc** (`jiuwei-relay.vxc`). In [Studio](studio/README.md#检视二维分层录一段互动) choose **创作 → 互动记录 → 录制或打开 → 打开文件** and select the pair. **导出角色源文件** saves the editable drawing separately.

For a standalone host, load two independent engines from the same bytes, apply the same actor setup, clock, camera and marker subscriptions, and disable automatic stepping. The relay binds its exact ordered packet strings and a version prefix in [mountRelay](../packages/web/examples/agent-runtime/relay.mjs). Studio accepts a plain bundle or the [trusted relay setup](../packages/web/examples/agent-runtime/setup.mjs) shared with the example. A custom host must reproduce its own setup. A source ID checks for a matching input and grants no authority to run setup commands from a file.

To try a single actor, serve the exported `jiuwei-relay.vxc` beside your own app page on localhost or HTTPS. The relay's development server serves only its own files. Run this module with the matching web package. It uses the bundle's original actor without the relay setup and logs two observations without opening a canvas.

```ts
import {
  loadBundledVoxletWasm, recordVoxletSession, replayVoxletSession, voxletSessionSourceId,
} from '@voxlet/web/runtime';

const response = await fetch('./jiuwei-relay.vxc');
if (!response.ok) throw Error('Missing jiuwei-relay.vxc');
const bytes = new Uint8Array(await response.arrayBuffer());
const sourceId = await voxletSessionSourceId(bytes, []);
const wasm = await loadBundledVoxletWasm();
await wasm.default?.();
const create = wasm.WasmVoxletEngine.createHeadless;
if (!create) throw Error('Update the web runtime for headless playback');

const live = create();
let recording;
try {
  live.loadVxc(bytes);
  const session = recordVoxletSession(live, sourceId);
  const before = session.controller.observeActors();
  if (!before.ok) throw Error(before.reason);
  const result = session.controller.act(before.cursor, [
    { cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'turn' },
  ]);
  if (!result.ok) throw Error(result.reason);
  if (!result.complete) throw Error('Unconfirmed turn');
  session.stepObserved(120);
  session.stepObserved(360);
  recording = session.finish();
} finally {
  live.free?.();
}

const fresh = create();
try {
  fresh.loadVxc(bytes);
  for (const { frame, events, batches } of replayVoxletSession(fresh, sourceId, recording)) {
    console.log(frame?.timeMs, events, batches);
  }
} finally {
  fresh.free?.();
}
```

To try storyboard conversion in Studio, save `JSON.stringify(recording)` as `single.session.json`. First load `jiuwei-relay.vxc` on the main stage. Then open the JSON in **互动记录 → 录制或打开 → 打开文件**. Studio checks the main stage's source before replacing its storyboard. The clip starts at 0 ms and the recording lasts 480 ms.

- Give the recorder exclusive control from scene time zero. Use its `controller` for turns, `sendEffectCommand` for native effect tracks and `stepObserved` for every step. The recorder keeps fully accepted batches, each target's status, effect commands and ordered step sizes, including zero and skipped presentations. A missing frame still consumes the elapsed time.
- The JSON contains the source ID, initial cast and ordered inputs. Version 1 covers turns, effects and steps. The first confirmed host edit selects version 2 at finish. Both omit unsubmitted decisions, seat tokens and control cursors. Use trusted host records only. Review actor data before sharing. A rejected read-only check can be corrected. Discard an interrupted recording after a partial or uncertain write.
- Replay checks the source, cast, order, permissions and available bindings before dispatch. A matching engine also checks effect bindings without a renderer. Active clip IDs, combined budgets and device limits still depend on the actual execution. Consume the iterator to completion, including any commands after the final step. Discard the replay engine if validation or receipts diverge. Keep model calls, payments, notifications and other external actions out of the replay loop.
- Use the same runtime version. Actor cursors guard logical writes. Current browser builds additionally detect out-of-band steps, including zero-time draws, and effect timeline changes with `sessionRevision()`. Neither mechanism captures arbitrary host state, input devices, view-only decorations, or a bundle swap. A [take](ANIMATION.md) captures one actor pose. It cannot reconstruct a full performance.

### Record a confirmed hit

For a separate recording on a canvas, use [live drawing picking](AUTHORING.md#picking-a-live-drawing) after a submitted frame to identify one actor and part. Check the generation and frame before issuing a host edit. Save the resolved identity and desired parameters. Replay never fires another pointer event.

```ts
// Inside the recording, after a successful pick on a multi-frame drawing.
const receipt = session.edit(hit.actorId, { cmd: 'setLayerFrame', part: hit.part, frame: 1 });
if (!receipt.ok) throw Error(receipt.reason);
session.stepObserved(0);
```

The host allowlist contains `setLayerFrame` (zero-based index, explicit `null` to release), [`setActorPoseLayers`](ANIMATION.md#independent-gestures-on-separate-branches) and `setActorJointSprings`. Pass the actor separately. The engine confirms what actually took effect, including resolved origins and scene time. This input uses the current actor cursor even if the same drawing was already pinned. Check `sessionEdits` on older engines. A seat has no access to this method.

### Seek, edit a copy and export

The recording clock is the sum of input deltas. The actor clocks can differ. Seek applies every entry up to and including that boundary in its original order. Forward seeks return events since the previous sample. Backward seeks reload and replay the prefix. A preview between steps samples a temporary state. Persistent emitters, active particle bursts and cross-form morphs can require a disposable replay. Use a dedicated engine and release it on completion, error or cancellation.

During a seek or a recut the player consumes every recorded step, including zero-length steps. On matching engines, `advanceSession` lets intermediate steps omit pose serialization and, for eligible 2D scenes, drawing. Native trails and events still advance once. The renderer falls back to a full draw when history depends on it. A normal `replayVoxletSession` iterator still requests a picture at every step. See the [comparison and limits](plans/live-performance/results.md#网页无画布重播).

Continue the single-actor module above in a WebGPU browser. Replace its first input with a timed move and sample the copy on a separate canvas.

```ts
import { createVoxletSessionPlayer, editVoxletSession, voxletSessionFrames } from '@voxlet/web/runtime';

const signal = new AbortController().signal;
const canvas = document.createElement('canvas');
const copyEngine = await wasm.WasmVoxletEngine.createOnCanvas(canvas, 1);
const reset = () => { copyEngine.loadVxc(bytes); return copyEngine; };
try {
  const cut = await editVoxletSession(reset(), sourceId, recording, 0, {
    op: 'act',
    packets: [{ cmd: 'setActorTransform', actor_id: 'hero_sprite', position: [3, 0, 0], yaw: 0, duration_ms: 350 }],
  }, signal);
  const player = createVoxletSessionPlayer(reset, sourceId, cut);
  for (const { time, duration } of voxletSessionFrames(cut, 30)) {
    signal.throwIfAborted();
    const frame = player.seek(time).frame ?? player.seek(time).frame;
    if (!frame) throw Error('Frame unavailable');
    console.log(time, duration, frame.actors[0]?.position);
    // Copy the canvas before awaiting encoding. Pass the exact duration to the encoder.
  }
  player.seek(player.durationMs); // Check the tail without emitting an extra frame.
} finally {
  copyEngine.free?.();
}
```

Choose an existing non-step entry by its `seq`. For example, replace a drawing input with `{ op: 'host', actorId, edit: { cmd: 'setLayerFrame', part, frame: 0 } }`. Editing keeps the operation class and actor scope, validates the original prefix and recomputes the suffix on a detached copy. Keep the original until the new cut succeeds. Repeating `seek(t)` reuses the delivered sample. Use `seek(t, true)` to request another presentation at the same time without re-emitting events.

A host edit keeps its command. An effect keeps its operation and ID, when present. Replacement tracks can use only actor IDs already referenced by the original tracks or beam endpoints. They can change bones, sockets and offsets on those actors. World points are allowed only if the original command used a world point, and their coordinates may change.

`voxletSessionFrames` uses the same integer frame boundaries as storyboards. It accepts a whole frame rate of 1–60 fps and a duration of 1–60,000 whole milliseconds. The [Studio recording panel](../apps/studio/src/features/projects/session/index.tsx) exports at 30 fps using the storyboard's aspect ratio. A 12-second recording produces 360 PNGs and an `animation.json` timing manifest. A failed or cancelled export discards the temporary renderer.

`voxletSessionStoryboard(recording, actorIds)` copies only representable clip and agent state cues. Examine `issues` for the original entry number, time and reason before accepting a partial conversion. Queues, layer changes, springs and procedural effects stay in the recording.

## Decide from one observation

The mounted `VoxletStageHandle` implements `VoxletController`. The standalone [runtime entry point](../packages/web/src/runtime.ts) works without importing React. For a raw WebAssembly engine call `createVoxletController(engine)` after loading the bundle. Check `actorControl`, `animationEvents` and `effectTimeline` on older engine builds.

```ts
import { beginVoxletTurn, createVoxletTurnTools, type VoxletController } from '@voxlet/web/runtime';

export function openTurn(controller: VoxletController, leftId: string, rightId: string) {
  const turn = beginVoxletTurn(controller, [leftId, rightId]);
  const tools = turn.seats.map(createVoxletTurnTools);
  return { tools, commit: turn.commit, cancel: turn.cancel };
}
```

Before opening a turn, stop automatic stepping if a decision can outlive a frame. On the Web stage use `setRenderLoopPaused(true)`, then drive `stepObserved(dtMs)` explicitly. A continuously advancing scene invalidates its observation even while a model is deciding. The host chooses when to resume or cancel. Actor permissions, allowed game actions, targeting, collisions, hits, health, scoring, pickups, network authentication and timeouts belong to the application.

### Plug in a model

Expose only the matching seat's `listTools()` and `callTool(name, arguments)` to each model. They return tool descriptions and text content in MCP format. This adapter runs in the host process. The application connects its model or transport, holds the controller privately and supplies the human's instruction separately.

```js
const observation = seatTools.callTool('voxlet_observe_turn');
if (observation.isError) throw new Error(observation.content[0].text);
const state = JSON.parse(observation.content[0].text);
const me = state.actors.find(actor => actor.id === state.actorId);
const submission = seatTools.callTool('voxlet_submit_turn', {
  cursor: state.cursor,
  seatToken: state.seatToken,
  packets: me.controllable ? [{
    cmd: 'setActorTransform', position: [3, 0, 0], yaw: 0, duration_ms: 350,
  }] : [],
});
if (submission.isError) throw new Error(submission.content[0].text);
```

- All seats see independent copies of the initial roster and any extra IDs explicitly selected by the host. They cannot see pending submissions. A model omits `actor_id`. Its tool binds the target and rejects other fields. Direct calls to `seat.submit` require that seat's exact `actor_id`.
- The shared `cursor` is an opaque version of the mounted simulation. The `seatToken` also identifies the individual seat for this turn. Reopening after a cancellation creates fresh seat tokens even at the same scene time. They guard against delayed or misrouted tool calls. Keep real access control in the host. The tool adapter needs `crypto.randomUUID()` and `structuredClone`.
- Submission runs read-only preflight. A seat may correct an invalid action. A successful submission occupies the seat once. An empty list passes. Missing decisions prevent commit. The host can fill an outstanding seat with `seat.submit([])` or cancel the turn.
- After all seats respond, `commit()` dispatches in roster order and closes the turn. On `staleState`, open a new turn and obtain new decisions. After an uncertain transport failure, observe again before retrying. A canceled turn applies nothing.

## The runtime contract

The [TypeScript requests and receipts](../packages/protocol/src/control.ts) mirror [the shared Rust implementation](../crates/voxlet-ffi/src/runtime/control.rs).

| Operation | Authority and output |
| --- | --- |
| `observeActors({ actorIds, catalog })` | Reads live placement, active movement, requested clip, its clock, state and sequence. Omit IDs to select everyone. An empty array requests just the version and time. A catalog adds clips, bones, sockets and exposed parameters. No simulation step, event drain or GPU operation occurs. |
| `checkActions(cursor, packets)` | Rejects stale versions and checks all targets, commands, clips and parameter constraints without writing. Priority is decided when executing the batch. |
| `act(cursor, packets)` | Preflights the full list before dispatch. Each packet keeps its target receipt. An empty batch consumes a turn too. The call never advances time or draws. |
| `stepObserved(engine, dtMs, compose?)` | The standalone helper returns `{frame, events}`. A mounted stage returns the frame and routes events to `onEvents`. Use 0 to redraw without advancing. The optional synchronous callback reads the pose and projection of the upcoming submission. Avoid re-entering the engine from inside it. |

A successful `act` means execution returned a report. Check `complete` before assuming all packets were accepted. A lower-priority sequence can be skipped while other packets apply. `accepted` counts packets whose targets were all accepted, including unchanged targets. `applied` counts packets with a change, retrigger or queued operation. It does not count finished animations. On failure inspect `reason`, any `failedIndex` and any earlier receipts. No rollback is promised after dispatch starts. Re-read the scene rather than blindly replaying the batch.

A cursor expires when the scene is replaced, a command is dispatched, an explicit pass succeeds or the simulation clock advances. An inspection does not spend it. A frame ID identifies a sampled pose and can change on a zero-time redraw. An actor observation may already show a new position while the screen still shows the previous frame. A missing surface may return `frame: null` after time advanced. On a surviving device the particle simulation also advances without a drawable. Keep the events, wait for presentation to recover and redraw with zero delta. Retrying the same positive delta advances twice.

### Query nearby actors before a turn

Use the current simulation roots to select an observation without evaluating the skeletons. For example, a host that can share only three named actors may ask for the nearest two.

```ts
const around = controller.observeActors({
  actorIds: ['runner', 'partner', 'beacon'],
  near: { actorId: 'runner', radius: 32, limit: 2 },
});
if (around.ok) {
  for (const actor of around.actors) console.log(actor.id, actor.distance);
}
```

The simulation filters the candidate list first, excludes the anchor, includes the radius boundary and orders roots by straight-line 3D distance in world units. Equal distances keep candidate order or scene order when the list is omitted. A zero limit returns just the snapshot header and an empty list. This query includes offscreen actors and ignores occlusion. It does not implement collision detection or game visibility. Supply only authorized candidates. Pass selected IDs as the third argument to `beginVoxletTurn` if both seats may see them.

For a mounted editable directory, [`voxlet_observe_sites`](PARTICLE_WORLDS.md#find-and-reserve-a-site) resolves authored uses and occupancy against current poses. It shares the actor control cursor. Keep this full authoring tool with the trusted host when an agent can see only a subset of the cast.

The native MCP tool `voxlet_observe_actors` accepts `{"actor_ids":["partner","beacon"],"near":{"actor_id":"runner","radius":32,"limit":2}}`. It returns the same compact actor records and version as the embedded controller. It can also list every actor with `{}`. Use `voxlet_send_packet` for detailed pose receipts or to change the scene.

### Runtime instances and placement

A host can issue the following commands through `sendPacket` on a stage. Use actual IDs from your scene.

```json
[
  {"cmd":"spawnActor","template_id":"guide","actor_id":"copy","position":[4,0,0],"yaw":0},
  {"cmd":"setActorTransform","actor_id":"copy","position":[12,0,0],"yaw":1.57,"scale":1.2,"duration_ms":500}
]
```

- A fresh stationary instance reuses its template's assets and authored defaults. It owns an independent playhead, configuration and attachments. `despawnActor` accepts only runtime-created IDs. The embedded renderer drops attached effects on removal.
- Direct placement uses absolute world coordinates, radians and positive uniform scale. An omitted scale keeps the current value. An explicit null is invalid. Omit duration for immediate movement. A timed change interpolates from the current state, including shortest-arc yaw, in scaled scene time. A subsequent move replaces the unfinished target. `resetActorTransform` cancels it and restores the instance's authored position, surface adjustment, heading and scale.
- `controllable` indicates direct placement. Spline and formation owners keep their paths. Controllers can still request supported actions. The controller allowlist includes placement/reset, clip playback, sequences, exact actor seeks, behavior state and declared host-writable parameters. Membership, timeline, marker configuration, pose layers and camera edits stay with the host.
- A single-actor take freezes a stationary actor's sampled placement before visual offsets. A missing placement restores the authored root. Replaying cancels that actor's pending move. Recreate runtime actors before replay. Takes require compatible assets and exclude the roster, other actors' actions, pending movement and the live effect history.

### Timing, attachment and effects

Use [action markers and priorities](ANIMATION.md) to report crossings and [native effect tracks](EFFECTS.md) to follow an actor, bone, socket or world point. A host can overlay a weighted bone subtree or [independent gestures on separate branches](ANIMATION.md#independent-gestures-on-separate-branches). A single flat drawing cannot separate its limbs. Shadow tracks draw soft projected ellipses. A host can also submit its own one-frame primitives.

Decide each trigger and cancellation once in the host. Let the renderer own the lifetime of a scheduled clip. If the host overrides the effect clock, keep one authority for that clock. For a detached prop, sample at the event boundary before hiding its socket and retain the returned `worldFromSocket` transform in the host. Follow `logicalPosition` for contact and `position` for the visible attachment. A later frame's attachment is not evidence of the earlier pose. Frame observations include culled actors only if evaluated. A general attachment handoff or throw simulation is outside this API.

For storyboard export, `--clock exact` advances the old state to each boundary, applies equal-time events in file order and then advances the remaining time. The default retains the earlier timing. The [timing guide](ANIMATION.md#export-at-exact-event-times) explains the difference. A new export process does not inherit live tracks.

### Inspect performance

Call `stage.current?.getPerformance()` on the mounted web stage. The snapshot includes `loadGeneration`, `residentSurfels`, `submittedSurfels`, `estimatedGpuBytes`, `fps` and `frameIntervalMs`. The rate and interval cover foreground render callbacks, including stalls. They are null until a fresh half-second sample is ready. Studio counts its own reloadable library bytes separately.

For a native MCP session, call `voxlet_performance` with `{}`. This reads the current upload and its last submission without rendering. With no device the GPU estimate and submission are null. After moving the camera or editing, use `voxlet_render_view` at a known size for a new sample, then read `last_submission.render_readback_ms`. It includes synchronous pixel transfer. A replay or diagnostic sheet leaves the last sampled view here. This session has no continuous frame rate.

Loaded points count stored surface assets once. Submitted counts include instances after culling and detail selection. The estimate counts the main scene buffers, card effect caches, internal render targets and surface scratch space. It excludes browser memory, driver overhead and transient passes.

### Mobile and command-line hosts

The React Native view provides asynchronous `observeActors`, `checkActions`, `act` and `sendEffectCommand` through its mounted handle. Check `ok` after each call. A detached or replaced view can return `noScene` or `staleSample`. The view's `paused` property stops its drawing loop. Send a `setPaused` packet and leave the view loop running when decisions should stop scene time but new placements should remain visible. The observation's `paused` describes simulation time.

The native `voxlet mcp` server owns its own scene in a separate process. To control that scene, call `voxlet_send_packet` with `{"observe":["guide"]}` and then use its returned version as `expected_cursor`.

```json
{
  "expected_cursor":"<cursor from the same session>",
  "packets":[{"cmd":"setActorTransform","actor_id":"guide","position":[12,0,0],"yaw":0,"duration_ms":500}],
  "step_ms":250,
  "observe":["guide"]
}
```

This is a trusted authoring tool with broader packet permissions. It can step the simulation after dispatch. Read its `observations`, `receipts` and `events` together. An observation-only call does not drain events. A guarded empty packet list explicitly passes. Unknown top-level fields or a supplied `step_ms` outside the numeric range 0 to 10,000 fail before dispatch and leave the cursor usable. Current placement informs framing and relative placement. Scene export with `persist_runtime_state` saves current stationary positions and compatible transforms, without serializing an unfinished move as an animation. Use the web seat adapter to reach a live browser session.

## Focused checks for contributors

After the relevant development builds, run the checks appropriate to the changed paths. The Rust suites include membership and cursor regressions, timing boundaries, effect validation and sprite analysis. The web tests use controlled renderer doubles. The browser and GPU still need separate visual inspection.

```sh
cargo test -p voxlet-sim
cargo test -p voxlet-ffi live_control
cargo test -p voxlet-gpu effects
cargo test -p voxlet-cli control_tests
cargo test -p voxlet-compiler --test sprite_plan
node --test packages/web/tests/control.mjs packages/web/tests/effects.mjs packages/web/tests/stage.mjs packages/web/tests/recording.mjs
pnpm --filter @voxlet/react-native build
node --test packages/react-native/tests/runtime.mjs
```
