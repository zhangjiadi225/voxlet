# Action timing and storyboard export

An action has a local clock that advances even when the camera culls the actor or several video frames share a single drawing. Use this clock for action events. Use the scene clock for scheduling commands across actors. Rendering resolves direction, art ticks and blends separately.

## Subscribe and play

Use the actor and action IDs from the loaded scene. For the [inspector duet](../examples/authoring/inspector/duet-front.json), pass the following arguments to `voxlet_send_packet` or send the two `HostPacket` objects in order. In Rust, advance with `VoxletSimulation::step` and read `drain_events()` once per update.

```json
{
  "packets": [
    {
      "cmd": "setClipMarkers",
      "actor_id": "mira",
      "clip_id": "wave.r",
      "markers": [
        { "time_ms": 0, "name": "start" },
        { "time_ms": 300, "name": "accent" }
      ]
    },
    {
      "cmd": "playActorSequence",
      "actor_id": "mira",
      "clips": ["wave.r", "wave.r"],
      "priority": 2
    }
  ],
  "step_ms": 350
}
```

Starting at scene time zero and normal speed, the first update crosses both markers. The second notification identifies the action, its unwrapped clock and the exact scene time at which it crossed the marker.

```json
{
  "event": "clipMarker",
  "actor_id": "mira",
  "clip_id": "wave.r",
  "name": "accent",
  "clip_time_ms": 300,
  "clock_ms": 300,
  "direction": 1,
  "sequence_index": 0,
  "at_ms": 300
}
```

- `setClipMarkers` replaces one instance's subscription for a logical clip. Use a nonblank name and an integer offset from zero through the action duration, with the same 16 ms minimum as `clip_time`. Use `[]` for completion only and explicit `null` to remove a subscription. Subscribe before playing to receive the origin marker. Replacing a track never restarts the actor.
- `playActorSequence` checks all IDs before changing the actor. Intermediate clips play one cycle, including both legs for `PingPong`. The final clip keeps its native mode. The existing transition settings apply at each handoff. Unused time from a long step advances the next clip immediately. Movement can continue while the playlist owns its local clock.
- Both packets require one concrete actor ID. A new sequence with equal or higher priority interrupts the old one. The default priority is zero, with an allowed range of 0–255. A lower priority leaves playback untouched and produces a `lower_priority` receipt. A final looping clip retains the priority until interrupted. Explicit clip playback, including a broadcast, can always take over.
- `clipEnded` identifies a completed queued entry or the natural end of a subscribed `Once` or `Hold` action. It includes `clock_ms`, `at_ms`, `sequence_index` and `next_clip_id`. The latter is null at a natural final end. Indices start at zero and are null outside a sequence. Interruption does not announce completion.

The host owns subscriptions. A controller can request a sequence for an actor it controls. While the sequence is active, the actor observation includes `sequence.index`, `sequence.length` and `sequence.priority`. A controller can use those fields to decide whether to wait or interrupt.

## Blend one subtree while the base action continues

For an actor with a `torso` joint and a `wave` action, a host can keep the walk cycle on the legs and mix a gesture into the upper body. Supply IDs from the same loaded rig.

```json
{
  "cmd": "setActorPoseLayer",
  "actor_id": "actor",
  "layer": { "root_bone_id": "torso", "clip_id": "wave", "weight": 0.75 }
}
```

The host can set one layer per instance. A new setting replaces it immediately without changing the base clip, queue, playhead or events. Use `"layer": null` to remove it. Only bones with nonempty tracks at or below the selected joint are blended. An unkeyed joint still passes its transform to its descendants. There must be at least one keyed bone in the subtree. Layer keys need finite translations, nonzero rotations and positive finite scales. The weight ranges from zero (base only) to one (layer transforms on all selected tracks).

The named layer clip samples the base action's unwrapped milliseconds using its own duration, loop mode and art cadence. For example, at 850 ms on the base action a 600 ms looping gesture samples 250 ms before art-tick quantization. Seeking, pausing or restarting the base controls both poses. The layer ignores camera direction variants and emits no markers of its own.

The engine blends local translation, shortest-arc rotation and scale after the ordinary base crossfade and before drivers, director edits, bone previews and inverse kinematics. The base still supplies image frames, visibility, materials, deformation, parameters and contact targets. Sockets and skinned geometry follow the resulting hierarchy. Existing card sizes and IK segment lengths use actor scale. The layer can move a joint and its children, but cannot isolate an arm drawn inside a single full-body image.

