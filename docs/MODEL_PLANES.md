# Model-driven particle import

`voxlet entity segment` connects a trusted external segmenter and an optional inpainting provider to the [same importer as reviewed layers](PARTICLE_WORLDS.md). It creates a new editable project. No weights are bundled. Select executables explicitly from the native command line. Scene files, portable requests and MCP inputs cannot select a process.

```sh
voxlet entity segment art.png --id street --out target/street \
  --provider /path/to/segment --inpaint /path/to/fill \
  --options labels.json --max-vxc-bytes 4000000
voxlet entity query target/street --request '{"op":"checks"}'
```

The optional options file contains JSON understood by both providers, for example a list of desired labels. Supply `--license` when known. Only run trusted executables, which have the permissions of the calling user. The temporary workspace organizes outputs and is not a process sandbox.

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
