# Visual QA & License Compliance Checklist

Run BOTH structural validation AND visual inspection after every asset/scene change.

## 1. Mandatory Gate Commands

```bash
./target/release/voxlet check examples/packs/<pack>/pack.json
./target/release/voxlet build examples/scenes/<scene>/scene.json --out target/<scene>.vxc
./target/release/voxlet check target/<scene>.vxc
./target/release/voxlet render-qa target/<scene>.vxc --out target/qa \
  --width 520 --height 520 --upscale 1 --clip idle
```

Always open and visually inspect:
- `target/qa/scroll-day.png` — silhouette cleanliness, exact daylight palette, framing
- `target/qa/scroll-night.png` — rim/emissive lighting, no glowing edge halos
- `target/qa/choreography-4panel.png` — cross-frame baseline stability, motion progression
- `target/qa/living-scroll.gif` — loop seam smoothness, playback tempo

## 2. Defect Diagnosis & Fixes

| Symptom Seen in Render | Root Cause | Exact Fix |
| :--- | :--- | :--- |
| Green or magenta outline rim on chroma-key sheet | Background spilled past key tolerance or dark JPEG fringe | Raise `--bg-tolerance` slightly (e.g. `55–75`); prefer clean flat key opposite to subject hue |
| Dark halo around downsampled transparent anime lines | Non-premultiplied resize bleeding black RGB from `alpha=0` pixels | Ensure frames go through `voxlet dissect-sprite` (uses premultiplied-alpha Lanczos3) |
| Jump/bounce action appears frozen vertically | `PerFrame` alignment pinned feet to the same baseline each frame | Pass `--align union` (or `--align auto` with a fixed-canvas manifest JSON) |
| Character shifts left/right between frames | Tail/prop swings skew bbox center | Use `--align per-frame` (head-band COM horizontal center) |
| Head, ahoge, or prop clipped at card edge | Tight canvas without breathing room or wrong `ortho_height_voxels` | Increase `ortho_height_voxels` / `world_height` or verify `tight_alpha_bbox` |
| Colors look washed-out / sepia in daylight | Missing `true_color: true` on `CardManifestEntry` | Set `"true_color": true` (dissected packs enable this automatically) |
| 3D baked surface looks stepped / blocky under light | Flat voxel face normals instead of smooth vertex normals | Use `voxlet bake-mesh` (writes 2-byte octahedral smooth vertex normals) |

## 3. Open-Source Asset License Checklist

Before committing any asset pack (MIT-only packs under `examples/packs/<name>/`; non-commercial third-party assets strictly isolated under `showcase/packs/<name>/`):
- [ ] Verify upstream license (MIT / Apache-2.0 / CC0 / CC BY-NC-SA 4.0 / custom non-commercial).
- [ ] If third-party artwork is NOT MIT / Apache-2.0, add a `NOTICE.md` in the pack directory listing upstream repos, original character designers, and license terms.
- [ ] Set `meta.license` accurately in `pack.json` (never label CC BY-NC-SA 4.0 artwork as `"MIT"`).
- [ ] Mention non-commercial / attribution terms clearly in `README.md` and `README.zh-CN.md` wherever preview GIFs/PNGs are displayed.
- [ ] Keep temporary raw downloads gitignored (e.g. `.fetched/`).
