# Voxlet — Single-Asset Open 2.5D Voxel Sprite-Stacking Engine Architecture

> **Core Philosophy**: Voxlet is a **capability-driven, single-asset 2.5D sprite-stacking engine**. It owns voxel compilation, hierarchical part rigging, deterministic keyframe evaluation, and single-asset rendering — leaving multi-actor staging, world orchestration, camera sequencing across scenes, and video encoding pipelines completely open to the host.

---

## 1. System Boundary & Responsibilities

```mermaid
flowchart TB
    subgraph Host["Host / User Layer (External Orchestration)"]
        H1["UI / Agent Avatars\n(<VoxletCanvas />)"]
        H2["Multi-Actor Stages / Games\n(Host manages positions, sorting, actors)"]
        H3["Short Video / Offline Rendering\n(Host feeds deterministic nowMs per frame)"]
    end

    subgraph Web["@voxlet/web (Single-Asset Renderer & Adapters)"]
        W1["drawVoxlet(ctx, opts)\nDirect draw onto any CanvasRenderingContext2D"]
        W2["renderVoxletToCanvas / <VoxletCanvas />\nDPR + zero-CLS bleed wrapper"]
        W3["SpriteStrip Importer & Extensions\nPNG strip loader, EffectRenderer, RenderPlugin"]
    end

    subgraph Core["@voxlet/core (Zero-Dependency Single-Asset Kernel)"]
        C1["Universal Voxel Asset Model\nArbitrary W×D×H, FlexiblePalette, TrueColor RGBA"]
        C2["Open Rig & Motion Evaluator\nSingle body or multi-part tree, slice frame swaps, hold mode"]
        C3["Registry & Validation Profiles\nCustom easings, avatar-strict vs. freeform"]
    end

    Host --> Web
    Host --> Core
    Web --> Core
```

### What Voxlet Owns vs. What the Host Owns

| Concern | Owned by Voxlet | Owned by Host / User |
| :--- | :--- | :--- |
| Voxel geometry & baking | Arbitrary `W×D×H` slice compilation (`ortho-views`, `indexed-slices`, `rgba-slices`) | Importing `.vox` / external files (or using `parseSpriteStackStrip`) |
| Color & shading | 6-slot semantic palettes, arbitrary indexed palettes, true-color RGBA, depth shading | Global scene lighting / post-processing filters |
| Animation & rigging | Continuous-time keyframes, `partTracks`, `frameId` swaps, `explode`, `hold` mode, events | Multi-actor timelines, audio sync, cross-actor interactions |
| Rendering | `drawVoxlet(ctx, ...)` onto any 2D context, `ViewCamera`, `RenderStyleOptions`, extensions | World layout, multi-actor depth sorting, `<canvas>` export/encoding |
| Validation | Optional profiles: `avatar-strict` (16³ UI avatar rules) and `freeform` (structural only) | Custom project-specific asset linting |

---

## 2. Layer 1: Universal Single-Asset Data Model (`@voxlet/core`)

Removes the hardcoded `16×16×16` grid and 6-slot (`o/b/s/h/a/e`) limits while preserving full compatibility with legacy `VoxelViews` and `CharacterSpec`.

```ts
export interface VoxelDimensions {
  width: number;  // X axis voxels (any positive integer)
  depth: number;  // Y axis voxels (slice depth)
  height: number; // Z axis slice count
}

export type FlexiblePalette = Record<string, string>;

export type VoxelSource =
  | {
      kind: 'ortho-views';
      views: VoxelViews;
      palette?: FlexiblePalette;
    }
  | {
      kind: 'indexed-slices';
      dimensions: VoxelDimensions;
      slices: string[][]; // slices[z][y], length === width, '.' is transparent
      palette: FlexiblePalette;
      emissiveKeys?: string[];
    }
  | {
      kind: 'rgba-slices';
      dimensions: VoxelDimensions;
      rgba: Uint8Array; // length === width * depth * height * 4 (z = 0..height-1)
    };

export interface VoxelModelSpec {
  id: string;
  name?: string;
  pivot?: { x: number; y: number; z: number }; // normalized, defaults to bottom-center
  source?: VoxelSource;
  frames?: Record<string, VoxelSource>;      // slice-swap morph / walk / FX frames
  defaultFrameId?: string;
  meta?: Record<string, unknown>;
}

export interface BakedVoxelStack {
  width: number;
  depth: number;
  height: number;
  slicesRgba: Uint8Array[]; // one RGBA buffer (width * depth * 4) per Z slice
  flatRgba?: Uint8Array;    // optional front projection for flat/micro LOD
  cacheKey: string;
}
```

