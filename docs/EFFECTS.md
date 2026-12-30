# Native effect tracks

A host schedules a named clip once. The Rust renderer binds its tracks to the loaded scene,
reads the evaluated main-view pose on each submitted frame and projects world positions with
the same snapped camera as the scene. The GPU draws transparent instances after particles,
before final composition and nearest-neighbor upscaling. No DOM overlay or pixel readback is
required. [TypeScript definitions](../packages/protocol/src/effects.ts) and the
[Rust command schema](../crates/voxlet-gpu/src/effects/timeline.rs) describe the same commands.

## Particle animation on a single actor

`playActorParticles` requires the [1.3.0 development build](../CHANGELOG.md). The 1.2.0 packages do not include this command.

In Studio, select an actor and open **Motion → Particle VFX**. The first two controls
still affect the whole scene. The row with the actor ID plays an independent cycle.
Drag its slider to hold a phase and use the reset button to restore the original draw.
The storyboard editor also accepts an **Actor particles** cue with a target and duration.
A newly inserted cue fits the remaining sequence time. Imported and edited durations are explicit.

| Motion | Studio duration | Action |
| --- | ---: | --- |
| `eclipse` | 9 s | The contour peels into a tilted disk, contracts to a hairline, then flashes and reforms. |
| `transit` | 8 s | A release front sends the actor along braided streams and back. |
| `ripple` | 1.8 s | A raised circular wave crosses the surface. |
| `wind` | 3.6 s | Filaments lift off the windward edge and return. |
| `sand` | 3.4 s | The lower edge crumbles into a dune that rises back into shape. |
| `levitate` | 4.2 s | Loose grains rise above a drifting silhouette. |
| `scan` | 2.6 s | A luminous plane separates and restores the drawing. |
| `breathe` | 3 s | The silhouette expands and settles with a small phase delay at the edge. |

Use the mounted stage's `sendPacket` method after loading a scene. The first call
starts playback on one instance. The second holds a different actor in the middle
of its outward transfer.

```ts
stage.sendPacket({ cmd: 'playActorParticles', actor_id: 'left', motion: 'eclipse', duration_ms: 9000 });
stage.sendPacket({ cmd: 'setActorParticles', actor_id: 'right', motion: 'transit', progress: 0.28 });
```

The equivalent timed storyboard event works in Studio and `voxlet render-video`.

```json
{ "time_ms": 0, "event": { "kind": "play_actor_particles", "actor_id": "left", "motion": "eclipse", "duration_ms": 9000 } }
```

- An actor owns one cue. A new cue replaces it. Use `"*"` for the current roster.
  The duration is a positive integer in milliseconds. The scene clock controls pause,
  time scale and timeline seeks. Seeking back into the last cycle samples it again.
- A manual phase between 0 and 1 holds the effect while the underlying rig can continue
  playing. Sending either endpoint clears the cue. A hard playback reset
  (`seekTimeMs`), despawn or scene replacement also clears it. Playback telemetry
  exposes the inspected actor's `actorParticles` with `motion`, `progress` and `held`.
- Placement, contacts and sockets continue to use the logical pose. Each view samples
  that pose's card pixels, visible drawing tiles, exposed voxels and skinned surface
  points. The renderer uses the nearer source frame for interpolated cards and a
  bounded sample for dense assets. Projected backdrops and incomplete staged surfaces
  retain their regular drawing. Independent media timelines have no actor bindings.
- Global shatter, implode and cross-form transitions take visual priority while active.
  The actor clock keeps advancing. Playing or scrubbing an actor in Studio clears a
  global shatter or implode. At rest the renderer uses the original asset path.

## Composing motion, surface transfer and weather

Use a `preset` track to sweep any of the eight actor motions between two phases.
The last active preset on an actor overrides its manual cue. Other actors keep their
own cues. At the end of the preset the underlying cue resumes at its current phase.
The original material and surface samples still belong to the actor. A preset's
`color` and `glow` apply to an optional glow at the anchor.

```ts
import { weatherTrack } from '@voxlet/web/runtime';

stage.sendEffectCommand({
  op: 'play', id: 'handoff', startMs: 0,
  tracks: [
    { at: { actor: 'left' }, durationMs: 1600, color: 0xb1eeff,
      effect: { kind: 'preset', motion: 'wind', from: 0, to: 1, ease: 'smooth' } },
    { at: { actor: 'left' }, durationMs: 1400, delayMs: 100, color: 0xb1eeff,
      fadeOutMs: 240, effect: {
        kind: 'field', count: 180, seed: 73, size: 2, endSize: 0.6,
        to: { actor: 'right' }, curve: [0, 0, 8], spread: 1.2, vortex: 2,
        release: 0.04, stagger: 0.32, ease: 'smooth', endColor: 0xffbe50,
      } },
    weatherTrack('splash', { at: { actor: 'right' }, delayMs: 1350 }),
  ],
});
```

