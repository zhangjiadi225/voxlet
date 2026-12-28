# Model-driven particle import

`voxlet entity segment` connects a trusted external segmenter and an optional inpainting provider to the [same importer as reviewed layers](PARTICLE_WORLDS.md). It creates a new editable project. No weights are bundled. Select executables explicitly from the native command line. Scene files, portable requests and MCP inputs cannot select a process.

```sh
voxlet entity segment art.png --id street --out target/street \
  --provider /path/to/segment --inpaint /path/to/fill \
  --options labels.json --max-vxc-bytes 4000000
voxlet entity query target/street --request '{"op":"checks"}'
```

The optional options file contains JSON understood by both providers, for example a list of desired labels. Supply `--license` when known. Only run trusted executables, which have the permissions of the calling user. The temporary workspace organizes outputs and is not a process sandbox.

## Use the local Vision adapter on macOS

On macOS 14 or later with the Swift command line tools, [planes-vision.swift](../scripts/authoring/planes-vision.swift) uses Apple's on-device Vision models for foreground instances and image classification. It runs directly from the repository without a server, extra weights or network calls. Use a native development CLI and a fresh output directory.

```sh
v=target/debug/voxlet
adapter="$PWD/scripts/authoring/planes-vision.swift"
project=target/sky-study
printf '%s\n' '{"labels":["people"]}' > target/vision-options.json
"$v" entity segment examples/styles/anime/preview.png --id sky_study --license MIT \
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

Stage two receives the same request with `stage: "inpaint"` and the returned `parts`. Return isolated backing artwork for any subset of those IDs, transparent outside each intended fill. Keep canvas dimensions and source alignment fixed. Do not change the supplied files.

```json
{"protocol":"voxlet.planes/1","fills":{"wall":"behind-gate.png"}}
```

The importer always takes visible color from the source. Original points and new backing points are counted separately as `ink` and `inferred`. Check the reported counts, bytes and budget warnings. Trial a movement of the occluder and inspect exposed edges, pivot and cover order at playback scale. Reject or correct bad masks before accepting the work. A valid reply says nothing about the accuracy of a label.

## Optional HTTP model service

The [Node adapter](../scripts/authoring/planes-http.mjs) sends the same JSON by POST with **base64 PNG bytes** in each `source`, `mask` and `fills` value in place of a filename. Configure an endpoint implementing this protocol. No network connection is made by the CLI itself. Use a local provider for private artwork. The adapter sends the full image, options and masks to the configured server. It accepts HTTPS or loopback HTTP, refuses redirects and takes an optional bearer credential from `VOXLET_PLANES_TOKEN`.

```sh
adapter="$PWD/scripts/authoring/planes-http.mjs"
VOXLET_PLANES_URL=http://127.0.0.1:8091/planes \
  voxlet entity segment art.png --id street --out target/street \
  --provider "$adapter" --inpaint "$adapter"
```

An existing service with a different API can implement the two-file contract directly. A project remains editable after the provider is disconnected.

To exercise both stages without a model, run `VOXLET_BIN=target/debug/voxlet node --test scripts/authoring/planes-http.test.mjs` on a Unix host. The fixture starts a loopback server and uses a repository image to exercise masking and recovery. It checks transport and provenance only.
