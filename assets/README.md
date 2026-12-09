# Voxlet Assets Registry

Independent, engine-free repository directory for shareable **single-asset voxel models (`*.voxlet.json`)** and **reusable cross-character motion clips (`*.motion.json`)**.

Keeping assets here (separate from `@voxlet/core` and `@voxlet/web`) ensures:
- The engine packages remain zero-asset and lightweight.
- Every character or motion gets a permanent raw/CDN URL for instant sharing (`?asset=<URL>&motion=<URL>`).
- Anyone can mix and match reusable motions onto compatible rigs via `mergeMotionIntoRig`.

## Directory Layout

```text
assets/
├── registry.json                # Master index of available assets and motions
├── motions/                     # Standalone reusable clips (*.motion.json)
│   └── <motion-slug>.motion.json
└── characters/                  # Self-contained character/object directories
    └── <slug>/
        ├── voxlet.json          # Portable single-file bundle (kind: "voxlet-asset")
        ├── strips/              # Optional original PNG sprite-stack strips
        ├── motions/             # Optional asset-specific motions
        └── preview.png          # Optional preview thumbnail
```

## Portable Formats

- **Asset Bundle (`*.voxlet.json`)**: `schemaVersion: 1`, `kind: "voxlet-asset"`, `meta`, `rig` (`ActorRigSpec`), optional `clips`, optional `defaultClipId`.
- **Motion Bundle (`*.motion.json`)**: `schemaVersion: 1`, `kind: "voxlet-motion"`, `meta`, `clip` (`MotionClip`), optional `expectedParts`.

## Recommended Semantic Part Names (for Cross-Rig Motion Reuse)

While Voxlet supports arbitrary part IDs, using these standard IDs when authoring humanoid/creature rigs allows standalone `*.motion.json` clips to apply out of the box:

- `body` (root torso)
- `head`
- `arm_l`, `arm_r`
- `leg_l`, `leg_r`
- `prop` (optional held/attached item)

## Validation

```bash
pnpm --filter @voxlet/core build
node skills/voxlet-craft/scripts/validate-voxlet.mjs assets/characters/<slug>/voxlet.json
node skills/voxlet-craft/scripts/validate-voxlet.mjs assets/motions/<slug>.motion.json
```
