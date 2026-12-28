# Incremental playback of saved casts

Start with a [composed scene directory](PARTICLE_WORLDS.md#grow-a-saved-scene). The repository publishes a complete cast and asset pins. A playback session owns its camera, actor clocks and a verified copy of the compressed scene and address maps. Publication never switches that session automatically.

For rapid actor and point changes, [prepare a live edit](LIVE_WORLD_EDITS.md) and stage the accumulated result once. This page covers switching to a published revision.

## Refresh a mounted revision

1. Call `voxlet_load_scene` in MCP with `{"path":"/work/scenes/stage"}`. Save the returned `scene_id`.
2. After a publish or restore, request the difference from that ID on the publishing side. Use `voxlet_entity_query` with the saved directory as `path` and this request, or the CLI equivalent.

```sh
voxlet entity query /work/scenes/stage --request \
  '{"op":"world_delta","base_scene_id":"0123456789abcdef"}'
```

3. Pass the returned `delta` object unchanged to `voxlet_load_scene` with the original `path` and `base_scene_id`. The session checks the old ID, directory, newly published ID and cast identity. It reads the current publication metadata and `cast.json`, reconstructs `scene.vxc` and `locations.json` from mounted bytes, then runs the ordinary digest, codec, limit and acceptance checks. The two new payload files need not be present on the receiving side. The producer still reads and verifies the two revisions. Replication of publication metadata between hosts is up to the host.
4. Keep the returned `scene_id` for the next refresh. A stale or malformed update leaves the current session in place. Query a fresh delta from the still-mounted ID. If the payload changed extensively, omit `delta` to load complete local files with the same guard. Omitting `base_scene_id` starts a new session scene.

`full_bytes` counts the two raw target files. `delta_bytes` counts compact JSON for the delta only. Neither includes publication metadata or RPC framing. A patch may be larger than the original files. Each payload contains ordered copy triples `[destination, source, length]` in bytes and base64 literals for gaps. Copies only read the specified base. The reconstruction limit per payload is the standard uncompressed byte budget. These checks detect mistakes and corruption. Only trust publications from a known producer.

## Move a runtime window

Call `voxlet_load_scene` on the current directory, for example with the following arguments.

```json
{
  "path": "/work/scenes/stage",
  "base_scene_id": "0123456789abcdef",
  "region": {
    "min": [-32, -32, -8],
    "max": [32, 32, 64],
    "always_loaded": ["floor"]
  }
}
```

Use finite, strictly increasing bounds. Each axis includes its minimum and excludes its maximum. The selection uses the authored actor pivot. Keep wide scenery explicitly resident with `always_loaded`. Staged backdrops stay resident automatically. Assign independent world sections separate actor IDs and asset aliases so they can leave memory independently. Sharing an alias keeps its entire visual set resident while any user of it remains loaded. Crossing an edge during playback does not move the window. Send the next bounds explicitly. Omit `region` on refresh to preserve the window, or send `null` to clear it.

A fresh revision always goes through full verification. For unchanged, already verified core particle casts, moving the window decodes the selected particle and clip chunks from the cached archive. Cards and extended scenes use the full decoder before filtering. The session retains the compressed base for the next update. Simulation and GPU resources use the resident actors and aliases. Empty windows are valid. The camera and unchanged resident actors retain playback state. Re-entering actors initialize from authored bindings. Synchronized actors use the scene clock.

The response contains `actors`, `resident_surfaces`, `unloaded_actors`, `reset_actors`, `delta_applied` and `surface_upload`. Upload statistics are null until the session has a renderer. `unchanged`, `patched` and `allocated` count surface assets. `point_writes` counts contiguous partial writes. `point_bytes` includes new and rewritten 16-byte point records, excluding skinning, morphs, materials, other scene resources and command overhead. Changed counts, skin or morph streams, retained transition endpoints and more than 64 disjoint runs use a fresh allocation. GPU timings require separate measurement.

## Compact inactive history

Use the library root for edits. Copy `base_revision` from the scene's `world_history`. This history token changes on restore even if the older scene ID repeats.

```sh
voxlet entity edit /work --request \
  '{"mode":"world_compact","scene":"scenes/stage","base_revision":"HISTORY_TOKEN"}'
```

The writer lock protects compaction. Only inactive published snapshots qualify. The original composition, active version, open candidates, nested worlds and unrelated files stay in place. Each smaller `world.delta.json` refers directly to the original composition. It is written and reconstructed byte-for-byte before the two payload files are removed. `compact.packed` lists affected revisions and `compact.bytes_saved` counts logical bytes saved. Interrupted operations can be retried. Discarded, unpublished candidates are outside this operation.

Keep the initial files and history together. Use `world_restore` before opening a compacted revision as a standalone directory. Restore verifies and materializes its complete files before switching the published pointer. Copy the active `vxc_path` returned by `world_history` for standalone playback.

## Reproduce the measurements

Use development builds with access to a GPU. The single-point tests include an actual entity edit and a rendered pixel comparison against a fresh upload. The ignored upload benchmark changes the same point on a 300,000-point skinned surface 20 times per path and waits for the queue after each upload.

```sh
cargo test --locked -p voxlet-gpu --lib world_upload -- --include-ignored --nocapture --test-threads=1
cargo test --locked -p voxlet-cli --bin voxlet mcp::world -- --nocapture
```

The growth harness starts from a 64×64 source split into four tiles, referenced under four distinct aliases. It publishes 12 additions, taking the cast from 4 to 16 actors. Each iteration resolves the pinned inputs, stages and accepts the edit, constructs a delta and refreshes the mounted session. It then makes 32 moves between overlapping two-alias windows. Each move keeps four surface buffers, drops four and allocates four (65,536 point bytes uploaded). Finally it compacts 11 inactive revisions. The timings include GPU queue waits and exclude frame rendering. The following macOS command measures the test process separately from compilation.

```sh
binary=$(cargo test --locked -p voxlet-cli --bin voxlet --no-run --message-format=json |
  jq -r 'select(.reason == "compiler-artifact" and .target.name == "voxlet" and .profile.test and .executable != null) | .executable')
/usr/bin/time -l "$binary" measure_growing_cast --ignored --nocapture --test-threads=1
```

### Local development results

Two consecutive runs on an arm64 Mac with a GPU used the same inputs and queue waits. Other development work ran concurrently. The growth process used 7.42 and 7.44 seconds of user CPU time over 42.24 and 35.38 seconds elapsed, including setup and compaction. Treat the rates as observations under load. They do not measure rendered frames per second.

| Measurement | Run 1 | Run 2 |
| --- | ---: | ---: |
| 12 complete additions | 36.58 s | 28.15 s |
| Stage and accept, cumulative | 28.09 s | 20.98 s |
| Generate deltas, cumulative | 5.82 s | 4.86 s |
| Refresh and wait, cumulative | 2.68 s | 2.30 s |
| Complete additions per second | 0.33 | 0.43 |
| Window changes per second | 56.41 | 20.59 |
| Growth process peak resident memory | 51.7 MiB | 55.0 MiB |
| Separate 300,000-point test, full upload mean | 22.35 ms | 13.72 ms |
| Same test, single-point upload mean | 14.96 ms | 11.52 ms |

In both runs the 12 generated deltas totaled 14,128 bytes as compact JSON versus 9,929,471 bytes of full scene and map data. Compaction saved 9,088,197 logical bytes. Verifying and publishing the pinned sources remained the largest cost. A separate two-alias test changed a single sample's color. The delta used 570 of 106,420 bytes. The renderer reused seven surfaces and issued one 16-byte point write on the eighth, with no new point buffers.

With `CARGO_PROFILE_DEV_OPT_LEVEL=1 CARGO_PROFILE_DEV_DEBUG=0` exported before compiling the same harness, two additional runs completed the 12 additions in 3.37 s and 1.40 s (3.56 and 8.56 per second). The cumulative stage and accept times were 2.25 s and 1.05 s. Generating the deltas took 453 ms and 222 ms, refreshing and waiting took 668 ms and 130 ms. Window changes measured 315 and 414 per second. Peak process residency was 45.2 and 45.4 MiB. Byte counts and all assertions matched the default development runs. The concurrent workload varied. These figures are observations for this cast, not a frame rate or a guarantee for larger worlds.
