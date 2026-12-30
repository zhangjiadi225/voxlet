# Plan a sprite sheet before import

`sprite_plan` reads an RGBA sheet without writing a project. It proposes cuts, visible supports and an optional point track. A caller can review the evidence, change the grid, labels or timing, and use the existing [regions confirmation](AUTHORING.md#turning-a-drawing-into-editable-parts) to obtain editable pixels.

## Try it with Jiuwei

Export the first four idle frames from the [Jiuwei pack](../examples/packs/shanhai-dex/creatures/jiuwei/pack.vxpack) with the [card reader](../examples/packs/shanhai-dex/README.md#export-drawings-and-rebuild-packs). This example uses FFmpeg to arrange them into one row and jq to select fields. Set `V` to the CLI built from this source. Run from the repository root.

```sh
V=target/debug/voxlet
D=$(mktemp -d)
dex=examples/packs/shanhai-dex
cargo build --locked --manifest-path "$dex/extract/Cargo.toml" --target-dir target
target/debug/shanhai-cards "$dex/creatures/jiuwei/pack.vxpack" "$D" 0
ffmpeg -loglevel error -i "$D/0-%d.png" \
  -vf 'format=rgba,tile=4x1' -frames:v 1 "$D/sheet.png"
"$V" entity query "$D/sheet.png" --request '{"op":"sprite_plan"}' \
  | jq '{grid_candidates,grid,clips,cells}'

# The selected four drawings occupy four cells. Choose 100 ms per frame for a preview.
"$V" entity query "$D/sheet.png" \
  --request '{"op":"sprite_plan","options":{"grid":[4,1],"frame_ms":100}}' > "$D/plan.json"
jq '{source_id,cells,clips,region_options}' "$D/plan.json"
```

For the quick preview, pass the reviewed ranges to the normal sprite pipeline. The range syntax uses inclusive ends. This example chooses an idle loop with four frames. The importer normalizes sprite sizes. Its union crop uses an alpha threshold of 128, so a faint halo can be clipped and an entirely translucent sheet below this threshold can become blank. Use the confirmed regions path below to retain every nonzero-alpha pixel.

```sh
"$V" dissect-sprite "$D/sheet.png" --grid "$(jq -r '.grid|join("x")' "$D/plan.json")" \
  --clips "$(jq -er '.clips' "$D/plan.json")" --fps 10 --align union --bg-tolerance 0 \
  --id idle --out-vxc "$D/idle.vxc"
"$V" check "$D/idle.vxc" --json
"$V" render-qa "$D/idle.vxc" --out "$D/qa" --sprite-qa
```

Inspect the rendered images before shipping. For an editable source that keeps every cell and its margins, review the single drawing assignment and replace the example identity and license with the source's actual values. The following uses the [MIT license of the example](../examples/packs/shanhai-dex/NOTICE.md).

```sh
jq -e '.region_options | select(. != null) | .confirm.entity_id="idle" |
  .confirm.license="MIT" | {op:"regions",options:.}' "$D/plan.json" > "$D/review.json"
"$V" entity query "$D/sheet.png" --request "$D/review.json" \
  | jq -e '.candidate' > "$D/entity.json"
"$V" entity build "$D/entity.json" --out "$D/edited"
```

The confirmation checks the sheet's `source_id`, ownership and decoded pixels. Recompute the plan after changing the image, grid or grouping. Retain the original sheet, plan and reviewed request with the editable document. The source ID uses the original RGBA bytes, including hidden RGB under zero alpha. The editable drawing normalizes those invisible colors to transparent black. The quick `--clips` import alone cannot check the source identity.

## Interpret the evidence

- `grid_candidates` lists valid column and row counts independently. Each strip must have ink and each internal cut must touch a transparent scanline. The finest regular split is a proposal. Detached parts can create false gutters and touching frames can hide them. Override with `grid:[columns,rows]`, including `[1,1]` for a still.
- Cells run left to right, then top to bottom. A row start or a gap separates clip candidates. A single column runs continuously until a gap. Empty cells keep their index, have a null silhouette and are skipped in `clips`. Empty sheets have no clips or editable proposal. There is no inference of animation names, frame rate or body parts.
- Cell `rect` is in sheet pixels. Silhouette `bounds` is in local pixels. Both are `[x,y,width,height]` from the top left. `top` is the center of the upper bounds edge. `bottom` is the lower edge of the last occupied row, horizontally centered between its outermost supports and rounded down. Check `bottom_spans` and `touches_bottom` before using it as a baseline. A point between supports may lie in a gap. Detached particles, shadows or cropping can also move this estimate.
- Set `include_runs:true` for nonzero-alpha intervals `[row,left,rightExclusive]` preserving holes. The geometry includes partially transparent pixels. `group:"rgba"` separates differently colored regions for tracking while keeping these silhouette spans independent of color.
- Set `seed:[x,y]` to follow a visible first-cell pixel in cell coordinates. The whole region must have a unique exact translation between successive cells. `track.lost_at` records the first zero-based cell with insufficient evidence. The track stops there and the tool withholds `region_options`. For a successful track the assignment uses the pixel's top-left corner as the pivot of a separate layer.
- Multi-cell sheets need explicit `frame_ms` for `region_options`. The proposal preserves all cells in a single non-looping `sequence`, including blanks. Adjust `confirm.clip.edges_ms` for uneven timing before confirmation. The total duration must fit a 32-bit millisecond clock and reach 16 ms.

## Use from an agent

Pass the same request to `voxlet_entity_query` as `{"path":"sheet.png","request":{"op":"sprite_plan","options":{"frame_ms":100}}}`. For an initialized compiler-enabled web module, a two-cell marker example needs no files.

```ts
const clear = '00000000'
const ink = '0d46e0ff'
const pixels = {
  size: [8, 4] as [number, number],
  rgba_hex: clear.repeat(9) + ink + clear.repeat(4) + ink + clear.repeat(17),
}
const { result } = authorEntity(module, {
  op: 'sprite_plan', ...pixels, options: { frame_ms: 100, seed: [1, 1] },
})
// Expected grid [2, 1] with points [[1, 1], [2, 1]].
console.log(result.grid, result.track, result.region_options)
```

After reviewing the proposal, use the same pixels with `op:"regions"` and the reviewed `options`. Only the subsequent confirmation produces a candidate document.

## Guide and repair a drawing

The native CLI and `voxlet_entity_edit` share `mode:"drawing"`. Use a working directory as `path`. Paths in the request stay under that directory. Use a new output directory for each candidate. Sheets, patches and masks must be static RGBA8 PNGs, untagged or sRGB, with fixed cell dimensions. Masks use exact opaque white to select and opaque black to protect. The original stays in place.

In this example, `keys.png` contains two approved poses. Review the grid and cells, then reuse the `source_id` from `sprite_plan` for this exact image, grid and grouping. Use `group:"rgba"` on both requests if the plan used that grouping.

```sh
voxlet entity query keys.png --request '{"op":"sprite_plan","options":{"grid":[2,1]}}' > plan.json
jq '{source_id,grid,cells}' plan.json
jq '{mode:"drawing",sheet:"keys.png",grid,group,source_id,output:"strip",
     task:{kind:"guide",cells:[0,null,1]}}' plan.json > guide.json
voxlet entity edit . --request guide.json
```

`strip/guide.png` has a blank between the neighbors. Source cells and destination slots are zero-based. To disambiguate a limb on the first reference, optionally add `"marks":[{"slot":0,"mask":"sleeve.png","rgb":[255,0,220]}]` inside `task`. Use a color absent from the design. Marks retain alpha. Overlaps and marks on transparent pixels fail. Keep a clean strip for the actual repair.

Ask the artist or image tool for a single cell at the same scale. Save that drawing as `between.png` and its reviewed cell-sized mask as `allowed.png`. Use the clean strip as the new source. A full white mask is appropriate when the entire blank can change.

```sh
voxlet entity query strip/guide.png --request '{"op":"sprite_plan","options":{"grid":[3,1]}}' > strip.json
jq '{mode:"drawing",sheet:"strip/guide.png",grid,group,source_id,output:"fixed",
     task:{kind:"repair",cell:1,patch:"between.png",mask:"allowed.png"}}' strip.json > patch.json
voxlet entity edit . --request patch.json
```

`fixed/sheet.png` takes exact RGBA values only from selected pixels. Inspect `changed_pixels`, `ignored_outside_mask` and the result. A stale source ID, a wrong patch size or no change inside the mask fails before publication. For a single occurrence of a repeated drawing, first lay out separate cells for the occurrences. Rerun `sprite_plan` before confirming the candidate as an editable project. Never carry the previous region numbers into a changed sheet.

## Share selected drawings

This path takes final drawings directly. It requires no scene compilation or GPU. For a rendered world, use [video or frame export](ANIMATION.md) from its pinned scene instead. Review which visible cells, clip names, anchors and events can leave the project.

```sh
voxlet entity query fixed/sheet.png --request '{"op":"sprite_plan","options":{"grid":[3,1]}}' > final.json
jq '{mode:"drawing",sheet:"fixed/sheet.png",source_id,grid,group,output:"delivery",
     task:{kind:"share",clips:[
       {action:"gesture",cells:[0,1,2,0],edges_ms:[0,120,160,280,400],looped:true,
        events:[{name:"touch",time_ms:160}]},
       {action:"rest",cells:[0],edges_ms:[0,300]}
     ]}}' final.json > share.json
voxlet entity edit . --request share.json
```

- Give someone **`delivery/index.html` alone** for offline playback in a browser. The player embeds the PNG and timeline, supports clip selection, pause and restart, and respects reduced motion on initial load. Events are metadata for a consumer. The player does not send messages or run event handlers from the manifest.
- For another renderer, give **`atlas.png` and `animation.json`** together. Version 1 uses top-left row-major cells with `grid:[columns,rows]` and `cell_size:[width,height]`. The atlas includes each requested source index once. Clip indices are remapped into the new atlas. Padding and fully transparent pixels contain zero RGBA. Semitransparent pixels retain their values.
- `edges_ms` gives one start per occurrence beginning at zero, followed by the exclusive end. Times increase strictly. A one-shot holds the final pose. A loop wraps at its end. Event times are relative to the clip and must precede the end. Optional `anchors` map a public name to one cell-local `[x,y]` per occurrence, in pixels from the top left.
- For contact review, add the fields below to a three-pose clip, using **actual** measurements. `first` and `last` are inclusive occurrence indices. `travel_px` describes cumulative cell-origin travel relative to the ground for each pose in the contact interval. Omit it for a fixed origin. The reply includes Euclidean `drift_px` from the first planted point, here `[0,3]`. Contact intervals and travel stay out of the files. The measurement depends on the supplied labels. Inspect the [actual motion](../skills/voxlet-visual-qa/SKILL.md#review-drawn-action).

```json
{"anchors":{"sole":[[12,30],[7,30],[9,24]]},
 "contacts":[{"anchor":"sole","first":0,"last":1,"travel_px":[[0,0],[8,0]]}]}
```
