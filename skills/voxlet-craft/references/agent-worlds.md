# From a brief to a world that can grow

Start from what the user wants to see or do. Keep persona, private memory, schedules, permissions and the user's world rules with the host. Persist the visible designs, named places, accepted relationships and placements in the editable library. Keep a separate working area for attempts and delivery files.

## Pick a first result

> A fox who likes to draw lives in a canal town. When there is time, it sketches by the river.

Choose a moment that makes the brief legible. For example, the fox checks the opposite bank, touches the page with the pencil and looks up again. Keep the waterline clear of its face and the hand readable against the page. Preserve a distinctive feature from the user's design through each pose. A complete first view can include a home, a piece of riverbank and one usable place. Let later requests determine the rest of the map.

- For a drawing or shareable animation alone, make the approved poses and [export the selected cells](../../../docs/SPRITE_PLAN.md#share-selected-drawings). No scene, model weights, account or Voxlet player needs to travel with the result.
- For a returning resident, check the library with `find`, then read `history`, `describe` and the active cast before creating anything. Reuse the existing ID and design where applicable. Keep a character's actions separate from the location it visits. Give a repeated object one asset alias and a distinct actor ID per instance.
- For a new resident, use [reference analysis](../../voxlet-reference/SKILL.md) and [motion design](../../voxlet-motion/SKILL.md). Use existing art or an authorized art tool for complex drawings. Start from the master and key poses. Give each missing in-between the actual pair of neighbors with [guide and repair](../../../docs/SPRITE_PLAN.md#guide-and-repair-a-drawing). A blank guide slot is work remaining. Replace only the missing or rejected drawing. Inspect gesture, silhouette, contact and the loop before adding detail.

For a reviewed sheet, keep the verified `regions` candidate with its confirmed timing. Create a fresh editable project with `{"mode":"create","source": ...}` and the appropriate checks. Preserve the real license and any existing approval requirements. See [the sheet example](../../../docs/SPRITE_PLAN.md#try-it-with-voxbot) and [guarded editing](../../../docs/AUTHORING.md). Use a separate prop project for a seat or easel. Declare only uses supported by the design.

## Compose once

With existing projects under `$LIB/fox` and `$LIB/jetty`, replace the representation, action, part and anchor names below with names confirmed on those assets. A marker can name a part pivot alone. Omit the marker only when the actor origin is the intended point.

```sh
voxlet entity edit "$LIB" --request '{"mode":"compose","output":"scenes/canal","cast":{
  "id":"canal",
  "assets":{"artist":{"directory":"fox","rep":"pixels"},"pier":{"directory":"jetty","rep":"dots"}},
  "actors":{"fox":{"asset":"artist","action":"sketch"},"pier-west":{"asset":"pier","position":[16,0,0]}},
  "sites":{"west-bank":{"actor":"pier-west","uses":["sketch","rest"],
    "marker":{"part":"deck","anchor":"seat"}}}}}'
```

Inspect the full frame and a close view at contact. Check actual reachable geometry, scale, overlap, visibility and support. A use such as `sketch` is an authored label. The action still has to exist on the resident and be permitted. Use the resolved site position to align the resident's contact marker. Recheck the posed result before accepting. [Site commands and ownership](../../../docs/PARTICLE_WORLDS.md#find-and-reserve-a-site) cover claims, releases and live control.

## Continue from a prior visit

1. Read `world_history` at the scene directory. In a running session refresh the mount, then call `voxlet_observe_sites` with `{"near":"fox","purpose":"sketch","available_only":true}`. Use the saved `world_sites` query for a separate authored preview. If there are no usable results, check unresolved anchors and the loaded region before proposing construction.
2. Keep momentary motion in the simulation. When the user expects a change to survive, submit the site edit and any lasting actor changes together in a guarded `world_trial`. For a busy site, choose another plausible location or keep the prior activity. A release names the actual occupant. Re-read after a conflict.
3. For a request such as “add a teahouse upriver”, reuse the established horizon, scale, light and palette. Pin a new project and add only its actor and sites. Check the new area **and** the old view from the same camera. Verify existing IDs, source pins and occupancy in the draft. Keep new work out of the active view until it passes [review](../../voxlet-visual-qa/SKILL.md).
4. After publishing, compare `world_changes` against the intended change. Refresh the mounted scene and obtain a fresh control cursor. On restart, read the current publication again. Follow the host's policy for any interrupted activity.

## Deliver the right evidence

For an update about what happened, use [published changes and recorded inputs](../../../docs/PARTICLE_WORLDS.md#read-a-past-state). A reservation alone cannot establish that the fox finished a sketch. Base a recap on confirmed action receipts, frames and available times. Label re-enactments and missing intervals. For a scene film, use the pinned scene, actual camera, an [exact storyboard](../../../docs/ANIMATION.md) and inspected frames. For a pack or scene, run `voxlet check` and inspect `voxlet render-qa` output before delivery. Keep candidate files private until review is complete.

Return the result first, then the editable project location and any limitations. Share only the requested finished media or selected animation. Omit the library, personal context, other takes, receipts and source paths.
