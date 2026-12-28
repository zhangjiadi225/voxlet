# Directing actors with agents

This guide follows the repository sources. Use matching Rust and TypeScript builds. The [two-seat example](../packages/web/examples/agent-runtime/) uses the four [MIT VoxBot views](../examples/packs/voxbot-turntable/NOTICE.md). It does not load a service, game, model or key from outside the checkout.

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

Use [action markers and priorities](ANIMATION.md) to report crossings and [native effect tracks](EFFECTS.md) to follow an actor, bone, socket or world point. One optional weighted bone subtree can overlay the base clip. A single flat drawing cannot separate its limbs. Shadow tracks draw soft projected ellipses. A host can also submit its own one-frame primitives.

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
node --test packages/web/tests/control.mjs packages/web/tests/effects.mjs packages/web/tests/stage.mjs
pnpm --filter @voxlet/react-native build
node --test packages/react-native/tests/runtime.mjs
```