Camera resampling uses the layer frozen with that observation. Captures retain the setting in `poseLayer`. Replaying an older take with no such field clears the layer. A failed replay restores the previous state. The host can change the setting even while paused. It stays with the instance across scene seeks and is never inherited by a newly spawned actor.

## Event boundaries

Positive playback emits crossings in `(previous, current]`. Explicit playback also includes the origin on its first advance. At a transition the engine reports outgoing markers, completion and incoming origin markers in that order. The same clip can appear repeatedly. A loop can have distinct markers at the endpoint and at zero. A ping-pong turn belongs to the arriving leg exactly once. `direction` is 1 on the outward leg and −1 on the return leg. Equal-time markers retain author order in both directions.

Passive patrol subscriptions follow the actual stride rate. A stop reports crossings through the distance traveled, then the stop action enters at clock zero. The navigation system holds that pose for the remainder of the update. A requested sequence keeps its own playback rate during patrols. A final `Once` or `Hold` action releases its priority on completion. Its clock continues at scene speed and its final pose stays visible across patrol stops until another playback request or seek.

Pausing, evaluating the current picture and inspecting from another camera produce no action crossings. Exact or indexed seeks clear that actor's queue and move silently. A scene seek clears all queues and keeps the subscriptions. The next positive advance starts at the new clock. Already delivered actions belong to the host, which decides how to handle replay and side effects. Removing an instance also removes its tracks and undrained action events. A new instance that reuses the ID starts fresh. Subscriptions and queues are runtime state and do not change the bundle format.

Drain frequently. Once the pending event queue reaches 4,096 entries, additional action notifications are dropped and one `animationOverflow` warning is added. Playback continues. Discard assumptions about missed markers and observe current playback before deciding what to do next.

## Export at exact event times

```sh
voxlet render-video scene.vxc --storyboard reel.json --clock exact --fps 25 --out frames --format png-seq
```

The same option is `"clock": "exact"` on `voxlet_render_video`. Omitting it or using `legacy` retains the existing dispatch-before-step video behavior. The storyboard format is unchanged. Live subscriptions and playlists belong to the simulation session. Recreate the desired action changes as storyboard events for a separate export.

In a standalone storyboard, an empty `actor_id` targets the first actor of the current scene. Studio writes the selected actor's explicit ID for default targets before the first morph when exporting a standalone file. A morph changes the default to the first actor of the destination. Explicit IDs and `*` keep their usual meanings. Unknown targets fail the export. With `--clock exact`, the destination starts at local time zero and the storyboard clock continues. The legacy clock advances the destination to the previous scene time.

The exact clock uses `ceil(duration_ms × fps / 1000)` output samples, each at `floor(index × 1000 / fps)`. The interval excludes the duration endpoint. At 30 fps the first requests are 0, 33, 66 and 100 ms. Events after the last request have no visible frame.

The [Rust timeline](../crates/voxlet-sim/src/timeline/mod.rs) consumes a stably sorted event slice and splits gaps into steps of at most 50 ms. For each target, process all `steps_to` entries in order. Advance the old state for each positive `dt_ms`. At a zero-duration boundary apply the batch in source order, then evaluate once with `evaluate_snapshot()`. Pass intermediate snapshots to `HeadlessFramePipeliner::advance_frame` at the output dimensions to preserve particle history and level of detail. Submit only the `present` snapshot for readback. Recreate all state for a rewind.

For a burst at 75 ms between pictures at 50 and 100 ms, playback advances 25 ms, emits once at 75 ms and ages the particles another 25 ms. An event at 100 ms appears in that picture at age zero. An action starting at 2,560 ms therefore has age 1,840 ms at 4,400 ms in both 25 and 50 fps exports. Moving the start by 960 ms moves the marker to 5,360 ms. For a start at 2,563 ms the exact crossing is 4,403 ms, visible on the first output sample at or after that time. See the [clock and single-delivery cases](../crates/voxlet-sim/src/timeline/tests.rs). Matching event times alone cannot guarantee identical pixels when physics or emission depends on integration steps. Cross-bundle morphs still upload a new scene and reset the previous scene's persistent particle state.
