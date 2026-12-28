# Voxlet style gallery · 风格画廊

In **Studio → Library** (素材库), select a work to play and edit it directly. Find *Paint the midnight* and *Flight of light* under **3D**. The first selection loads the original cast and camera. Save a copy to keep edits across page reloads.

For a preview, open **Studio → Playground → Style gallery** (演示库 → 风格画廊). Choose a subject to narrow the list, or search in English or Chinese. Click a card to play one cycle. **Edit a copy** opens the study as a separate work. Browsing never applies a look to your scene.

These ten original studies are [MIT-licensed](../../LICENSE). Each image links to a full-size GPU render. Each title opens an optional skill. Use the [style guide](../../skills/voxlet-craft/references/styles.md) when a user wants ideas. If they provide a reference, an established design or a specific direction, work from that.

| Preview | What to look for |
| --- | --- |
| [![Cinematic pixel](cinematic/preview.png)](cinematic/preview.png) | [**Cinematic pixel · 电影感像素**](../../skills/voxlet-style-cinematic/SKILL.md)<br>**The last watch** · Watch the meteor, then the keeper’s gaze. Steam, flame and harbor reflections have separate rhythms. The window light is drawn into the shot.<br>[Art and animation](cinematic/entity.json) · [Cast and camera](cinematic/cast.json) |
| [![Anime pixel](anime/preview.png)](anime/preview.png) | [**Anime pixel · 日系精细像素**](../../skills/voxlet-style-anime/SKILL.md)<br>**The wind courier** · Watch the planted feet and sword grip through a gust. The silk ribbons, ponytail and coat change silhouette on different beats. The eyelids have their own keys.<br>[Art and animation](anime/entity.json) · [Cast and camera](anime/cast.json) |
| [![Hi-bit 3D](hibit-3d/preview.png)](hibit-3d/preview.png) | [**Hi-bit 3D · 高精度立体像素**](../../skills/voxlet-style-hibit-3d/SKILL.md)<br>**Paint the midnight** · The easel rises and turns as the rifle drops away. A floating brush sketches the silhouette and picks up blue and gold. A spiral fills the frame before the model turns in the night sky.<br>[Prop and brush](hibit-3d/entity.json) · [Painted scenery](hibit-3d/setting/entity.json) · [Cast and camera](hibit-3d/cast.json) |
| [![Isometric diorama](isometric/preview.png)](isometric/preview.png) | [**Isometric diorama · 等距微缩世界**](../../skills/voxlet-style-isometric/SKILL.md)<br>**Maple crossing** · Follow the traveler from the lanterns across the red bridge. The far terrace grows from the path before the bell tower rises. The expansion repeats each cycle.<br>[Art and animation](isometric/entity.json) · [Cast and camera](isometric/cast.json) |
| [![Particle art](particle/preview.png)](particle/preview.png) | [**Particle art · 粒子艺术**](../../skills/voxlet-style-particle/SKILL.md)<br>**Flight of light** · Follow 3,226 named points from a spiral through a wave into butterfly wings. A single control changes shape on both sides while separate joints move the wings.<br>[Art and animation](particle/entity.json) · [Cast and camera](particle/cast.json) |
| [![Retro pixel](retro/preview.png)](retro/preview.png) | [**Retro pixel · 复古限色像素**](../../skills/voxlet-style-retro/SKILL.md)<br>**Beyond the pass** · A hooded traveler, a distant castle and a full moon share four colors. Watch the scarf and ravens break the stillness.<br>[Art and animation](retro/entity.json) · [Cast and camera](retro/cast.json) |
| [![Classic 16-bit](classic/preview.png)](classic/preview.png) | [**Classic 16-bit · 经典 16 位像素**](../../skills/voxlet-style-classic/SKILL.md)<br>**Gale Express** · Track the red seaplane over the bay. The propeller spins behind its cap as the shoreline and streaks of wind slide past.<br>[Art and animation](classic/entity.json) · [Cast and camera](classic/cast.json) |
| [![Cozy pixel](cozy/preview.png)](cozy/preview.png) | [**Cozy pixel · 治愈系像素**](../../skills/voxlet-style-cozy/SKILL.md)<br>**Rain at the bookshop** · Watch the sleeping cat breathe under the lamp. Rain on the glass, steam from the mug and a flickering candle each keep their own rhythm.<br>[Art and animation](cozy/entity.json) · [Cast and camera](cozy/cast.json) |
| [![Pixel illustration](illustration/preview.png)](illustration/preview.png) | [**Pixel illustration · 像素插画**](../../skills/voxlet-style-illustration/SKILL.md)<br>**Headland at sunset** · Follow the sail and terns past the lighthouse. Compare the poppies in the foreground with the broad shapes along the horizon.<br>[Art and animation](illustration/entity.json) · [Cast and camera](illustration/cast.json) |
| [![Voxel art](voxel/preview.png)](voxel/preview.png) | [**Voxel art · 体素艺术**](../../skills/voxlet-style-voxel/SKILL.md)<br>**Juniper and the fireflies** · Watch the fox turn its head, blink and flick the tip of its tail by the brook. The joints move box surfaces. Editing individual cells would require a voxel world.<br>[Art and animation](voxel/entity.json) · [Cast and camera](voxel/cast.json) |