The two actors must exist. Either endpoint can also name a bone or socket. For
`field`, the default source is one point. Use `source: {kind:'line', end:[5,0,0]}`,
`{kind:'plane', u:[5,0,0], v:[0,5,0]}` or `{kind:'model', asset:'body'}` for a
line, parallelogram or a local surface. `targetModel` with `to` maps the same
particle indices onto a second surface. The model points are bound once at play
time. Each sample uses the two current attachment transforms. Movement of the
entire anchor after release still moves the analytical path. For independently
simulated debris use the persistent emitter.

The GPU evaluates each lane from its seed and cycle time. `release` holds it
at its source, `stagger` spreads departures across a cycle and their sum must
be below one. `cycles` is a positive integer no greater than `durationMs`.
`flow` distributes phases for continuous emission. A negative `attraction`
repels. `wind`, `acceleration`, `velocity`, `curve`, `vortex`, `turbulence`,
and `spread` control the trajectory. Use `material` (`pixel`, `disc` or
`mist`), `glow` and the optional end size, alpha and color for appearance.
`weatherTrack` builds ordinary editable field tracks for rain, snow, smoke,
fire, splash and ash. A field reserves `count` of the shared instance budget.

## Optical layers and transparent composition

`lightField` installs reusable orbit and anchor data. `lightSample` supplies a
complete instant with a time in seconds, emitters, atmosphere and optional flares.
The renderer computes point energy into a floating-point target, combines up
to six diffusion scales, applies the response curve and screens the light over
the scene. Replacing the field clears its last sample. Send `field: null` to
remove it. `grade` controls subject exposure, saturation, contrast, sepia, edge
masks, a crop and up to three successive alpha shadows. Use `grade: null` to
reset. The [optical types](../packages/protocol/src/post.ts) specify units.

For multiple canvases, `createVoxletCompositor` in `@voxlet/web/runtime` accepts
premultiplied grids and captures from a live surface, then draws ordered quads,
gradients and timed masks. `draw()` returns false on a skipped presentation.
Retry the same time when exporting and release the compositor with `free()`.
Concurrent canvases in one browser module and thread share the GPU device.
Each retains its own scene and frame state. The final release destroys the device.

## Mounted renderers

The Web stage and React Native view expose `sendEffectCommand(command)` on the mounted handle.
On React Native await the result and check `ok` before assuming the effect is scheduled.
The C and JNI inspection request is `{"op":"effect","command":{"op":"clear"}}`.
Check `effectTimeline` when loading an older binary. Schedule after a scene and GPU surface
are attached. Replacing the renderer or loading another bundle discards its effect history.

## Web example

Start with a loaded engine and pause automatic stepping before using this manual loop.
Pick two actors from an observed frame. A missing socket falls back to the actor origin in
this example. The engine rejects an explicitly named socket if it does not exist.

```ts
import { sendEffectCommand, stepObserved, type VoxletEffectAnchor } from '@voxlet/web';
import type { WasmVoxletEngineInstance } from '@voxlet/protocol';

export function playRelay(engine: WasmVoxletEngineInstance) {
  const { frame, events } = stepObserved(engine, 0);
  if (!frame) return events; // Retry on a later frame if the surface is being recreated.
  const [a, b] = frame.actors;
  if (!a || !b) throw new Error('Load a scene with two visible actors');
  const tip = a.sockets[0];
  const source = tip ? { actor: a.id, socket: tip.id } : { actor: a.id };
  const target: VoxletEffectAnchor = { actor: b.id, offset: [0, 0, 6] };
  const color = 0x65dcff;

  sendEffectCommand(engine, {
    op: 'play', id: 'relay', startMs: frame.timeMs,
    tracks: [
      { at: source, color, durationMs: 500, fadeOutMs: 100,
        effect: { kind: 'glow', radius: 12 } },
      { at: source, color, durationMs: 500,
        effect: { kind: 'trail', width: 3, historyMs: 140, breakDistance: 8 } },
      { at: source, color, delayMs: 80, durationMs: 380, fadeInMs: 60,
        effect: { kind: 'beam', to: target, width: 2, glow: 5 } },
      { at: target, color, delayMs: 400, durationMs: 240,
        effect: { kind: 'burst', count: 16, radius: 32, width: 2, seed: 42 } },
      { at: target, color, delayMs: 400, durationMs: 400,
        effect: { kind: 'shockwave', radius: 36, width: 3 } },
    ],
  });
  return events;
}
```

