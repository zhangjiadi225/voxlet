# Live actor and particle edits

A mounted cast already has verified asset pins, rig definitions and point addresses. Use `voxlet_world_edit` in a native MCP session to try a series of placements or paint strokes against those dependencies. Only `stage` writes a project or world trial. Publication still requires the [normal review and acceptance workflow](PARTICLE_WORLDS.md).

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
- Each successful apply or undo advances the generation. Undo removes one applied step, including its pending stroke or placement changes. An existing trial on disk stays intact. Explicitly loading a scene again clears the preview and outstanding work. Reload to switch edit kinds or paint a different alias after staging.
- While a preview is active, use this tool for roster changes. Direct add, remove, update, pack import, membership packets and scene saves are blocked to keep the session and its undo records aligned. An ordinary detached edit outside a preview invalidates pending work. Mount the directory again to resume.
- A renderer is optional. Inspect `voxlet_scene_graph` or `voxlet_validate` in a CPU-only session. `voxlet_render_view` uses the current preview when a GPU is available. Disk-based queries continue to see published files or an explicitly selected draft.

### Actor changes

`actors` upserts complete cast records by ID. Copy the previous record before changing a field if you want to preserve all other choices. Use `remove_actors` for removals. Combine both in one edit using distinct IDs. An actor can reuse an asset and equipment combination from the mounted cast. Use a formal `world_trial` to load new assets, introduce new fittings, remove actors with staging references or change their asset. A [region](WORLD_STREAMING.md#move-a-runtime-window) restricts changes to resident actors and available placements.

The simulation moves actor slots by ID, preserving the scene clock, camera, existing rigs and point buffers. Changing an action, sync group, phase, fitting or asset resets that binding. Deleting and then restoring a member recreates it from authored defaults. Undo restores authored placements and materials. It does not rewind time.

After reviewing the final configuration, stage the whole actor batch. The library and relative scene must identify the mounted directory.

```json
{"op":"stage","generation":13,"library":"/work","scene":"scenes/grid"}
```

The returned `trial` is a normal `world_trial`. Check its candidate before issuing `world_accept` with the matching `base_revision` and `candidate_revision`. Then [refresh the mounted scene](WORLD_STREAMING.md#refresh-a-mounted-revision). Staging performs the ordinary synchronous verification, including re-reading the pinned projects. Missing sources can block staging while leaving the preview available.

### Paint named particles

Use the source or `probe_region` query to obtain real point IDs from the pinned representation. This operation addresses one visible raw point set in a single patch. All actors sharing the alias see the change. Use a separate alias for independently editable copies. The example uses a tile imported from a segmented image.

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

The first stroke reads the verified address map on the worker. Later strokes reuse it. Use a new stroke ID per change. Paint replaces the material, with defaults of zero metallic and emissive intensity and roughness 0.65. The preview rejects hidden or unknown point IDs, locked colors and fitted variants. Use ordinary source trials for generated surfaces, geometry changes and fitted assets. No preview counts as approval evidence.

Poll and apply as above. Additional strokes can target the same alias. Stage them together with an entity operation ID.

```json
{"op":"stage","generation":3,"library":"/work","scene":"scenes/grid","operation_id":"ground_light"}
```

The result includes the source project directory, its `entry` and an `after_entity_accept` request. Staging converts actual point IDs into ordinary `draw` strokes and checks that the project's revision, artifact and calibration still match. Source policies, locks, stroke IDs and review requirements still apply. Review the entity trial and explicitly accept it in the project. Only then submit `after_entity_accept` as a world edit at the library root. This produces a separate world candidate for review and acceptance. One preview history targets either actors or one paint alias to avoid a partially written multi-project transaction.

### CLI preflight and protocol

For a one-shot check, use `entity query` with the published scene ID. The same planner validates the requested change and returns its scope without creating a session, image or trial.

```sh
voxlet entity query /work/scenes/grid --request \
  '{"op":"world_preview","base_scene_id":"0123456789abcdef","edit":{"actors":{"lamp2":{"asset":"lamp","position":[4,1,0]}}}}'
```

Native MCP hosts can import `VOXLET_WORLD_EDIT_TOOL`, `VoxletWorldEditRequest` and `VoxletWorldPreviewEdit` from `@voxlet/protocol`. The embedded mobile tool list excludes the native repository tool.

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