### Compilation & Import Helpers
- `compileVoxelSource(source, opts?)`: Compiles any `VoxelSource` into a cached `BakedVoxelStack`. True-color `rgba-slices` passes through unmodified unless `depthShading` is explicitly requested.
- `parseSpriteStackStrip(rgba, stripWidth, stripHeight, opts)`: Zero-DOM parser converting vertical or horizontal sprite-stack strips (`bottomToTop` configurable) into `rgba-slices`.
- `characterToActorRig(character, palette?)`: Adapter wrapping legacy `CharacterSpec` into `ActorRigSpec` transparently.

---

## 3. Layer 2: Open Rig & Motion System (`@voxlet/core`)

Replaces single-rigid-body-only `Pose` and closed enums with hierarchical multi-part rigging, slice frame swapping, explode keyframes, millisecond timing, and custom easings/effects.

```ts
export interface RigLimbSpec {
  upperLength: number;
  lowerLength?: number; // enables analytic 2-bone IK solver
  restTarget: { x: number; y: number; z: number };
  bendHint?: { x: number; y: number; z: number };
  samplesPerSegment?: number;
  flatSlices?: boolean;
}

export interface RigPartSpec {
  id: string;
  parentId?: string;
  model: VoxelModelSpec;
  offset: { x: number; y: number; z: number };
  zBias?: number;
  limb?: RigLimbSpec;
}

export interface ActorRigSpec {
  id: string;
  name?: string;
  rootModel?: VoxelModelSpec;
  parts?: RigPartSpec[];
  clips?: Record<string, OpenMotionClip>;
  stateMap?: Record<string, string>;
  supportsExpression?: boolean;
  meta?: Record<string, unknown>;
}

export interface Transform3D {
  x: number;
  y: number;
  z: number;
  yaw: number;
  tilt: number;
  pitch?: number;
  roll?: number;
  twistYaw?: number; // progressive Z twist across slice height (bottom -> top)
  tx?: number;       // local IK end-effector target deltas (when limb is set)
  ty?: number;
  tz?: number;
  scaleX: number;
  scaleY: number;
  stretchZ: number;
  opacity: number;
}

export type EasingSpec =
  | EasingName
  | { type: 'cubic-bezier'; x1: number; y1: number; x2: number; y2: number }
  | { type: 'step'; steps: number }
  | (string & {});

export interface PartKeyframe extends Partial<Transform3D> {
  t: number;            // normalized 0..1 or ms when timeUnit === 'ms'
  ease?: EasingSpec;
  frameId?: string;     // slice frame swap
  explode?: number;     // animated slice explosion factor
}

export interface CustomEffectSpec {
  type: string;
  fromT?: number;
  toT?: number;
  params?: Record<string, unknown>;
}

export interface ClipEventSpec {
  t: number;
  name: string;
  payload?: unknown;
}

export interface OpenMotionClip {
  id: string;
  name?: string;
  mode: 'loop' | 'once' | 'pingpong' | 'hold';
  durationMs: number;
  timeUnit?: 'normalized' | 'ms';
  blendInMs?: number;
  blendOutMs?: number;
  spinYawTurns?: number;
  keyframes: PartKeyframe[];
  partTracks?: Record<string, PartKeyframe[]>;
  effects?: Array<ClipEffectSpec | CustomEffectSpec>;
  events?: ClipEventSpec[];
  meta?: Record<string, unknown>;
}
```

### Key Evaluation Behaviors
- **External Clock Purity**: `VoxletActorController.sample({ nowMs, overrideElapsedMs })` and `evaluateClip(clip, elapsedMs, opts)` depend strictly on caller-supplied timestamps. Hosts can run at 60/120fps `rAF` or scrub deterministically via `overrideElapsedMs`.
- **Hold Mode & Multi-Part Blending**: Clips with `mode: 'hold'` freeze on their final keyframe (`t = 1`). Clip switches blend root `Pose`, part `worldTransform`, and `limbJoints` smoothly across `blendInMs`.
- **Hierarchical Parts & 2-Bone IK**: `evaluateRigParts` resolves parts topologically, rotating child offsets by parent `yaw`/`pitch`/`roll`, and solves analytic 2-bone IK (`solveTwoBoneIK`) when `part.limb` is defined.

---

## 4. Layer 3: Open View & Single-Asset Renderer (`@voxlet/web`)

Decouples rendering from owning an entire `<canvas>` element and opens up view projection and stylization.

```ts
export interface ViewCamera {
  yaw?: number;          // additional view azimuth (radians)
  pitchScale?: number;   // Y squash factor (default 0.68; ~0.25 eye-level to 1.0 top-down)
  sliceSpacing?: number; // Z pitch multiplier
  zoom?: number;         // view scale multiplier
  roll?: number;         // screen-plane roll (radians)
}

export interface RenderStyleOptions {
  outline?: false | { color: string; width: number };
  shadow?: false | { color: string; opacity?: number };
  depthShading?: false | { min: number; max: number };
  subSliceSteps?: number;
  artTickHz?: number;
  showSkeleton?: boolean;
}
```

