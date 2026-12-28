# Editable particle worlds

A library holds independently versioned entity projects and composed scenes. The editable source owns part names, hierarchy, poses, brush history and raw point IDs. The scene owns instance placement and pins exact entity revisions. The running MCP session has its own camera and playback clock. Accepting a source change leaves the scene unchanged until its pin is updated. Publishing a scene leaves the running session unchanged until an explicit load.

This branch reads and writes **entity v5, Studio project v3, VXC v6 and VXPACK v6 only**. Other versions are rejected. There is no automatic migration. Retain the original files and a matching toolchain for older work. Media catalogs, calibration records and storyboard events have their own version contracts.

## From external segmentation to particles

Use a human-reviewed layer export or a segmenter's aligned masks. To invoke an external model directly, follow [segmentation and inpainting](MODEL_PLANES.md). The model supplies labels and inferred pixels. The engine owns part placement and point identity. The CLI resolves image file names from the process working directory. The portable `split` operation takes the same `input` with row-major RRGGBBAA hex strings in place of files and an outer `size: [width,height]`. Supply straight-alpha images of identical dimensions, including the transparent margins.

```sh
LIB=target/library
voxlet entity edit "$LIB/ground" --request '{
  "mode":"split","entity_id":"ground","max_vxc_bytes":4000000,
  "input":{"kind":"segments","parts":[
    {"id":"base","role":"ground","image":"stage.png","mask":"base.png",
     "fill":"backing.png","tile_size":128},
    {"id":"body","role":"body","image":"stage.png","mask":"body.png","pivot":[90,120]},
    {"id":"detail","role":"detail","parent":"body","image":"stage.png","mask":"detail.png"}
  ]}}'
```

- Order planes back to front. At the front view each subsequent plane is 1.75 units closer along negative Y. Keep separate planes for overlaps. A `parent` sets the transform hierarchy independently of depth. An omitted pivot uses the selected bounding box center. An explicit `pivot` is in pixels from the top left of the entire canvas. Pixel centers are at half integers.
- Supply transparent cutouts directly, or add a `mask`. The default `channel: "luma"` requires both alpha and luminance at least 128. Use `"alpha"` to check only alpha. A separate `fill` is already isolated backing art for this part. Only pixels absent from its selected artwork become `inferred` samples. Check the exposed areas by moving the front part aside. Partial alpha changes disc area. Use live drawings for exact translucent artwork.
- A source pixel at column 134, row 25 in a 128-pixel grid is addressed as `base.tile.1.0 / ink / p134_25`. Without tiling it belongs to `base`. Tile children inherit their parent's pivot. Empty tiles have no record. Tile boundaries limit neighborhood brushes. A drag across a boundary does not change the point's stable source name or ownership.
- For an untiled surface, query `describe` first. For imports read `source_point_counts`, `partial_alpha`, `vxc_bytes` and `warnings`. Dense art can exceed the cost of a flat image. Choose a tile size from the edit footprint and draw budget. Smaller tiles increase part and draw counts. Use coarser source art when full-detail samples exceed engine limits. Progressive rendering changes runtime detail while the source keeps all named samples.

## Change one sample

```sh
voxlet entity query "$LIB/ground" --request '{"op":"history"}'
voxlet entity query "$LIB/ground" --request '{"op":"checks"}'
voxlet entity query "$LIB/ground" --request '{"op":"source","rep":"dots","part":"base.tile.1.0","patch":"ink","point_id":"p134_25"}'
```

For `entity edit "$LIB/ground"` substitute a confirmed address and `history.active_revision`. Copy the patch-local point fields from `evidence.source.data.point` and change only the intended values. This example replaces a complete sample.

```json
{"mode":"trial","operation_id":"surface_edit","base_revision":"ENTITY_REVISION",
 "changes":[{"rep":"dots","ops":[
   {"op":"update_point","part":"base.tile.1.0","patch":"ink","point_id":"p134_25",
    "point":{"pos":[1.5,0,3.5],"normal":[0,-1,0],"radius":0.79,"material":{"rgb":[198,160,103]}}}
 ]}]}
```

