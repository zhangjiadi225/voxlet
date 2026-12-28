# Scene staging

Use `cast.environment.staging` to reveal an existing 3D surface, animate light or keep a hand-painted background framed during a camera orbit. The cast owns timing. The source model owns its particles, rig, parameter defaults and appearance. Reusing that model in another scene leaves the source unchanged.

This fragment assumes a surface actor named `subject` with a rigid part `panel` and a single-card actor named `sky`. Preserve your existing ground height when adding an environment. A cast without an environment defaults to zero, whereas an explicit environment defaults to eight.

```json
{
  "environment": {
    "base_ground_z": 0,
    "staging": {
      "duration_ms": 2400,
      "backdrop": { "actor": "sky", "projection": "screen" },
      "lighting": [
        { "ms": 0, "night": 0.8, "intensity": 0.7 },
        { "ms": 1200, "night": 0.2, "intensity": 1.1 },
        { "ms": 2400, "night": 0.8, "intensity": 0.7 }
      ],
      "surfaces": [{
        "actor": "subject",
        "part": "panel",
        "reveal": { "kind": "path", "points": [[-8,0,0], [-2,0,3], [8,0,2]] },
        "trail": 0.14,
        "keys": [
          { "ms": 0, "progress": 0 },
          { "ms": 900, "progress": 0.8, "emission": 0.12, "flow": 0.6, "glow": 0.9 },
          { "ms": 1200, "progress": 1, "flow": 1 },
          { "ms": 1800, "progress": 1, "flow": 2 },
          { "ms": 2400, "progress": 0, "flow": 3 }
        ]
      }]
    }
  }
}
```

## Timing and control

The simulation samples keys in strictly increasing milliseconds, interpolates linearly and holds the endpoints. Omit `duration_ms` or use zero to hold the final state indefinitely. A positive duration loops on the scene clock. Keep keys inside the period and match the end to the start for a continuous loop.

Send `{"cmd":"seekTimeline","time_ms":900,"group":"*"}` for staging and stationary actor clips together. Seeking only an actor leaves the scene clock alone. Alternate views share the logical frame and the same light and reveal samples.

Set `"param":"paint"` on a surface track to give the actor's resolved `paint` parameter control of progress. Declare a 0–1 parameter on the source rig. A [contact or trace link](MOTION_LINKS.md) can supply it from the authored motion. For direct live input, enable host overrides. For example, send `{"cmd":"setAgentParam","actor_id":"subject","name":"paint","value":0.4}`. Clearing that override restores the parameter's clip or default value. Material keys continue to run on scene time.

## Choosing a reveal

A track selects all surfaces of an actor or just those attached to one named rig bone. An unowned skinned surface can be controlled actor-wide. Each attachment on an actor can have one track. The GPU evaluates order in the surface's local bind coordinates before skinning and morphs, so moving the actor or changing cameras preserves the result.

| Kind | Data | How points appear |
| --- | --- | --- |
| `horizontal` (default) | none | Left to right across the local X bounds |
| `axis` | `from` and `to` XYZ | Project onto the directed segment |
| `radial` | `center` XYZ and positive `radius` | Distance from the center divided by the radius |
| `path` | `points` with 2–64 XYZ positions | Nearest point on the polyline, ordered by accumulated distance. Use distinct adjacent positions |
| `mask` | `size` of [width, height] and `values` | Row-major bytes across the local XZ bounds. Start at top left. Zero appears first, 255 last |
| `noise` | unsigned 32-bit `seed` | Each particle grows from a stable threshold to its full radius |

`progress` defaults to one. Zero hides every point including the zero threshold. One reveals all. Decrease progress to dissolve in reverse. Path and axis order apply across the selected surface. For a narrow brush mark, target a separate painted part. Reorder or rebuild a packed asset and the seeded noise pattern may change.

The optional `trail` width is a fraction of reveal order from 0 to 1. `glow` lights the moving edge and fades behind it. Zero width leaves a thin edge. This analytic trail can be scrubbed without retaining earlier frames. `emission` adds to surface emission, saturating at one. A nonzero `flow` key enables a traveling highlight. Advancing its phase by one cycles the highlight once. Omitted appearance values default to zero.

`lighting` controls the day-to-night blend from 0 to 1 and a light `intensity` multiplier (default 1) before surface emission. Leave out these keys to retain the runtime day/night control. Intensity and glow accept 0–8. Raw surface inspection bypasses decorative shading and keeps the reveal cutout.

## Backdrops and storage

`screen` covers the viewport with an aspect-preserving center crop. `panorama` samples a full equirectangular sky (typically 2:1), wrapping longitude as the camera turns and tracking pitch with a 60° vertical field of view. Both use the actor's current card frame, ignore its world transform and sit behind ordinary geometry. They remain visible with transparent output. Omit the backdrop to retain world-space cards.

The optional v6 scene chunk `SceneStaging` uses capability bit 4. The asset pack stays reusable. Scene validation rejects unknown actors, parts or parameters, overlapping targets, invalid keys and malformed masks. The shared static buffer charges one sample per mask byte and four per point of a polyline with at least three points. Their combined count must fit the scene's frame point limit. Straight strokes use the cheaper axis projection. A fully hidden track consumes no particle draw budget. A seek updates the draw uniforms and leaves static points, paths and masks intact.

Surface cutouts affect GPU depth and color in the ordinary surface renderer. Source geometry queries still describe the whole model. A cross-form transition that replaces the normal surface draw has its own effect and timing.
