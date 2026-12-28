# Live actor and particle edits

A mounted cast already has verified asset pins, rig definitions and point addresses. Use `voxlet_world_edit` in a native MCP session to try a series of placements or paint strokes against those dependencies. In a live session, only `stage` writes a project or world trial. Publication still requires the [normal review and acceptance workflow](PARTICLE_WORLDS.md).

## Preview a change

Start `voxlet mcp` and call `voxlet_load_scene` with a composed directory such as `{"path":"/work/scenes/grid"}`. Keep the returned `generation`. A standalone VXC has no pinned authoring inputs. Use `{"op":"status"}` in `voxlet_world_edit` to see the current generation, scene ID, history token, undo depth and resident actor records. While a job is outstanding the response omits the full actor list.

Each line below is a separate `voxlet_world_edit` argument object. Replace the example generation and job ID with the actual responses.

```jsonl
{"op":"prepare","generation":1,"edit":{"actors":{"lamp2":{"asset":"lamp","position":[4,1,0]}}}}
{"op":"status"}
{"op":"apply","job_id":1}
{"op":"undo","generation":2}
```

- A single read-only worker prepares each batch. `prepare` returns immediately with a job ID. Additional edits wait until the current job is applied or cancelled. Playback and observation can continue.
- Poll `status.job.state`. A job moves from `preparing` to `ready` or `failed`. Review its plan or error. Use `{"op":"cancel","job_id":1}` to drop the job. A cancelled worker can finish reading its private inputs before the next request starts.
- `apply` commits a ready result only on the session request thread. An early apply returns `preparing`. A changed generation or published history cannot commit. A busy writer lock or rejected upload keeps the successful plan available for retry. A failed preparation can be cancelled or consumed by an unsuccessful apply.
- Each successful apply or undo advances the generation once. Undo restores the entire last step, including every actor and painted point it changed. You can mix edit kinds and aliases across successive steps. An existing trial on disk stays intact. Explicitly loading a scene again clears the preview and outstanding work.
- While a preview is active, use this tool for roster changes. Direct add, remove, update, pack import, membership packets and scene saves are blocked to keep the session and its undo records aligned. An ordinary detached edit outside a preview invalidates pending work. Mount the directory again to resume.
- A renderer is optional. Inspect `voxlet_scene_graph` or `voxlet_validate` in a CPU-only session. `voxlet_render_view` uses the current preview when a GPU is available. Disk-based queries continue to see published files or an explicitly selected draft.

### Mix actors and paint in one step

Use one `edit` to add or move actors, remove others and paint one or more resident assets. In this example `tile0` and `tile1` are two asset aliases, and `old_lamp` is an existing actor. Read the mounted actor records and use real point IDs from the asset's source map.

```json
{
  "op": "prepare",
  "generation": 1,
  "edit": {
    "actors": {"lamp2": {"asset": "lamp", "position": [4, 1, 0]}},
    "remove_actors": ["old_lamp"],
    "paint": [
      {"asset":"tile0","part":"tile.tile.0.0","patch":"ink","id":"glow","point_ids":["p1_0","p2_0"],"material":{"rgb":[251,9,109]}},
      {"asset":"tile1","part":"tile.tile.0.0","patch":"ink","id":"glow","point_ids":["p1_0"],"material":{"rgb":[6,220,250]}},
      {"asset":"tile0","part":"tile.tile.0.0","patch":"ink","id":"core","point_ids":["p1_0"],"material":{"rgb":[251,18,9]}}
    ]
  }
}
```

The worker checks the complete request against the mounted version. A failed stroke or an invalid actor rejects the batch. Review `status.job.plan`, then call `apply` with the returned job ID. Strokes run in array order. Here the last stroke sets the final material of `tile0` point `p1_0`. The other two points retain their own colors. Stroke IDs must be unique per asset throughout the active preview. Different aliases can use the same stroke ID, even when they share a source directory.

`painted` counts distinct points whose final packed material changed. The renderer validates all target buffers before writing the first range. When it needs a full editable upload, a rejected upload leaves the actors, samples, generation and undo history intact. Retry the same apply job or undo generation after resolving the cause.