Use `add_point` for a fresh name. `update_point` preserves brush history. Later paint strokes can override the raw material. Both edits require unlocked shape and color. For reversible local hiding use a `draw` stroke with `effect.kind` set to `erase` or `restore`. `remove_point` deletes the source point, prunes its brush references and removes the patch when empty. Check dependent markers, morphs and policies. Always inspect the trial, preview the same view and [complete the project review](AUTHORING.md) before accepting. The initial split defaults to visual review.

## Coordinates and palette keys

For a pixel drawing at rest, `offset` locates the pivot relative to the parent pivot, or to the canvas origin for a root. `pivot` locates the pivot inside the drawing. A root with offset [20,12] and pivot [3,5] starts at [17,7] before rotation or motion. Segment import instead accepts absolute canvas pivots. A raw point's position is local to its patch.

For `recolor_visible`, read `pixel_colors` first. `from` names an existing palette key and `glyph` names the destination key. Supply `color` only when defining a fresh key. Only visible owned pixels on the selected beat are affected. Inspect hidden areas and other beats separately. For a particle surface use a paint stroke on named points.

## Grow a saved scene

Compose once under a library. Copy the resulting `scene_id` and the pins returned in `cast`. Use a fresh output directory for the initial composition.

```sh
voxlet entity edit "$LIB" --request '{"mode":"compose","output":"scenes/stage","cast":{
  "id":"stage","assets":{"floor":{"directory":"ground","rep":"dots"}},
  "actors":{"floor":{"asset":"floor"}}}}'
voxlet entity query "$LIB/scenes/stage" --request '{"op":"world_history"}'
```

For the next edit pass the **library root** again. Copy `base_revision` from the scene's history and use the committed source revision from a second project under `$LIB/prop`. The two revisions serve different purposes.

```json
{"mode":"world_trial","scene":"scenes/stage","base_revision":"HISTORY_TOKEN",
 "assets":{"item":{"directory":"prop","rep":"dots","revision":"ENTITY_REVISION"}},
 "actors":{"second":{"asset":"item","position":[14,-2,0],"yaw_deg":15}}}
```

