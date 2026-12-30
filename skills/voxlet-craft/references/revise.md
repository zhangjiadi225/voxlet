# Edit a saved project

Use Node 18+ with the installed Voxlet CLI. From this skill's directory run the following commands. If a wrapper is required, put `--cli ./voxlet.mjs` immediately after the script name and run from the wrapper's directory using the full script path. All native calls, including checks and previews, go through that wrapper. Each call counts separately.

## Find the editable source

Read the handoff and locate the referenced project (`entity-build.json`). For a placed actor read the saved scene's `cast.json` first and match its asset directory, representation and revision. Use `baseScene` for that scene. A mismatch means the pinned actor and active project differ. Resolve the intended revision before editing. A standalone playback file cannot restore the project.

```sh
node scripts/revise.mjs inspect library/actor
node scripts/revise.mjs inspect library/actor '{"rep":"solid","baseScene":"library/scenes/take"}'
```

One read-only query returns the active revision, original checks, pending operations, locks, actions and source path. For baked pixel layers, `colors` maps each key to its hex color followed by every layer using it, and `cells` counts source cells including hidden ones. Check neighboring layers, trim and shadows. Use `pixel_colors` for actual visible samples at each beat. Resolve shared actor scope, drafts and calibration before making a new independent project.

## Inspect a surface rig

Pass the last argument inline or as a file. Select only the parts you need. With no scene, use just `space.parts` and optional `space.actions` for local data.

```sh
node scripts/revise.mjs inspect library/actor space.json
```

```json
{
  "rep": "solid", "baseScene": "library/scenes/take",
  "space": {
    "actor": "workshop", "parts": ["hand.r", "wrench", "workbench"],
    "actions": ["idle"], "camera": "front", "times_ms": [0, 2600],
    "patches": [{"part": "workbench", "patch": "tabletop"}]
  }
}
```

- `space.rig` includes parents, local pivot offsets, axes, angle limits, anchors and available patch names. An angle key uses one axis. `rotation_dof` describes full transform rotation under the declared limits. Respect motion locks independently. `space.keys` preserves original key times on the selected chains, including representation overrides. Independent keys can fall between beats.
- With `baseScene`, one extra query samples the saved action in world space. Choose the actor if several instances match. The default is the first camera at 0 ms. Check placement, camera definitions, actual clip and local clock. `actions` selects source keys only. Each sampled part includes its pivot, named anchors and world-axis bounds of the decoded surface discs. A patch isolates a support surface from other geometry on that part. Empty or hidden geometry can give unknown bounds.
- To measure support directly, add native [scene probes](../../../docs/AUTHORING.md) under `space.probes`, e.g. `{"foot":{"kind":"support","actor":"mira","feet":[{"part":"wheel.r","anchor":"foot"}],"floor_z":0,"tolerance":0.2}}`. For a raised surface replace `floor_z` with a `platform` containing its actor, part and optional patch. Inspect the reported height and gap at each foot.

## Change a layer across all its drawings

For one standalone palette-backed entity, choose the parts and colors. Pass a JSON file or inline JSON. Replace the example IDs, times and keys with inspected values. Pick a **new** output directory under an existing parent, outside the original.

```sh
node scripts/revise.mjs recolor original/actor candidate '{"revision":"<active>","rep":"front","colors":{"fabric":{"x":"#216069","y":"#52aabb"},"seam":{"z":"#194050"}},"intent":"Teal fabric","keep":"Preserve trim and timing","previews":[{"action":"idle","time_ms":0,"size":[640,480]}]}'
```

This affects every use in each selected layer, including rest and hidden drawings. Shared keys split at the original width. Keep the original alpha. The tool refuses color locks, unknown keys, changes to live artwork and exhausted key spaces. For just one beat use a guarded `recolor_visible` trial instead. For a live tile use `edit_drawing`. For a surface use a trial with `recolor_patch` on the confirmed patches. A cast with shared instances needs a scoped draft preview.

The result keeps the create request, independent project, both check reports and a draft `handoff.json`. Playback and source paths are relative to their project, project and image paths to the handoff. The first snapshot precedes file checks and CPU previews. Reopen the candidate via `inspect` before retrying interrupted work. Use the next command with a fresh report directory to repeat checks without creating the candidate again.

## Record any existing candidate

Run as soon as a new playable revision exists. Supply both scene directories for a saved cast. For an unaccepted project trial give its `operation` ID instead of the scene fields and inspect the saved cast separately with the draft. Omit previews if you have other captures.

```sh
node scripts/revise.mjs handoff original/actor candidate/actor review '{"revision":"<original>","rep":"solid","baseScene":"original/stage","scene":"candidate/stage","previews":[{"camera":"study","time_ms":500}]}'
```

Recolor costs five native calls for a normal single representation with pack, plus one per preview. Handoff costs four plus one for a scene and one per preview. Scene previews follow the saved action unless you provide both actor and action. Use a fresh output directory outside the original project and scene.

The new report directory gets a `README.md` before captures start. Read it with `handoff.json` and `checks.json`. Editing the generated note stops its automatic updates. A delivery-level note can link to it and add the author's observations. Check pending steps in the JSON after any interruption. Compare named rules, including existing failures, newly failing and unknown results. Arrays count as one changed path. A geometry match covers sampled ownership and transforms only. Source comparisons cover old action definitions. A new shared prop can still enter an old frame.

## Check a saved action

Use `node scripts/revise.mjs handoff original/actor candidate/actor review handoff-request.json`. Replace the example times, anchors and tolerances with the intended events and world units for this work.

```json
{
  "revision": "<original>", "rep": "solid",
  "baseScene": "original/stage", "scene": "candidate/stage",
  "intent": "Strike the block once", "keep": "Keep the idle pose and both cameras",
  "motion": {
    "actor": "workshop", "action": "strike", "times_ms": [300, 500, 650],
    "cameras": ["front", "oblique"], "size": [640, 480],
    "distances": {
      "grip": {"first":{"part":"hand.r","anchor":"grip"}, "second":{"part":"hammer","anchor":"grip"}, "max":0.15},
      "contact": {"first":{"part":"hammer","anchor":"face"}, "second":{"part":"block","anchor":"top"}, "times_ms":[500], "max":0.2},
      "release": {"first":{"part":"hammer","anchor":"face"}, "second":{"part":"block","anchor":"top"}, "times_ms":[650], "min":2}
    },
    "compare": {"idle":[0, 600]}
  }
}
```

- `motion` adds one scene query plus a CPU preview per key time and camera. The optional `action` must match the saved action and never overrides it. Omit `cameras` to use all saved views. Use `previews` only for extra captures. Verify the actual clip and clock before interpreting the poses.
- Each optional distance uses two markers on the selected actor. Override `actor` on either endpoint for another participant. Omit `anchor` for a pivot. Extra distance times add no images. Bounds are inclusive. Omit both for measurement alone. These samples cannot prove continuous contact, surface alignment or visibility.
- `compare` requests two extra previews per original action time and camera. It plays that action explicitly on the same actor in each scene. Original images come from a temporary scene copy. A changed PNG flags a full-scene difference. Check the cast diff for other causes. An unmatched actor, camera or action leaves a gap. Omit `compare` to compare source definitions only.

Read the report even on a nonzero exit. It can flag failed or unknown requested measurements, unexpected playback, old frame differences or incomplete checks. CPU images omit effects and can differ in lighting and deformation. Review the images, record the ones actually seen and describe remaining gaps. Keep the complete project, original source, saved scenes and linked images. Before shipping run the required GPU checks and inspect all outputs. The report never approves a candidate.
