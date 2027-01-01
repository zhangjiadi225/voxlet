# Particle Rig Quality Inspection

`scripts/authoring/rig/inspect_quality.py` validates an existing `.vxrig` without modifying it. Particle rigs are domain-agnostic by default and impose no character control naming. Enable the optional `portrait-v1` profile when you want a shared portrait control contract designed to carry the same control identity across 2D particle rigs and future 3D portrait rigs.

## Requirements and Quick Start

Requires Python 3.9+ with `numpy`, `scipy`, and `Pillow`, plus the native `voxlet` binary. Invoke the script directly or with `python3 -m scripts.authoring.rig.inspect_quality`. `DEST` must be a new or empty directory. Setting `"expression_profile": "portrait-v1"` at the recipe root runs the same static check during compilation (unknown values fail, and the flag is not written into `.vxrig`).

```bash
python3 scripts/authoring/rig/inspect_quality.py "$RIG" "$TMP/qa-out" \
  --voxlet "$VOXLET" --profile portrait-v1 --landmarks "$TMP/landmarks.json" \
  --play "$TMP/clip.jsonl" --sweep
```

Optionally add `--interactions` (independent of `--sweep`, default behavior unchanged) to stress-test simultaneous 2- and 3-channel deflections that single-axis sweeps can miss.

## Outputs, Exit Codes, and Report Schema

The tool writes `quality.json` (`schema` `"voxlet.rig-quality.v1"`) and `diagnostics.png` (part boundaries and numbered markers, red for `error`, blue for `review`, scaled to max 2048 px, up to 256 markers). Exit code `0` means `ok` is `true` with zero `error` findings (`review` hints do not block). Exit code `1` means a report was written with `error` findings. Exit code `2` means invalid input, bad JSON, or tool failure with no success report written.

Top-level fields are `schema`, `asset` (source SHA-256), `size` (`[W, H]`), `ok`, `summary` (`errors`, `reviews`), `annotations`, `expression`, `deformation`, and `findings` (concatenated from all sections). `summary.errors` and `summary.reviews` count all `error` and `review` entries in top-level `findings`, and `ok` is `true` when `summary.errors` is `0`. Disabled sections report `checked` as `false` with `reason` `"not checked"`. Each finding contains `severity` (`"error"` or `"review"`), `code`, `message`, `hint`, and when applicable `part`, `xy` (`[x, y]` integer source pixels from top-left), and section-specific evidence.

## Annotations and Landmarks

Annotation checks always inspect pixel ownership against source alpha. Unowned visible pixels (`alpha >= 16`), unowned low-alpha pixels (`0 < alpha < 16`), owned transparent pixels (`alpha == 0`), empty parts (`0` pixels), and transparent-only parts (`max_alpha == 0`) are `error` findings. A valid part containing only semi-transparent pixels (`alpha` in `1..15`) is flagged as `review` (`part.low_alpha_only`), not as an empty part. Tiny visible parts (`< 4` pixels) and detached fragments are also `review` findings. Internal boundaries between opaque pixels (`alpha >= 128`) are scanned up to `6` px along the boundary normal for strong image edges (`grad >= 42.0`, misaligned below half peak) over connected runs of at least `6` px, emitting at most `12` advisory `edge.boundary_offset` reviews (`2` per part pair) and failing with exit code `2` if either axis exceeds `250,000` internal boundary pixels.

Pass `--landmarks FILE` to verify exact part ownership at points bound to the source image SHA-256 (up to 4096 points, up to 20 individual mismatch findings plus a summary when exceeded).

```json
{
  "version": 1,
  "asset": "<64-char hex sha256 of source.png>",
  "points": [
    { "xy": [120, 96], "part": "head_part" },
    { "xy": [120, 148], "part": "torso_part" }
  ]
}
```

## `portrait-v1` Expression Profile