### Bring-Your-Own-Context Rendering (`drawVoxlet`)
- `drawVoxlet(ctx, opts)` draws a single asset centered at `(opts.originX, opts.originY)` onto **any** `CanvasRenderingContext2D`.
- Never resizes `ctx.canvas` and never calls full-canvas `clearRect`, allowing hosts to compose arbitrarily many assets, backgrounds, and post-FX in a single canvas.
- `renderVoxletToCanvas(canvas, opts)` remains as the managed single-canvas wrapper (handling DPR, zero-CLS bleed margins, and clearing).
- **Multi-Part Depth Sorting**: When `frame.parts` is present, parts are sorted back-to-front by camera depth `-x * sin(yaw) + y * cos(yaw)`, then `z`, then `zBias`.
- **Extension Hooks (`WebRenderRegistry` / `defaultWebRegistry`)**:
  - `registerEffect({ type, layer, draw })` for custom or overridden back/front effects.
  - `registerPlugin({ id, phase: 'before-body' | 'after-body' | 'after-fx', render })` for custom render passes around the asset.

---

## 5. Validation Profiles & Backward Compatibility

### Validation Profiles (`ValidationProfile`)
- **`avatar-strict`** (default for `validateCharacterGeometry` / `validateMotionClipContinuity`): Enforces `16×16×16` orthographic IoU `>= 0.85`, zero stray voxels, grounded base (`z <= 2`), eye anchor support, loop seam invariance, and smooth 60fps transitions.
- **`freeform`**: Verifies structural soundness only (valid positive dimensions, exact RGBA byte lengths, non-empty keyframes sorted by `t`, acyclic `parts` hierarchy) without blocking creative shapes, arbitrary sizes, or open-ended animations.

### Zero-Preset Pure Kernel & Backward Compatibility

`@voxlet/core` ships with **zero built-in characters, palettes, or business-specific clips** (`VoxletRegistry` starts empty). Legacy schemas (`CharacterSpec`, `VoxelViews`, `carveVoxelStack`, `bakeAtlasRgba`) remain supported at the type and compiler level for callers that bring their own orthographic assets.

| API / Schema | Support Status |
| :--- | :--- |
| `ActorRigSpec` & `VoxelModelSpec` | Primary open single-asset schema (arbitrary `W×D×H`, multi-part, slice frames) |
| `CharacterSpec` & `VoxelViews` | Supported via `ortho-views` / `characterToActorRig` adapter when provided by caller |
| `VoxletActorController` | Pure state/command/timeline evaluator (falls back to neutral `createRestClip` when clip missing) |
| `<VoxletCanvas />` | Accepts `rig`, `camera`, `renderStyle`, `plugins`, and renders cleanly even when empty |
| `carveVoxelStack` & `bakeAtlasRgba` | Preserved in `voxelCarver.ts` |

---

## 6. Portable Asset & Motion Distribution (`assets/` + `VoxletBundle`)

To separate creative content from the zero-preset engine kernel (`@voxlet/core` / `@voxlet/web`), shareable assets and reusable animations live outside the engine packages using self-contained exchange formats:

- **`VoxletBundle` (`*.voxlet.json`)**: Portable single-file asset package (`schemaVersion: 1`, `kind: 'voxlet-asset'`, `meta`, `rig`, optional `clips`, `defaultClipId`). Binary `rgba-slices` buffers serialize cleanly via base64 (`serializeVoxletBundle` / `parseVoxletBundle`).
- **`VoxletMotionBundle` (`*.motion.json`)**: Standalone motion clip (`schemaVersion: 1`, `kind: 'voxlet-motion'`, `meta`, `clip`, `expectedParts`) that can be attached to any compatible rig via `mergeMotionIntoRig(rig, clip, partAlias?)`.
- **`assets/` Registry**: Houses `assets/registry.json`, shared `assets/motions/*.motion.json`, and self-contained `assets/characters/<slug>/voxlet.json` bundles for direct CDN/URL sharing (`?asset=<URL>&motion=<URL>`).

---

## 7. Roadmap
- **Phase 1 (Implemented)**: Open data model (`ortho-views`, `indexed-slices`, `rgba-slices`, `parseSpriteStackStrip`), hierarchical `ActorRigSpec` & `OpenMotionClip` (`partTracks`, `frameId`, `explode`, `hold`, `timeUnit: 'ms'`, custom easings, events), `drawVoxlet(ctx, ...)` bring-your-own-context renderer, `ViewCamera`, `RenderStyleOptions`, `WebRenderRegistry`, and `freeform` vs `avatar-strict` validation.
- **Phase 2 (Future / Optional)**: Pure-TS MagicaVoxel `.vox` parser, Playground importers & camera/style inspector controls, and single-asset PNG-sequence / WebM export helpers.
