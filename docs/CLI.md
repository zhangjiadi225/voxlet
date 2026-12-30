# Voxlet CLI reference

Use `npx voxlet` after installing `@voxlet/cli` in the project, or use a local binary such as `target/debug/voxlet`. Only [launcher management](#npm-launcher-management) requires the npm launcher. Check `voxlet <command> --help` for flags and examples from the [command registry](../crates/voxlet-cli/src/commands/mod.rs).

With the [1.3.0 development build](../CHANGELOG.md), `voxlet --version` prints the workspace version. On 1.2.0, use `npm ls @voxlet/cli` to check a local installation and `voxlet schema entity-v5 --example` wherever this guide uses `schema entity-source --example`.

## 0. `voxlet schema`
Use `--list` for available schemas, `--example` for a starter input and `--schema` for its structure.
```bash
voxlet schema --list
voxlet schema pixel-grid --example > sprite.json
voxlet schema storyboard --schema
voxlet schema effects --schema
```

## 1. `voxlet craft-pixel`
Build animated sprites, accessories, icons or props from a text grid and a palette. No image file is required.
```bash
voxlet craft-pixel <recipe.json> [--out-pack <dir> --out-scene <dir> --out-vxc <bundle.vxc> --id <name>]
```

## 2. `voxlet dissect-sprite`
Converts 2D spritesheets, `.vxasset` folders, community manifest-driven sheets (`hunmer/aboutme-pets`, `aldegad/sprite-gen`), or multi-state transparent folders into RGBA8 or 256-color Indexed-Delta `PixelCardAsset` packs + optional stage scenes.
```bash
voxlet dissect-sprite <image|dir.vxasset | --action clip:src[:manifest] ... | --from-dir <dir>> \
  [--out-vxc <scene.vxc> | --out-pack <dir> --out-scene <dir>] \
  [--id <name> --grid CxR|--auto-slice \
  --clips idle:0-3,... --target-height 160 --world-height 28 --fps 6 --output-fps <F> \
  --stride 1 --max-frames <N> --align auto|union|per-frame --bg-tolerance 38 \
  --pixelize-mode contrast|lanczos|nearest|center --outline-expand 0.55 \
  --palette-colors <K> --palette-ref <anchor.png|dir.vxasset> --indexed-delta \
  --matting-cmd <cmd> --export-normal-map]
```

## 3. `voxlet dissect-video`
Extracts high-FPS video/GIF frames via external `ffmpeg` subprocess into 256-color Indexed-Delta `StepHold` Asset Packs (with optional `--auto-loop` seamless cycle detection).
```bash
voxlet dissect-video <video.mp4|webm|gif | --action clip:video.mp4 ...> \
  [--out-vxc <scene.vxc> | --out-pack <dir> --out-scene <dir>] \
  [--id <name> --fps 24 --max-frames 240 \
  --auto-loop --min-loop-frames <N> --max-loop-frames <N> --target-height 160 \
  --world-height 28 --pixelize-mode contrast --outline-expand 0.55 \
  --palette-colors <K> --palette-ref <anchor.png|dir.vxasset> --bg-tolerance 38 \
  --matting-cmd <cmd> --align auto|union|per-frame]
```

## 4. `voxlet entity`
Manages and builds canonical `entity.json` manifests unifying L0–L4 representations (`anchor.vxasset`, shared palette/height/origin, per-rep `.vxc` outputs, and `@rep_key` storyboard resolution).
```bash
voxlet entity <init | build | inspect> ...
voxlet schema entity-source --example > source.json
voxlet entity build source.json --out <dir> [--only <rep> | --checks <policy.json>]
voxlet entity query <dir-or-source> [--request <JSON-or-file>] [--draft <operation_id>]
voxlet entity edit <dir> --request <JSON-or-file>
```

See the [authoring workflow](AUTHORING.md) for editable sources (independent joint keys, drivers/morphs/appearance, live layers, multi-view calibration, policy, review, and reuse). `init` creates a file-based recipe. For named segments, CPU composition previews and incremental scene editing see [particle worlds](PARTICLE_WORLDS.md).

## 5. `voxlet dissect-layers`
Builds a 2.5D animated scene from individual cutouts or a single image with optional depth information.
```bash
voxlet dissect-layers <--layer <name:path:y:z:h[:sway]> ... \
  | --from-image <img.png> [--auto-layers 3 --depth-cmd <cmd>]> \
  [--out-vxc <scene.vxc> | --out-pack <dir> --out-scene <dir>] \
  [--id <name> --bg-tolerance 38 --matting-cmd <cmd> --export-normal-map]
```

## 6. `voxlet bake-mesh`
Bakes textured `.glb`, `.vrm`, or `.obj` meshes into either a 2-level `8×8×8` `SparseSurfaceVolume` PBR shell (up to `384³`) or a hollow 4-bone skinned 3D `SurfelAsset` shell, with optional preset/clip retargeting and modular sockets.
```bash
voxlet bake-mesh <model.glb|model.vrm|model.obj> \
  [--out-vxc <scene.vxc> | --out-pack <pack.vxpack> --out-scene <scene.vxc>] \
  [--id <name> --resolution 128 \
  --representation sparse-voxel|surfel --surfel-outline --max-surfels <N> \
  --anim-mode auto|static|parts|frames --retarget-presets --retarget-clip <anim.glb> \
  --attach-modular-sockets --auto-rig-cmd <cmd> --editable-out <project> --json]
```

For a source that must remain editable, query the installed MCP server's `tools/list` for `inspect_editable`. Call `voxlet_convert_asset` with these separate requests, substituting local paths.

```json
{"input_path":"model.glb","id":"model","resolution":128,"inspect_editable":true}
```

```json
{"input_path":"model.glb","id":"model","resolution":128,"representation":"surfel","out_vxc_path":"take.vxc","editable_out":"model-project"}
```

The first call only classifies the input. The second saves playback and requests a separate source. Use a fresh playback path outside the project, or retry with identical bytes. Check `editable.editable`, `editable.out`, `editable.revision` and `editable.source_content_id`. Compare the IDs with the probe if the input may have changed. A rejection lists `editable.reasons`. A previous model project returns `existing_project_preserved` with a topology comparison. Preserve the existing version. Playback representation, outline, preset retargeting and added sockets apply to the playback bundle. Retain the original model alongside the complete project.

On reimport, read `existing_revision`, `same_source` and `same_point_addresses` alongside `topology`. The addresses combine part, patch and point in `solid`. A different material slot can change the patch even with identical faces and joints. Matching addresses alone do not verify positions, attachments or intent. Query the preserved project before transferring edits to a new one.

The command-line equivalent for the second request is `voxlet bake-mesh model.glb --id model --resolution 128 --representation surfel --out-vxc take.vxc --editable-out model-project --json`.

## 7. `voxlet pack-build`
Validates and packs a reusable Asset Pack into an LZ4 `.vxpack`.
```bash
voxlet pack-build <pack.json | pack_dir> --out <pack.vxpack>
```

## 8. `voxlet build`
Compiles and validates a scene recipe into a compressed, addressable **`.vxc`** bundle with declared capability flags.
```bash
voxlet build <scene.json | input.vxc> --out <bundle.vxc> [--grid-edits changes.json] [--compact] [--json]
```

Optional `--grid-edits` operations run in array order before validation and saving. The example paints one source cell and gives it a separate 600 ms departure and return clip.

```json
[
  {"at":{"rigId":"hero","part":"wing","frame":0,"id":42},"expected":{"rgba":[255,200,100,255]},"color":{"rgba":[255,240,170,192]}},
  {"at":{"rigId":"hero","part":"wing","frame":0,"id":42},"flight":{"clip":"spark","durationMs":600,"offset":[6,-8]}}
]
```

* Copy an address from `inspect --particle` or the optional `hit.particle` in a live layer pick. A part edit updates the rig for all its actors and isolates the drawing from other parts sharing its storage. Use `{"cardId":"wing","frame":0,"id":42}` to edit all references to an asset. Pass `{"material":3}` for a material grid. The optional `expected` value rejects a stale color before any output is written.
* A flight requires an occupied rig cell, a new clip name and a duration of at least 16 ms. It adds a child part with a single cell and one drawing with the source cell removed. The offset peaks halfway through the clip in source cells, positive right and down. The original drawing returns at the end. A layer used as a stencil cannot detach a particle. Use the existing `playActorClip` or `seekActorTimeMs` controls to run the new rest-pose clip on one actor. The JSON result lists generated part names in `grid_flights`.

## 9. `voxlet video`
Review and annotate a local video project, extract layers, then promote approved slices to a `.vxlib` library and search it. Frame ranges are half-open.
```bash
voxlet video --help
voxlet video promote shot.vxvideo --library collection.vxlib --slices approved.json
voxlet video search collection.vxlib --action idle --json
```

## 10. `voxlet image`
Dissects an image into a native-resolution standalone `.vxasset`.
```bash
voxlet image dissect <image.png|jpg|webp> --out <dir.vxasset> \
  [--id <name> --entity <id> --tag <tag> --key-bg --bg-tolerance <N> \
  --anchor centroid|bottom-center|top-left --adapter-bin <prog> --adapter-arg <arg> --pad <px>]
```

## 11. `voxlet check`
Validates schema integrity, references, spatial QA, and `VoxletLimits` across packs, scenes, `.vxc`, and native media artifacts.
```bash
voxlet check <pack.json | pack.vxpack | scene.json | bundle.vxc | .vxvideo | .vxasset | .vxlib> [--strict-spatial]
```

## 12. `voxlet inspect`
Exports the 3D scene graph, spatial relations, issues and camera framing. Pass `--summary --json` to list actors, clips, sockets, `camera_presets` and a `quick_embed` example.
```bash
voxlet inspect <scene.json | bundle.vxc> [--summary | --particle <address-json>] [--json]
voxlet inspect hero.vxc --particle '{"rigId":"hero","part":"wing","frame":0,"id":42}'
```

The JSON summary lists `grids` and each rig’s `gridParts`. A particle ID is `y * width + x` from the top left, including empty slots. Regular cards use their own dimensions. A live layer uses its original canvas and drawing index even when its tiles have different crop origins. `--particle` returns the address, exact RGBA or material value, and occupancy. A filtered live pick supplies a contributing source cell even when the projected pointer falls over a transparent hole.

## 13. `voxlet mcp`
Runs the native stdio JSON-RPC 2.0 MCP server. Discover `tools/list`, `resources/list` and `prompts/list` at runtime. Use `voxlet_entity_query` or `voxlet_entity_edit` with `{path, request}` and the `author-entity` prompt for editable assets.
```bash
voxlet mcp
```

## 14. `voxlet render-qa`
Renders headless GPU QA stills, 4-panel choreography sheets, 6-view spatial diagnostics (`--diag-views`), machine-readable 2D sprite QA (`--sprite-qa` JSON + filmstrip), and living GIFs.
```bash
voxlet render-qa <bundle.vxc | scene.json | .vxvideo | .vxasset> --out <dir> \
  [--layer <subject> --width 1280 --height 640 --upscale 2 --preset <id> \
  --clip <clip_id> --gif-frames 16 --seek-ms 2200 --tour --diag-views --sprite-qa]
```

## 15. `voxlet render-video`
Deterministically renders HD animated videos or storyboards via headless GPU (`mp4`, `webm`, `mov`, `gif`, `webp`, `png-seq`, with optional alpha channel).
```bash
voxlet render-video <bundle.vxc | scene.json> --out <path> \
  [--storyboard <sb.json> --clock exact --fps 30 --duration-ms 4000 \
  --aspect 16:9|9:16|1:1 --upscale 2 --transparent --format mp4|webm|mov|gif|webp|png-seq]
```

Use `--clock exact` to evaluate events at their authored times, including between frames. The default `legacy` mode preserves older exports. See [sampling and event order](ANIMATION.md#export-at-exact-event-times).

### Replaying a performance

```bash
voxlet render-video scene.vxc --performance show.json --out frames --format png-seq
```

A version 1 recording supplies `width`, `height`, `fps`, `upscale`, `transparent`
and the ordered `frames`. Each frame supplies `dtMs` plus optional host `packets`,
`effects` and packed `viewEffects`. It owns the camera and timing. Apply these
commands in order before each step. Zero delta evaluates a held pose. Use even
dimensions for MP4 or WebM. The recording contains controls and references to
the supplied scene. Keep this intermediate file outside the asset library.

### `voxlet effects`

```bash
voxlet effects --scene scene.vxc --example --out base.json
voxlet effects base.json extra.json --scene scene.vxc --replace-clips --shift-ms 200 --out combined.json --json
voxlet render-video scene.vxc --effects combined.json --out demo.mp4 --duration-ms 4000
```

Inputs are arrays of [effect commands](EFFECTS.md). Use `--drop-id ID` to remove
a clip. Replacement preserves the first active slot, and time shifts reject overflow.
With `--scene` the GPU-free preflight checks anchors, light samples and the cumulative
budget in command order. Without a scene the report covers structure and references
only. Outputs are write-once. MCP clients can call `voxlet_effects` with `scene_path`
or the active scene, `read_paths`, `commands`, `drop_ids`, `replace_clips`, `shift_ms`
and `out_path`. The discovery resource is `voxlet://schemas/effects`.

## 16. `voxlet bench`
Measures [offscreen rendering](BENCHMARK_REPORT.md) in two passes. Compare `pipelined_avg_ms` for throughput and `total_p95_ms` for per-frame latency including the GPU wait. The reciprocal fields do not measure screen presentation. Record the output and internal size, actual actor count, adapter and backend. A missed `--target-fps` budget produces a warning.
```bash
voxlet bench <bundle.vxc | scene.json> \
  [--actors 820 --frames 180 --width 1920 --height 1080 --upscale 2 \
  --surfel-compute --surfel-lod-bias 1.0 --surfel-outline --target-fps 60 --json]
```

## 17. `voxlet batch`
Runs a heterogeneous multi-core asset factory manifest through `voxlet_compiler::pipelines::PIPELINE_REGISTRY` (`sprite_actions`, `sprite_dir`, `sprite_sheet`, `pixel_grid`, `layers`, `mesh`, `surface`, `image_hd`, `video_hd`), validates every bundle, optionally renders a QA contact sheet, and runs synchronous GPU benchmarks.
```bash
voxlet batch <manifest.json> --out <dir> \
  [--jobs <N> --render-qa --qa-size 360 --bench-frames 60 --upscale 2]
```
Outputs `bundles/*.vxc`, `qa/*.png`, `factory-contact-sheet.png`, `factory-report.json`, and `factory-report.md`.

## npm launcher management

Asset commands and manual `voxlet mcp` work without setup. The npm launcher caches its platform binary under `$XDG_CACHE_HOME/voxlet` or `~/.cache/voxlet`. The [resolver](../packages/distribution/release.cjs) checks downloaded files and extracted contents against hashes pinned in the npm package. The [npm build record](https://registry.npmjs.org/-/npm/v1/attestations/@voxlet%2fcli@1.2.0) identifies the publishing workflow for the baseline package. It does not independently sign native binaries.

**Optional persistent installation.** For example, `npx voxlet setup --agent codex` installs the CLI globally, stores the release's skills under `~/.voxlet`, links them into the selected client's skills directory and registers the `voxlet` MCP server. Without `--agent`, setup targets every detected client. Setup has no dry run. It requires Node.js 18+, npm, curl, tar and a writable global npm prefix.

| `--agent` | Default configuration file | Default skill links |
| --- | --- | --- |
| `codex` | `~/.codex/config.toml` | `~/.agents/skills/voxlet-*` |
| `claude-code` | `~/.claude.json` | `~/.claude/skills/voxlet-*` |
| `cursor` | `~/.cursor/mcp.json` | `~/.cursor/skills/voxlet-*` |

The [installer](../packages/cli/scripts/agents.mjs) uses `CODEX_HOME` for Codex configuration. With `CLAUDE_CONFIG_DIR` set, Claude Code uses `.claude.json` and `skills/` under that directory. Setup checks for conflicts before editing client files. Restart the selected clients after setup.

- `voxlet update` upgrades the global npm package to the latest version and runs setup again. Repeat the client selector to limit the update.
- `voxlet uninstall` removes managed links, unmodified server entries and the global npm launcher. Cached assets and downloaded skill sources remain in the user profile.