Control channels use unitless normalized ranges (`[-1, 1]` or `[0, 1]`), while `dt` and `transition` are in seconds and `amount` scales a viseme weight. Static profile values are compared after single-precision (`float32`) conversion. Suffixes `_l` and `_r` denote the character's own left and right (character's left appears on the viewer's right when facing forward). This is an authoring convention and cannot be verified semantically from channel names alone. Extra custom channels are allowed.

| Category | Required Names and Exact Rules |
| :--- | :--- |
| Channels `[-1, 1]` | `yaw`, `pitch`, `roll`, `breath`, `gaze_x`, `gaze_y`, `brow_l`, `brow_r`, `brow_tilt`, `lid_l`, `lid_r`, `smile` (exact range `[-1, 1]`) |
| Channels `[0, 1]` | `blink_l`, `blink_r`, `joy`, `blush`, `mouth_open`, `mouth_round` (exact range `[0, 1]`) |
| Presets (8) | `neutral` (all zero) plus `curious`, `surprise`, `worry`, `joy`, `shy`, `focus`, `sad` (distinct, non-zero). Standard presets and springs must never set `blink_l` or `blink_r` non-zero. Use `joy` or `lid_*` for squinting, or a custom preset for blinks. |
| Visemes (7) | `rest` (all zero) plus `A`, `I`, `U`, `E`, `O`, `M` (distinct, non-zero). Standard visemes may list only `mouth_open`, `mouth_round`, and `smile` (even explicit `0` on other channels is rejected). Custom visemes may use `mouth_open`, `mouth_round`, `smile`, and custom extension channels outside the 18 standard channels, and must not touch any other standard channel. |

Runtime evaluation resolves in strict override order from `presets` (weights normalized when their sum exceeds `1`), then `viseme` scaled by `amount`, then explicit `controls` (overriding presets, visemes, and springs, with out-of-range values rejected rather than clamped). When static checks fail, the `expression` section still reports `checked` as `true` and `static_checked` as `true`, while `dynamic_checked` is `false` and `probes` is `0`. When static checks pass, 48 headless `rig-live` probes verify reset, all 8 presets with left and right wink isolation, dual blink, gaze and reset, all 7 visemes with override precedence, and interrupted smoothstep transitions. Checking the control contract and these 48 probes verifies control state only and does not prove visual correspondence.

## Playback Clips and Deformation Analysis

Each `--play FILE` (repeatable) replays a JSONL clip (`pose`, `step`, `direct`, `reset`) in its own fresh headless `rig-live` process. `frame` and `draw` are validated and stripped (`null` is treated as unset in `rig-live`). The inspector always samples every `step` and `direct`, and also samples any `pose` or `reset` carrying a non-null `frame` or `draw` set to `true` (a `reset` without either render flag is not sampled). Only when none of those produce a sample in a clip containing solely `pose` and `reset` does it fall back to sampling every `pose`, and a clip producing zero samples fails with exit code `2`.

```jsonl
{"op":"reset"}
{"op":"pose","weights":{"joy":1.0},"viseme":"A","amount":0.8,"controls":{"blink_l":0.5},"transition":0.4}
{"op":"step","dt":0.2}
{"op":"step","dt":0.2}
```

`--sweep` appends a synthetic `"$sweep"` clip over each field's axis knot anchors with unlisted channels at `0` (capped at `4096` unique frames, failing with exit code `2` if exceeded).

`--interactions` (independent of `--sweep`, default behavior unchanged) checks boundary deformations from simultaneous multi-channel deflections without depending on character names or clips. For each layer (`outer` first, then `local`), it collects deduplicated, name-sorted channels appearing in `fields[].axes[].channel`, takes all 2- and 3-channel combinations over the Cartesian product of their non-zero, deduplicated `spec["channels"]` range endpoints (unlisted channels `0`, cross-layer duplicates removed, no extra neutral frame), and enforces a separate `100,000` combination-frame cap (failing with exit code `2` if exceeded rather than truncating). Results are recorded as a `"$interactions"` clip and `deformation.interaction_frames` (if zero combinations exist, no empty clip is added and `interaction_frames` is `0`; when no `--play` or `--sweep` clips are run, `deformation` reports `checked` as `false` with `reason` `"no eligible channel combinations"`). Synthetic stress poses (`"$sweep"` and `"$interactions"`) stay separate from real `--play` frames and neither mix `outer`/`local` layers nor simulate springs or semantic limits.

