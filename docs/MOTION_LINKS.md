# Motion links and scene interactions

Use `actions.<action>.motion_links` for a relationship authored into one rig. Use [`cast.environment.interactions`](#interactions-between-actors) when a separate actor can move during playback.

## Linking motion to a surface

A moving tool can carry a second part, turn a gauge when it reaches a marker, or uncover a line as its tip travels. Declare these relationships under `actions.<action>.motion_links.<surface_rep>` in the v5 entity source. The list belongs to one action and one surface representation. Its ordering does not control evaluation.

The source owns the poses, anchors, measured path and parameter names. The cast chooses the material effect that consumes each parameter. Changing a source key and recompiling regenerates the dependent tracks. A v6 player samples ordinary bone and parameter keys at the actor's local clip time. Seeking, reversing, pausing, looping and replaying an export therefore need no contact history.

## A working source

Here the carriage moves by two units in X and three in Y. The needle's tip follows the socket. At 200 ms the needle reaches the corner, the gauge turns 90 degrees and the line is 40% complete. At 500 ms the gauge returns to zero and the complete line remains visible.

```json
{
  "schema_version": 5,
  "entity_id": "plotter",
  "parts": {
    "carriage": {"role": "source"},
    "needle": {"role": "tool"},
    "line": {"role": "surface"},
    "gauge": {"role": "indicator"}
  },
  "representations": {
    "solid": {
      "kind": "surface", "spacing": 0.1,
      "nodes": {
        "carriage": {"anchors": {"socket": [0, 0, 0.1]}},
        "needle": {
          "anchors": {"tip": [0, 0, -0.5]},
          "patches": {
            "stem": {"shape": {"kind": "box", "size": [0.15, 0.15, 1]}, "material": {"rgb": [250, 180, 65]}}
          }
        },
        "line": {
          "anchors": {"corner": [2, 0, 0]},
          "patches": {
            "first": {"center": [1, 0, 0], "shape": {"kind": "box", "size": [2, 0.15, 0.1]}, "material": {"rgb": [70, 150, 250]}},
            "second": {"center": [2, 1.5, 0], "shape": {"kind": "box", "size": [0.15, 3, 0.1]}, "material": {"rgb": [70, 150, 250]}}
          }
        },
        "gauge": {
          "offset": [0, 2, 0],
          "patches": {
            "hand": {"center": [0.5, 0, 0], "shape": {"kind": "box", "size": [1, 0.15, 0.1]}, "material": {"rgb": [250, 110, 60]}}
          }
        }
      }
    }
  },
  "params": {
    "near": {"kind": "scalar", "min": 0, "max": 1, "default_value": 0, "allow_host": false},
    "coverage": {"kind": "scalar", "min": 0, "max": 1, "default_value": 0, "allow_host": false}
  },
  "drivers": {
    "turn": {
      "scope": "actor_pose", "rep": "solid",
      "input": {"kind": "param", "param": "near"},
      "target": {"kind": "bone_angle", "part": "gauge", "axis": [0, 0, 1]},
      "samples": [
        {"input": 0, "value": {"kind": "scalar", "value": 0}},
        {"input": 1, "value": {"kind": "scalar", "value": 90}}
      ]
    }
  },
  "actions": {
    "mark": {
      "beats_ms": [0, 500],
      "representation_tracks": {
        "solid": {
          "carriage": {"kind": "trs", "keys": [
            {"ms": 0, "translation": [0,0,0], "rotation_quat": [0,0,0,1], "scale": [1,1,1]},
            {"ms": 200, "translation": [2,0,0], "rotation_quat": [0,0,0,1], "scale": [1,1,1]},
            {"ms": 500, "translation": [2,3,0], "rotation_quat": [0,0,0,1], "scale": [1,1,1]}
          ]}
        }
      },
      "motion_links": {
        "solid": [
          {"kind": "follow", "source": {"part": "carriage", "anchor": "socket", "offset": [0,0,-0.1]},
           "target": "needle", "target_anchor": "tip"},
          {"kind": "contact", "source": {"part": "needle", "anchor": "tip"},
           "target": "line", "target_anchor": "corner", "radius": 0.25, "falloff": 0.5, "param": "near"},
          {"kind": "trace", "source": {"part": "needle", "anchor": "tip"},
           "target": "line", "path": [[0,0,0],[2,0,0],[2,3,0]], "radius": 0.05, "param": "coverage"}
        ]
      }
    }
  }
}
```

In a cast, play `mark` on the actor using this representation. Add the following entry to `environment.staging.surfaces`, substituting the cast's actor ID for `plotter`.

```json
{
  "actor": "plotter", "part": "line", "param": "coverage",
  "reveal": {"kind": "path", "points": [[0,0,0],[2,0,0],[2,3,0]]}
}
```

Use the same local points in the link and the reveal. The link measures the path. The reveal places that measurement on the geometry. `param` supplies progress and any separate glow or flow keys keep their own timing. A parameter can also feed an existing [driver](./AUTHORING.md), including a visibility or joint driver on a different part.

## Coordinate and timing rules

- `source.anchor` names an entry in the source node's `anchors` map. The default is its pivot. Add `source.offset` in that node's local coordinates, before scale and rotation. The compiler composes the complete parent chains on both sides.
- `follow` solves the target's translation in its own parent frame. It aligns `target_anchor` (default pivot) to the transformed source point. Target rotation and scale remain independently keyable. A second follow, a nonzero target translation or a competing translation path is rejected.
- `contact` measures distance from the source to `target_anchor` in target-local units. Its output is 1 through `radius`, then drops to 0. A positive `falloff` adds a linear fade of that width outside the radius. This value reports current proximity.
- `trace` measures cumulative arc length along 2–64 finite local points with distinct neighbours. Contact must reach the start before progressing along the ordered segments. Lifting the tool holds progress until the tip returns to the last reached position. Dragging the tool backwards does not erase a stroke. Reversing **playback** samples earlier progress. A loop starts over at the clip seam.
- Keep the tip close to the actual surface. Set a positive `radius` smaller than the gap to neighbouring strokes. Include bends in the path. A segment crossing the middle of another line cannot start that line. A tip passing its start within the chosen tolerance can.
- Declare each output as an action-writable scalar spanning at least `[0,1]`. A parameter has one writer per action and representation. Omit a separate `param_tracks` entry for it. Use `allow_host: false` to keep host overrides from replacing the measurement.

## Checks for compiled motion links

Action links operate inside one authored surface rig. Missing parts or anchors, circular parent/follow dependencies, conflicting writers and runtime pose drivers on measured joints or their ancestors fail validation. Runtime pose overrides, cross-actor collisions and deformed mesh intersections do not feed back into compiled links. Governed source edits also check the motion locks of linked followers and driver targets.

The compiler samples the [baked motion curves](./MOTION.md) at integer milliseconds and checks the sweep between samples for trace entrances and ends. Linear runs of scalar values and follower translations are reduced with a `1e-5` per-component error tolerance. Changes to a follower’s rotation or scale preserve the sampled keys. Every participating transform and probe per millisecond counts against the existing motion budget. Subdivide very long actions if rejected. For a precise test, move the example's corner key from 200 to 400 ms and recompile. Coverage at 200 ms should fall from 0.4 to 0.2, and the gauge should reach full deflection at 400 ms.

See the [surface source](../examples/styles/hibit-3d/entity.json) and its [cast](../examples/styles/hibit-3d/cast.json) for a multi-stroke sequence.

## Interactions between actors

A crane moves a tool, a dock detects its arrival and a door opens. The crane, tool and dock each have their own asset, placement and playback clock. Put the following object in the cast's `environment.interactions`. The names refer to actor IDs in the cast and to parts and anchors in their respective source assets.

```json
{
  "follows": [
    {
      "source": {"actor": "z_crane", "part": "slider", "anchor": "mount"},
      "target": {"actor": "b_token", "part": "head", "anchor": "pin"}
    }
  ],
  "contacts": [
    {
      "source": {"actor": "b_token", "part": "head", "anchor": "tip"},
      "target": {"actor": "a_station", "part": "stand", "anchor": "slot"},
      "radius": 1,
      "falloff": 4,
      "response": {
        "actor": "a_station",
        "action": "unlock",
        "drive": "proximity",
        "param": "pressure"
      }
    }
  ]
}
```

The composer looks up named surface anchors in the pinned, equipped asset map. The editable cast keeps those names. The scene stores local offsets and part IDs in a capability-gated v6 chunk. Refreshing an asset resolves its anchors again. Scenes without interactions have no extra chunk.

- Omit `part` to use the actor root, or omit `anchor` to use the specified part's pivot. Add an optional `offset: [x, y, z]` in that frame before rotation and scale. An anchor name requires a surface part.
- A follow translates the entire target actor until its target point coincides with the source point. Its pose, orientation, scale and motion clock remain independent. The underlying placement remains available when the constraint is removed.
- A contact compares the two current points in **world units**. The response can belong to either actor or a third one. It can select an action, write a scalar parameter or do both. The example gives pressure 1 up to distance 1, 0.5 at distance 3, then 0 from distance 5. Omitting `falloff` gives a binary switch.
- The default `drive: "clock"` plays the selected action at the recipient's current local clock while the distance is at most `radius`. The actor returns to its ordinary clip outside the radius. `drive: "proximity"` samples the action from start to end by pressure. At zero the ordinary clip resumes. The clip is sampled directly on contact, without an entry timer. Moving away reverses the door smoothly when the ordinary pose matches the start of the action.
- Declare `pressure` as an action-writable scalar covering `[0, 1]` on the receiving rig. It takes precedence over its clip track. Explicit host overrides still win when allowed. A driver or a staged surface can read the same parameter. Setting `allow_host: false` keeps it under scene control.

### Playback and editing

Hosts can subscribe to the `contactChanged` engine event. The first sampled contact inside the radius emits `active: true`. The first subsequent sample outside emits `active: false`. Staying in the same state produces no additional events. The falloff controls continuous responses outside the radius and never counts as contact. The payload identifies the sensor pair (`source_id`, `target_id`), responding `actor_id`, zero-based `contact_index` in the loaded table and sampled scene time `at_ms`.

Only a playback evaluation updates the contact state. Peeking and rendering another camera leave notifications untouched. Seeking or moving while paused can change the next evaluated sample. Skipped frames produce no synthetic events. Replacing the contact table starts a fresh set of states. Contact notifications share the animation event budget.

Each snapshot resolves the dependencies before emitting draws in cast order. A recipient measures its own pose before its contact response, including its incoming follow. Downstream actors see the resulting pose and any re-aligned target anchor in the same frame. The solver uses the physical skeleton before alternate camera corrections. Detection is point-to-point at the sampled instant. A brief crossing between frames does not latch an event or test the mesh surface.

To inspect a specific instant, send `{"cmd":"seekTimeline","group":"*","time_ms":1400}` for all stationary actors, or seek the named synchronization group. A paused actor can still be moved by a host transform. Read back the current position and proximity after the edit. Clock seeks, reverse playback and repeated frame reads all recompute the result without carrying previous contact state.

A [world trial](./LIVE_WORLD_EDITS.md) can replace the entire `interactions` table. An empty object clears it. Removing an actor also removes its participating links. A resident region includes connected actors so a follower or its sensor input cannot disappear at the edge of a window. Live placement edits preserve the topology. Use a trial to remove or replace a connected actor.

Composition and decoding reject missing actors, parts, clips or parameters, invalid distances, cycles between actors, duplicate translation or action writers, and duplicate writers to a single parameter. Scenes respect the actor-count budget for total links and the per-rig driver budget for contacts on one recipient. Projects requiring action approval apply that check to contact-selected actions too.
