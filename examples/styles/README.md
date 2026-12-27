# Voxlet style gallery · 风格画廊

Open **Studio → Playground → Style gallery** (演示库 → 风格画廊). Choose a subject to narrow the list, or search in English or Chinese. Click a card to play one cycle. **Edit a copy** opens the study as a separate work. Browsing never applies a look to your scene.

These ten original studies are [MIT-licensed](../../LICENSE). Each image links to a full-size GPU render. Each title opens an optional skill. Use the [style guide](../../skills/voxlet-craft/references/styles.md) when a user wants ideas. If they provide a reference, an established design or a specific direction, work from that.

| Preview | What to look for |
| --- | --- |
| [![Cinematic pixel](cinematic/preview.png)](cinematic/preview.png) | [**Cinematic pixel · 电影感像素**](../../skills/voxlet-style-cinematic/SKILL.md)<br>**The last watch** · Watch the meteor, then the keeper’s gaze. Steam, flame and harbor reflections have separate rhythms. The window light is drawn into the shot.<br>[Art and animation](cinematic/entity.json) · [Cast and camera](cinematic/cast.json) |
| [![Anime pixel](anime/preview.png)](anime/preview.png) | [**Anime pixel · 日系精细像素**](../../skills/voxlet-style-anime/SKILL.md)<br>**The wind courier** · Watch the planted feet and sword grip through a gust. The silk ribbons, ponytail and coat change silhouette on different beats. The eyelids have their own keys.<br>[Art and animation](anime/entity.json) · [Cast and camera](anime/cast.json) |
| [![Hi-bit 3D](hibit-3d/preview.png)](hibit-3d/preview.png) | [**Hi-bit 3D · 高精度立体像素**](../../skills/voxlet-style-hibit-3d/SKILL.md)<br>**The tide engine** · Compare the counter-rotating bands as the axle pins slide out and return. Orbit the model to inspect the gold inlays, mounting struts and two trails.<br>[Art and animation](hibit-3d/entity.json) · [Cast and camera](hibit-3d/cast.json) |
| [![Isometric diorama](isometric/preview.png)](isometric/preview.png) | [**Isometric diorama · 等距微缩世界**](../../skills/voxlet-style-isometric/SKILL.md)<br>**The mill at reed crossing** · Follow the traveler. A cottage appears, the far bank extends from the path and the bell tower rises. This is a staged expansion on a loop. No terrain is streamed or saved over time.<br>[Art and animation](isometric/entity.json) · [Cast and camera](isometric/cast.json) |
| [![Particle art](particle/preview.png)](particle/preview.png) | [**Particle art · 粒子艺术**](../../skills/voxlet-style-particle/SKILL.md)<br>**Tidal pulse** · Follow 999 named points through three forms. One parameter drives two morph targets. Try the manual control below to hold an intermediate shape.<br>[Art and animation](particle/entity.json) · [Cast and camera](particle/cast.json) |
| [![Retro pixel](retro/preview.png)](retro/preview.png) | [**Retro pixel · 复古限色像素**](../../skills/voxlet-style-retro/SKILL.md)<br>**Pocket surveyor** · Follow a tiny airborne scout against a four-color landscape. Compare the exhaust and the bright beacon at the bottom and top of the hover.<br>[Art and animation](retro/entity.json) · [Cast and camera](retro/cast.json) |
| [![Classic 16-bit](classic/preview.png)](classic/preview.png) | [**Classic 16-bit · 经典 16 位像素**](../../skills/voxlet-style-classic/SKILL.md)<br>**Gale Express** · Track the red aircraft over a busy shoreline. Check the separate propeller, canopy and trailing marks against both water and sky.<br>[Art and animation](classic/entity.json) · [Cast and camera](classic/cast.json) |
| [![Cozy pixel](cozy/preview.png)](cozy/preview.png) | [**Cozy pixel · 治愈系像素**](../../skills/voxlet-style-cozy/SKILL.md)<br>**Warm sill** · Study how the gesture of a cat’s tail and a curl of steam give the room a sense of time without moving the furniture.<br>[Art and animation](cozy/entity.json) · [Cast and camera](cozy/cast.json) |
| [![Pixel illustration](illustration/preview.png)](illustration/preview.png) | [**Pixel illustration · 像素插画**](../../skills/voxlet-style-illustration/SKILL.md)<br>**The headland keeper** · Follow the sail, terns and light across a fixed composition. The broken colors in the foreground flowers give way to broad shapes at the horizon.<br>[Art and animation](illustration/entity.json) · [Cast and camera](illustration/cast.json) |
| [![Voxel art](voxel/preview.png)](voxel/preview.png) | [**Voxel art · 体素艺术**](../../skills/voxlet-style-voxel/SKILL.md)<br>**Juniper** · Check the ears, head and tail against a block silhouette. These are jointed box surfaces. Editing cell occupancy would require a voxel world.<br>[Art and animation](voxel/entity.json) · [Cast and camera](voxel/cast.json) |

## Try an edit

- **Pixel layers** — Open a copy of *The wind courier*. Under **Create → Local color → Edit colors**, select `streamers`, choose a red swatch and compare the change at 840 ms and through the full action. The six flat studies carry the editable grid, palette and layer ownership in the project. They have no custom check policies. Review the result before creating a new look.
- **Surface animation** — Open *Tidal pulse*. Select **Time → Pose** in the timeline, enter `0`, `0.5` or `1` under **Override pulse** and press Enter for a ring, wave or wings. **Clear** returns control to the action track. The host controls the same parameter on actor `subject`. No microphone is involved.
- **Geometry** — All ten copies support camera and storyboard editing. The four surface projects save their compiled scenes. To rebuild geometry, change the linked entity source and use the original cast. Keep point addresses and the base geometry revision in sync when [editing a morph](../../skills/voxlet-craft/references/driver-edits.md).

## Reproduce the covers

Use a development CLI with a GPU adapter. From the repository root, run the following commands to regenerate just two covers. Omit the study names to regenerate all ten.

```sh
cargo build --locked -p voxlet-cli
node examples/styles/preview.mjs anime cinematic
```

Set `VOXLET_BIN` to use another local executable. [The script](preview.mjs) builds each `entity.json` in a fresh temporary directory, composes `cast.json`, runs `voxlet check` and renders a frame from the same camera and action Studio opens. It updates the selected `preview.png` files and leaves compiled scenes and diagnostic images under `target/style-previews/`.

Inspect the cover and the moving result. Compare the first pose, fastest change, maximum reach and return to rest. Check the native pixel grid for stray fragments and the display size for readability. The gallery loads source and cast data when selected. It does not distribute the temporary scene files.