## Compare an edit

Select a card with a sparkle in **Playground → Style gallery**. Preview **Original** and its local edit. Once both reach the sample time, switch versions to compare the two stills in place. Click the card to replay. **Edit a copy** takes the selected source into Studio. The library keeps the original. The [variation recipes](../../apps/studio/src/registries/studyVariations.ts) use only the existing studies.

| Study | First change | Check in both versions | Follow-up after reopening |
| --- | --- | --- | --- |
| Wind courier | Jade ribbons on all three drawings | 1,200 ms. Face, jacket, gold trim and ribbon silhouette | Recolor just the lightest silk swatch on `streamers` |
| Maple crossing | Add a tapered fourth storey and lift the spire | 4,000 ms. Lower floors, bridge, pilgrim and skiff | Ease the rise of `bell_tower` without retiming the traveller |
| Flight of light | Glide through the second wing beat | 3,500 ms. Compare the fold, then check the initial spiral and final dispersal | Ease both wing tracks and leave `pulse` and point IDs intact |

For a handoff exercise, save the chosen copy and reopen its project in a fresh session. Give the next editor the project and the follow-up alone. Record the source revision before and after, time to the first accepted result, model calls and usage if available, retries and failed steps, package bytes, changed protected areas and whether the next edit worked. Report successful local edits over attempts and distinguish an unreviewed draft from an accepted result.

## Try an edit

- **Pixel layers** — Open a copy of *The wind courier*. Under **Create → Local color → Edit colors**, select `streamers`, choose a red swatch and compare the change at 840 ms and through the full action. The six flat studies carry the editable grid, palette and layer ownership in the project. They have no custom check policies. Review the result before creating a new look.
- **Inspection** — Open *Paint the midnight*. With `subject` selected, seek to 1,210 ms for the easel, 9,550 ms for a brushstroke and 15,570 ms for the night reveal. The `inspection` group moves the scenery with the prop. Orbit to inspect the model against a screen-locked landscape. Open Create → Motion curves to edit the easel's [entry path](../../docs/MOTION.md). The [brush tip](../../docs/MOTION_LINKS.md) drives 15 outlines and 11 color strokes. Retime the brush alone and check that the outlines follow it. The final gold uses a separate radial [reveal](../../docs/STAGING.md).
- **Surface animation** — Open *Flight of light*. Select **Time → Pose** in the timeline, enter `0`, `0.5` or `1` under **Override pulse** and press Enter for a spiral, wave or wings. The wing joints keep moving while the shape is held. **Clear** returns control to the action track. The host controls the same parameter on actor `subject`. No microphone is involved.
- **Geometry** — All ten copies support camera and storyboard editing. Surface projects retain the cast, pinned source documents and compiled scene together. In a downloaded project follow the primary source's `drawing.path` to its `documents` and `cast`. Studio checks the revisions and recompiles the sources against the saved playback bytes on reopen. Use **Create → Motion curves → Edit current motion in a copy** for unlocked tracks. This starts a new work from the source cast. For geometry edits retain the original project, edit the extracted source separately and update only its pin when composing a new scene. Keep point addresses and the base geometry revision in sync when [editing a morph](../../skills/voxlet-craft/references/driver-edits.md).

## Reproduce the covers

Use a development CLI with a GPU adapter. From the repository root, run the following commands to regenerate just two covers. Omit the study names to regenerate all ten.

```sh
cargo build --locked -p voxlet-cli
node examples/styles/preview.mjs anime cinematic
```

Set `VOXLET_BIN` to use another local executable. [The script](preview.mjs) reads the asset directories from `cast.json`, builds each distinct source in a fresh temporary directory, composes the scene, runs `voxlet check` and renders a frame from the same camera and action Studio opens. It updates the selected `preview.png` files and leaves compiled scenes and diagnostic images under `target/style-previews/`.

Inspect the cover and the moving result. Compare the first pose, fastest change, maximum reach and return to rest. Check the native pixel grid for stray fragments and the display size for readability. The gallery loads the artwork for a study when you select it. It does not distribute the temporary scene files.
