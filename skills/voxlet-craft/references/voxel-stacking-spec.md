# Voxlet 2.5D Voxel Asset & Sprite-Stacking Specification (v2)

## 1. Supported `VoxelSource` Formats

Voxlet supports three open `VoxelSource` encodings with arbitrary positive `dimensions: { width, depth, height }` (no fixed `16×16×16` limit):

1. **`rgba-slices` (Recommended for sculpted / multi-tone characters)**
   - True-color voxel grid serialized row-major (`((z * depth + y) * width + x) * 4`) from bottom slice `z = 0` to top `z = height - 1`.
   - Coordinate convention:
     - `+X`: character's right (viewer's right in front view when centered at `x = width / 2`)
     - `+Y`: **front** (face / chest at high `y`, back / tail at `y = 0`)
     - `+Z`: **up** (sole at `z = 0`, crown at `z = height - 1`)
   - In `.voxlet.json` bundles, binary `Uint8Array` buffers serialize via `rgbaBase64`.
   - Passes through `compileVoxelSource()` untouched without palette quantization or unwanted shading shifts.

2. **`indexed-slices` (Recommended for pixel-art rigs & dual-theme palettes)**
   - `slices: string[height][depth]` with `palette: Record<string, string>` (arbitrary color keys, `'.'` is transparent) and optional `emissiveKeys`.

3. **`ortho-views` (Legacy / 16³ Compact Mode)**
   - Optional 4-view (`front`, `back`, `side`, `top`) orthographic carving; when validated with `avatar-strict` profile, enforces `meanIoU >= 0.85`, `strayVoxelCount === 0`, ground contact `z <= 2`, and `6`-slot semantic palette.

---

## 2. Multi-Part Rigs, Anatomical Pivots & 2-Bone IK (`ActorRigSpec`)

```ts
export interface VoxelModelSpec {
  id: string;
  name?: string;
  pivot?: { x: number; y: number; z: number }; // normalized 0..1 inside (width, depth, height)
  source?: VoxelSource;
  frames?: Record<string, VoxelSource>;      // flipbook frames e.g. f0, f1_blink, f2_happy
  defaultFrameId?: string;
}

export interface RigPartSpec {
  id: string;
  parentId?: string;
  offset: { x: number; y: number; z: number }; // child pivot minus parent world pivot at rest
  zBias?: number;
  limb?: {
    upperLength: number;
    lowerLength?: number;                      // enables analytic 2-bone IK (mid joint)
    restTarget: { x: number; y: number; z: number }; // relative to this part's world pivot
    bendHint?: { x: number; y: number; z: number };  // knee forward +Y, elbow back -Y
    samplesPerSegment?: number;
    flatSlices?: boolean;                      // keep slices horizontal along bones (default true)
  };
  model: VoxelModelSpec;
}
```

### Zero-Error Reassembly Equation
For a part whose tight voxel bounding box starts at `(min_x, min_y, min_z)` of size `(pw, pd, ph)` in unified world coordinates centered around `(X_CORE, Y_CORE, 0)`:

```text
worldPivot.x = (min_x - 0.5) + pw * pivot.x - X_CORE
worldPivot.y = (min_y - 0.5) + pd * pivot.y - Y_CORE
worldPivot.z = min_z + ph * pivot.z
part.offset  = worldPivot - parentWorldPivot   // rest seam error === 0.000
```

### Rules for Modular Characters vs. Carved Statues
1. **Model movable limbs as separate volumes** whenever a clip will swing arms/legs `> 25°`, giving shoulders and hips rounded overlap capsules inside torso/skirt bounds so joints never open gaps.
2. **Use `limb` + small `5×5` / `6×6` disc slices** for expressive legs and arms with true knee/elbow bending: stack slices from shoulder/hip (`z = height - 1`) down to hand/ankle (`z = 0`) so `render` maps normalized limb progress `0..1` to `height - 1 .. 0`.
3. **Reserve thin features >= 2 voxels thick** along BOTH X and Y in protruding fins, ribbons, or horns so `Image` rotation never flickers at oblique angles.

---

## 3. Flipbook Multi-Frame Authoring (`frames`)

Every articulated head or organic body benefits hugely from explicit voxel states:
- `f0`: Default neutral pose / open eyes.
- `f1_blink`: Same dimensions `(pw, pd, ph)` and exact same `pivot`, replacing bright sclera/iris eye band voxels on the front surface with a clean 1–2 voxel dark/eyelid crescent line matching adjacent skin/lash tones.
- `f2_happy` / `f3_step_a`: Same dimensions and `pivot`, so frame switches (`PartKeyframe.frameId`) never shift centers or trigger layout pops.

---

## 4. 4-View Carving Pipeline Checklist (For Custom Pets / Dioramas)

When carving from a 4-view pixel sheet (`TOP`, `SIDE`, `FRONT`, `BACK`):
1. Ensure **identical voxel scale** and zero perspective tilt across all four orthogonal views.
2. Verify every hollow concavity (between legs, under ears) opens to an outer silhouette edge or use side/height exclusions — fully enclosed holes carve solid!
3. Keep thin protruding details (`>= 2px`) painted in the matching `TOP` and `SIDE` thickness bands, not paper-thin 1px planes.
4. Compute soft contact ambient occlusion (`0.88–1.00`) and ensure **exact outer alpha silhouettes** pass `scripts/validate-voxlet.mjs` (`freeform`) and `scripts/render-qa.py`.
