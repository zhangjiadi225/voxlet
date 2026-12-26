# Edit and replay one particle part

Suppose the request is “give the needle a gold tip, sweep right and left once, and return to center.” The [sample dial](./dial.json) starts as one rigid part. The shaft, tip, hub and scale share a patch. Decide which points belong together by comparing the request with the source. The hub and scale should remain on the plate.

## Locate the boundary

Use an existing CLI from the repository root and a fresh directory. For an existing project, set `P` to its directory and skip `create`. For imported artwork, [start from aligned layers, a mask or a seed](../../../docs/AUTHORING.md#split-one-editable-target). Skip splitting if the requested part already exists. For a color-only request, paint the confirmed points on the original patch and keep the current hierarchy.

```sh
V=target/debug/voxlet
P=target/library/dial
"$V" entity edit "$P" --request skills/voxlet-craft/references/dial.json
REV=$("$V" entity query "$P" --request '{"op":"history"}' | node -pe 'JSON.parse(require("fs").readFileSync(0)).active_revision')
"$V" entity query "$P" --request '{"op":"describe"}'
"$V" entity query "$P" --request '{"op":"pick","rep":"dots","origin":[0,-10,3],"direction":[0,1,0]}'
"$V" entity query "$P" --request '{"op":"source","rep":"dots","part":"plate","patch":"ink"}'
"$V" entity query "$P" --request '{"op":"neighborhood","rep":"dots","target":{"part":"plate","patch":"ink"},"seed":"p3","radius":3}'
```

Look for `plate / ink / p3` under the ray. The adjacent `tick` shares its color while `p1` and `p2` have a different material. Growing by color from `p3` could include the scale and miss the shaft. Select the three needle IDs explicitly. Set the parent-local pivot at the hub. The default centroid would put the hinge at `p2`.

For other assets, inspect the locks, parent chain and existing clips first. If the request points to an area in a rendered view, use [`probe_region`](../../../docs/AUTHORING.md#selecting-particles-during-playback) to find candidate samples and confirm their ownership in `source`. For an existing rigid joint, see `set_joint` in [the authoring guide](../../../docs/AUTHORING.md#adjusting-a-rigid-joint). Keep uncertain membership open until another view or source layer resolves it.

## Try the changes together

Check that the queries returned the revision in `REV`. If it changed, read `history` and inspect again. After `split`, target `needle / ink / p3` for the paint stroke. The point keeps its name but changes owner.

The selected normals point along −Y, so the new joint rotates about −Y. A −35° turn moves the tip toward +X. Choose beats and thresholds for the intended movement. Here the tip is three units from the hub and should travel about 1.72 units to each side. Test it relative to the plate and protect the fixed tick with a separate ray at the first extreme.

```sh
"$V" entity edit "$P" --request '{
  "mode":"trial","operation_id":"sweep-1","base_revision":"'"$REV"'",
  "changes":[{"rep":"dots","ops":[
    {"op":"split","part":"plate","patch":"ink","ids":["p1","p2","p3"],"new_part":"needle","pivot":[0,0,0]},
    {"op":"draw","part":"needle","patch":"ink","stroke":{"id":"gold",
      "region":{"kind":"point","id":"p3"},"effect":{"kind":"paint","material":{"rgb":[255,196,53]}}}},
    {"op":"animate","part":"needle","action":"sweep","beats_ms":[0,250,500,750],"angles_deg":[0,-35,35,0]}
  ]}],
  "add_goals":{"rules":{
    "swing":{"rep":"dots","kind":"motion","goal":{
      "action":"sweep","moving":{"part":"needle","particle":{"kind":"point","patch":"ink","point_id":"p3"}},
      "reference":{"part":"plate"},"window_ms":[0,750],"axis":[1,0,0],
      "min_excursion":1.5,"cycles":1,"return_tolerance":0.1}},
    "scale":{"rep":"dots","kind":"posed_ray","action":"sweep","beat":1,
      "origin":[0,-10,4],"direction":[0,1,0],
      "expect":{"kind":"hit","target":{"part":"plate","patch":"ink"},"point_id":"tick"}}
  }}
}'
```

## Inspect the draft and reopen the project

```sh
"$V" entity query "$P" --request '{"op":"trial","operation_id":"sweep-1"}'
"$V" entity query "$P" --draft sweep-1 --request '{"op":"source","rep":"dots","part":"needle","patch":"ink","point_id":"p3"}'
"$V" entity query "$P" --draft sweep-1 --request '{"op":"action","action":"sweep"}'
"$V" entity query "$P" --draft sweep-1 --request '{"op":"trace","rep":"dots","action":"sweep","times_ms":[0,250,500,750],"marker":{"part":"plate","particle":{"kind":"point","patch":"ink","point_id":"tick"}}}'
"$V" entity query "$P" --draft sweep-1 --request '{"op":"render","action":"sweep","times_ms":[0,250,500,750],"views_deg":[[0,0],[30,10]],"detail":"full","compare_part":"needle"}'
```

Read `after.checks`, `tracks` and `eligible`. Check the tip's effective material, the played excursion and the fixed tick's position at all four samples. Inspect the images alongside `comparison.reference` with the needle omitted. The hub, scale and dark backing should remain. On other sources, inspect any `<new_part>_inferred` patch for gaps or a duplicate silhouette. A passing ray covers only that ray at that beat.

- **Wrong boundary or motion** — discard with `{"mode":"discard","operation_id":"sweep-1","base_revision":"<original revision>"}`. Re-read `history` and retry the corrected selection, pivot or angles under a fresh operation ID. Keep the original checks. On a previously accepted track use `angle` for a single beat.
- **Ready for review** — keep the draft pending for the human reviewer. Follow [acceptance and recovery](../../../docs/AUTHORING.md#repair-acceptance-and-recovery) using `sweep-1`, the original base, `after.revision` as `candidate_revision` and the render's `review` object with the actual reviewer supplied.
- **Reopen** — point `entity query` at the same directory and read `history`. Until acceptance, the base stays active and `--draft sweep-1` selects the proposal. After acceptance, confirm the active revision matches the candidate and repeat `source`, `action` and `trace` without `--draft`. Read `checks` to confirm the saved goals.
