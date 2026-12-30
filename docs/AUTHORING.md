# Editable pixel and particle entities

An editable entity describes the parts of an object, how they move and how they are drawn. The compiler handles plain parts, joint tracks, drivers, morphs and [live 2D drawings](#live-2d-drawings). Start with the example from your installed CLI and keep its format fields intact. See [particle worlds](PARTICLE_WORLDS.md) for named segmentation, point edits, CPU previews, budgets, scene history and live refresh. Keep the project directory when handing it to another agent. A compiled scene can play independently. A pack provides reusable compiler inputs. Keep the source to preserve layer ownership, drawing instructions and edit history.

## First run

Use the [1.3.0 development build](../CHANGELOG.md) from this branch. With the released 1.2.0 CLI, run `voxlet schema entity-v5 --example` in place of `voxlet schema entity-source --example`. Check `voxlet schema --list` before using other new commands. The examples assume a POSIX shell at the repository root and a recent Node.js with `structuredClone`. No external service or model key is needed.

```sh
cargo build -p voxlet-cli
V=target/debug/voxlet
D=examples/authoring/inspector
node "$D/exercise.mjs" "$V" target/qa --render
```

The script prints a new `inspection-*` directory on each run. It uses fresh processes for command line and MCP requests. It builds both representations, rediscovers the asset in a library, puts two instances into each scene, checks motion, support and hand-to-wheel clearance from two cameras, and tries repairing a damaged copy. Read `result.json` for operation times, attempts and instance selection, `scene-*.json` for each observation, and `trial.json` for before/after checks. Inspect the images under `qa/` and the draft images referenced by `review.json` (relative to `repair/`). Omitting `--render` runs the non-GPU checks only. The script leaves acceptance to the reviewer.

For a smaller source, use `voxlet schema entity-source --example`. The existing `entity init` command creates a file-based recipe. To work on the complete [example](../examples/authoring/inspector/entity.json) step by step, use a fresh output directory.

```sh
V=target/debug/voxlet
D=examples/authoring/inspector
LIB=target/library
P="$LIB/robot"
"$V" entity build "$D/entity.json" --out "$P" --checks "$D/checks.json"
"$V" entity query "$P" --request '{"op":"describe","selector":{"role":"gripper","side":"right"}}'
"$V" entity query "$P" --request '{"op":"action","action":"wave.r"}'
"$V" entity query "$P" --request '{"op":"checks"}'
"$V" entity query "$LIB" --request '{"op":"find","filter":{"tags":["blue-light"],"part":{"role":"gripper","side":"right"},"actions":["wave.r"],"editable":true,"representations":["front","solid"]}}'
for rep in front solid; do
  "$V" entity edit "$LIB" --request "$D/duet-$rep.json"
  "$V" entity query "$LIB/scenes/duet-$rep" --request "$D/inspect-$rep.json"
done
```

`--checks` creates a versioned project with a fixed [check policy](../examples/authoring/inspector/checks.json). A plain build exports artifacts and can select a single representation with `--only`. Read `entity-build.json` to locate actual files. Verify each exported pack and scene with `voxlet check` and visually inspect `voxlet render-qa <scene.vxc> --out <qa>` before delivery. Include multiple angles and times for moving parts.

## What the agent can know

1. **Identity and intent.** The source owns stable part IDs, actor-relative side, parent links, roles, tags, local pivots and anchors. Locks cover color, shape and motion. Named actions supply beats in milliseconds, joint angles and loop behavior. `describe` explains what drives a selected part. The hand can inherit its motion from the forearm.
2. **Pixels.** Layers draw back to front. Each has its own pivot, offset from its parent, frames and per-beat overrides. Pixel coordinates start at the top left. The compiler records final ownership runs, source frame and transform, clipping and occlusion. `pixel` looks up a canvas position at a zero-based beat even when two layers have the same color. `paint_pixel` copies the addressed layer frame before editing it. `shift_layer` corrects one beat.
3. **Particles.** A node carries a local origin and optional joint axis in a Z-up world. Patches generate oriented discs directly from named points, planes, boxes, cylinders or a revolved profile. Only the discs enter this rendering path. It uses the engine's progressive surfel codec and renderer. The mapping from decoded sample to part, patch, section and local coordinates accompanies the artifact. `pick`, `section`, `coverage` and `fit` inspect a representation. Use `draw`, `move_patch`, `add_patch`, `remove_patch` or `resample` for changes within a patch or node.
4. **Playback.** The decoded rig owns the available clips. `action` reports playback packets per representation. Beat-aligned actions can also export a pattern. Independent tracks report a transfer restriction to prevent timing loss. Supply that pattern to a target entity's `action` query to resolve roles, side, parent, axes, clocks and limits before trying its proposed edits. `animate` adds tracks. `angle` changes an existing shared track, which invalidates both representations. Pixel frame indices belong to their original layers. Recheck the new asset's actual excursion and timing.
5. **Evidence.** `trace` and `motion` replay the simulation in isolation. The tests measure a marker relative to another marker through the selected time window. A matching clip name alone cannot establish two completed swings. The example checks two cycles on both the held pixel frames and the particle joint transforms.

Use `motion` for alternating swings. The moving marker is measured in the reference part's axes. Subtract its projection at the start of `window_ms`. Each cycle must reach at least `+min_excursion` then at most `-min_excursion`. The window ends near its starting projection and the final sample must return to rest. Set `cycles >= 1` and `0 <= return_tolerance < min_excursion`. A tool that lifts and comes back down twice might never cross the negative threshold. Use `trace` at the lows, highs and endpoints for that motion, a walk to a new location or a lasting rotation. Track a point away from the axle to measure a turn.

## Inspect visible colors before a local edit

For palette-backed pixel layers, `pixel_colors` reports the source color keys that contribute to each pose of one part. See the [Airmail example](../examples/authoring/airmail/README.md) for an editable two-actor scene.

```bash
"$V" entity query examples/authoring/airmail/entity.json --request '{"op":"pixel_colors","rep":"front","action":"idle","part":"scarf"}'
```

Read `evidence.pixel_colors.palette` for key-to-RGBA values and `beats[].hits` for visible canvas pixel counts per key. Use `sampled_beat` to avoid double counting the end of a loop. `__rest` selects the rest pose. A `recolor_visible` edit uses the same ownership rules. Check `locked`, preserve the original alpha and try the edit against the revision that supplied the query. Existing checks and visual review still apply.

### Change the source of a held drawing or a surface patch

Read `capabilities.appearance_ops` from the project's `history` response. Use a listed operation inside the intended representation's `ops` in a [trial](#repair-acceptance-and-recovery). On earlier versions keep a separate proposed source if the operation is absent. Preserve the active revision and review the candidate in each affected action and actor.

- For [live drawings](#live-2d-drawings), read the layer key and look up its local frame in `frames`. The following operation on the `entity-source` example changes one occurrence of tile `a` in `front`. Recolor matches exact source RGB and skips transparent pixels. All alpha values and the tile origin stay fixed. To replace the artwork, use `"change":{"kind":"replace","drawing":{"png":"…","origin":[0,0]}}` with the actual PNG and origin. A shape lock also protects bounds and alpha. Loop endpoints stay paired. [Review the hold boundaries](../skills/voxlet-craft/references/drawing-sheets.md).

```json
{"op":"edit_drawing","part":"bar","action":"swing","beat":1,"expected_tile":"a","tile":"blue","change":{"kind":"recolor","from":[30,60,90],"to":[20,90,230]}}
```

- For a surface, query `source` first and copy the exact part and patch IDs. A fresh editable GLB import through `bake-mesh` or the conversion tool groups samples by joint and source material slot. Slots with the same name remain distinct. Primitives without a material still use `surface`. Old saved projects retain their original grouping. This operation sets a uniform base color, including explicit point materials. It preserves metallic, emission, existing strokes and any omitted roughness. A stroke or animated appearance can still cover the new base. Inspect the affected patch from multiple views.

```json
{"op":"recolor_patch","part":"bar","patch":"rod","rgb":[28,47,90],"roughness":0.8}
```

### Keep new props out of existing actions

A surface part is shared by all actions. Adding a tool can therefore change an earlier shot even when its motion keys stay identical. For each existing action that should omit a new part, add a visibility key at zero in its `appearance_tracks` for the correct representation. The equivalent operation in a trial under `solid` is shown below. Use the actual part and action IDs. Read the current track first. The operation replaces that part's entire appearance track, including any material keys. It requires unlocked motion.

```json
{"op":"set_appearance_track","part":"tool","action":"idle","track":{"visibility":[{"ms":0,"visible":false}]}}
```

Compare the same views and times of the old actions, verify the new action with the prop visible, then switch back. Check the rest pose separately. See the [playback regression](../crates/voxlet-authoring/tests/playback.rs).

## Independent motion keys

The drawing clock stays in `beats_ms`. Its last entry defines the duration. Insert an intermediate key on one joint without retiming drawings, layer poses or beat-based rules. The active revision changes only after acceptance. Scene and pack codecs are unchanged.

For the inspector above, read the active revision with `entity query "$P" --request '{"op":"history"}'`. Supply that revision in the following request to `entity edit "$P" --request` or the MCP edit tool.

```json
{
  "mode": "trial",
  "operation_id": "wave250",
  "base_revision": "<active_revision>",
  "changes": [{
    "rep": "solid",
    "ops": [{
      "op": "insert_key",
      "action": "wave.r",
      "part": "forearm.r",
      "key": { "ms": 250, "deg": 24 }
    }]
  }]
}
```

Inspect the draft before accepting it. All original times are retained. The right forearm now has 14 keys, the upper arm has 13, and beat 3 still means 300 ms. The front drawing at 250 ms holds beat 2. Its original pack can be reused when every sampled drawing input is identical.

```sh
"$V" entity query "$P" --draft wave250 --request '{"op":"action","action":"wave.r"}'
"$V" entity query "$P" --draft wave250 --request '{"op":"trace","rep":"solid","action":"wave.r","marker":{"part":"hand.r","anchor":"tip"},"times_ms":[200,250,300]}'
```

- `insert_key` requires a new time. `update_key` expects an existing time and the same key shape. `remove_key` takes `ms` at the operation level. A new track starts from identity at both endpoints. Required endpoints cannot be deleted. Editing a loop endpoint updates its peer and preserves whole turns.
- Shared angles live in `tracks[part]`. A local operation sets `local: true` and uses the batch’s `rep`. It splits an existing shared track into explicit per-view tracks under `representation_tracks[rep][part]`. New local tracks affect only their own view. A joint may have only one applicable source. Use millisecond edits once a channel has been converted. The previous beat-based `angle` operation cannot overwrite it.
- A legacy angle column with a near-half turn needs special care when another surface uses it. Converting it would add an intermediate rotation to that surface. The compiler rejects an implicit local split in this case. First insert a shared key at the intended midpoint, review the motion on all surfaces, then make the local edit.
- For a free three-dimensional joint, use a full local transform, e.g. `{"op":"insert_key","part":"hand.r","action":"wave.r","local":true,"key":{"ms":250,"translation":[1,0,0],"rotation_quat":[0,0,0,1],"scale":[1,1,1]}}`. Translation adds to the parent-local rest offset. Rotation is a unit quaternion in XYZW order applied after the rest orientation. Scale multiplies the rest scale per axis and must stay positive. Limited joints must stay on their hinge axis. Give near-half turns an intermediate orientation. Hinge tracks get a signed midpoint during encoding for intervals of 179.75° to 180°. Use shared angle keys for winding.
- Keys use strictly increasing integer milliseconds from zero to duration. The runtime interpolates translations and scales linearly, rotations spherically, and holds the drawing selected at its original beat. Source locks, limits, contact rules and required views still apply. Evidence identifies the authored beat when present, the held drawing, source keys and extra samples. Sampling does not establish continuous clearance.
- Inspect the editable source with `voxlet schema entity-source --example` (see [continuous driver edits](../skills/voxlet-craft/references/driver-edits.md) and [the multi-view calibration study](../examples/authoring/bust/README.md)). The project history and portable session open result report `capabilities`. Read `source_versions`, `key_ops`, `track_kinds`, and `runtime_capabilities` from the executing compiler before offering these edits.

To inspect a running instance, send `{"cmd":"seekActorTimeMs","actor_id":"mira","clip_id":"wave.r","time_ms":250}`. Use `sampledTimeMs` from playback telemetry for the actual position after looping, reversing or discrete time sampling. On Web, select the actor. During paused editing call `stepDeterministic(0)` after seeking to evaluate the pose without advancing the scene. Use `getActorPose("mira", "")` for all bound surfaces, or pass a single surface ID. Read the pose and telemetry from the same load generation and sample. Bounds cover every transformed point center in the selection before screen effects or occlusion. Mean displacement compares at most 120 corresponding samples. Missing comparisons after seeks or selection changes carry no displacement value.

## Split one editable target

An agent picks the part to change. Voxlet moves the selected source points into an editable child, estimates exposed material from neighboring particles where possible and leaves the result for human review. Imported images and generated particles use the same surface editor.

### Import external layers or a mask

Run segmentation separately. The CLI and `voxlet_entity_edit` accept `mode: "split"` with an `entity_id` and one `input` below in a fresh project. File paths resolve from the working directory. All planes must share one canvas.

| Input | How Voxlet uses it |
| --- | --- |
| `{"kind":"layers","layers":["rear.png","front.png"],"max_edge":256}` | Import complete RGBA planes, for example from [Qwen-Image-Layered](https://huggingface.co/Qwen/Qwen-Image-Layered), back to front. Keep covered samples. Skip empty planes and preserve input indices as `layer0`, `layer1`, etc. Each layer is already editable. Omit `max_edge` for native resolution or set it to downsample all planes on the same nearest-neighbor grid. |
| `{"kind":"mask","image":"source.png","mask":"selected.png"}` | A mask such as an exported [SAM 2](https://github.com/facebookresearch/sam2) selection gives exact point IDs, including disconnected regions. The source supplies the colors. Default `luma` selects pixels with brightness and alpha both at least 128. Set `"channel":"alpha"` to use opacity alone. |
| `{"kind":"image","image":"source.png","seed":[45,44]}` | Convert one plane, then split from `p45_44` using the native particle neighborhood. Coordinates start at zero at the top left. Optional `tolerance` controls color distance. Both seed and mask inputs accept a `pivot` in canvas coordinates. |

The project stores one particle representation, `dots`. Each nontransparent pixel becomes a named disc `pX_Y` on the layer's `ink` patch. Disc area approximates opacity. Check `partial_alpha` for the number of affected samples. Use [regions](#turning-a-drawing-into-editable-parts) for exact 2D pixel editing and sprite sheets.

The portable equivalent `{"op":"split","entity_id":"sample","size":[2,1],"input":{"kind":"image","image":"102030fff05020ff","seed":[1,0]}}` takes row-major RRGGBBAA hex for every plane. Both interfaces report `canvas`, `partial_alpha` and `source_point_counts` by part and patch. The portable host stores the returned `candidate` and manages approval.

### Edit the particles

This example imports a single plane, then selects and animates a region in one trial. For an already separated layer, animate its part directly. For [generated points](../examples/authoring/vessel/points.mjs), start with `mode: "create"` and the editable document. Use `pick` for the representation's `part`, `patch` and `point_id` and pass the last value as `seed`.

```sh
V=target/debug/voxlet
P=target/library/split-example
dex=examples/packs/shanhai-dex
cargo build --locked --manifest-path "$dex/extract/Cargo.toml" --target-dir target
target/debug/shanhai-cards "$dex/creatures/jiuwei/pack.vxpack" target/fox 0 0
"$V" entity edit "$P" --request '{"mode":"split","entity_id":"sample","license":"MIT","input":{"kind":"layers","layers":["target/fox/0-0.png"]}}'
REV=$("$V" entity query "$P" --request '{"op":"history"}' | node -pe 'JSON.parse(require("fs").readFileSync(0)).active_revision')
"$V" entity edit "$P" --request '{
  "mode":"trial","operation_id":"rotate","base_revision":"'"$REV"'",
  "changes":[{"rep":"dots","ops":[
    {"op":"split","part":"layer0","patch":"ink","seed":"p68_44"},
    {"op":"animate","part":"target","action":"rotate","beats_ms":[0,400,800],"angles_deg":[0,30,0]}
  ]}]}'
"$V" entity query "$P" --draft rotate --request '{"op":"render","action":"rotate","times_ms":[0,400],"detail":"full"}'
```

- `split` requires one surface representation and an unlocked, rigid part with named visible points. A `seed` grows through [surface neighbors](#editing-a-thin-particle-surface) within Euclidean RGB distance `tolerance` of the seed (0–442, default 32). Set a positive `radius` for a graph distance limit in model units. This allows all colors unless `tolerance` is also given. Alternatively, supply exact `ids` on the same facing side and omit `seed`, `radius` and `tolerance`.
- The child `target` inherits the parent transform, point names and applicable strokes. The default pivot is the selected centroid. A trial can override `pivot` in parent-local 3D coordinates. Use a fresh `new_part` to split again, even on the new child. Subsequent edits only need the stored particle source.
- Where a boundary exists, Voxlet propagates neighboring material inward and places backing one point radius behind the selection. A nearby backing surface in the same node takes precedence. Inferred samples live in a separate `<new_part>_inferred` patch on the parent. Isolated selections may have no backing.
- `describe` counts source points, including erased ones. Use `source` and `pick` to inspect actual visibility. Move the child aside in a draft and review the exposed area. Estimates can miss hidden patterns. The default import policy requires visual review for [acceptance](#repair-acceptance-and-recovery). The original revision stays active until acceptance.

## Selecting particles during playback

In the [particle editing walkthrough](../skills/voxlet-craft/references/particle-editing.md), the scale and the needle initially share a color. The author chooses which parts should move and where they should hinge. For a local color correction use a stroke directly. Split only when separate ownership is needed.

After accepting the walkthrough's sweep, inspect a matching frame and query its projected particles. When inspecting a pending draft, pass the same `--draft` to both queries and use the draft revision. A draft selection can only be reused for an edit once that revision is the active base.

```sh
REV=$("$V" entity query "$P" --request '{"op":"history"}' | node -pe 'JSON.parse(require("fs").readFileSync(0)).active_revision')
"$V" entity query "$P" --request '{"op":"render","reps":["dots"],"action":"sweep","times_ms":[250],"views_deg":[[0,0]],"size":[640,520],"detail":"full"}'
"$V" entity query "$P" --request '{
  "op":"probe_region","revision":"'"$REV"'","rep":"dots","action":"sweep","time_ms":250,
  "size":[640,520],"view_deg":[0,0],"detail":"full",
  "region":{"kind":"rect","rect":[320,180,130,150]},"details":true,"map":true
}'
```

Choose the rectangle from the actual preview. The example covers part of the rightward sweep. Coordinates are integer pixels from the top left of the original viewport. A rectangle is `[x,y,width,height]`. A single pixel uses `{"kind":"point","at":[375,245]}`. A cropped mask uses `{"kind":"mask","rect":[374,244,3,2],"rows":["010","111"]}` where each 1 selects a pixel. The region must fit inside the viewport. Match the action, time, dimensions, detail and camera. Omit `view_deg` to use the asset camera. Supplying `revision` catches a stale preview before projection.

- `evidence.groups` separates actors, parts and patches. Each group reports bounds, hit pixels, unique particle count and runs of `[y,x_start,x_end_exclusive]`. `details:true` includes individual point IDs or generated sample addresses. Only named particles get a reusable `selection`. The engine cannot establish the intent or original provenance of a patch from its name.
- A pixel samples the nearest posed disc at its center. Coplanar samples on the same patch use the closest normalized disc center. Unresolved ties are excluded and listed in `ambiguous_runs`. `missed_runs` gives the empty ranges. A miss alone cannot distinguish missing artwork from an intentional opening. An optional `part` and then `patch` restrict the search **before** testing depth. To examine a hidden surface, compare an unrestricted query with one restricted to the rear part.
- Native CLI and MCP queries accept `map:true` to save a cropped PNG under `reviews/`. Read `image.path`, `evidence.map` and each group's `map_rgb`. Outside-mask pixels are transparent. Device hosts can draw the same runs. This geometry map excludes shading, blending, postprocessing and GPU allocation decisions. Compare the actual render and its capture allocations when detail or overlap matters. A map cannot satisfy visual review.
- For a saved scene, put `{"kind":"probe_region","region":{"kind":"point","at":[375,245]}}` in `inspection.probes` under a chosen name. Match `viewport`, `times_ms` and `views`. A `subject` takes an actor ID and optional part and patch. Mixed card or brick scenes require an explicit particle subject. The probe then ignores geometry outside that subject. Use each group's pinned source revision and representation to edit the asset. Other instances sharing that asset retain their original pinned revision until recomposed.

### Reusing a confirmed group

Copy one group's complete `selection` object, keeping the same representation, part and patch. The following operations show two alternatives using a caller-selected group `g`. For split, all selected points must be visible on the same facing side. Omit seed, radius, tolerance and ids.

```js
const paint = {
  op: 'draw', part: g.part, patch: g.patch,
  stroke: { id: 'accent', region: { kind: 'selection', selection: g.selection },
            effect: { kind: 'paint', material: { rgb: [245, 180, 60] } } }
}
const separate = {
  op: 'split', part: g.part, patch: g.patch, selection: g.selection, new_part: 'piece'
}
// Pick one operation and submit it in a trial.
const changes = [{ rep: g.rep, ops: [paint] }]
```

A selection stores inclusive ranges in the immutable sorted table of source names. The trial resolves them against the base revision and stores exact point membership in the candidate. Acceptance replays the edit from that base without consulting a camera. Re-probe after a revision change, replacement or refinement. For a fresh child created earlier in the same trial, address its new owner and explicit point IDs. Inspect the candidate and any inferred backing before acceptance.

## Adjusting a rigid joint

A split defaults to the centroid. If the group should turn about a different point, use `set_joint` on the existing part in a trial. For example, on a needle originally split at its centroid, use the plate's hub as the hinge.

```json
{"op":"set_joint","part":"needle","parent":"plate",
 "pivot_point":{"part":"plate","patch":"ink","point_id":"hub"},
 "axis":[0,-1,0],"limits_deg":[-45,45]}
```

Supply only the fields to change. A numeric `pivot` is a 3D position in the resulting parent's rest frame, or model coordinates for a root. Alternatively `pivot_point` uses the center of a visible named source point at that step in the edit sequence. Omitting both preserves the existing rest pivot. Set `parent:null` to detach or `limits_deg:null` to clear limits. Limits must include zero and all existing keys. The engine compensates patch centers, anchors and direct child offsets to keep the artwork fixed at rest. Existing angle tracks keep their values and may trace different paths.

Use one surface representation and a rigid joint. Changes that would introduce a cycle, cross socket membership, violate a motion lock or affect a blended subtree are rejected. Review `joint_impacts` for affected descendants and actions, including inherited motion lost or gained when changing parents. With configured rules, uncovered affected tracks need goals. With no rules the trial remains unchecked. Compare rest positions and trace the hinge, a moving point and a fixed reference over the action before accepting.

## Proofing a hand-drawn sprite

Use a fixed-canvas proof before preparing layers. Export a static 8-bit RGBA PNG in sRGB. Untagged input is interpreted as sRGB. Convert embedded ICC or other color profiles first. The hand-drawn importer retains the entire canvas, including transparent margins and hidden RGB. It disables background removal, resizing and palette reduction. A sheet can use an explicit, evenly divisible `--grid CxR`.

```sh
"$V" dissect-sprite drawing.png --hand-drawn --out-pack target/drawing/pack --out-vxc target/drawing/still.vxc
"$V" pack-build target/drawing/pack --out target/drawing/still.vxpack
"$V" check target/drawing/still.vxc
"$V" check target/drawing/still.vxpack
"$V" render-qa target/drawing/still.vxc --hand-drawn --out target/drawing/full
"$V" render-qa target/drawing/still.vxpack --hand-drawn --height 160 --out target/drawing/small
```

The proof requires one unquantized card with one frame. For sheets, proof the individual source frames. Each run writes the original-size `decoded.png` and four GPU renders, `transparent.png`, `black.png`, `white.png` and `color.png` (background RGB 40, 102, 174). Use separate directories to retain multiple runs. The optional height measures the full canvas and preserves aspect ratio.

Compare the source against the decoded pixels first. Then compare visible color and alpha at original size. Rendering clears RGB where alpha is zero. Shrinking averages covered samples in premultiplied linear light. This explicit proof bypasses the world camera, lighting, animation and depth threshold. Ordinary sprite playback retains its existing behavior.

## Live 2D drawings

Use an entity with a `pixels` representation and an explicit `live` object for independently posed drawings. Existing baked sprites keep their original path. See the [eight-part companion](../showcase/authoring/cherry-companion/layers.json) and its [usage notice](../showcase/authoring/cherry-companion/NOTICE.md). Studio loads `front.vxc` directly. To edit the companion, use the matching WebAssembly bindings to recover its ten drawings from the scene. The temporary v5 source stays under `target/`. From the repository root, after preparing the Studio bindings, run

```sh
V=target/debug/voxlet
OUT=target/cherry-demo
"$V" schema entity-source --example
DIR=showcase/authoring/cherry-companion
VOXLET_WASM_DIR=apps/studio/wasm node scripts/authoring/layer-source.mjs "$DIR/front.vxc" "$DIR/layers.json" target/cherry-source.json
"$V" entity build target/cherry-source.json --out "$OUT"
REL=$(node -p "require('./$OUT/entity-build.json').representations.front.vxc_path")
SCENE="$OUT/$REL"
"$V" check "$SCENE"
"$V" check "$(dirname "$SCENE")/asset.vxpack"
"$V" render-qa "$SCENE" --out "$OUT/rest" --width 1254 --height 1254 --upscale 1 --seek-ms 0 --gif-frames 0 --transparent
"$V" render-video "$SCENE" --out "$OUT/wave" --format png-seq --clip wave --width 640 --height 640 --upscale 1 --duration-ms 2400 --fps 30 --transparent
```

The editable source owns the following data.

- `parts` supplies stable IDs and parents. Parents pass motion to children even when their own drawing is hidden. The order of `live.layers` controls painting from back to front. Supply one entry for each part.
- `live.tiles` stores named, base64-encoded straight RGBA8 PNGs. Supply the top-left pixel of each rectangle in `origin`. The canvas starts at the top left, with positive Y down. Pivots and named anchors use absolute canvas coordinates. The compiler retains the offset when it crops transparent margins.
- Each layer lists tile names in `frames`. Drawing zero is the rest pose. For each action in `keys`, supply one local drawing index and visibility state per beat. Loop endpoints must agree. The player holds each drawing until the next beat and samples joint tracks separately. Reusing a drawing or extending a hold adds no new image.

Scenes and packs with live drawings require a player with live-layer support. Keep the source to change drawings or animation and rebuild. A compiled scene can travel on its own.

In Studio, import the resulting `.vxc`, pause, and open **2D layers**. Try drawing 1 on `eye`, move or hide `bangs`, or rotate `forearm`. **Reset actor** resamples the current clip at its current time. These adjustments are temporary and local to the selected actor. Export a transparent PNG at the preview size to capture them. To see the authored gesture, reset the actor, select **wave**, and seek to 720 ms.

### Binding live anchors in a cast

Name the point in the layer's `anchors`, then use its actor, part and anchor IDs in `cast.environment.interactions`. In the [writing example](../crates/voxlet-authoring/tests/live_interactions.rs), the left hand has `"pivot": [40, 200]` and `"anchors": {"nib": [20, 200]}`. The fragment below attaches a marker near the nib and drives the desk's `ink` parameter as the nib approaches a mark on the paper.

```json
{
  "follows": [{
    "source": {"actor": "writer", "part": "hand.l", "anchor": "nib", "offset": [2, 0, 0]},
    "target": {"actor": "token", "part": "body", "anchor": "pin"}
  }],
  "contacts": [{
    "source": {"actor": "writer", "part": "hand.l", "anchor": "nib"},
    "target": {"actor": "desk", "part": "paper", "anchor": "mark"},
    "radius": 1, "falloff": 4, "response": {"actor": "desk", "param": "ink"}
  }]
}
```

Composition subtracts the pivot from the absolute canvas point and adds the optional part-local `offset`. The follow source becomes `[-18, 0, 0]` in source pixels. Keep the tile origin and transparent crop out of this calculation. The evaluated bone applies the hierarchy, canvas scale and actor transform once. At rest, a 320-pixel-tall canvas with `world_height: 160` and unit actor scale maps two canvas pixels to one world unit. Contact radius and falloff use world units.

Named interaction anchors require live 2D layers or surfaces, including mixed pairs. Baked pixel frames support separate image probes. Keep the editable cast to resolve names again after a revision. A missing named point blocks composition.

To check a stroke, trace the nib, the paper mark and the supporting foot throughout the action, then repeat with just the `head` entry from the [gesture example](ANIMATION.md#independent-gestures-on-separate-branches). Set `start_ms` to 0 and `weight` to 1 for the writer's one-second stroke. A contact measures the target before its response. A reaction that moves the paper can change the drawn position afterward. Visibility, alpha masks and tile bending leave these physical points in place.

### Clipping a drawing with another layer

Use `mask` on a live layer to name another part on the same actor. For an eye with existing parts `aperture` and `pupil` and matching tiles, these two entries in `live.layers` clip the pupil to a moving opening.

```json
[
  {"part": "aperture", "pivot": [12, 10], "frames": ["opening"], "mask_only": true},
  {"part": "pupil", "pivot": [12, 10], "frames": ["dot"], "mask": "aperture"}
]
```

The renderer multiplies the two alpha samples before reducing the image to its output size. Each layer keeps its own pose, drawing and sampling mode. Either can appear first in the list. A regular mask source remains visible and selectable in its own place in the paint order. Set `mask_only: true` to supply alpha alone. Hiding the source removes coverage from every drawing that uses it.

Several drawings can share an unmasked source. Self references, nested masks, missing sources and unused mask-only parts fail validation. Saving a mask requires `CAP_LAYER_MASKS` (`0x80`) alongside `CAP_LIVE_LAYERS` (`0x08`) in both scenes and packs. A player that lacks the mask capability rejects them. Unmasked drawings retain the previous encoding. On the web, check `stage.getRuntimeCapabilities().layerMasks` before choosing a masked asset. Read `mask` and `maskOnly` from `stage.getLiveLayers(actorId)`.

### Bending one drawing

For a moving seam, first check the pivots and try a little overlap between separate parts. To keep one continuous drawing, a web host can move the center of a 3 × 3 grid while its boundary stays fixed. For a `sleeve` with a single 16 × 8 cropped tile, move the center three source pixels down on a mounted stage.

```js
if (stage.getRuntimeCapabilities().layerBend) {
  stage.setLayerOverride(actorId, 'sleeve', { bend: [0, 3] })
}
```

The displacement is relative to each cropped tile's center, with positive X right and positive Y down. Its absolute components must be strictly smaller than half the width and height of **every** drawing on that part, including drawings currently off screen. The example rejects a vertical offset of 4. A masked drawing can bend. A layer supplying a mask cannot bend. This change affects the drawing alone. Children and anchors keep following the joint.

Each call replaces the entire temporary override for that part. Resend any `dx`, `dy`, `angle`, `scale`, `frame` or `hidden` settings to keep them. Omit `bend` or use `[0, 0]` to release just the bend while resending the other settings. Pass `null` as the third argument to clear the part, or call `stage.setLayerOverride(actorId, '*', null)` to clear all parts on that actor. These adjustments stay on the instance across seeks. They do not update source or compiled assets. Clear them and draw again before [capturing a take](ANIMATION.md#restore-gestures-and-joint-releases).

### Picking a live drawing

With **2D layers** open, click the visible part on the Studio canvas. Use the list to select a hidden part. The selection itself leaves the source unchanged.

On the web, call `stage.pickLiveLayerAt(x, y)` on the mounted stage. Map the actual canvas bounds to normalized coordinates with the upper left at `(-1, 1)` and the lower right at `(1, -1)`. A successful sample carries `loadGeneration`, `frameId`, `hasLiveLayers` and `hit`. Check the generation before applying a delayed result. A hit identifies the frontmost contributing live layer by `actorId`, `part`, drawing `frame` and `local` coordinates on the original top-left canvas, including the crop offset. The renderer uses the last submitted projection, paint order, visibility and alpha coverage. A skipped presentation keeps the previous sample at the same output size.

Picking follows mirrored and rotated parts, the selected `nearest` or `linear` sampling mode, masks and bends. On a bent drawing, `local` maps back through the grid to the original drawing. A hole or clipped edge lets the next contributing layer receive the hit, even on a different actor. At small output sizes the decision uses the samples contributing to one output pixel. With linear filtering, a partially covered edge can return coordinates just outside the tile. A narrow strand of hair can win over the face behind it. The host decides which parts should trigger a response.

Each candidate must contribute at least 0.5/255 alpha at the output pixel on its own. Several individually fainter edge samples can collectively be visible without producing a hit. An empty pixel gives `{ ok: true, hit: null, … }`. A missing frame, stale sample or unsupported engine gives `ok: false`. Both should leave the existing layer selection unchanged. This query covers live drawings only. It excludes particle replacements, speech and native window hit regions.

In a mixed scene, after a successful empty layer pick, call `stage.pickActorAt(x, y, canvasWidth / canvasHeight, { excludeLiveLayers: true })` to check other actors by their projected bounds. This removes live drawings before comparing depths, so an invisible foreground actor cannot block a card behind it. Older engines can only check whether their first candidate is a regular actor and may return `null` at overlaps. The three-argument call keeps all actors eligible. Never turn an empty result into a wildcard pointer command.

## Turning a drawing into editable parts

Start from a PNG or a row-major sheet. A numbered map is optional. It writes side-by-side evidence under `reviews/` beside the input, so copy read-only inputs to a workspace first.

```sh
mkdir -p target/regions
dex=examples/packs/shanhai-dex
cargo build --locked --manifest-path "$dex/extract/Cargo.toml" --target-dir target
target/debug/shanhai-cards "$dex/creatures/jiuwei/pack.vxpack" target/regions 0 0
cp target/regions/0-0.png target/regions/unit.png
"$V" entity query target/regions/unit.png --request '{"op":"regions","options":{"group":"rgba"},"map":{"frame":0,"ids":[768,935,1095,1096,1189]}}'
```

The selected regions have similar shades of cream. Check the numbered map and pixel runs before assigning them to parts. `alpha` (default) groups all four-connected pixels with positive alpha. `rgba` also splits changes of exact color or opacity. Set `grid` to `[columns,rows]` for a sheet. Frames start at zero, region numbers at one. Each run is `[row,start,end_exclusive]` in frame coordinates. `unlabeled` lists numbers that could not fit on the overlay. `previous.kind = unique_translation` requires a unique match of all translated pixel positions and colors in the adjacent frames. Duplicate shapes remain ambiguous and changed or occluded regions can be unknown.

Repeat the same query with `options.confirm`. Supply `source_id` from the scan, `entity_id`, `rep` and a back-to-front `parts` array. Each entry needs a `part` ID, `role` and `regions` (one list of numbers per frame). For example `{"part":"eye.a","role":"eye","parent":"unit","regions":[[35]],"pivots":[[46,45]]}` describes one eye in the image above. Each visible region must be assigned exactly once. An empty frame list for a part leaves its hidden pixels unknown. Specify `side` only with evidence. Optional `pivots` are canvas positions for every frame. For a sheet, also supply `confirm.clip` with `action`, `looped` and `edges_ms` (start of each frame from zero and an exclusive end).

Confirmation rejects stale IDs and checks the decoded card against every visible input pixel. RGB under zero alpha becomes transparent black. Use the returned `candidate` as `source` in a `mode:"create"` request with a check policy. Query `source` for current drawings, historical region assignments and the fixed ASCII `glyph_width`. On stills, edit `action:"__rest",beat:0`. `recolor_visible` changes a single `from` swatch in the selected part's visible runs. `paint_pixel` targets one canvas coordinate. Both accept a palette `glyph` and an optional `color` for a new key. Existing named actions keep their original drawings after a rest edit. Hosts can use `op:"regions"` with `size:[width,height]` and row-major `rgba_hex` (eight RRGGBBAA digits per pixel) through the in-memory interface. The same `options` and assignments apply.

## Editing a thin particle surface

```sh
node examples/authoring/vessel/exercise.mjs target/debug/voxlet target/qa --render
```

[The vessel example](../examples/authoring/vessel/exercise.mjs) generates a portable source of individually named points, including two sides of the same wall, an open spout and a handle. It selects the outer wall, raises and smooths the surface, paints a motif and inserts detail. The draft remains pending. Compare the images in `before/` and `decorate/`.

- `{"op":"source","rep":"front","part":"hand.r","frame":0}` returns original glyph rows, palette and layer settings. For a surface, specify `patch` and optionally `point_id`. A point read returns its local values and current material and visibility after strokes.
- Use `pick` or a scene ray to get a stable `point_id`. A raw point's numeric section may change after insertion. Keep the part and patch together with the ID. Generated surfaces instead use section and UV coordinates.
- `{"op":"neighborhood","rep":"solid","target":{"part":"cup","patch":"walls"},"seed":"outer.150.36","radius":6}` returns patch-local positions and path distances to visible, similarly oriented neighbors. The graph uses overlapping support and tangent agreement. Its connections are estimates. Separate ambiguous surfaces into different patches. A point set alone cannot prove closure or volume.
- `sculpt` takes `seed`, `radius` and a `tool`. Use `{"kind":"pull","distance":0.45}` for signed normal motion, `slide` with `delta` for tangential motion, `smooth` with `strength` from 0 to 1, or `refine` with `spacing` and a fresh ID `prefix` for one pass of supported edge insertions. Existing IDs stay intact. `add_point` inserts an explicit oriented sample. `draw` accepts a `points` region containing selected `ids` for paint, erase and restore.
- A policy `ray` rule checks a decoded rest-pose hit (`target`, optional `point_id` or `rgb`) or a clear ray. Use multiple probes and visual review for openings. `artifacts` returns a verified build manifest for the project or a specified draft. Use its paths to check both exports.

## Bending and following the surface

A [flexible sleeve](../examples/authoring/flex/entity.json) uses two bones. Each node defaults to `{"kind":"rigid"}`. A child can specify `"binding":{"kind":"blend","start":[0,0,-10],"end":[0,0,10]}` in its own rest coordinates. The projected distance along this segment sets the child's smoothstep weight from zero to one. The parent takes the remainder. A `bind` edit replaces this rule under the part's motion lock. The compiler recalculates weights after drawing or resampling and rejects a segment without mixed particles. Joint limits are part of the target document.

For one strip that bends twice, set `"binding":{"kind":"chain","start":[0,0,-10],"end":[0,0,10]}` on the last of three consecutive joints. Author the whole surface in that joint's rest space. The start follows its grandparent, the midpoint follows its parent and the end follows the joint itself. Each half interpolates between adjacent joints with smoothstep. Keep mixed samples on both halves even at the coarsest authoring density. If an overlapping part conceals the first half, move the start into the visible strip. The compiler emits the existing skinned surface format with three palette entries. Older authoring tools need the updated compiler for this source binding.

```sh
S=examples/authoring/flex/entity.json
"$V" entity query "$S" --request '{"op":"pick","rep":"shell","origin":[0,-24,16],"direction":[0,1,0]}'
"$V" entity build "$S" --out target/flex
"$V" entity query target/flex --request '{"op":"render","action":"turn","times_ms":[0,165,300,900],"views_deg":[[0,0],[157,25]],"detail":"coarse","size":[640,540]}'
```

Copy `evidence.marker` from `pick` or the `marker` on a scene ray into `trace`, `join` or `motion`. A marker names the part and either a fixed `anchor` or a `particle`. Raw points use `{"kind":"point","patch":"wall","point_id":"p1"}`. Generated patches use `kind:"sample"` with `patch`, `section` and exact `uv`. Erasure or resampling can invalidate that address. Pick again if the sample is missing. Trace returns joint names, decoded weights and posed centers. Axes for relative measurements come from the named part's bone. A tracked center alone does not establish on-screen visibility.

For a smooth two-joint field the renderer and scene probes also account for the change in weight across the disc when computing its tangents. This derivative is estimated at load time only if the stored weights agree with a single smoothstep field to within one 8-bit code. Otherwise the engine keeps the affine tangents. Check seams at the extreme angles and in between, then review different viewpoints and detail levels. A passed pair of seam markers only measures that pair.

## Transferring a gesture

```sh
node examples/authoring/inspector/transfer.mjs target/debug/voxlet target/qa --render
```

This [example](../examples/authoring/inspector/transfer.mjs) moves a wave with two pinches to a longer arm. It changes the elbow and finger IDs, the order of the drawings and the blend along the new elbow. Both the input project and a deliberately damaged copy keep their active revision. Inspect `plan.json` for the resolved roles, `trial.json` for the checks, `review.json` for image paths under `target/` in the run directory, and `repair.json` for the attempt that restores the missing angle at 300 ms.

`contacts.json` records two additional observations. Adjacent pixel runs show whether the visible drawings touch at an edge. Rays through the open grip pick the inner faces of the two jaws. The example follows those exact particles during playback. Their center distance differs from the distance between the authored tip anchors because each disc covers an area.

1. Name the drawings in each pixel layer. A source can define `"poses":{"open":{},"closed":{"frame":1}}` while the target uses `{"op":"name_pose","part":"digit.inner","pose":"closed","key":{"frame":2,"shift":[0.38,0]}}`. Each name resolves locally to a frame, shift and visibility. Naming a pose leaves existing action keys unchanged. If a drawing changes, export needs an unambiguous label for its exact key.
2. Query the donor with `{"op":"action","action":"wave.r"}`. Pass the returned `evidence.pattern` as `pattern` in an action query on a target without that clip. Inspect `evidence.binding`, `pixel_only_parts` and `changes`. Each part in `pixel_only_parts` has named drawings with no direct hinge track. It can inherit a parent's movement. To test a moving 3D grip, give the fingers their own joints and measure the gap. A pattern made only of pixel poses cannot drive a surface.
3. Send the ordered `changes` together in one `trial`. The shared angles are written once. Each pixel view resolves its own drawing keys. An ambiguous match, missing pose, incompatible axis, lock or angle outside the target's limits blocks the proposal. Check `candidate_revision` against the planned revision and replay the result.
4. In the target policy, `join` checks two markers at a required zero-based `beat`. An optional `search` such as `[{"part":"digit.inner","deltas_deg":[30]}]` permits that adjustment to the existing angle at that beat. Use `separation` with a specific `beat` to check the following open pose. Omitting it checks every authored beat. These distances use canvas pixels or model units and do not prove contact between samples.

### Transferring gaze across canvas sizes

The [gaze example](../examples/authoring/gaze/README.md) transfers the 12 beats of `gaze_sweep` from a 24 × 24 owl to a 40 × 32 fox using named poses on baked pixel layers. The target maps `dot` to `iris` and `shutter` to `lid`. It keeps its own drawings and offsets. Run from the repository root with a development CLI.

```sh
node examples/authoring/gaze/verify.mjs ./target/debug/voxlet target/gaze-check
```

The script tries the mapping in a draft and checks nine gaze directions with open, half-closed and closed lids on each source. It compares the pupil's `center` anchor to the eye white's `center`. Horizontal travel is ±1 pixel on the owl and ±2 on the fox. Both move ±1 vertically. The compiled ownership tables must show the eye white and pupil fully covered when closed.

Restore missing poses such as `lid_half` and check that `lid_closed` names an available drawing before retrying. A pupil can leave the white while still inside the canvas, so check both boundaries. Correct an isolated wrong beat in its action key. For a repeated error, fix the local named pose, drawing or pivot. Inspect the blink timing separately before accepting the draft.

### Carrying goals across assets

For an action query, `evidence.source_goals` preserves the donor's measurements. The action pattern carries `contacts` as pairs of role and side selectors with a beat. The proposal resolves these to `add_goals.rules` on each target drawing. A `pixel_contact` requires two displayed, four-connected cells on the decoded frame. The report returns the cells it measured.

Check `goal_scope` before submitting the proposed `changes`. Shared angles need coverage in every representation, even though they are written once. Supply the target's own distances and rays. A `posed_ray` uses the played pose at an action beat in world coordinates. A `ray` checks the rest asset. For example, an additional rule on an arm with a tip could be

```json
{"rep":"model","kind":"posed_ray","action":"lift","beat":1,"origin":[0,3,5],"direction":[0,0,-1],
 "expect":{"kind":"hit","target":{"part":"tip","patch":"p"}}}
```

## Playback identity and sampling

The last key defines duration. A one-shot action can hold its last drawing. A loop wraps to beat zero exactly at duration. Its first and last layer keys must match and joint angles may differ by whole turns. Editing either endpoint keeps the other synchronized, preserving winding. For a 6000 ms loop, observe 5999 ms and 6000 ms to see both sides of the seam. Held drawings only change at the key.

A named preview requires a completed transition and either the requested clip or its explicitly declared `direction_variants` mapping for the current camera sector. Legacy directional names still work for playback but cannot certify a substitution. The requested action controls duration and loop timing. Pixel checks report its authored `beat` and the displayed clip’s `sampled_beat` at the same normalized progress. Scene probes expose both clips and the declared variant’s `variant_basis` when applicable.

Use `particle_budget` in `render` or `scene_render` to reproduce a device budget. `image.capture` records the actual action, time, camera, size, budget and each visible draw's requested and submitted counts. A requested detail tier may still be limited by the budget. When a budget ends between two tiers, `sample_interval: [start, end]` means all points below `start` survived. The remaining slots sample the entire interval up to the exclusive `end`. This preserves the original addresses for skinning. The omission pass reuses the first pass's allocations, intervals, radius multipliers and draw paths. Review uses ordered compute output so scheduling cannot reorder unrelated color blends. Real-time playback keeps parallel visibility compaction. Timing includes both passes when `includes_comparison` is true. New image reviews must carry this playback record. Keep it with the PNG when moving a project.

### Check a live instruction

Use `voxlet_send_packet` with a concrete actor ID. After a timeout, send only `{"observe":["mira","echo"]}` before deciding whether to retry. This reads both actors at the same instant. Replaying a clip can restart its clock. Only an explicit `step_ms` advances playback between observations.

- `received` counts input commands. A malformed or preflight-rejected batch executes nothing. For an executed batch, `accepted` counts commands with at least one confirmed target, including unchanged values. `applied` counts commands with a confirmed change, retrigger or queue insertion. Inspect `receipts[].targets` for partial broadcasts, skips and reasons. A legacy command with no confirmed effect is `unverified` and may still have executed.
- Always supply `part_id` to `setSocketPart`. Pass an explicit `null` to detach. When comparing two exports, copy the returned `camera` fields into a `setCamera` packet for each scene. A manual camera cancels an ongoing tour or glide. A queued preset may still be in motion. Check the camera on the rendered samples as well.
- `observations[actor]` describes the final state after the entire batch. Compare the request with the effective and sampled clips, clock, transition and resolved parameters. An unknown clip can leave an unresolved request in a tolerant player. Send the corrected action and recheck. An offscreen pose also has playback state. Check visible movement separately.
- Use `voxlet_render_view` without a timestamp for the live pose, including temporary overrides. A temporary night setting applies only to that image. `time_ms` and `timestamps_ms` replay from the loaded world with the selected clips and current camera. These independent samples exclude live parameter changes, ongoing transitions and persistent GPU particles. Temporary bone or view previews block timed replay. Check `source`, `session_time_ms` and `samples` before comparing frames. To move the playhead intentionally, send a seek packet.

### Retrieve matching frames

For an entity, run the same `render` request on the active project and again with top-level `draft` set to the operation ID. Keep action, representations, times, views, size, detail and budget identical. MCP attaches up to eight evenly spaced thumbnails for multiple frames. Check `attachment.tiles`, `omitted` and `missing`. A clean first frame does not settle what happens in the middle.

To inspect a full frame, repeat the query with the zero-based `image_index` alongside `path` and `request`. Copy `expected_revision` from the entity render and `expected_artifact` and `expected_image_id` from the selected frame's `image`. The server reruns the query and rejects a mismatch. Keep the previous evidence if the new image differs. An entity revision can change even when an unaffected representation still has the same pixels.

## Repair, acceptance and recovery

Start with `history` and `checks`. Copy the active revision into `base_revision`, choose a fresh `operation_id` and send `entity edit <project> --request <file>`. The examples below show the request body. Use one operation per ID.

```json
{
  "mode": "trial", "operation_id": "adjust-wrist", "base_revision": "<active revision>",
  "changes": [{"rep": "front", "ops": [
    {"op": "shift_layer", "action": "wave.r", "part": "hand.r", "beat": 3, "delta_px": [-2, 0]}
  ]}]
}
```

That change is appropriate for the damaged example, where the wrist is two pixels to the right. For automatic proposals use `{"mode":"repair","operation_id":"fix-1","base_revision":"<active revision>","budget":8}`. The repairer tries permitted corrections, records rejected attempts, preserves passing checks and stops on success, lack of improvement or budget exhaustion. Read `{"op":"trial","operation_id":"fix-1"}` to see failures and measurements. A structurally valid source may still fail its policy.

```sh
"$V" entity query "$P" --draft fix-1 --request '{"op":"render","action":"wave.r","times_ms":[0,300,600,900,1200],"size":[640,520],"detail":"full"}'
```

Use the returned paths and artifact IDs to review the exact draft. For the script's damaged project, `pending.json` contains the accept request with the reviewer field left blank. After examining the images, supply the reviewer identity and run `entity edit <inspection-dir>/repair --request <inspection-dir>/pending.json`. A policy requiring visual review keeps the draft pending until the evidence is present. A reviewer remains responsible for judging the images.

`accept` and `discard` use the original operation ID and base. Accept also pins the candidate revision. Replaying the same request is idempotent. A changed base or changed evidence invalidates acceptance. A successful transaction switches the project index after writing its source, artifacts and record. `restore` uses a fresh operation ID, the current base and an earlier `revision`. It restores the recorded checks too, so a restored work-in-progress can still be ineligible.

### Work in progress and approval

`find` reports `transactional` for a verified project and `can_adopt` for an editable ordinary export or source. Run `entity edit` against the library with `{"mode":"adopt","directory":"original","revision":"<revision>","output":"editable"}` to create a separate project. The revision must match the source. The original files remain intact.

An empty policy permits saving work without approval. `trial` then returns `stop: "unchecked"` and the report has no passing verdict. Once rules exist, a newly animated track requires a passing goal on its part or a descendant for each affected representation and action. Inspect `tracks` for uncovered parts or playback errors. A trial can supply `add_goals` with new rule and view IDs. Acceptance replays the edits from the base and saves the extended policy with the version. Restore recovers that version's goals.

Use `{"mode":"approve","base_revision":"<revision>","operation_id":"inspect-1","add_goals":{"rules":{...}}}` to check an existing version without changing its source. `add_goals` is optional when checks are already configured. `policy.views` can require specific captures, for instance `{"joint":{"rep":"shell","action":"turn","time_ms":300,"view_deg":[157,25],"size":[160,144],"full_detail":true}}`. Every required view needs a named review and matching capture. Full detail also checks for completely omitted draws. Visual judgment remains with the reviewer.

Use the `approved` filter with `representations` and `actions` to discover covered clips. A cast asset reference can require `"require_approved":true` for both initial playback and later `perform`. Only a verified project supplies this evidence. In-memory source documents cannot assert approval. The checks cover the named rules on the asset. Add scene checks for a particular combination of equipment, poses and neighbors.

### Preview a change on one actor

First query the saved scene directory with `{"op":"scene","inspection":{"selection":{"by":"leftmost","camera":"south"}}}`. Keep its `scene_id` and the selected actor ID when changing cameras. Resolve the actor's asset alias in `cast.assets`. Check its pinned revision against that project's active revision. Trial the local changes there and read `entry.candidate_revision`.

For the candidate pass the **library root** as `path`, omit top-level `draft`, and give the following request to `voxlet_entity_query` or `entity query`. Replace the example IDs with the returned values.

```json
{
  "op": "scene",
  "preview": {
    "scene": "scenes/duet-solid",
    "scene_id": "<saved scene_id>",
    "actor": "mira",
    "operation_id": "second-wave",
    "candidate_revision": "<entry.candidate_revision>"
  },
  "inspection": {
    "views": ["south", "north"],
    "times_ms": [300, 500, 600, 700, 800, 900, 1000],
    "markers": [{"part":"hand.r","anchor":"tip"}, {"part":"upper.r","anchor":"elbow"}]
  }
}
```

Run the same inspection without `preview` on the saved scene directory. Both actors have markers when `selection` is omitted. Check the hand relative to its elbow, the unchanged actor and the first wave. Use the entity's `trace` on the other representation as a separate control.

For visual comparison, run `{"op":"scene_render","actor":"mira","camera":"south","time_ms":700,"size":[768,440],"detail":"full","compare_part":"hand.r"}` on the saved directory. Repeat at the library root with the same `preview` object added to that request. Compare each result's `image` (MCP index 0). The `reference` (index 1) omits the selected part or actor to measure its contribution. Each proof path is relative to the root used for that query.

The returned preview is marked `published:false`. All pinned sources must remain available. The original camera framing, equipment and other instances stay fixed. A closed or superseded draft, changed scene, stale base or required action approval can block the preview. Project review still requires the candidate's own captures. After explicit acceptance, compose a **new** take with a separate asset alias pinned to the accepted revision for this actor only. Keep the previous alias pinned for everyone else. Rerun the comparisons.

The [two-actor diagnostic](../examples/authoring/inspector/preview.mjs) takes a CLI path, an output parent and optional `--render`. It leaves the proposal pending for visual review.

### Hand off editable work

For a model, call `voxlet_convert_asset` with `{"input_path":"model.glb","resolution":128,"inspect_editable":true}` for a read-only classification. This examines the original mesh, creates no project and leaves the active scene alone. Supply only the input path, optional ID and resolution with this flag. A true `editable.editable` in this response means the input is representable.

For conversion, omit the inspection flag and supply separate `out_vxc_path` and `editable_out` paths. With this option the playback file must be new or byte-identical. Keep the original input, the whole returned `editable.out` directory and `editable.revision`. See [mesh import](CLI.md#6-voxlet-bake-mesh) for the equivalent CLI invocation. Playback can succeed while the authoring result lists unsupported joints or influences. Existing model projects are preserved. Inspect the topology report and use a separate directory for a new import. Playback-only presets, sockets and outline settings do not reconstruct the editable source.

For the [Studio gallery handoff](../examples/styles/README.md#compare-an-edit), retain the full project archive. Surface and palette studies carry their pinned documents, including the separate scenery of a multi-asset cast. An older playback-only copy cannot recover lost geometry by reopening it.

For a pixel-grid animation that should stop on its final drawing, specify
`"looped": false` on the clip and make it the first entry in `clips` for
automatic playback. A four-frame example is
`{"id":"start","start_frame":0,"end_frame_incl":3,"fps":10,"looped":false}`.
The last frame remains visible after 400 ms. Existing JSON with no flag still
loops. Rust callers constructing `PixelGridClip` directly should supply
`looped: true` to keep the previous behavior. Explicit clip bounds must name
an ordered, inclusive range inside `frames`. Give each clip a unique ID.

To check startup, use `render-qa` with `--seek-ms 0 --gif-step-ms 100 --gif-delay-ms 100`.
The first regular GIF frame honors the explicit seek. With no explicit time,
the default warm-up is unchanged. A tour starts at zero. The diagnostic GIF
repeats the sampled interval even for one-shot clips. Inspect a late scene
sample to verify the final state.

For a pixel grid keep the JSON input and the compiled bundle together. In MCP, include a fresh `out_recipe_path` such as `signal/v1.json` and optionally `out_vxc_path` such as `signal/v1.vxc` in `voxlet_craft_pixel`. With this option only identical files can be reused. An output collision can leave a valid source file even if the bundle could not be written. The tool reports that case without loading the result. A new session can call the same tool with only `{"read_recipe_path":"signal/v1.json"}`. Edit the returned `recipe`, use new output paths and keep the previous pair. When two flashes share a swatch, assign a new swatch only to the second flash's cells. Retain clip ranges, frame rate and unaffected rows.

The pixel recipe describes the drawings and their timing. A later camera adjustment belongs to the scene. Before rebuilding, load the approved playback file and keep `samples[0].camera` from a live `voxlet_render_view`. After crafting the new version, send those fields with `cmd: "setCamera"`, verify the returned camera and save a fresh scene with `save_camera: true`. Match the original export size, clip and frame rate. A changed crop can make every frame look different even when only one swatch changed.

For a versioned project transfer the complete project, pinned scene folders, original inputs and linked evidence, preserving relative paths. Include the intended change and protected parts if they are missing from the saved goals. Record the active revision, pending operation and candidate IDs, selected actor, cameras, sample times, approval status and any unexamined frames. Reopen with `history`, `trial`, `checks` and `describe` in a fresh process. A standalone playback bundle cannot recover the source recipe, and a missing review cannot be reconstructed from a successful render.

### Per-instance equipment

Declare `sockets` on the source. For example, `{"tip":{"parent":"arm","options":{"light":"lamp","cover":"cap"},"default":"cover"}}` names two existing child parts. The parent-local offsets, motion and descendants belong to the parts. Omit `tip` from an actor's `equipment` to inherit the cover, use `{"tip":null}` to remove it or `{"tip":"light"}` to attach the lamp. A nondefault selection needs the exact editable source at composition time.

The scene keeps the resolved choices per actor. Equal selections share a rig. Each distinct drawing combination has its own composited frames and ownership maps. Particle variants share the same point data and change which draws belong to their rig. A detached subtree cannot establish support. `cast.environment` supplies the scene settings and `cast.cameras` supplies views. Without them the scene frames the cast independently of asset ordering.

## Measure contact in a saved scene

After the [first run](#first-run), check two wrist markers and the playing clip from two cameras in one query per scene.

```sh
for rep in front solid; do
  "$V" entity query "$LIB/scenes/duet-$rep" --request "$D/check-wrist.json"
done
```

The [request](../examples/authoring/inspector/check-wrist.json) names two distinct actor and marker pairs. Use the same actor for a joint or two actors for a handoff. The `distance` probe resolves both from the same decoded physical pose. Its `delta` points from the first marker to the second in world units. A matching `within` expectation accepts distances up to and including its tolerance. Missing or detached markers and identical endpoints give an unknown result. Use a separate `clip` expectation to check playback identity.

Set `inspection.summary_only` to true with at least one expectation for pass, fail and unknown counts, the first issue, and the largest measured distance with its time, camera and delta. Omit the flag for individual samples. Both modes check every requested camera and time. Test contact keys, impacts and intermediate times separately when they have different tolerances. A sample cannot prove continuous contact, visibility or freedom from collision.

A rig with rigidly attached particle surfaces preserves animated rotations in the compiled scene. It uses the existing full-precision escape when a compact rotation would move the pose. Compact tracks on purely skinned rigs keep their angular error bound.

## Scene measurements and their limits

A cast pins source revisions and keeps each actor's pose, phase and equipment independent. A camera-relative selection such as `leftmost` resolves once to an actor ID. Reopening the saved scene uses its recorded sources of geometry and location maps. Changing cameras can change projected order while the actor ID and world distances stay fixed.

- [Pixel probes](../examples/authoring/inspector/inspect-front.json) report projected layer ownership and other-actor occlusion at sampled centers. A flat image cannot establish which hidden part owns a pixel without source evidence.
- [Particle probes](../examples/authoring/inspector/inspect-solid.json) use posed discs. A ray returns what it hit. Span and passage project extents onto an axis. Support measures a marker against the specified plane or platform. Separation gives a conservative lower bound from disc bounds. Intersecting bounds return `unknown`. The cylindrical fit test has its own assumptions and distinguishes designed clearance from sampled blockage.
- `scene_render` can omit an actor or a single particle part and compare both GPU frames. Differences include shading. Inspect changed pixels, differences above one channel level and the peak channel delta. Tiny variations can occur between identical renders. Sampling poses or forcing coarse/full detail does not establish continuous collision freedom or visibility on every device.
- `difference_edges` lists borders where a channel changes by more than one level when the subject is omitted. Check framing when this list is nonempty. For horizontal contact repeat both captures at a wider aspect ratio. Shadows can also reach a border. An empty list with zero changed pixels provides no evidence that the subject was visible.

A scene inspection can include `expect`. Match each key to a probe, or use a standalone `clip` expectation for an actor. Inspect the verdict per view and time. The following fragment checks a moving tip and a stationary neighbor.

```json
{
  "views":["front"],"times_ms":[200],
  "probes":{"grip":{"kind":"ray","origin":[0,3,5],"direction":[0,0,-1]}},
  "expect":{"grip":{"kind":"hit","actor":"left","part":"tip","patch":"p"},
            "other":{"kind":"clip","actor":"right","action":"__rest"}}
}
```

Set `cast.acceptance` to an inspection to require it before saving. All expectations must pass on the decoded scene at every requested sample. Missing measurements, ambiguous depth at the threshold and inconclusive separation block approval. The saved receipt binds those checks to the cast, scene bytes and maps. Reopening the scene runs them again. A passing set of samples only covers the probes and instants requested.

## Interfaces

- CLI and MCP share the same requests. Use `voxlet schema entity-query` and `voxlet schema entity-edit`, or MCP tools `voxlet_entity_query` and `voxlet_entity_edit` with `{path, request}`. Queries can also specify `draft`. The `author-entity` prompt describes the workflow. Project paths are local to the server.
- [The portable Rust API](../crates/voxlet-authoring/src/portable.rs) accepts in-memory `split`, `regions`, `build`, `query`, `trial`, `repair` and `scene` requests. It returns results and relative files. The caller owns storage, approval, history and presentation. A trial returns a candidate and its evidence. Persisting it is a separate decision.
- [Web](../packages/web/src/authoring.ts) uses `authorEntity(initializedModule, request)` with `web-compiler`. Returned files are byte arrays. [React Native](../packages/react-native/src/compiler.ts) uses `await authorEntity(request, outputDir)` with `native-compiler`. Give exports a fresh directory. The embedded tool `voxlet_author_entity` uses an `output_id` under the host's own root. Both use [the same typed request](../packages/protocol/src/authoring.ts). Playback-only builds can omit the compiler.

### Repeated edits and large point sets

A project keeps the complete source identity at `sources/<revision>.json`. Small documents and earlier exports are plain JSON. Large explicit point tables use a manifest with `source_chunks: 1`. Each `groups` entry addresses one representation, part and patch, then lists content IDs in point order. Keep the accompanying `sources/blocks/<id>.json` files with the manifest. The compiler checks each block and the reconstructed document against its revision before opening it. To copy a project, retain all the referenced blocks, including those needed by its history. The full document, preview and pack formats remain independent.

For interactive adjustments, load the saved `.vxc` once. Use `seekActorTimeMs` for one actor’s exact clip time, `seekActorClip` for legacy frame or progress positioning or [`setBonePreview`](INTEGRATION.md) to try a temporary rotation on one actor. The preview lives only in the player. On release, clear it and send the intended source edits in one trial. Source locks, joint limits and approval still apply. For repeated queries and trials, keep an editing session open.

A trial reuses a checked representation or particle part when its dependencies, palette indices and compiler version agree. A batch of `angle`, `animate`, `insert_key`, `update_key` or `remove_key` edits can rebuild motion while retaining the rig layout, particles and bindings. Multi-action surfaces can reuse unchanged clips from the same in-memory compilation. A cold reopen rebuilds those clips from source to avoid accumulating preview quantization. Mixed edits check each part. Unchanged particle tiers keep their compressed payloads, and identical source addresses keep their serialized map. Pixel frames still follow their own composition path.

The compiler assembles a standalone preview, decodes the result for evaluation and writes a complete pack. Acceptance independently replays the source mutations. In the CLI, `work.updated_surface_tracks` lists representations updated through the track-only path when present. `work` describes the retained trial generation or the fresh acceptance replay. `trial_work` preserves the original trial's counts. Repeating an already committed command returns no new work. A repair can also explore unsuccessful candidates, listed in `attempts`.

Pixel composition skips empty intervals while keeping blend order, source ownership and distinct beat maps. A scene observation shares decoded drawings and posed particle discs within a camera and time. Inspect `samples[].work` for the number of drawings decoded, draws and particles posed, bounds rejected and individual ray tests. These counts describe execution. They do not establish whether a goal passed.

### Host-owned editing sessions

Use `withAuthoringSession(module, input, callback)` on Web or `withAuthoringSession(input, callback)` on React Native. Run the Web compiler in a worker for large documents. The callback gets the opened revision and a function for subsequent [typed steps](../packages/protocol/src/authoring.ts). The Web function returns an output immediately and the native function returns a promise, so shared callbacks can await both.

```ts
const input = { source: sourceJson, policy }
const changes = [{ rep: 'solid', ops: [{
  op: 'insert_key' as const, action: 'wave.r', part: 'forearm.r', key: { ms: 250, deg: 24 }
}] }]
const exported = await withAuthoringSession(module, input, async (opened, execute) => {
  if (!opened.capabilities?.key_ops.includes('insert_key')) throw new Error('Update the compiler')
  const base = opened.revision
  const trial = await execute({ op: 'trial', base_revision: base, changes })
  const candidate = trial.result.candidate_revision
  if (!candidate) return
  await execute({ op: 'query', revision: candidate, request: { op: 'checks' } })
  if (!trial.result.trial?.eligible || trial.result.requires_visual_review) {
    await execute({ op: 'discard', candidate_revision: candidate })
    return
  }
  const accepted = await execute({ op: 'accept', base_revision: base, candidate_revision: candidate })
  return execute({ op: 'export', revision: accepted.result.revision! })
})
if (exported) {
  // Host writes all files, policy and evidence before switching its active pointer.
  await saveRevisionAtomically(exported.result, exported.files)
}
```

- Supply a source object, a JSON string, or `{ manifest, readBlock }` as `input.source`. The reader returns the unmodified UTF-8 text for each block ID. Pin `input.revision` when reopening. Restore the policy from the host's accepted record. The helper sends ordered chunks of up to 32,768 UTF-16 units without splitting a surrogate pair. The compiler caps staged bytes with `VoxletLimits`.
- Each session holds one base and at most one draft. Query either by revision. A trial can add goals. A repair also stages a draft if it changes the source. Discard a failed candidate before retrying. A `scene` step references the current document by a logical `directory` and can assemble many instances. Set `export: true` to return scene files.
- Acceptance repeats the edits on the confirmed base without using the draft's compiled parts. A failure leaves the base intact. A session never grants visual approval. A project requiring visual review can export the candidate for review and use the project workflow above. An empty policy permits unchecked work only.
- Export returns the source, maps and playable files plus the policy and report. Persist them together. On React Native pass a **fresh** host-chosen directory as the second argument to `execute` for any step returning files. All session state is released at callback exit, including errors. The low-level equivalents are `createAuthoringSession` / `free` on Web and `start_authoring` / `author_step` / `close_authoring` through the native compiler. Sessions use no renderer or global project paths.

## Reproduce the capacity checks

[Authoring capacity](AUTHORING_CAPACITY.md) covers drawing reuse, failed edits, part reuse, a blocked hand, a reopened scene, and GPU comparisons under the particle budget. It includes the test commands, reference measurements and their limits.

## Upgraded asset catalog

Keep the editable source (`entity.json`) together with its acceptance rules (`checks.json`). The catalog verifier uses these sources.

- [Inspector](../examples/authoring/inspector/) (MIT) exercises a shared rig across pixel and surface representations.
- `examples/authoring/shanhai/{baize,bifang,danfeng,dijiang,feifei,feiyi,huodou,jiuwei,kun,yinglong}/` (MIT): all 10 ShanHai VoxDex creatures upgraded with `regions`-confirmed body frames, independent orbiting emissive `aura.a`/`aura.b` layers, named poses, and 5 actions each.
- `showcase/authoring/deepseek-whale/` (CC-BY-NC-SA-4.0, see `NOTICE.md`): `regions`-confirmed 4-clip (`idle`, `coding`, `eat_rice`, `pout`) editable mascot with named poses.

Verify all 12 upgraded entities, portable library discovery, and cross-entity scene composition in one command:

```sh
node examples/authoring/verify-catalog.mjs target/debug/voxlet target/qa --render
```

## Design references and scope

Sculta v0.5.1 informed stable selection and provenance ([selectors](https://github.com/wrong-nebula/sculta/blob/v0.5.1/crates/sculta-core/src/selector.rs)), spatial queries and measured clearance ([spatial](https://github.com/wrong-nebula/sculta/blob/v0.5.1/crates/sculta-core/src/spatial.rs)), and observing edits before committing ([scene](https://github.com/wrong-nebula/sculta/blob/v0.5.1/crates/sculta-core/src/scene.rs)). Voxlet implements these ideas against its own pixel layers, oriented particles, simulation and storage. No external modeling runtime is required.

Legacy assets, 2.5D import routes, historical format migration and Studio restructuring are deferred. Keep existing importers for those projects. For new editable entities, begin with explicit pixel layers and particle nodes.