Resume the normal render loop or call `stepObserved(engine, dtMs)` once per tick. Deliver
returned events to your application. The regular loop needs no per-frame effect callback.

- Anchors take `{ world: [x, y, z] }`, `{ actor }`, `{ actor, bone }` or `{ actor, socket }`.
  Both ends of a beam follow the current pose. Under perspective the renderer uses the
  endpoints' clip-space weights to interpolate depth along beams and trails. A missing pose hides that track and breaks
  its trail. Removing an actor retires any clip that references it, including beam targets.
- The observed socket's `position` follows the rendered joint. `logicalPosition` stays
  on the pre-view contact pose. `worldFromSocket` contains 16 column-major values for
  the visible attachment's position, rotation and scale, including on empty sockets.
  For a detach, sample at the event time before unequipping, retain that transform and
  use a world anchor for an independent effect. The host decides whether to detach.
- An actor anchor accepts an optional finite `offset: [x, y, z]` in actor-local units.
  The example aims six local units above the second actor's origin, useful for a single
  card with no chest socket. The renderer adds `pose.root.transform_vector3(offset)`
  to the resolved root, bone or socket position each frame. Rotation and scale come from
  the actor root even when a bone rotates independently. Omitting the offset keeps the
  exact anchor position. A `world` anchor rejects `offset`.
- Screen widths and radii use virtual pixels. Ground shadows and `breakDistance` use world
  units. `color` packs RGB as `0xRRGGBB`. `alpha` defaults to 1. Each point follows linear scene
  depth even when parallax is active. Depth varies along beam and trail segments. Supply
  `depth` in [0, 1] to override it, with 0 in front. Effects test scene depth and leave
  the depth buffer intact.
- Clips blend in submission order, tracks in array order. A positive beam `glow` adds a
  soft band on each side. Glow uses local opacity falloff, with no full-frame bloom pass.
- Tracks run from `startMs + delayMs` inclusive for `durationMs` milliseconds. Durations
  and delays use integer milliseconds. Each optional linear fade may span at most the
  duration. Overlapping fades multiply. Burst and shockwave also fade as they expand.

## Projecting a ground shadow

Add this track to the example's array before the luminous tracks. It follows actor `a`
for the duration of the relay. No per-frame camera query is needed.

```ts
{
  at: { actor: a.id }, color: 0x161a2a, alpha: 0.35, durationMs: 800,
  effect: {
    kind: 'shadow', width: 7, length: 5, height: 9,
    light: [0.5, 0.3, -1], groundZ: 0, falloff: 1.5,
  },
}
```

A single world-space ellipse represents the footprint of a vertical caster. `width` is
the full width across the light ray. `length` runs along the ray and defaults to `width`.
With overhead light the length axis is world X. `height` extends upward from the anchor
and defaults to zero. All three dimensions and the receiving plane's `groundZ` are world
units. `light` points in the direction light travels. It must point down and defaults to
`[0, 0, -1]`. For example, `[0.5, 0, -1]` shifts the footprint half a unit in X per unit
of elevation. A caster eight units tall adds four units of length and moves its midpoint
another two units. `falloff` controls edge softness, with a default exponent of 1.5 and
zero for a hard edge.

The shader projects the ellipse with the scene camera. It interpolates linear depth across
the plane with a small bias toward the camera so a coplanar floor receives the shadow.
Foreground geometry can cover it. The default plane is the environment's `base_ground_z`.
An anchor below that plane is clamped to the plane for the offset calculation. Set
`groundZ` explicitly for elevated platforms or lowered floors. The plane extends through
gaps and transparent areas. It does not follow slopes, stairs, or changes in terrain height.
The ellipse approximates the caster independently of limb outlines and scene lights.

The existing contact shading on opaque stages stays enabled. An explicit shadow blends on
top of it, so reduce `alpha` where both overlap. On transparent stages this track can supply
a visible shadow by itself. Leave `depth` unset to preserve floor occlusion.

## Lifetime and replay

A new `play` with the same ID replaces all tracks in place and resets history. The renderer
checks every binding, number range and allocation budget first. Invalid input returns an
error and preserves the previous clip. `{ op: 'cancel', id: 'relay' }` rejects unknown or
retired IDs. `{ op: 'clear' }` removes all scheduled clips, resets optical layers and restores the scene clock.
Loading a new bundle resets tracks, clock, host primitives and card projections.