### Actor changes

`actors` upserts complete cast records by ID. Copy the previous record before changing a field if you want to preserve all other choices. Use `remove_actors` for removals. Combine both in one edit using distinct IDs. An actor can reuse an asset and equipment combination from the mounted cast. Use a formal `world_trial` to load new assets, introduce new fittings or remove or rebind an actor referenced by staging. Follow and contact bindings also protect referenced actors from removal or asset and equipment replacement during previews. A [region](WORLD_STREAMING.md#move-a-runtime-window) restricts changes to resident actors and available placements.

The simulation moves actor slots by ID, preserving the scene clock, camera, existing rigs and point buffers. Changing an action, sync group, phase, fitting or asset resets that binding. Deleting and then restoring a member recreates it from authored defaults. Undo restores authored placements and materials. It does not rewind time.

After reviewing the final configuration, stage the whole actor batch. The library and relative scene must identify the mounted directory.

```json
{"op":"stage","generation":13,"library":"/work","scene":"scenes/grid"}
```

The returned `trial` is a normal `world_trial`. Check its candidate before issuing `world_accept` with the matching `base_revision` and `candidate_revision`. Then [refresh the mounted scene](WORLD_STREAMING.md#refresh-a-mounted-revision). Staging performs the ordinary synchronous verification, including re-reading the pinned projects. Missing sources can block staging while leaving the preview available.

### Paint named particles

Use the source or `probe_region` query to obtain real point IDs from the pinned representation. Each stroke addresses a visible raw point set in a single patch. For a single stroke, `paint` also accepts an object. All actors sharing the alias see the change. Use a separate alias for independently editable copies. The example uses a tile imported from a segmented image.

```json
{
  "op": "prepare",
  "generation": 1,
  "edit": {
    "paint": {
      "asset": "tile0",
      "part": "tile.tile.0.0",
      "patch": "ink",
      "id": "highlight1",
      "point_ids": ["p3_0", "p4_0"],
      "material": {"rgb": [251, 9, 109]}
    }
  }
}
```

The first stroke reads the verified address map on the worker. Later strokes reuse it. Use a new stroke ID for each change on that alias. Paint replaces the material, with defaults of zero metallic and emissive intensity and roughness 0.65. The preview rejects hidden or unknown point IDs, locked colors and fitted variants. Use ordinary source trials for generated surfaces, geometry changes and fitted assets. No preview counts as approval evidence.

Poll and apply as above. For any history containing paint, supply an `operation_id` when staging. Use the current generation from `status`.

```json
{"op":"stage","generation":3,"library":"/work","scene":"scenes/grid","operation_id":"ground_light"}
```

Read the returned `kind` before saving.

- **`entity_trial`** applies when only one alias has paint and the actor roster is unchanged. Review the source `entry`, accept it in the returned project and submit `after_entity_accept` at the library root to preview the updated world.
- **`world_trial`** covers actor changes alone, several painted aliases, or any combination of actor changes and paint. Inspect `trial.candidate_path` with `check` and `render-qa`. Inspect each affected source under `trial.asset_trials[alias].directory` relative to the library. All participants share one `candidate_revision`.
- **`review_required`** keeps the entire group pending. For each member with `review_required: true`, use the returned `review.operation_id` as `--draft` in its project. Inspect checks and render the draft. Run the usual [entity acceptance](AUTHORING.md) with that operation ID, its `review.base_revision`, the member's `revision` as `candidate_revision` and any required image review. This only affects the private branch. Repeat the identical stage request to assemble the world candidate. A discarded asset draft needs a new operation ID.

### Publish and restore a group

`world_trial` also accepts direct, guarded source changes without a running preview. Send the request to `voxlet entity edit` or `voxlet_entity_edit` at the library root. Use the history token of the mounted world. Each `asset_edits` key names a retained alias and takes the same list of changes as an entity trial. This permits structural edits alongside placement changes. Use `assets` to add other pinned projects. Replacing and editing the same alias in one request is rejected.

```json
{
  "mode": "world_trial", "scene": "scenes/grid",
  "base_revision": "HISTORY_TOKEN", "operation_id": "move_two_parts",
  "actors": {"lamp2":{"asset":"lamp","position":[4,1,0]}},
  "asset_edits": {
    "tile0":[{"rep":"dots","ops":[{"op":"draw","part":"tile.tile.0.0","patch":"ink",
      "stroke":{"id":"light","region":{"kind":"point","id":"p1_0"},"effect":{"kind":"paint","material":{"rgb":[255,169,42]}}}}]}],
    "lamp":[{"rep":"solid","ops":[{"op":"move_patch","part":"stand","patch":"rim","delta":[0,0,0.5]}]}]
  }
}
```

The direct response contains the trial fields at the top level. If review is required, perform the same steps above and resubmit the identical request. Change the operation ID when changing the payload for that history token. To replace scene relationships, include `interactions` with the same [follow and contact rules](MOTION_LINKS.md) as `cast.environment.interactions`. An empty object clears the list. Removing an actor also removes rules that reference it.

Use `world_accept` with the returned `base_revision` and `candidate_revision`, or `world_discard` to close the draft. On acceptance the engine checks the original project histories, repeats each edit under its frozen policy, verifies the new artifacts and evidence, then reassembles the cast. A missing file, stale source or failed review leaves the published scene untouched. Fix missing inputs and retry, or refresh a stale session before editing again.

The world owns its edits. Each changed alias gets an editable branch under the scene's `.world-assets/` directory. A `world_trial` can advance a published alias on its branch. Only the batch can introduce a new private branch, so copying the path from a pending review cannot publish one member early. Other aliases and other scenes keep their original pins even if they started from the same project. The shared source indexes stay unchanged. Find current project paths in `world_history.cast.assets`. Keep this directory with the world for future edits. Private branches and abandoned drafts stay outside library search.

One atomic replacement of `world.json` publishes the complete cast. A process interrupted before that replacement can leave unreferenced files. Reopen `world_history` to check which revision is active and repeat the same trial if necessary. After publication, [refresh](WORLD_STREAMING.md#refresh-a-mounted-revision) or issue one `world_restore` with the **new** history token and the previous `scene_id` to restore all placements, relationships and project pins. Restoration adds a history entry.

### CLI preflight and protocol

For a one-shot check, use `entity query` with the published scene ID. The same planner validates the requested change and returns its scope without creating a session, image or trial.

```sh
voxlet entity query /work/scenes/grid --request \
  '{"op":"world_preview","base_scene_id":"0123456789abcdef","edit":{"actors":{"lamp2":{"asset":"lamp","position":[4,1,0]}}}}'
```

Native MCP hosts can import `VOXLET_WORLD_EDIT_TOOL`, `VoxletWorldEditRequest`, `VoxletWorldPreviewEdit` and `VoxletWorldPaint` from `@voxlet/protocol`. The embedded mobile tool list excludes the native repository tool.

## Reproduce the development benchmark

The two ignored tests use the same native CLI test binary and GPU. Each starts from the [growth fixture](WORLD_STREAMING.md#reproduce-the-measurements) with 16,384 unique points, four asset aliases and four actors. Both add the same 12 actors. The first publishes and refreshes after every placement. The second prepares and applies 12 previews, stages and accepts once, and refreshes from the final delta. It asserts that the published actor records match the preview. It then measures 12 individual point changes with the source index unchanged.

```sh
binary=$(cargo test --locked --offline -p voxlet-cli --bin voxlet --no-run --message-format=json |
  jq -r 'select(.reason == "compiler-artifact" and .target.name == "voxlet" and .profile.test and .executable != null) | .executable')
"$binary" mcp::world::tests::preview --nocapture --test-threads=1
/usr/bin/time -l "$binary" measure_growing_cast --ignored --nocapture --test-threads=1
/usr/bin/time -l "$binary" measure_live_world --ignored --nocapture --test-threads=1
```

The commands use macOS `time`. The harness executes handlers in-process and includes worker scheduling, status polling and GPU queue waits. It excludes external agent latency, stdio transport, rendering and human review. Compare the measured addition and final publication phases. Whole-process time and memory also cover fixture setup and different follow-up operations. The batched workflow retains one published change instead of twelve intermediate revisions.