- Supply complete records for changed IDs. Leave other records out. To update all instances of `floor`, change its asset pin. To change just one, add another alias and assign it to that actor. Preserve required approvals. Use `remove_actors:["second"]` to remove an instance. The last instance of an alias also releases that reference. Keep at least one actor. Cameras stay fixed.
- Inspect the returned `candidate_path` as a scene directory. Use `scene`, `preview_cpu`, `budget` or `scene_render`. Confirm the expected instances, frame and occlusion. The draft is separate from the active scene.
- Accept through `entity edit "$LIB"` with `{"mode":"world_accept","scene":"scenes/stage","base_revision":"HISTORY_TOKEN","candidate_revision":"CANDIDATE_ID"}`. Acceptance checks the snapshot, source pins and scene rules again. Use `world_discard` with the same fields to close a draft. Use `world_restore` with `revision` in place of `candidate_revision` to reselect an already published scene. A stale base fails even after a restore. Refresh history before retrying.
- The initial files stay in place. Subsequent snapshots live in `revisions/<scene_id>/`. A locked atomic update to `world.json` selects the published version. A publish or restore clears open draft pointers. Discard leaves snapshot data on disk. **Read the current `vxc_path` from `world_history`** for playback, checks and export. Root `scene.vxc` always represents the original composition.
- The entity compiler can reuse unchanged part geometry. The scene encoder reuses unchanged compressed particle tiers from a verified archive. Each revision verifies sources, assembles a scene and writes a self-contained snapshot with its address maps. Use [`world_compact`](WORLD_STREAMING.md#compact-inactive-history) to reduce storage for inactive publications while retaining restore points.

For repeated changes in a running session, [preview actor and point edits](LIVE_WORLD_EDITS.md) through `voxlet_world_edit` before creating a guarded trial. To change several editable sources and placements together, use [a grouped world trial](LIVE_WORLD_EDITS.md#publish-and-restore-a-group). Its asset paths belong to that world and a single restore switches the pins back together.

## Inspect and refresh

```sh
voxlet entity query "$LIB/ground" --draft surface_edit --request '{"op":"preview_cpu","rep":"dots","size":[800,600]}'
voxlet entity query "$LIB/scenes/stage" --request '{"op":"budget","max_vxc_bytes":4000000,"max_surface_bytes":12000000,"particle_budget":500000}'
```

Both queries also take a standalone VXC or scene recipe, a saved directory or an [actor preview](AUTHORING.md#preview-a-change-on-one-actor). Use `camera` for a saved preset ID and `time_ms` to inspect a frame. With `action`, specify `actor` for a cast. CPU previews use sampled poses and an orthographic depth buffer, with unlit particle discs, cards, live drawings and voxels. Inspect the returned PNG. Blending, deformation, lighting, effects, detail selection and edge quality can differ from GPU output. A CPU image cannot satisfy visual approval. Use `voxlet check` and visually inspect `voxlet render-qa` before delivering a scene or pack.

The budget counts full-detail instances before culling. Point and skin storage estimates exclude render targets, morph data and scratch space. Byte and particle thresholds are warnings. Frame rate remains unknown without measurement. `entity build` accepts `--max-vxc-bytes N` per representation. On a GPU host, use `voxlet bench ACTIVE.vxc --actors 0 --target-fps 60 --json` to compare the 95th percentile synchronous frame time with 16.67 ms for this cast. Keep resolution, adapter and detail settings fixed for comparisons.

In an MCP session, call `voxlet_load_scene` with the saved directory as `path`. When that directory advances, call it again with the same path and the previous `base_scene_id`. A matching refresh keeps the camera and unchanged actors' playback state. Changed bindings restart. Identical particle assets retain their GPU buffers when a renderer is active. Compatible point edits update dirty ranges. See [world streaming](WORLD_STREAMING.md) for `world_delta`, `region`, transfer measurements and GPU counters. Treat local unsaved scene edits and transient effects as disposable on refresh. Loading without a base starts a new session scene.

## Find and reserve a site

A site is a stable name for a use of one cast member. For example, a pier can have two seats with different anchors. Define each seat in `cast.sites` at composition or add it with `site_edits` on a world trial. Keep names stable across moves. The [worked brief](../skills/voxlet-craft/references/agent-worlds.md) shows an initial cast.

```sh
voxlet entity query "$LIB/scenes/canal" --request '{"op":"world_sites",
  "time_ms":0,"filter":{"near":"fox","purpose":"sketch","available_only":true}}'
```

The saved query opens the verified scene and samples its initial playback in isolation. Optionally supply a preset `camera` and a scene `time_ms`. A site's `actor` selects the instance. Its `marker` uses the existing part, anchor or particle address, resolved on the sampled pose. Omit it for the root. Composition checks all sites at time zero after applying any `perform` action. Unknown occupants, invalid references and markers that cannot resolve in that opening pose fail composition. A marker unavailable at a later sample is reported in `unresolved` and omitted from the ranked results.

The cast owns the `uses` strings and optional `occupied_by` actor ID. Omit `purpose` to include all uses. `available` means the site has no occupant. With `near` the result is ordered by 3D distance from that actor's current root to the site, then by site ID. Without `near`, distance is null and ordering is by ID. Check clearance, reach, support, visibility and authorization separately.

For in-memory or cross-platform authoring, pass the same filter as `inspection.site_filter` to the existing `scene` request. Each `samples[].site_query` uses the same physical pose as the other world markers at that camera and time, before view-only corrections. Pass `{}` to include all sites. Only a native saved directory maintains publication history.

For **live** positions, load the composed directory in native MCP and call `voxlet_observe_sites` with the filter object directly. A read samples the current camera and resident poses without advancing time. An occupant outside the window still holds its reservation. Undo unpublished previews or stage, accept and refresh before observing. A changed publication requires a refresh even after a restore to the same scene ID.

| Returned field | What it controls |
|---|---|
| `scene_id` | Pins the cast and source maps for review, refresh and recorded input. Site metadata participates in this identity and stays out of the VXC payload. |
| `base_revision` | Guards a durable world edit against the publication order, including restores. |
| `cursor` from live observation | Use as `expected_cursor` for the next `voxlet_send_packet`. Check per-target receipts and the subsequent pose. Live actions do not publish a world revision. |

For a durable reservation, pass the query's `base_revision` to the library. Read the candidate's sites, complete review, then [accept or discard](#grow-a-saved-scene).

```json
{"mode":"world_trial","scene":"scenes/canal","base_revision":"HISTORY_TOKEN",
 "site_edits":{"west-bank":{"op":"claim","actor":"fox"}}}
```

- `claim` requires a free site and an existing actor. `release` requires the current occupant ID. These checks protect consistency. The host decides who may act for that ID.
- `place` adds or replaces a free site with a complete `site`. `remove` requires a free site. Release an occupied site before replacing or deleting it. Removing an actor must leave all remaining references valid. Each site accepts one operation per trial.
- Put related site, actor and asset changes into one trial. If the result exactly matches the initial scene and the trial requests `world_restore`, verify that initial revision and restore it explicitly. On a stale base, read again before deciding whether the action still makes sense.
- Persistence is explicit. A claim does not move a character, run a clip, schedule a task or expire on logout. Reserve lasting changes through the repository and keep frame-by-frame control in the runtime.

For example, use this draft to extend the world with a new project while retaining the existing home and resident.

```json
{"mode":"world_trial","scene":"scenes/canal","base_revision":"HISTORY_TOKEN",
 "assets":{"tea":{"directory":"teahouse","rep":"dots","revision":"ENTITY_REVISION"}},
 "actors":{"shop":{"asset":"tea","position":[48,0,0]}},
 "site_edits":{"terrace":{"op":"place","site":{"actor":"shop","uses":["sketch"],
   "marker":{"part":"terrace","anchor":"seat"}}}}}
```

## Read a past state

```sh
voxlet entity query "$LIB/scenes/canal" --request '{"op":"world_changes","index":1}'
```

The index addresses `world_history.history`. Index 1 compares the first publication with its successor. Omit it for the most recent transition. A restore can repeat a scene ID at a later index. Both snapshots are verified, including when an older one must be reconstructed from a compacted delta. Changed actor, asset and site records include `before` and `after`. A missing record is null. A changed asset pin may affect many actors without changing their placement records. The response also flags environment and effective camera changes. Keep these internal records private.

To inspect an earlier pose, use a published `scene_id` and the host's recorded inputs. For just the authored pose pass `events:[]`. A replay returns `replayed_inputs` and omits the current write token.

```json
{"op":"world_sites","time_ms":500,"filter":{"purpose":"sketch"},
 "recording":{"scene_id":"PUBLISHED_ID","events":[
   {"time_ms":100,"seq":1,"kind":{"kind":"play_clip","actor_id":"fox","clip_id":"sketch"}},
   {"time_ms":200,"seq":2,"kind":{"kind":"seek_clip","actor_id":"fox","clip_id":"sketch","time_ms":80}}
 ]}}
```

The replay clock applies events through the target time in `(time_ms, seq)` order. Duplicate pairs fail. The inner seek time belongs to the clip. Other supported inputs are `set_param` with `actor_id`, `name` and `value`, `clear_param` with `actor_id` and `name`, and `camera_view` with `target`, `yaw_rad`, `pitch_rad` and `ortho_height_voxels`. Use camera events in place of a preset during recorded playback. The host supplies the recording and its provenance. The repository stores publications, so it cannot recover missing actions, movement packets or wall-clock times from two snapshots.