Time defaults to the scene's integer milliseconds. For controlled playback send
`{ op: 'clock', timeMs: 160 }` before stepping. This sets the time for every clip and leaves
simulation time and poses under host control. Use `timeMs: null` to resume scene time.
A clip retires on the first sample at or beyond its final end. Replay from a fresh schedule
after retirement. Identical seeds, camera, times and pose samples reproduce the same tracks.
Trails use actual world samples reprojected with the current camera. Repeating a timestamp
replaces its latest sample. Rewinding, losing a pose or exceeding `breakDistance` breaks
the ribbon. Rebuild history by replaying samples when seeking to an arbitrary point.

Each layer is bounded by the smaller of `VoxletLimits.max_instances_per_frame` and the GPU
buffer capacity divided by 64 bytes. A clip reserves its worst case across all tracks,
including delayed tracks. Shadow, glow and shockwave each cost one instance, beam one plus
one for a halo, burst `count`, and trail `min(historyMs, durationMs)` for a one-millisecond
sample grid.

## Coordinating with action markers

[Action markers](./ANIMATION.md) report crossings after the step. For a hit at a known
offset, start the action and queue its effect before stepping. For example, when a
normal-speed action starts at scene time 1000 ms, set `startMs: 1000` and `delayMs: 300`
for its 300 ms accent. The first submitted frame at or after 1300 ms will show the
effect at its current age, provided the track is still active. Cancel or replace the
named clip if playback is interrupted. An external effect clock needs the corresponding
offset in its own time domain.

A `clipMarker` event's `at_ms` is the scene time of the crossing. Its `clock_ms` and
`clip_time_ms` describe the action. A fractional scene start or stride-adjusted patrol
can yield a fractional `at_ms`. The effect API requires safe integer milliseconds.
For a reactive effect tied to scene time, `Math.ceil(event.at_ms)` rounds up to avoid an
early start. `stepObserved` returns the event after presentation, so a new command can
first affect a subsequent draw. A step that spans a whole short effect can miss every
visible sample. To guarantee visible feedback after a late notification, choose the
current frame's `timeMs` as a fresh start and request a zero-delta draw. That choice
changes the authored timing. A null frame has no submitted pose. Keep its events and
choose the same timing policy when a later frame becomes available.

The CLI's exact storyboard clock handles the existing storyboard events, including
particle bursts. A separate export does not inherit live subscriptions, queued tracks,
or recorded trail samples. To reproduce these tracks in Rust, replay commands and
poses at the same boundaries and prepare effects before each draw.

## Host primitives and Rust integration

For a custom view-space overlay, fill a reusable `new VoxletEffects(width, height)` with
`ellipse`, `rect`, `segment`, `ring`, `glow`, `cone`, `star` or `flare`. Pass `'screen'`
as the third constructor argument to screen light over the scene. An optional fourth
argument sets left/right, top and bottom edge widths in whole percentages for that
light layer. Call `clear()` before refilling it. Return the batch from
the optional synchronous `stepObserved` callback or call `batch.submit(engine)` before a
step. Never re-enter the engine from the callback. This layer draws after scheduled tracks
for one playback submission only. Omitting the next batch removes it. Live observations using
the submitted camera can read these layers. Other cameras, independent observations and
static references omit them.

Rust hosts use `VoxletGpuRenderer::apply_effect_command(&sim.bundle, command)`. Before each
draw call `prepare_effects(&sim.bundle, snapshot, actors, [width, height])` with the actual
view from `sim.evaluated_main_view(&sample)`, falling back to the original `step_rendered`
sample when absent. Invoke `forget_actor_effects(id)` before recycling entity IDs.
The embedded runtime handles these steps for web clients. `set_view_effects` accepts
`VIEW_EFFECT_STRIDE` floats per primitive and an empty slice clears that layer.

For fixed planes, `engine.setCardUvProjection?.(cardId, coefficients)` remaps top-left
texture coordinates for every instance of a card. Supply a `Float32Array` of
`[a,b,c,d,e,f,g,h]` to sample `[(a*u+b*v+c)/w, (d*u+e*v+f)/w]` with `w = g*u+h*v+1`.
The denominator must remain positive throughout the unit square. An empty array restores
the identity transform. The world footprint is unchanged.

While a nonidentity projection is active, that plane stays textured during clip
changes, shatter and implode. RGBA and indexed colour frames blend at the projected
coordinates. Other cards keep their particle effects. Clearing the projection restores
the usual particle transitions. Independent observations and static references always
use the original texture mapping.
