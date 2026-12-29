# The lamplighter

[The original painting](../../src/art/visitor/lamplighter.png) guides the character and doubles as the fallback when live rendering is unavailable. The [portrait](rig/portrait.png) and [clothing](rig/parts.png) sheets were created for this character. The live desktop now uses the [Starbridge Courier](../star-courier/). The older seven sheets, [timings](clips.ts) and [compiler](build.mjs) are retained as source references for the previous animation.

[Landmarks](../../src/art/visitor/rig.ts) guide the [reference builder](rig/build.mjs). The builder assembles a v5 entity with 30 parented layers. It registers the wrist, elbow, ankle and neck pivots, separate eye, mouth and hand drawings, book and lantern, ponytail and eleven tail joints. The engine handles parent transforms, filtering and compositing.

For interactive trajectories and the current action library, see the [visitor](../../src/art/visitor/).

To rebuild from this directory, put the matching Voxlet CLI, Node 24 and FFmpeg on PATH.

```sh
work="$(mktemp -d)"
node --experimental-strip-types rig/build.mjs "$work/source" "$work/lamplighter.vxc"
scene=$(node -p "require('$work/source/entity-build.json').representations.rig.vxc_path")
voxlet check "$work/lamplighter.vxc"
voxlet check "$work/source/$(dirname "$scene")/asset.vxpack"
voxlet render-qa "$work/lamplighter.vxc" --out "$work/qa" --clip idle --transparent --width 640 --height 640 --upscale 1 --gif-frames 3
```

Inspect the day, night, strip and loop renders before replacing the scene. The static clip checks rig registration. Use an isolated desktop preview for live joint motion, planted boots, interruptions, peeking, resize and recall.
