# Plan a sprite sheet before import

`sprite_plan` reads an RGBA sheet without writing a project. It proposes cuts, visible supports and an optional point track. A caller can review the evidence, change the grid, labels or timing, and use the existing [regions confirmation](AUTHORING.md#turning-a-drawing-into-editable-parts) to obtain editable pixels.

## Try it with VoxBot

The four [MIT VoxBot views](../examples/packs/voxbot-turntable/NOTICE.md) are separate PNGs. This example uses FFmpeg to arrange them into one row and jq to select fields. Set `V` to the CLI built from this source. Run from the repository root.

```sh
V=target/debug/voxlet
D=$(mktemp -d)
ffmpeg -loglevel error -i 'examples/packs/voxbot-turntable/cards/voxbot_dir4_f%d.png' \
  -vf 'format=rgba,tile=4x1' -frames:v 1 "$D/sheet.png"
"$V" entity query "$D/sheet.png" --request '{"op":"sprite_plan"}' \
  | jq '{grid_candidates,grid,clips,cells}'

# The original pack establishes four cells. Choose 100 ms per view for a preview.
"$V" entity query "$D/sheet.png" \
  --request '{"op":"sprite_plan","options":{"grid":[4,1],"frame_ms":100}}' > "$D/plan.json"
jq '{source_id,cells,clips,region_options}' "$D/plan.json"
```

For the quick preview, pass the reviewed ranges to the normal sprite pipeline. The range syntax uses inclusive ends. This example chooses a looping turn through four views. The importer normalizes sprite sizes. Its union crop uses an alpha threshold of 128, so a faint halo can be clipped and an entirely translucent sheet below this threshold can become blank. Use the confirmed regions path below to retain every nonzero-alpha pixel.

```sh
"$V" dissect-sprite "$D/sheet.png" --grid "$(jq -r '.grid|join("x")' "$D/plan.json")" \
  --clips "$(jq -er '.clips' "$D/plan.json")" --fps 10 --align union --bg-tolerance 0 \
  --id turn --out-vxc "$D/turn.vxc"
"$V" check "$D/turn.vxc" --json
"$V" render-qa "$D/turn.vxc" --out "$D/qa" --sprite-qa
```

Inspect the rendered images before shipping. For an editable source that keeps every cell and its margins, review the single drawing assignment and replace the example identity and license with the source's actual values. The following applies to VoxBot.

```sh
jq -e '.region_options | select(. != null) | .confirm.entity_id="turn" |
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
