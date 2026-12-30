# Particle import and inpainting

`voxlet entity segment` creates an editable particle project with the [reviewed layer importer](PARTICLE_WORLDS.md). Use **one** input path. Pass `--parts` to send reviewed masks or aligned layers straight to a generic inpainting provider. Pass `--provider` to have a segmenter discover the parts first. Only the native CLI can select executables. Scene files, portable requests and MCP inputs cannot run them.

## Inpaint from a hand mask

Take a flattened `art.png` and a same-size black and white `gate.png` painted white over the gate. Save the following manifest beside the mask. `voxlet schema planes --example` prints this example. `voxlet schema planes --schema` exposes JSON Schema definitions for the manifest, provider requests and replies. They are also available from `voxlet://schemas/planes`.

```json
{
  "protocol":"voxlet.planes/1",
  "parts":[
    {"id":"wall","role":"background"},
    {"id":"gate","role":"door","mask":"gate.png"}
  ],
  "targets":{"wall":"gate.png"}
}
```

```sh
voxlet schema planes --example > planes.json
voxlet entity segment art.png --id street --out target/street \
  --parts planes.json --inpaint /path/to/fill --max-vxc-bytes 4000000
voxlet entity query target/street --request '{"op":"checks"}'
```

This sends one `inpaint` request. The gate keeps its original pixels. The wall takes the remaining source pixels, plus inferred backing behind the gate. Each target is local to its named part, so lifting the gate reveals the backing. The executable may also be the [HTTP adapter](#optional-http-model-service) when a compatible service is available.

## Inpaint several existing layers

List layers back to front. The positional image remains the flattened context. Relative filenames in `--parts` resolve beside the manifest. Every image must share the same pixel grid and top-left origin. The importer rejects parent traversal, absolute filenames, symlinks and mismatched dimensions.

```json
{
  "protocol":"voxlet.planes/1",
  "parts":[
    {"id":"wall","role":"background","image":"wall-with-holes.png","tile_size":128},
    {"id":"gate","role":"door","mask":"visible-gate.png","pivot":[192,253]},
    {"id":"sign","role":"sign","image":"cutout.png","parent":"gate"}
  ],
  "targets":{"wall":"behind-gate.png","gate":"behind-sign.png"}
}
```

- `image` supplies an existing RGBA layer. Even partially transparent pixels are known. Without an image, colors come from the positional source.
- `mask` selects visible pixels on that layer or source. The default `luma` channel requires brightness and alpha of at least 128. Use `"channel":"alpha"` for opacity alone. When a part only has a target, the source outside the target is its known region.
- `targets` maps each part to its allowed fill area. White allows writing with the same brightness and alpha thresholds. A target may cover a different foreground part. An empty target, an unknown ID or overlap with explicitly known pixels on the same part fails before inpainting.
- Supply `--options settings.json` for provider-specific JSON and `--license` when known. Only run trusted executables. Copies of inputs are isolated for import integrity. The provider still has the permissions of the invoking user.

## Automatic segmentation

```sh
voxlet entity segment art.png --id street --out target/street \
  --provider /path/to/segment --inpaint /path/to/fill \
  --options labels.json --max-vxc-bytes 4000000
```

Omit `--inpaint` for segmentation alone. Segmentation replies can opt into the same bounded protocol by including `targets`. Existing providers that omit it keep their original request and reply shapes.

## Use the local Vision adapter on macOS

On macOS 14 or later with the Swift command line tools, [planes-vision.swift](../scripts/authoring/planes-vision.swift) uses Apple's on-device Vision models for foreground instances and image classification. It runs directly from the repository without a server, extra weights or network calls. Use a native development CLI and a fresh output directory.

```sh
v=target/debug/voxlet
adapter="$PWD/scripts/authoring/planes-vision.swift"
project=target/sky-study
printf '%s\n' '{"labels":["people"]}' > target/vision-options.json
VOXLET_BIN="$v" node examples/styles/preview.mjs anime
"$v" entity segment target/style-previews/anime.png --id sky_study --license MIT \
  --out "$project" --provider "$adapter" --inpaint "$adapter" \
  --options target/vision-options.json > target/vision-report.json
scene=$(node -p "require('./target/vision-report.json').build.primary_vxc_path")
pack=$(node -p "require('./target/vision-report.json').build.representations.dots.asset.pack_path")
"$v" check "$project/$scene"
"$v" check "$project/$pack"
"$v" entity query "$project" --request '{"op":"checks"}'
"$v" render-qa "$project/$scene" --width 832 --height 468 --upscale 1 \
  --seek-ms 0 --gif-frames 0 --out target/sky-qa
```

The adapter assigns each nontransparent pixel to the strongest qualifying instance or the remaining background. For a connected cutout on transparency, it keeps the whole island together if a single instance covers at least 90% and no second instance touches it. Each part pivots about its visible centroid. The optional background comes first. Subjects are numbered left to right, such as `people_1` and `people_2`. Their order does not establish which subject occludes another.

Omit `--options` to use defaults. To tune a run, pass one JSON object with any of these keys.

| Key | Effect |
| --- | --- |
| `threshold` | Minimum instance mask value in (0, 1], default 0.5. Lower values can recover wisps and include more background. |
| `min_confidence` | Minimum classification score in [0, 1], default 0.1. The adapter reports its top five candidates on standard error and uses `foreground` if none qualify. |
| `labels` | Restrict names to exact Vision identifiers. This filters classifications after segmentation. It cannot prompt a new mask. Omit it to skip generic media labels such as `art`, or use `[]` for unnamed instances. |
| `tile_size` | Optional positive integer edge up to 65535 for editable background tiles. |

The optional `--inpaint` stage in this script estimates hidden background color by multiscale interpolation from visible background pixels away from the silhouette. It only fills the area covered by foreground instances on a fully opaque source. Transparent inputs, missing backgrounds and cases with no safe color samples get no fill. This estimate cannot restore texture, writing or hidden limbs. Omit the flag to keep holes, or substitute a separate inpainting provider.

Inspect `source_point_counts` in the report, then [trial a rotation](AUTHORING.md#edit-the-particles) on a returned subject ID in `dots`. Check hair, shadows and newly exposed texture. Vision can group a subject with an accessory or miss a thin edge. Model results can change with macOS. If no visible subject survives, the import fails before creating the project. Use [reviewed masks or complete layers](PARTICLE_WORLDS.md) for precise joints or hand-painted backing.

For repeated imports, compile once with `swiftc -O scripts/authoring/planes-vision.swift -o target/planes-vision` and pass its path to both stages. To exercise the real models on the repository's opaque and transparent fixtures, run `VOXLET_BIN=target/debug/voxlet node --test scripts/authoring/planes-vision.test.mjs` on a supported Mac.

## Local provider contract

Each invocation receives two absolute arguments, a request JSON path and a reply JSON path. Resolve image names relative to their directory. Write the reply before returning success. A nonzero exit or malformed reply aborts before project creation. Stage one receives the normalized straight-alpha PNG.

```json
{"protocol":"voxlet.planes/1","stage":"segment","source":"source.png","size":[640,360],"options":{}}
```

Return full-size masks in back-to-front order. The first entry in this example owns the visible background only. The second can pivot at a hinge. Roles and IDs come from the provider. An optional parent establishes transform ownership independently of depth.

```json
{"protocol":"voxlet.planes/1","parts":[
  {"id":"wall","role":"background","mask":"visible-wall.png","tile_size":128},
  {"id":"gate","role":"door","mask":"gate.png","channel":"alpha","pivot":[192,253]}
]}
```

The CLI sends `stage: "inpaint"` with the source, size, options and parts. When targets are supplied, the CLI converts known and target selections to aligned binary masks and gives the process copies of the inputs. A supplied RGBA layer remains available as `parts[].image`. The file names are opaque and may change between runs.

```json
{
  "protocol":"voxlet.planes/1","stage":"inpaint","size":[640,360],
  "source":"source.png","options":{},
  "parts":[
    {"id":"wall","role":"background","mask":"known-0.png","channel":"luma"},
    {"id":"gate","role":"door","mask":"known-1.png","channel":"luma"}
  ],
  "targets":{"wall":"target-0.png"}
}
```

Return a full-size PNG per requested ID. A provider can return isolated artwork or a processed canvas. The importer clips each result against its own copy of the target, then imports nontransparent samples. A missing, unexpected, misaligned or entirely off-target fill aborts before project creation. Without `targets`, return isolated backing artwork for any subset of the received parts, transparent everywhere else. Visible source pixels always win on their own layer.

```json
{"protocol":"voxlet.planes/1","fills":{"wall":"behind-gate.png"}}
```

The import report separates original `ink` and new `inferred` patches under `source_point_counts`. For explicit targets, `inpaint_counts` records the number of requested pixels, applied nontransparent samples and discarded nontransparent samples outside each target. A partial result leaves `requested - applied` holes. With tiled parts, sum the child patches when checking the parent totals.

```json
{"inpaint_counts":{"wall":{"requested":200,"applied":198,"discarded":12}}}
```

Check the counts, scene bytes and budget warnings. Trial a movement of the occluder and inspect exposed edges, pivot and cover order at playback scale. Correct poor masks or fills before acceptance.

## Optional HTTP model service

The [Node adapter](../scripts/authoring/planes-http.mjs) sends the same JSON by POST with **base64 PNG bytes** in each `source`, `parts[].mask`, `parts[].image`, `targets` and `fills` value in place of a filename. Configure an endpoint implementing this protocol. No network connection is made by the CLI itself. Use a local provider for private artwork. The adapter sends the full source, named layers, options and masks to the configured server. It accepts HTTPS or loopback HTTP, refuses redirects and takes an optional bearer credential from `VOXLET_PLANES_TOKEN`.

```sh
adapter="$PWD/scripts/authoring/planes-http.mjs"
VOXLET_PLANES_URL=http://127.0.0.1:8091/planes \
  voxlet entity segment art.png --id street --out target/street \
  --provider "$adapter" --inpaint "$adapter"
```

An existing service with a different API can implement the two-file contract directly. A project remains editable after the provider is disconnected.

To exercise both stages without a model, run `VOXLET_BIN=target/debug/voxlet node --test scripts/authoring/planes-http.test.mjs` on a Unix host. The fixtures use a repository image and a loopback server. They exercise automatic segmentation and standalone inpainting, transport and point provenance. They do not measure artistic quality.
