# Particle Rig Recipes (`--recipe`)

Start with one straight RGBA8 `source.png` and a JSON file that describes part contours, controls and motion. `python3 scripts/authoring/rig` compiles both into a native `.vxrig`. It needs Python 3.9+, `numpy`, `Pillow`, `scipy` and the `voxlet` CLI. For a project with existing layers, omit `parts` to reuse `manifest.json` and `parts/*.png`.

## Quick Start

In the same shell, first run the [64 × 64 example](./PARTICLE_RIG.md#3-minimal-runnable-example) to create the artwork and define `$TMP` and `$VOXLET`. Save the following as `"$TMP/recipe.json"`. The two polygons supply the part boundaries, so this build reads only `source.png` from the assets directory.

```json
{
  "version": 1,
  "size": [64, 64],
  "local": [16, 4, 32, 48],
  "step": 1,
  "parts": [
    { "id": "body", "z": 1, "paths": ["M 16 20 L 48 20 L 48 52 L 16 52 Z"] },
    { "id": "crest", "z": 2, "paths": ["M 24 8 L 40 8 L 40 20 L 24 20 Z"] }
  ],
  "channels": { "crest_sway": [-1.0, 1.0], "cheek_blush": [0.0, 1.0] },
  "presets": { "breeze": { "crest_sway": 0.7, "cheek_blush": 0.6 } },
  "components": [
    { "type": "strand", "channel": "crest_sway", "box": [20, 4, 44, 24], "pivot": [32, 20], "angle": 0.25, "edge": 2, "falloff": [2, 12] },
    { "type": "blush", "channel": "cheek_blush", "label": "cheek_blush", "box": [20, 24, 44, 40], "color": [245, 120, 140], "parts": ["body"] }
  ]
}
```

```bash
SAMPLE="$TMP/animated.vxrig"
python3 scripts/authoring/rig "$TMP/assets" --recipe "$TMP/recipe.json" --out "$SAMPLE" --voxlet "$VOXLET"
"$VOXLET" render-qa "$SAMPLE" --out "$TMP/animated-qa"
printf '%s\n' \
  '{"op":"describe"}' \
  '{"op":"pose","weights":{"breeze":1.0},"transition":0.0}' \
  '{"op":"step","dt":0.0333333,"frame":"breeze.png"}' \
  | "$VOXLET" rig-live "$SAMPLE" --out "$TMP/frames"
```

## Authoring a New Character

1. Place the character artwork at `ASSET_DIR/source.png` and keep both `source.png` and your verified `parts` annotations as the stable base before authoring motion.
2. Annotate `parts` first, compile a static or minimal `.vxrig`, and inspect part boundaries and ownership before adding deformation.
3. Add drivable components (`pose`, `strand`, `cloth`, `look`, `brow`, `blink`, `mouth`, `blush`) one at a time with their channels, presets, and springs.
4. Render QA views and animated frames (`render-qa` and `rig-live`) after each addition to check for seams, clipping, or folds.

### Check the assigned parts

The neutral render shows the artwork even when a contour gives a stray lock of hair to the face. Run the inspector on the compiled asset to see which part actually owns each source pixel.

```bash
python3 scripts/authoring/rig/inspect_parts.py "$SAMPLE" "$TMP/ownership" --voxlet "$VOXLET"
printf '%s\n' '{"op":"locate","xy":[32,13]}' | "$VOXLET" rig-live "$SAMPLE"
```

Use a new or empty output directory. The inspector validates the rig with `voxlet check` and reads its packed ownership map. It works with layered and recipe builds and requires only NumPy and Pillow in addition to the CLI.

- `ownership.png` uses a unique solid color for each nonzero part index. Background pixels stay transparent. Colors identify indices within the current rig.
- `parts.json` lists the part ID, index, RGB color, pixel count and half-open bounding box for each part. A part without pixels has a null box.
- `locate` in the example checks which sources contribute at the given screen coordinate. At rest, the point belongs to `crest`. During a pose, the result can include several contributors and an overlay.

Correct wrongly assigned pixels in the source contours or masks. Recompile to a new output and inspect the result. For a local occlusion that must keep the existing part assignments, use the `blink` component's `protect_paths` or `erase_paths`.

After `inspect_parts.py`, run the generic [rig quality check](./PARTICLE_RIG_QUALITY.md) on the compiled asset without `--profile`.

```bash
python3 scripts/authoring/rig/inspect_quality.py INPUT.vxrig NEW_DIR --play PLAY.jsonl --sweep
```

For any rig, pass `--landmarks FILE` to check ownership against independently verified points. Image edges alone can only suggest where to inspect. Add `--profile portrait-v1` when the rig uses the shared portrait controls.

## Top-Level Keys

Every recipe root is a UTF-8 JSON object (max 16 MiB). Unknown keys, duplicate keys, non-finite numbers, booleans passed as numbers, external file references, executable code, and raw binary `fields` or `overlays` fail validation.

| Key | Req | Type | Default | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `version` | Yes | int | — | Strict integer `1` |
| `size` | Yes | `[int, int]` | — | `[W, H]` matching `source.png`, `1..=8192`, `W * H <= 16777216` |
| `sha256` | No | string | None | 64-char hex SHA-256 of `source.png` raw bytes |
| `local` | No | `[int, int, int, int]` | `[0, 0, W, H]` | `[x, y, w, h]` inside canvas, `w >= 1`, `h >= 1` |
| `step` | No | int | `3` | Grid stride in `1..=8192` |
| `parts` | No | array | Omit | Non-empty when present (omitting reads `manifest.json` + `parts/*.png`) |
| `channels` | No | object | `{}` | Map of non-empty name (no leading `$`) to finite `f32` `[lo, hi]`, `lo < hi`, `lo <= 0 <= hi` |
| `presets` | No | object | `{}` | Map of name to `{ channel: value }` within channel `[lo, hi]` |
| `visemes` | No | object | `{}` | Map of name to `{ channel: value }` within channel `[lo, hi]` |
| `springs` | No | array | `[]` | List of spring objects (max 4096) |
| `components` | No | array | `[]` | List of flat component objects with `"type"` |
| `expression_profile` | No | string | Omit | `"portrait-v1"` only (authoring-time contract, omitted from `.vxrig`). Conflicts fail validation without rewriting values. See [rig quality checks](./PARTICLE_RIG_QUALITY.md) |

## Coordinates, `local`, `box`, and Budgets

Origin `(0, 0)` is top-left with `+x` right and `+y` down. `local` uses `[x, y, w, h]`. Component `box` parameters use half-open global integer bounds `[x0, y0, x1, y1]` (`x0 < x1`, `y0 < y1`). Outer fields (`local=false`) fit inside `[0, 0, W, H]`, while inner fields (`local=true`) and all overlays fit inside `[lx, ly, lx + lw, ly + lh]`. Grid dimensions are `ceil((W - 1) / step) + 1` by `ceil((H - 1) / step) + 1` (using `lw` and `lh` for inner fields).

Total `.vxrig` size caps at 512 MiB, with max 65535 parts (`u16` owner, `0` reserved for `""`), 4096 channels, 4096 fields, and 4096 overlays. Each field or overlay takes 1 to 3 axes of at least 2 strictly increasing `f32` knots spanning `[lo, hi]` and including `0.0`, max 4096 combined axis samples, and max `268435456` evaluated pixels per overlay. Field displacements quantize to `i16` at `1/256` px (`[-128.0, 127.99609375]`), overlays require premultiplied RGBA (`RGB <= A`), and all-zero inputs must produce exact zero displacement or full transparency. Dead axes (zero quantized change) and unreferenced channels fail compilation. The compiler warns on the first fold per field among combinations of neutral values and axis endpoints, including transparent regions. Verify intermediate poses and overlapping fields in playback.

## Inline `parts` Partitioning

Providing `parts` partitions `ASSET_DIR/source.png` in memory without reading `manifest.json` or `parts/*.png`. Both entrypoints require a straight RGBA8 `source.png`, verify `size` and optional `sha256`, and zero RGB on `alpha == 0`.

| Field | Req | Type | Default | Constraints |
| :--- | :--- | :--- | :--- | :--- |
| `id` | Yes | string | — | Unique non-empty part name |
| `z` | Yes | float | — | Finite float depth |
| `paths` | Yes | `string[]` | — | Non-empty list of uppercase `M`/`L`/`Q`/`C`/`Z` SVG paths (max 4096/part) |
| `holes` | No | `string[]` | None | Optional cutout SVG paths (same syntax) |
| `filter` | No | object | None | Integer closed-interval AND of `r`/`g`/`b`/`a` (`0..=255`) and `br`/`rg`/`rb`/`bg` (`-255..=255`) `*_min`/`*_max` |
| `grow_px` | No | int | `0` | Euclidean dilation radius in `0..=256` |
| `seed` | No | bool | `true` | Whether this part's pixels can act as fallback seeds |

SVG paths allow max 65536 tokens, 131072 expanded points, `abs(coord) <= 1e6`, and flatten `Q`/`C` at 0.1 px tolerance (capped at 256/512 steps). Polygon scanlines test integer pixel centers `(x, y)` with both horizontal span ends included (`x_left <= x <= x_right`) and the vertical bottom bound excluded (`y_top <= y < y_bottom`). Because both horizontal ends are included, equal-`z` parts sharing an integer vertical edge claim that column on both sides and fail on visible pixels. Place shared vertical seams at half-pixel coordinates such as `31.5` so each integer center falls on one side.

Each part unions `paths`, subtracts `holes`, applies `filter`, dilates by `grow_px`, and then intersects `alpha > 0`. Transparent pixels already have RGB zeroed before `filter` runs, so include `"a_min": 1` in `filter` when color filtering should use only visible pixels as `grow_px` seeds. Parts sort ascending by `(z, id)` where higher `z` overwrites lower `z`, and equal `z` overlap on `alpha > 0` fails. Uncovered foreground pixels assign to the nearest `seed=true` pixel (at least one must exist if uncovered pixels remain), and every part must own at least one visible pixel.

## Controls and Springs

`Driver::set` resolves targets in fixed order — zero all channels, sum `weights` over `presets` (normalizing by `1 / sum` when `sum > 1.0`, clamping to `[lo, hi]`), apply `viseme` scaled by `amount` (`0.0..=1.0`), then apply explicit `controls` (overriding presets, visemes, and additive spring deltas). `transition` (`0.0..=1e6`) smoothstep-interpolates in `Driver::step(dt)` (`0 < dt <= 60.0`) continuously if interrupted. `blink_l` and `blink_r` are the only global special channel names, used exclusively by `Driver::set_blink(v)` (`0.0..=1.0`) as a temporary non-destructive override that `Driver::set` resets to `0.0`. Any custom channel can be driven directly through explicit `controls`.

| Spring Field | Req | Type | Constraints |
| :--- | :--- | :--- | :--- |
| `channel` | Yes | string | Unique declared channel name |
| `omega` | Yes | float | Finite `f32 > 0` with finite `omega * omega` |
| `zeta` | Yes | float | Finite `f32 >= 0` with finite `2 * zeta * omega` |
| `terms` | Yes | array | Max 1024 objects with `source` (channel or `"$wind"`), `order` (`0`/`1`/`2`), `gain` (`f32`), optional `absolute` (bool, default `false`) |

`order: 2` is rejected when `source` is itself a spring channel. At runtime, spring outputs pass through `tanh` into `[-1.0, 1.0]`, add to pose controls, and clamp to `[lo, hi]` unless overridden by `controls`.

## Motion Reuse and Build Safety

Choose one of `--recipe` and `--motion`, or omit both to build a static rig. The builder rejects output symlinks and collisions with inputs, writes a temporary sibling file and runs `voxlet check`. It replaces the requested output atomically only after validation succeeds.

Keep the source image, recipe and completed rig together. A `.vxedit` file binds to the exact bytes of its `.vxrig`. To reuse compiled motion with matching layered assets, see [Export Motion for Reuse](./PARTICLE_RIG.md#export-motion-for-reuse).

## Components

### `pose`

Global head-turn (`yaw`, `pitch`, `roll`) and breathing (`breath`) fields. Coordinates are canvas pixels (`(0,0)` top-left, `+x` right, `+y` down, `+deg` clockwise). Does not read `parts`. Weights use vertical smoothsteps, 2D Gaussians, and box-edge guards.

| Group | Parameters (type & unit) | Default & constraints / direction |
| :--- | :--- | :--- |
| **Required** | `box` `[x0,y0,x1,y1]` int px, `pivot` `[x,y]` float px, `head_y`, `neck_y`, `foot_y` float px | Half-open non-empty `box` inside canvas (`bw=x1-x0`, `bh=y1-y0`), `0<=head_y<neck_y<foot_y<=H`, at least one of `yaw`/`pitch`/`roll`/`breath` required |
| **Channels & knots** | `yaw`, `pitch`, `roll`, `breath` str, `yaw_knots`, `pitch_knots`, `roll_knots`, `breath_knots` int | Channels omitted (each emits one global field), knots `[2,15]`, default `3` (`roll_knots` `5`) |
| **Body & face** | `body_y` float px, `body_pivot` `[x,y]` px, `face_center`, `face_radius`, `yaw_face_radius`, `pitch_face_radius` `[x,y]` px | `body_y` default `neck_y` (`[head_y,foot_y)`), `body_pivot` default `pivot`, `face_center` default `[pivot.x, head_y-0.15*max(head_y-y0,0)]`, radii `>0`, default `[max(0.18*bw,1), max(0.25*head_span,1)]` (yaw/pitch radii default to `face_radius`) |
| **Breath area** | `chest_center`, `chest_radius` `[x,y]` px, `breath_y` float px, `breath_box` box, `breath_top` `[y0,y1]` px | `chest_center` default `[pivot.x, neck_y+0.2*(foot_y-neck_y)]` (`y<foot_y`), `chest_radius` `>0`, default `[max(0.18*bw,1), max(0.30*torso_span,1)]`, `breath_y` `(body_y,foot_y]`, default `foot_y`, `breath_box` default `box`, `breath_top` (`y0<y1`) omitted |
| **Masks & guards** | `hair_band` obj, `exclude_plane` obj, `back_regions` list, `margin` `[l,t,r,b]` float px | `hair_band` `{inner_x>=0, outer_x>inner_x, end_y>start_y, weight in [0,1], start_y?=head_y}`, `exclude_plane` `{origin, normal!=0, half_width>0}` (keeps `+normal`, uses raw dot product without normalizing `normal`, pass unit `normal` for pixel `half_width`), `back_regions` `[{center, radius>0, yaw?=0, pitch?=0}]`, `margin` `>=0`, default `[0.06*bw,0.12*bh,0.06*bw,0.06*bh]` |
| **Motion gains** | `yaw_shift`, `yaw_parallax`, `yaw_body` px, `pitch_shift`, `pitch_up_shift`, `pitch_parallax`, `pitch_body` px, `roll_deg`, `roll_body_deg` deg, `roll_body_sway` px, `breath_lift`, `breath_torso`, `breath_head`, `breath_expand` px | Per unit channel, `yaw_*` `+` right (`0.01*bw`, `0.02*bw`, `0`), `pitch_*` `+` down (`0.008*bh`, `pitch_shift` for `v<=0`, `0.012*bh`, `0`), `roll_*_deg` `[-90,90]` (`5`, `0`), `roll_body_sway` `+` right (`0`), `breath_lift`/`torso`/`head` `+` up (`0.005*bh`, `0`, `0`), `breath_expand` `+` outward (`0.0025*bw`) |

When `pose.box` is inset (`y0 > 0`), `margin[1]` attenuates all motion near the top edge of `box` instead of guarding upward motion only. Default `margin` scales with box size, so small boxes receive narrow guards and may need explicit pixel widths. If edge folding is detected, widen `margin` or reduce motion gains.

```json
{
  "type": "pose",
  "box": [0, 0, 384, 312],
  "pivot": [192, 130],
  "head_y": 110,
  "neck_y": 150,
  "foot_y": 290,
  "yaw": "head_yaw",
  "breath": "breath"
}
```

### `strand`

Global displacement field for hanging or hinged secondary parts (arms, hair locks, ears, tails). Integrates a weighted velocity field over `steps` midpoint substeps. `M = max(W, H, 1)`.

| Group | Parameters (type & unit) | Default & constraints / direction |
| :--- | :--- | :--- |
| **Required** | `channel` str, `box` `[x0,y0,x1,y1]` int px, `pivot` `[x,y]` float px | Registered channel, half-open global `box`, finite `pivot`, at least one of `angle` or `shift` non-zero |
| **Primary motion** | `knots` int, `angle` float rad, `shift` `[sx,sy]` px, `arc` float px, `asym` `[neg,pos]` float, `steps` int | `knots` `5` `[3,9]`, `angle` `0` `[-1.5,1.5]` (`+` clockwise), `shift` `[0,0]` `[-M,M]` (`+x` right, `+y` down), `arc` `0` `[-M,M]` (`+` down, scales by `v^2`), `asym` `[1,1]` `[0,2]`, `steps` `4` `[1,8]` |
| **Falloff & axis** | `falloff` `[r0,r1]` px, `power` float, `dir` `[dx,dy]` float, `width` `[half,fade]` px | `falloff` `[0,max(1,hypot(bw,bh))]` (`0<=r0<r1<=2*M`), `power` `1.0` `[0.25,4]`, `dir` omitted (radial) or non-zero vector (projected `max(0,dot)`), `width` requires `dir` (`half>=0`, `0<fade<=2*M`) |
| **Guards & protect** | `edge` float or `[l,t,r,b]` px, `protect` list of boxes, `protect_parts` list of str, `protect_edge` px, `planes` list, `top_guard` px | `edge` `min(16,M)` `[0,M]` (interior `box` sides only, `0` disables), `protect` `[]`, `protect_parts` omitted (2 px inner buffer), `protect_edge` `min(20,M)` `[1,M]`, `planes` `[[px,py,nx,ny,fade]]` (`normal!=0`, `fade` `[1,2*M]`, keeps `-normal`), `top_guard` `0` `[0,M]` |
| **Lift channel** | `lift_channel` str, `lift_knots` int, `lift_angle` rad, `lift_shift` `[lx,ly]` px | Optional second channel (`!=channel`), `lift_*` rejected without `lift_channel`, defaults `5` `[3,9]`, `0` `[-1.5,1.5]`, `[0,0]` `[-M,M]` (requires non-zero `lift_angle` or `lift_shift`) |

`strand.top_guard` is measured relative to the canvas top and fades upward velocity from `y = 4` to `y = 4 + top_guard` regardless of `box[1]`. On small canvases or boxes, `edge` (`min(16,M)`) and `protect_edge` (`min(20,M)`) may need smaller values to preserve motion. If edge folding is detected, increase `edge`, `protect_edge`, or `falloff` span, or reduce `angle`, `shift`, or `arc`.

```json
{
  "type": "strand",
  "channel": "arm_sway",
  "box": [40, 110, 150, 240],
  "pivot": [135, 140],
  "angle": 0.2
}
```

### `cloth`

Global displacement field for garments and flexible attachments, masked by owner `parts` and optional `exclude` parts.

| Group | Parameters (type & unit) | Default & constraints / direction |
| :--- | :--- | :--- |
| **Required** | `channel` str, `box` `[x0,y0,x1,y1]` int px, `parts` list of str, `pivot` `[x,y]` float px | Registered channel, half-open global `box`, non-empty valid `parts`, finite `pivot`, at least one of `shift`, `lift`, `angle`, `flare` non-zero |
| **Mask & exclude** | `knots` int, `mask_dilate`, `mask_blur` px, `mask_gain` float, `exclude` list of str, `exclude_dilate`, `exclude_fade` px | `knots` `3` (`[3,4096]`, `<=4096` after inserting `0`), `mask_dilate` `10` (`>=0`), `mask_blur` `22` (`>=0`), `mask_gain` `1.45` `[0,5]` (`0` disables `tanh`), `exclude` `[]`, `exclude_dilate` `1` (`>=0`), `exclude_fade` `max(24, mask_blur*1.5)` (`>=0`) |
| **Pinning & fades** | `pin_mode` str, `pin_y`, `pin_span` px, `pin_power` float, `edge_fade` px, `top_fade`, `bottom_fade` `[y0,y1]` px | `pin_mode` `"y"` (`"y"`, `"radial"`, `"none"`), `pin_y` `pivot.y`, `pin_span` `>=1e-3`, default `max(1,y1-pin_y)` (`"y"`) or `max(1,0.5*hypot(bw,bh))` (`"radial"`), `pin_power` `1.4` (`>=1e-3`), `edge_fade` `36` (`>=0`, interior `box` sides), `top_fade`/`bottom_fade` omitted (`y0!=y1`) |
| **Motion** | `shift` `[sx,sy]` px, `lift` px, `angle` deg, `flare` ratio | Per unit channel, `shift` `[0,0]` (`+x` right, `+y` down), `lift` `0` (`+` up, scaled by `abs(v)`), `angle` `0` `[-45,45]` (`+` clockwise), `flare` `0` `[-0.5,0.5]` (`+` outward from `pivot.x`, scaled by `abs(v)`) |

With `D = max(W, H)`, dilation radii are capped at `D`, blur at `max(1, D/2)` and exclusion fade at `2D`. Defaults are clamped to these bounds. Choose smaller margins and blur radii for compact sprites. If edge folding is detected, widen `edge_fade`, `mask_blur`, `exclude_fade`, or `pin_span`, or reduce `shift`, `lift`, `angle`, or `flare`.

```json
{
  "type": "cloth",
  "channel": "skirt_sway",
  "box": [96, 170, 288, 300],
  "parts": ["skirt"],
  "exclude": ["wheel_l", "wheel_r"],
  "pivot": [192, 180],
  "angle": 6.0,
  "lift": 3.0
}
```

### `look`

Local displacement field for one eye (`box` inside `local`, at least `8x8` px, `(0, 0)` top-left, `+x` right, `+y` down). Provide at least one of `gaze_x`, `gaze_y`, or `lid` with distinct channel names. Gaze parameters are required when `gaze_x` or `gaze_y` is set and forbidden otherwise. Lid parameters are required when `lid` is set and forbidden otherwise.

| Parameter | Req | Type / Units | Default | Limits & Behavior |
| :--- | :--- | :--- | :--- | :--- |
| `box` | Yes | `[x0, y0, x1, y1]` int px | — | Half-open ROI in `local`, at least `8x8` px |
| `allow` | Yes | `string[]` (parts) | — | Non-empty deformable parts, outer border `max(1, min(2, min(w, h) // 8))` px stays fixed |
| `gaze_x`, `gaze_y`, `lid` | >=1 | string (channel) | None | Distinct channels. `+gaze_x` moves right (`+x`), `+gaze_y` moves down (`+y`), `+lid` squints (upper `+y`, lower `-y`), `-lid` widens. `lid` channel range must lie within `[-1, 1]` |
| `inner_wall` | No | `[x, dir]` px, int | None | Hard protected wall where `dir` is `-1` (protects `<= x`) or `1` (protects `>= x`). With `lid`, place `x` on the inner side of `lower_curve` peak |
| `samples` | No | int | `5` | Knots per axis in `[3, 9]` including `0`, zero input produces zero warp |
| `interior` | Gaze | `string[]` (parts) | — | Non-empty movable eye parts (holes filled), must contain allowed pixels in `box` |
| `iris_center` | Gaze | `[x, y]` float px | — | Strictly inside `box` (`x0 < x < x1 - 1`, `y0 < y < y1 - 1`) |
| `plateau_radii` | Gaze | `[rx, ry]` float px | — | Inner weight `1` ellipse radii, each `>= 1e-3` |
| `zero_radii` | Gaze | `[rx, ry]` float px | — | Outer weight `0` ellipse radii, strictly greater than `plateau_radii` |
| `gaze_amp` | Gaze | `[ax, ay]` or float px | — | Two active gaze axes require `[ax, ay]` with each `>= 1e-3`. One active axis accepts a float `>= 1e-3` or `[ax, ay]` with `0` on the omitted axis |
| `plateau_center` | No | `[x, y]` float px | `iris_center` | Inner plateau center, strictly inside `box` |
| `gaze_steps` | No | int | `4` | Integration steps in `[1, 12]` |
| `mask_ramp` | No | float px | `21.0` | Protected-edge fade width, `>= 1.0` |
| `mask_aniso_y` | No | float | `1.25` | Vertical distance weight in `[0.2, 5.0]` |
| `upper_curve`, `lower_curve` | Lid | `[[x, y], [x, y], [x, y]]` px | — | `[outer, peak, inner]` ordered outer to inner for the same eye, with `peak.x` strictly between ends and `lower_peak.y - upper_peak.y >= 4.0` |
| `upper_span` | No | `[x_lo, x_pk, x_hi]` px | from `upper_curve` | Horizontal lid span with `x_lo < x_pk < x_hi` |
| `lid_amp` | No | `[uc, uo, lc, lo]` px | `[12, 6, 4, 1.5]` | Upper and lower close/open amplitudes, each `>= 0` |

```json
{
  "type": "look",
  "box": [220, 260, 380, 390],
  "allow": ["eye_r_iris", "eye_r_sclera", "face_skin"],
  "gaze_x": "gaze_x",
  "gaze_y": "gaze_y",
  "interior": ["eye_r_iris", "eye_r_sclera"],
  "iris_center": [300, 325],
  "plateau_radii": [26, 30],
  "zero_radii": [58, 52],
  "gaze_amp": [14, 10]
}
```

### `brow`

Local displacement field for one eyebrow (`box` inside `local`, at least `4x4` px). Sampled with `knots` per axis including `0` (zero input produces zero warp). Positive `channel` lifts up (`-y`). When `tilt_channel` is set, positive values raise the inner end (`-y`) and lower the outer end (`+y`). When `tilt_channel` is omitted, `channel` drives lift only and setting `tilt` or `angle` fails validation. Angles are in **degrees** (`deg`). Targets Jacobian determinant bounds `[0.36, 1.72]` with fallback `[0.34, 1.75]` for the pre-compile scene, using four-corner checks on this unquantized field alone at its sampled knots. Rounding displacements to `i16` during packing can slightly shift the determinant, and blending with other fields can change it further.

| Parameter | Req | Type / Units | Default | Limits & Behavior |
| :--- | :--- | :--- | :--- | :--- |
| `channel` | Yes | string (channel) | — | Lift channel |
| `tilt_channel` | No | string (channel) | None | Optional tilt/furrow channel, must be distinct from `channel` when set |
| `box` | Yes | `[x0, y0, x1, y1]` int px | — | Half-open ROI in `local`, at least `4x4` px, must contain `part` pixels |
| `part` | Yes | string (part) | — | Eyebrow part name |
| `inner` | With `tilt_channel` | int | — | Direction toward nose, `-1` (`-x`, nose on left) or `1` (`+x`, nose on right), validated if provided without `tilt_channel` |
| `skin` | No | string (part) | None | Optional skin part distinct from `part` |
| `center` | No | `[x, y]` float px | `part` centroid | Pivot inside `box` (`x0 <= x <= x1`, `y0 <= y <= y1`) |
| `lift` | No | float px | `8.0` | Lift amplitude in `[-40, 40]` px, must be non-zero |
| `tilt` | No | float px | `6.0` | Tilt amplitude in `[-40, 40]` px, requires `tilt_channel` if provided |
| `angle` | No | float **deg** | `8.0` | Rotation in `[-30, 30]` deg, requires `tilt_channel` if provided. With `tilt_channel`, at least one of `tilt` or `angle` must be non-zero |
| `pad` | No | float px | `18.0` | Brow falloff width in `[1, 80]` px |
| `protect` | No | float px | `8.0` | Adjacent-part protection fade in `[0, 40]` px, `0` disables forbidden-part fade |
| `knots` | No | int | `5` | Knots per axis in `[3, 11]` |

```json
{
  "type": "brow",
  "channel": "brow_r_lift",
  "tilt_channel": "brow_r_tilt",
  "box": [230, 210, 370, 275],
  "part": "brow_r",
  "skin": "face_skin",
  "inner": 1
}
```

### `mouth`

Premultiplied RGBA overlay for mouth shapes (`box` inside `local`). `open` is required, while `round` and `smile` are optional. All enabled channels must be distinct and match their declared range rules (`open` and `round` use `[0, hi]` with `hi > 0`, `smile` uses `[lo, hi]` with `lo < 0 < hi`). Positive `open` opens downward (`+y`), positive `round` puckers and rounds, positive `smile` widens and lifts corners (`-y`), and negative `smile` drops corners (`+y`). Enabled channels are normalized by their bounds and default to scaled fixed knot grids (10 for `open`, 8 for `round`, 11 for `smile`), overridable per enabled axis via `samples`. Output is transparent (`None`) when `max(op, abs(sm), 0.5 * rd) < 1e-6`.

| Parameter | Req | Type / Units | Default | Limits & Behavior |
| :--- | :--- | :--- | :--- | :--- |
| `label` | Yes | string | — | Non-empty non-whitespace overlay label |
| `box` | Yes | `[x0, y0, x1, y1]` int px | — | Half-open ROI in `local` |
| `open` | Yes | string (channel) | — | Required opening channel with range `[0, hi]` (`hi > 0`) |
| `round` | No | string (channel) | None | Optional rounding channel with range `[0, hi]` (`hi > 0`) |
| `smile` | No | string (channel) | None | Optional smile/frown channel with range `[lo, hi]` (`lo < 0 < hi`) |
| `samples` | No | object | fixed knots | One count or one explicit array of normalized positions per enabled axis. See below. |
| `center` | Yes | `[x, y]` float px | — | Neutral mouth center |
| `width` | Yes | float px | — | Closed mouth width, `>= 2.0` |
| `max_open` | Yes | float px | — | Maximum vertical opening, `>= 1.0` |
| `open_width` | No | float px | `1.25 * width` | Open mouth width, `>= 2.0` |
| `round_width` | No | float px | `0.78 * open_width` | Rounded mouth width, `>= 2.0` |
| `round_open` | No | float px | `1.15 * max_open` | Rounded vertical opening, `>= 1.0` |
| `smile_expand` | No | float px | `0.35 * open_width` | Positive smile width expansion, `>= 0.0` |
| `curve` | No | float px | `0.0` | Neutral corner curve in `[-max_open, max_open]`, positive lifts corners |
| `smile_curve` | No | float px | `0.25 * open_width` | Smile corner bend amplitude, `>= 0.0` |
| `line_width` | No | float px | `2.2` | Lip outline width, `>= 0.5` |
| `cover` | No | `[rx, ry]` float px | `[0.62 * w + lw, 0.24 * mo + lw]` | Skin cover ellipse radii, each `>= 1.0` |
| `cover_feather` | No | float px | `4.5` | Outer feather width for skin cover, `>= 0.0` |
| `teeth` | No | float | `0.55` | Upper teeth opacity in `[0, 1]`, `0` hides teeth (rises with `open` and `+smile`, fades with `round`) |
| `tongue_height` | No | float | `0.48` | Tongue height ratio in `[0.1, 0.85]` |
| `upper_lift` | No | float | `0.32` | Upper lip arch as a fraction of the opening in `[0, 1]`. Use smaller values for a flatter line during speech. |
| `round_tongue_height` | No | float | Relative to `tongue_height` | Tongue height at maximum rounding in `[0.1, 0.85]`. Requires `round`. |
| `skin_parts`, `protect_parts` | No | `string[]` (parts) | None | Non-empty part lists. `skin_parts` restricts skin sampling and overlay, `protect_parts` excludes parts |
| `skin_color` | No | `[r, g, b]` `[0, 255]` | auto-inferred | Inferred from bright opaque pixels in `box` ring `r_cov` in `[1.2, 2.4]` (fallback `>= 1.05`, then alpha `>= 200`), errors if none |
| `line_color`, `cavity_color`, `tongue_color`, `teeth_color` | No | `[r, g, b]` `[0, 255]` | auto-derived | `line_color` uses dark 20% median in `r_cov <= 1.05` (or `0.45 * skin_color`), others derive from `line_color` and `skin_color` |

Choose fewer samples to make the asset smaller, or place additional samples near the expressions and speech shapes used most often. The product of the sample counts must stay at or below 4096. The overlay pixel budget also applies.

For example, `"samples": {"open": [0, 0.06, 0.15, 0.35, 0.65, 1], "round": 6, "smile": 9}` yields 324 combinations. Specify at least two samples per axis. A signed `smile` count must be odd and at least three. Explicit lists must be strictly increasing and contain zero and both endpoints. Use `[0, 1]` for `open` and `round`, and `[-1, 1]` for `smile`. The compiler scales these positions to the actual channel bounds.

```json
{
  "type": "mouth",
  "label": "mouth",
  "box": [330, 415, 470, 510],
  "open": "mouth_open",
  "round": "mouth_round",
  "smile": "mouth_smile",
  "center": [400, 452],
  "width": 52,
  "open_width": 66,
  "max_open": 44,
  "teeth": 0.45
}
```

### `blush`

Soft elliptical premultiplied RGBA overlay (`box` inside `local`, at least `3x3` px). `channel` must have `lo >= 0` and `hi > 0`. Values are normalized by `hi`, and values `<= 0` output `None`. Output is multiplied by source alpha and faded over `max(1, min(w, h) * 0.03)` px at `box` edges. Raises an error if peak output has no visible pixels. Angles are in **degrees** (`deg`).

| Parameter | Req | Type / Units | Default | Limits & Behavior |
| :--- | :--- | :--- | :--- | :--- |
| `channel` | Yes | string (channel) | — | Non-negative channel with `hi > 0` |
| `box` | Yes | `[x0, y0, x1, y1]` int px | — | Half-open ROI in `local`, at least `3x3` px |
| `color` | Yes | `[r, g, b]` `[0, 255]` | — | Blush RGB color |
| `center` | No | `[x, y]` float px | `box` center | Ellipse center |
| `radius` | No | `[rx, ry]` float px | `[0.45 * w, 0.4 * h]` | Ellipse radii, each `> 0` |
| `angle` | No | float **deg** | `0.0` | Clockwise rotation in `[-180, 180]` deg |
| `label` | No | string | `"blush"` | Non-empty overlay label |
| `alpha` | No | float | `0.42` | Peak alpha at `hi` in `(0, 1]` |
| `power` | No | float | `1.6` | Radial falloff exponent in `[0.25, 6.0]` |
| `samples` | No | int | `4` | Knots in `[2, 16]` |
| `parts` | No | `string[]` (parts) | None | Non-empty allowlist of part names |
| `exclude` | No | `string[]` (parts) | `[]` | Denylist of part names, may be empty |

```json
{
  "type": "blush",
  "channel": "blush",
  "box": [220, 355, 345, 430],
  "color": [242, 132, 142],
  "angle": -6,
  "parts": ["face_skin"]
}
```

### `blink`

Generates a local pre-multiplied RGBA overlay for one eye's blink and optional smile-eye occlusion. Register one `blink` component per eye. At `channel = 0` the overlay is fully transparent, and as `channel` reaches its upper bound, reconstructed skin covers the open eye while the upper lash, optional crease, lower rim, and optional wings animate to the closed seam.

All coordinates use global source-image pixels with `(0, 0)` at the top-left, `+x` right, and `+y` down. `box` is a half-open integer rectangle `[x0, y0, x1, y1]` inside `local` and the canvas, padded by 10–15 px around the eye, lash, crease, and wings.

#### Identity, Channels, and Region

- `label` (required, non-empty string) descriptive overlay name.
- `channel` (required, string) blink channel in `channels` with `[0, positive]` range (`0` open, upper bound closed).
- `joy_channel` (optional, string) distinct `[0, positive]` channel for smile-eye blending.
- `box` (required, `[x0, y0, x1, y1]` int px) overlay bounds inside `local`.

#### Masks and Path Overrides

- `eye_parts` (required, non-empty `string[]`) parts for this eye (must overlap `box`).
- `skin_parts` (required, non-empty `string[]`) surrounding clean skin parts sampled for harmonic skin reconstruction.
- `protect_parts` (optional, `string[]`, default `[]`) foreground parts such as bangs or brows kept in front of the eyelid.
- `protect_paths` (optional, non-empty `string[]`) foreground masks in absolute source-image `parts.paths` syntax that must intersect `box` and take highest priority during blink and closed phases.
- `erase_paths` (optional, non-empty `string[]`) extra regions in absolute source-image `parts.paths` syntax that must intersect `box` and are covered by the reconstructed skin patch as the eye blinks.

#### Eyelid Curves (Outer Corner to Inner Corner)

Every curve needs at least 3 strictly distinct `[x, y]` points evaluated as a natural cubic spline. Order every curve from **outer corner to inner corner** (left to right for the viewer's left eye, right to left for the viewer's right eye) so the local eye frame and outward wings orient consistently. `open_upper` endpoints must not coincide.

- `open_upper` (required) inner edge of the open upper lash.
- `open_lower` (required) open lower eyelid rim.
- `closed` (required) neutral closed seam where upper and lower lids meet.
- `joy_closed` (requires `joy_channel`, default `closed`) smiling closed seam, typically arched upward.
- `crease` (optional) open upper eyelid fold, erased and shifted downward as the lid drops.
- `crease_closed` (requires `crease`) explicit closed-state crease curve, replacing the default downward shift.
- `lash_outer` (optional) top silhouette of thick painted upper lashes to prevent ghosting (defaults to `eye_parts` above `open_upper`).

#### Style Tuning and `outer_boundary`

- `lash_width` (optional, float `1.0..16.0` px, default `4.9`) base half-width of the upper lash stroke.
- `crease_opacity` (requires `crease`, float `0.0..1.0`, default `0.46`) opacity of the moving crease stroke.
- `wings` (optional, `object[]`, default `[]`) outer-corner lash flicks extending outward from the upper lash. Each item requires `length` (`1.0..60.0` px) and `lift` (`-40.0..40.0` px, negative curls upward), with optional `u` (`0.0..0.5`, default `0.03` along the lash from outer corner), `width` (`0.3..15.0` px, default `max(2.0, 0.5 * lash_width)`), and `joy_lift` (`-20.0..20.0` px, default `-2.5`).
- `outer_boundary` (optional, object) reconstructs a contrasting edge such as a hairline behind the erased outer lash. Requires `polyline` (`>= 2` `[x, y]` points), `outer_color` (RGB), and `edge_color` (RGB), with optional `edge_width` (`0.1..10.0`, default `1.45`), `feather` (`0.1..5.0`, default `0.9`), `end_fade` (`0.0..40.0`, default `6.0`), `max_outer` (`1.0..100.0`, default `40.0`), and `texture_guides`.
  - `texture_guides` (optional, `[[[nx0, ny0], [fx0, fy0]], [[nx1, ny1], [fx1, fy1]]]`) replaces the solid `outer_color` fill with interpolated source texture sampled from intact regions above and below the erased outer lash. Omitting it preserves the legacy solid `outer_color` default and unchanged binary output.
  - Both guides use finite, in-canvas absolute pixel coordinates ordered top-to-bottom along the eye's local `N` axis (`near` points strictly increasing in `N`), each running from the near-face side to the away-from-face side along local `-S` with a `-S` projection width `>= 1` px (tilted lines are allowed).
  - Samples are bilinearly read along each guide and blended across the erased band before the existing feather, edge, occlusion, and protection passes. Transparent samples fall back to `outer_color` weighted by their own alpha without leaking transparent RGB.
  - Use this when textured hair or patterned background behind the outer lash would otherwise flatten into a solid triangle (while `protect_parts` alone would leave dark lash spikes). Keep guides short and use `protect_paths` to shield unrelated artwork outside the patch.
  - Check half-blink and closed-eye frames for both eyes with `rig-live` to confirm continuous texture, clean outer edges, and no leftover lash spikes or bleed, because `render-qa` renders neutral still frames only.

Merge this property into an existing `outer_boundary` object.

```json
{
  "texture_guides": [[[214, 152], [204, 150]], [[214, 196], [204, 198]]]
}
```

#### Colors and Sampling

All color overrides are optional `[R, G, B]` arrays in `0..255`. Omit them first to use automatic sampling from the source image.

- `skin_color` fallback skin RGB when `skin_parts` has too few opaque pixels.
- `lash_color` and `lash_edge_color` upper lash core and outer edge (auto-sampled by contrast against local skin median).
- `lash_highlight_color` optional specular band along the upper lash (disabled by default).
- `lash_warm_color`, `lower_color`, `crease_color`, `lid_shadow_color`, and `eye_shadow_color` halo, lower rim, crease, lid shading, and eyeball cast shadow (auto-blended from `lash_edge_color` and local skin median).
- `blink_samples` (optional, int `3..61`, default `31`) keyframes along `channel`.
- `joy_samples` (requires `joy_channel`, int `2..31`, default `22`) keyframes along `joy_channel` when set. Total frames cannot exceed `1000` and total evaluated pixels (`frames * box_pixels`) cannot exceed `200,000,000` (auto-scaled when both counts are omitted).

```json
{
  "type": "blink",
  "label": "eye_r",
  "channel": "eye_r_blink",
  "box": [200, 140, 320, 220],
  "eye_parts": ["eye_r"],
  "skin_parts": ["face"],
  "protect_parts": ["hair_front"],
  "open_upper": [[216, 178], [260, 158], [304, 180]],
  "open_lower": [[216, 180], [260, 200], [304, 182]],
  "closed": [[216, 184], [260, 190], [304, 184]],
  "protect_paths": ["M 205 145 Q 225 162 218 176 L 205 170 Z"]
}
```