Exceeding resource bounds fails with exit code `2`, covering `16 MiB` and `100,000` requests per clip, `120` s process timeout (`dt` up to `60` s, `transition` up to `1e6` s), `4096` landmarks, `250,000` internal boundary pixels per axis, `1 MiB` per `rig-live` reply line, and `128 MiB` total stdout. The `128 MiB` stdout and `1 MiB` reply-line limits are checked only when reading the temporary output file after `rig-live` exits, so output can exceed them during execution and does not fail fast.

Deformation totals (`frames`, `fold_frames`, `over_limit_frames`, `low_frames`) deduplicate each risk kind per frame across `outer` and `local`, while each clip also records per-layer `active_cells`, `min_det`, `max_det` (`null` when no active cells), and frame counts. Analysis inspects every active step-grid cell whose closed region (clipped to canvas and `local` bounds) contains at least one `alpha > 0` source pixel, even when all four corners are transparent. Because inverse-mapping displacement is bilinear inside each cell, `det(I + grad D)` is checked at the four cell endpoints with trailing cells clipped to actual pixel extent (`frac_x`, `frac_y`) and partial derivatives divided by `step`.

- `deformation.fold` (`det <= 0`, `error`) indicates local fold or inversion (not double-reported as `low_det`).
- `deformation.over_limit` (`det > 2.0`, `review`) indicates high local compression where a destination cell samples a much larger source area.
- `deformation.low_det` (`0 < det < 0.25`, `review`) indicates severe local stretch where a small source area is magnified.

Each finding reports the clip name, layer (`outer` or `local`), 0-based sampled frame range, worst `det`, `worst_controls` (a dictionary of all non-zero active channels at the worst sampled frame for re-verification), `part`, `xy` (an actual `alpha > 0` pixel inside the cell), `cell_xy` (cell top-left), `sample_uv` (normalized `u, v` in `0..1`, possibly under `1` on clipped trailing cells), and up to 3 contributing fields and channels ranked by gradient norm at that point, so post-run inspection can locate the exact channel and grid cell directly from a single report entry without project-specific or hardcoded character rules.

## Repair Loop and Limitations

Fix root causes in the recipe (owner masks, control ranges, presets, visemes, springs, amplitudes, falloffs, or margins) without adding hardcoded exceptions. To visually inspect the first deformation finding's worst pose directly (without emitting a neutral frame when no finding has `worst_controls`), replay it via `rig-live`:

```bash
jq -ce 'first(.findings[] | select(.worst_controls != null)) | {op:"direct", controls:.worst_controls, frame:"worst.png"}' \
  "$TMP/qa-out/quality.json" > "$TMP/worst.jsonl" && \
  "$VOXLET" rig-live "$RIG" --out "$TMP/replay" < "$TMP/worst.jsonl"
```

Recompile `.vxrig`, re-run `inspect_quality.py` on the same inputs into a new or empty directory until `ok` is `true`, and re-verify on held-out motion clips that were not used during tuning before running visual QA with `voxlet render-qa` and `voxlet rig-live`.

This tool and the `portrait-v1` profile perform no visual or semantic recognition on overlays, textures, part names, or channel names. `active_cells` is based on rest-pose alpha, so deformation checks measure only grid cells with pixels at rest, while `outer` and `local` fields are evaluated separately rather than composed. Motion entering empty space, seams where `local` displacement jumps to zero at the boundary, cross-layer composition, and unsampled transitions can all be missed. `--sweep` samples only single-field knot anchors and `--interactions` samples only synthetic same-layer 2- and 3-channel endpoints without simulating springs or semantic limits, so run `--play` separately and inspect native rendered frames for actual transitions. Passing `inspect_quality.py` does not guarantee final rendered visual quality across all poses.
