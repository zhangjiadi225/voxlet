# The lamplighter

The live desktop uses the [Starbridge Courier](../star-courier/). Its [seated fallback](../../src/art/visitor/poses.pixel.json) is a pixel-grid pose adapted from the original painting. The local artwork archive retains the painting, the portrait and clothing layers, and seven animation sheets. The [timings](clips.ts) and [compiler](build.mjs) can still rebuild the previous animation.

[Landmarks](../../src/art/visitor/rig.ts) guide the [reference builder](rig/build.mjs). The builder assembles an entity with 30 parented layers. It registers the wrist, elbow, ankle and neck pivots, separate eye, mouth and hand drawings, book and lantern, ponytail and eleven tail joints. The engine handles parent transforms, filtering and compositing.

For interactive trajectories and the current action library, see the [visitor](../../src/art/visitor/).

For optional rebuilding only, set `VOXLET_ARTWORK_DIR` to the local archive root containing `apps/desktop-pet/`. Keep the original relative paths under that directory. The rig reads `artwork/lamplighter/rig/{portrait,parts}.png` and the cel compiler reads `artwork/lamplighter/sheets/`. Run from this directory with the matching Voxlet CLI, Node 24 and FFmpeg on PATH.

```sh
work="$(mktemp -d)"
node --experimental-strip-types build.mjs "$work/cels" "$work/cels.vxc"
node --experimental-strip-types rig/build.mjs "$work/source" "$work/lamplighter.vxc"
scene=$(node -p "require('$work/source/entity-build.json').representations.rig.vxc_path")
voxlet check "$work/lamplighter.vxc"
voxlet check "$work/source/$(dirname "$scene")/asset.vxpack"
voxlet render-qa "$work/lamplighter.vxc" --out "$work/qa" --clip idle --transparent --width 640 --height 640 --upscale 1 --gif-frames 3
```

Inspect the day, night, strip and loop renders before replacing the scene. The static clip checks rig registration. Use an isolated desktop preview for live joint motion, planted boots, interruptions, peeking, resize and recall.
