# Continuous control of one surface part

## Inspect the project

Call `voxlet_entity_query` with the project as `path` and `{"op":"history"}` as `request`. Record `active_revision`, `capabilities.source_versions`, `capabilities.key_ops` and `capabilities.runtime_capabilities`. Then query `{"op":"describe"}` and check that `revision` still matches. Inspect the following fields under `evidence`.

- `schema_version` gives the source version. `parts[part].source` gives the parent, limits and locks. `representations[rep].sources[part]` gives the local axis and pivot offset. Check the children that will follow the part.
- `params` contains numeric ranges, defaults and the `allow_host` and `allow_action` permissions. `drivers` maps IDs to their inputs, targets, representation scopes and samples. Use an unfiltered description before editing shared declarations. A part selector limits the returned drivers and parameters.
- `actions` gives the existing motion and parameter tracks. Check the whole motion range before adding any rotation. Preserve the fixed base. If a suitable host-writable parameter already drives only the intended parts, use it directly and skip the edit.

Use `voxlet schema entity-edit --schema` or `voxlet://schemas/entity-edit` for the operation examples in `changes.items.properties.ops.items.allOf`. Check for v4, the specific key operations and `rig_drivers` before adding control. If the tool lacks support, retain the current revision and any valid earlier draft, report the missing operation and show only the evidence available. Respect locks and never use a calibration proposal to bypass a restriction.

## Trial a bounded rotation

This request extends the v2 or v3 example with a new surface driver. Its existing swing reaches 45° within an 80° upper limit. A 30° offset keeps the combined pose within range. Substitute the actual project IDs, axis and safe range, choose a fresh operation ID and copy the current revision. Send the object as `request` to `voxlet_entity_edit` with the project as `path`.

```json
{
  "mode": "trial",
  "operation_id": "bar-control-1",
  "base_revision": "replace_with_active_revision",
  "changes": [{
    "rep": "solid",
    "ops": [
      {"op":"upsert_param","part":"bar","name":"deflection",
       "spec":{"kind":"scalar","unit":"ratio","default_value":0,"min":0,"max":1}},
      {"op":"upsert_driver","part":"bar","driver_id":"deflect_bar",
       "spec":{"rep":"solid","scope":"actor_pose",
         "input":{"kind":"param","param":"deflection"},
         "target":{"kind":"bone_angle","part":"bar","axis":[0,1,0]},
         "samples":[
           {"input":0,"value":{"kind":"scalar","value":0}},
           {"input":1,"value":{"kind":"scalar","value":30}}
         ]}}
    ]
  }]
}
```

Verify `candidate_schema_version` is 4, `active_revision` remains the original and `entry.candidate_revision` identifies the result. Query the candidate with top-level `draft` set to the operation ID. Check `describe`, `checks` and the saved `trial` audit. A failed check prevents acceptance. An unchanged or locked part needs no attempt to rewrite the source.

## Compare the original and the candidate

1. Query `{"op":"artifacts"}` for the original and the draft. For each, use `voxlet_load_scene` on the project-relative `build.representations[rep].vxc_path`. Match `preview_actor` from the corresponding description. Keep the same view, size and action time, using the same play packet from `representations[rep].play` and the same initial time step if needed.
2. Capture an original frame and a draft frame without an override. For the draft, send `{"packet":{"cmd":"setAgentParam","actor_id":"ACTOR","name":"deflection","value":0.5}}` via `voxlet_send_packet`. Substitute the observed actor ID. Repeat with `1` and then `0`. After each step use `voxlet_render_view` without a timestamp to capture the live pose. Omit `step_ms` during comparisons so the clock stays fixed.
3. Check `observations[actor].params` for the matching ID, effective value and source. An explicit zero is still a host override. Send `{"packet":{"cmd":"clearAgentParam","actor_id":"ACTOR","name":"deflection"}}` and inspect again. Expect the underlying action track or default. Repeat at a time with a nonzero track when available. Only expect zero and clear to match if their effective values coincide.
4. Compare the moving tip, pivot and fixed base in all images. State any missing visual evidence. Keep the draft separate until all checks and required review allow explicit acceptance.

For a concrete nonzero case, `voxlet schema entity-v4 --example` already declares the driver and has a `deflection` track. At 150 ms in `swing`, the track requests 0.25. Setting zero removes the extra rotation while clearing restores 0.25. Use the observed clip clock to confirm the sample.

## Leave a reviewable draft

When `visual_review` is true, collect project evidence separately from the live
parameter sweep. Query the project with top-level `draft` equal to the operation
ID, for example with `request: {"op":"render","action":"swing","times_ms":[0,150,300]}`.
Omit `reps` for all representations. Check the returned `revision` against
`entry.candidate_revision`. Inspect all relevant frames. Preserve the returned
`review.images` map, including its capture metadata. Only an authorized reviewer
can supply their own name and return the complete `review` object on acceptance.
Leave the original active and deliver the operation ID and evidence when approval
is pending. A live preview of a host override is additional evidence of behavior.

## Other ordinary v4 edits

| Operation | Scope and lock | Before applying | Invalid example |
| --- | --- | --- | --- |
| `upsert_param` | Shared, motion | Check the edit part and all consumers of a changed declaration. | A default of 2 in a range of 0 to 1 |
| `upsert_driver` | Motion, surface playback | Keep the original target part and representation scope. Omitting `spec.rep` makes it shared. | Replacing a scoped driver with a shared one |
| `remove_driver` | Motion | Match the original part and scope. Removal retains the parameter. | Removing a child driver through the parent part |
| `upsert_morph_target` | Surface, shape | Use a named point or exact generated address. Copy the trial base revision into `spec.base_geometry_revision`. | Reusing a point from a stale revision |
| `remove_morph_target` | Surface, shape | Resolve dependent drivers and action tracks first. | Removing a morph while an action still uses it |
| `set_appearance_track` | Surface, motion | Replace both channels of an existing action. Preserve wanted visibility and material keys. Use the surface's `material_ids`. | Two visibility keys at the same millisecond |

Within these six operations, guarded calibration permits only `upsert_driver` with an explicit representation and a bone or morph target, and `upsert_morph_target`. It also requires the calibration revisions, authorized parts, operations and budget. For pixel layers use their supported poses and keys.
