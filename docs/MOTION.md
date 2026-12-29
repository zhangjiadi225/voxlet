# Editing motion in Voxlet

An entity source owns the poses and the path between them. A cast owns the starting action, the time relationship between actors, and [lighting, backdrops and particle reveals](STAGING.md). The player owns the current clock. Keep the source and cast for later edits. The VXC contains the sampled performance.

## Try a change without replacing the artwork

Open the creation panel in Studio. In **Motion curves** open a local `entity.json` or try the easel study. Choose a representation, action, part and interval. Drag the control handles to change timing. Enable **Spatial path** on a local transform to edit the two XYZ controls. Preview the same moment again and play through the neighbouring intervals. **Fit track into** scales the whole selected track into the specified interval and holds its end poses outside that interval. Overlap the intervals of two parts for a staggered action. Changes accumulate on the current draft. Reset restores the original import.

Download **Source** to retain editable curves. **Open a copy** loads the compiled preview as an independent Studio scene. It does not overwrite the original file or publish a revision. For a project under review, apply changes through its trial and checks workflow before acceptance. The standalone importer shows unlocked motion channels for surfaces and live layers. A flat drawing with only baked frame changes has no continuous transform to edit.

## Author a path

In `actions.<action>.representation_tracks.<rep>.<part>` a transform track uses absolute local pose keys. For a 1200 ms action this example waits 200 ms, rises and turns along an arc, then holds. The tip's local +X axis follows the tangent. The rotation at the end of the motion has an identity offset because the last tangent is +X.

```json
{
  "kind":"trs",
  "keys":[
    {"ms":0,   "translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
    {"ms":200, "translation":[0,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]},
    {"ms":1000,"translation":[8,0,3],"rotation_quat":[0,0,0,1],"scale":[1,1,1],
     "ease":[0.22,0.06,0.34,1],"path":{"controls":[[3,0,0],[6,0,3]],"orient":true}},
    {"ms":1200,"translation":[8,0,3],"rotation_quat":[0,0,0,1],"scale":[1,1,1]}
  ]
}
```

- Controls belong on the **destination** key. Omit them for a linear interval. Both angle and transform keys accept `ease_in`, `ease_out`, `ease_in_out` or a cubic Bézier tuple `[x1,y1,x2,y2]` in the unit square. X is elapsed time and Y is the fraction of the transition. This remaps translation, shortest-arc rotation and scale together.
- `path.controls` contains two positions in the same space as translation. With `orient`, the tangent rotation precedes the authored quaternion. Shared endpoints have one pose. Align adjacent tangents for smooth joins and avoid stationary tangents. Keep live drawings in XY with rotation around Z. For exact contact at a specific time add a pose there.
- Use the existing parent hierarchy to follow an object. For a delayed gesture on its child, move the child's interior keys and hold its endpoints. A cast's `phase_ms` instead starts the selected action farther into its cycle. Independently keyed tracks leave the drawing beats intact.
- The compiler subdivides only shaped intervals, up to 64 slices per interval at integral milliseconds. It validates the resulting samples and writes ordinary motion tracks. This is an approximation. Subdivide unusually sharp paths at the turns. A source change participates in the same revision and representation reuse checks as a pose change.

## Sample an ensemble

In the [study cast](../examples/styles/hibit-3d/cast.json), `subject` and `vista` belong to the `inspection` synchronization group. The [source](../examples/styles/hibit-3d/entity.json) owns the brush and easel motion. Each of the 26 [trace links](MOTION_LINKS.md) measures the tip along its own path in local paint coordinates. The cast binds the resulting parameter to that stroke's reveal. The gold highlight keeps its own timing. Seeking changes both the scenery frame and the ink coverage without simulating the intervening frames.

In **Create → Motion curves**, open **Try the easel path**, choose `solid · idle · paintbrush` and set the end to 10,500 ms. After **Retime**, the first outline finishes at 1,935 ms instead of 3,870 ms. The easel and sky retain their timing. Reset the edit after inspecting the stroke so that the tool and the easel enter together again.

```ts
stage.sendPackets([
  { cmd: 'setPaused', paused: true },
  { cmd: 'seekTimeline', group: 'inspection', time_ms: 15570 },
])
stage.stepDeterministic(0)
```

Use `group: '*'` for all stationary actors. Omitting the group advances the scene clock alone. Use `seekActorTimeMs` for an isolated rehearsal, then resynchronize before comparing with the background. Use `setTimeScale` with scale −1 for reverse on a stationary cast and +1 to resume forward. Use `setPaused` for a hold. Walking and autonomous behaviours cannot be reconstructed backwards from a pose alone.
