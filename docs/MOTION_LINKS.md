# Linking motion to a surface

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

## Scope and checks

Links operate inside one authored surface rig. Missing parts or anchors, circular parent/follow dependencies, conflicting writers and runtime pose drivers on measured joints or their ancestors fail validation. Runtime pose overrides, cross-actor collisions and deformed mesh intersections do not feed back into compiled links. Governed source edits also check the motion locks of linked followers and driver targets.

The compiler samples the [baked motion curves](./MOTION.md) at integer milliseconds and checks the sweep between samples for trace entrances and ends. Linear runs of scalar values and follower translations are reduced with a `1e-5` per-component error tolerance. Changes to a follower’s rotation or scale preserve the sampled keys. Every participating transform and probe per millisecond counts against the existing motion budget. Subdivide very long actions if rejected. For a precise test, move the example's corner key from 200 to 400 ms and recompile. Coverage at 200 ms should fall from 0.4 to 0.2, and the gauge should reach full deflection at 400 ms.

See the [surface source](../examples/styles/hibit-3d/entity.json) and its [cast](../examples/styles/hibit-3d/cast.json) for a multi-stroke sequence.
