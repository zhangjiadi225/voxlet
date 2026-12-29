# Voxlet Host Integration & Cross-Platform Packaging

Single source of truth for TS message types: [`packages/protocol/src/index.ts`](../../../packages/protocol/src/index.ts).
Contract-tested against Rust: [`crates/voxlet-sim/src/packet.rs`](../../../crates/voxlet-sim/src/packet.rs).

## 1. `VoxletHostPacket` & Native `VoxletMediaPacket`

Send lightweight JSON `VoxletHostPacket` commands from JS/Swift/Kotlin to the Rust `wgpu` renderer (`VoxletStage` / `VoxletView` / MCP `voxlet_send_packet`). The 5 `VoxletMediaPacket` commands target the native `.vxasset`/`.vxvideo` media runtime:

```ts
export type VoxletParticleMotion = 'eclipse' | 'transit' | 'ripple' | 'wind' | 'sand' | 'levitate' | 'scan' | 'breathe';

export interface VoxletParticleParams {
  origin: [number, number, number];
  speed: number;
  spread: number;
  lifetime_sec: number;
  gravity: number;
  size: number;
  color_rgba: [number, number, number, number];
  end_color_rgba: [number, number, number, number];
  emissive: number;
  drag: number;
  bounce: number;
}

export type VoxletHostPacket =
  | { cmd: 'setNightBlend'; value: number }
  | {
      cmd: 'setCamera';
      target: [number, number, number];
      yaw_rad: number;
      pitch_rad: number;
      ortho_height_voxels: number;
    }
  | { cmd: 'panCamera'; dx: number; dy: number }
  | { cmd: 'zoomCamera'; factor: number }
  | { cmd: 'orbitCamera'; dyaw: number; dpitch: number }
  | { cmd: 'selectPreset'; id: string }
  | { cmd: 'setTourPlaying'; playing: boolean }
  | { cmd: 'setPaused'; paused: boolean }
  | { cmd: 'setTimeScale'; scale: number }
  | { cmd: 'seekTimeMs'; time_ms: number }
  | { cmd: 'seekActorTimeMs'; actor_id: string; clip_id: string; time_ms: number }
  | { cmd: 'playActorClip'; actor_id: string; clip_id: string }
  | {
      cmd: 'seekActorClip';
      actor_id: string;
      clip_id: string;
      progress: number;
      frame_index?: number | null;
    }
  | {
      cmd: 'setBonePreview';
      actor_id: string;
      bone_id: string;
      rotation_quat: [number, number, number, number] | null;
    }
  | {
      cmd: 'setViewRotationPreview';
      actor_id: string;
      driver_id: string;
      input_deg: number;
      rotation_quat: [number, number, number, number] | null;
    }
  | ({ cmd: 'setParticleEmitter'; enabled: boolean; rate: number } & VoxletParticleParams)
  | ({ cmd: 'spawnParticleBurst'; count: number } & VoxletParticleParams)
  | { cmd: 'setShatter'; amount: number }
  | { cmd: 'triggerShatter' }
  | { cmd: 'setImplode'; amount: number }
  | { cmd: 'triggerImplode' }
  | { cmd: 'playActorParticles'; actor_id: string; motion: VoxletParticleMotion; duration_ms: number }
  | { cmd: 'setActorParticles'; actor_id: string; motion: VoxletParticleMotion; progress: number }
  | { cmd: 'setPixelUpscale'; upscale: number }
  | {
      cmd: 'setTransitionConfig';
      p1x: number;
      p1y: number;
      p2x: number;
      p2y: number;
      duration_ms: number;
      subframe_smooth: boolean;
      clip_morph: boolean;
      arc_strength: number;
    }
  | { cmd: 'setAgentState'; actor_id: string; state: VoxletAgentState }
  | { cmd: 'setLookAt'; actor_id: string; x: number; y: number }
  | { cmd: 'setAudioLevel'; actor_id: string; level: number }
  | {
      cmd: 'setSpeechBubble';
      actor_id: string;
      text: string;
      emoji?: string | null;
      duration_ms: number;
    }
  | {
      cmd: 'setRenderStyle';
      transparent_bg: boolean;
      parallax_strength: number;
      dof_strength: number;
      sprite_lighting: number;
    }
  | { cmd: 'setSecondaryMotion'; enabled: boolean; breathing_amp: number; sway_amp: number }
  | { cmd: 'pointerInteract'; actor_id: string; dx: number; dy: number; impulse: boolean }
  | { cmd: 'setAgentStateMachine'; spec: VoxletAgentStateMachineSpec }
  | { cmd: 'setEmotion'; actor_id: string; emotion: string; intensity: number }
  | { cmd: 'setAgentParam'; actor_id: string; name: string; value: number }
  | { cmd: 'clearAgentParam'; actor_id: string; name: string }
  | { cmd: 'setSocketPart'; actor_id: string; socket_id: string; part_id: string | null }
  | {
      cmd: 'setSurfelStyle';
      outline?: boolean | null;
      lod_bias: number;
      use_compute_skin: boolean;
    };

export type VoxletMediaPacket =
  | { cmd: 'seekMediaFrame'; frame_id: number }
  | {
      cmd: 'setLayerTransform';
      layer_id: string;
      transform_2d: [number, number, number, number, number, number];
      opacity: number;
    }
  | { cmd: 'setLayerVisible'; layer_id: string; visible: boolean }
  | { cmd: 'setParticleField'; field: VoxletParticleFieldState }
  | {
      cmd: 'restoreReconstruction';
      mode?: 'layers_linear' | 'source_reference' | 'dense_particle_field';
    };
```

### Preview a joint while dragging

Send `setBonePreview` to the loaded simulation for one actor ID and an existing bone. Each update replaces that actor's previous preview on the next frame, even while paused. The finite, nonzero quaternion uses `[x, y, z, w]` order and specifies the absolute orientation in the parent's coordinates, including the rest rotation. It takes precedence over the sampled clip and director rotation for that bone. Other actors sharing the rig keep playing normally.

```json
{"cmd":"setBonePreview","actor_id":"actor_1","bone_id":"joint_1","rotation_quat":[0,0,0.258819,0.965926]}
```

Send the same IDs with `"rotation_quat": null` to restore the current playback pose. Playing or seeking a clip also clears the targeted preview. The preview leaves the simulation clock, source, shared tracks and saved bundle untouched. To keep the change, submit the final angle as an authoring edit.

For a view-relative `bone_trs` driver, `setViewRotationPreview` replaces the relative rotation at one existing azimuth key before the engine interpolates the samples and applies them to the animated bone. To add a local offset, multiply the original key quaternion by the offset quaternion and send the result. This example sets the correction at the 30° key to 5° around Z.

```json
{"cmd":"setViewRotationPreview","actor_id":"actor_1","driver_id":"turn","input_deg":30,"rotation_quat":[0,0,0.043619,0.999048]}
```

Both commands share one preview slot per actor. Send the same actor, driver and input with `"rotation_quat": null` to restore the authored key before recording a take.

In MCP, use `voxlet_send_packet` to seek first and then apply the preview. Call `voxlet_render_view` without a time argument for the current pose. This also works with `diag_views` and a temporary `night_blend`. A temporary bone or view preview has no recorded history, so explicit-time requests fail until the preview is cleared.

For an independent replay, use `time_ms` or `timestamps_ms` (2 to 8 times in display order). Each sample starts at the loaded world's initial state with the selected clips and current camera settings. Live parameters, transitions and GPU particles are excluded. Inspect `source`, `session_time_ms`, and each entry in `samples` for its time, camera, actual clips and pixel identifier. The strip labels are added after computing the pixel identifier.

Older clients that relied on rendering to move the playhead or change the lighting must now use `voxlet_send_packet`. For example, `{"packet":{"cmd":"seekTimeMs","time_ms":300}}` resets playback and clears previews. Use `{"packet":{"cmd":"setNightBlend","value":0.6}}` for a lasting lighting change.

## 2. `VoxletEngineEvent` Callbacks

```ts
export type VoxletEngineEvent =
  | { event: 'ready'; bundle_id: string; chunks: number; bricks: number; actors: number }
  | { event: 'directorCueChanged'; cue_id: string; active: boolean }
  | { event: 'presetReached'; id: string };
```

## 3. React Native / Expo (`@voxlet/react-native`)

Uses native `CAMetalLayer` (`CADisplayLink` on iOS) and `TextureView` + Vulkan/GLES (`Choreographer` on Android) with pre-bundle packet queuing, `onEvents` event delivery, `packets[]` batching, `reloadKey` in-place hot reload, `pixelUpscale`, `transparent` overlay, and safe 32-bit Android ABI fallback (`isVoxletNativeAvailable()`).

```tsx
import { VoxletView, craftPixelToVxc, convertImageToVxc, isVoxletNativeAvailable } from '@voxlet/react-native';

// 1) Pure-Rust on-device generation (zero Python/ffmpeg/server/GPU): outputs `.vxc` + transparent `poster.png`
if (isVoxletNativeAvailable()) {
  await craftPixelToVxc(recipe, `${cacheDir}/avatar.vxc`, {
    posterPngPath: `${cacheDir}/avatar_poster.png`,
    posterSize: 160,
  });
}

// 2) Live single-instance GPU view (list screens can render static `avatar_poster.png` with zero VRAM)
export function AvatarWidget({ uri, posterUri, rev, state }: { uri: string; posterUri: string; rev: number; state: string }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri={uri}
      reloadKey={rev}
      pixelUpscale={2}
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
      transparent
      interactive={false}
      paused={false}
      fallback={<Image source={{ uri: posterUri }} style={{ width: 160, height: 160 }} />}
      onEvents={(evs) => console.log(evs)}
      onFailure={(msg) => console.warn(msg)}
    />
  );
}
```

Available on-device compiler functions (`@voxlet/react-native`):
- `isVoxletNativeAvailable()` — true only when the Expo module AND Rust native library are loaded (false in Expo Go or unsupported 32-bit Android ABIs)
- `craftPixelToVxc(recipe, outVxcPath, { posterPngPath?, posterSize? })` — L0 zero-image pixel grid → `.vxc` v6 + optional CPU transparent `poster.png`
- `convertImageToVxc(inputPath, outVxcPath, { posterPngPath?, posterSize?, targetHeight?, mode?, paletteColors?, grid?, autoSlice?, clips?, fps?, ... })` — single PNG/JPEG/WebP or spritesheet → `.vxc` v6 + optional `poster.png`
- `convertMeshToVxc(inputPath, outVxcPath, { resolution?, representation?, surfelOutline?, retargetPresets?, attachModularSockets? })` — `.glb`/`.vrm`/`.obj` → `.vxc` v6
- `inspectVxcBundle(vxcPath)` & `validateVxcBundle(vxcPath, strictSpatial?)` — offline metadata & structural/spatial validation
- `VOXLET_AGENT_TOOLS`, `VOXLET_MOBILE_AVATAR_SYSTEM_PROMPT` (from `@voxlet/protocol`) & `createVoxletNativeToolExecutor({ outputDir, onPacket })` (from `@voxlet/react-native`) — plug-and-play LLM Function Calling tool schemas + sandboxed executor for mobile/embedded agents with no shell or stdio MCP subprocess

## 4. Web (`@voxlet/web` — Zero-Config Bundled Slim WASM + WebGPU)

```tsx
import { useRef } from 'react';
import { VoxletStage, type VoxletStageHandle } from '@voxlet/web';

export function WebStage() {
  const ref = useRef<VoxletStageHandle | null>(null);
  return (
    <VoxletStage
      ref={ref}
      bundleUrl="/deepseek-whale-stage.vxc"
      pixelUpscale={2}
      defaultDragMode="pan"
      interactive
      onEvents={(evs) => console.log(evs)}
    />
  );
}
```

> `wasmModuleLoader` and `wasmBinaryUrl` are optional — omit them to load the bundled slim render-only `@voxlet/web/wasm` module automatically. Pass them explicitly only when serving `voxlet_ffi.js` / `voxlet_ffi_bg.wasm` from a custom CDN/subpath (as `apps/studio` does via `assetUrl(...)` using `pnpm --filter @voxlet/studio run build:wasm`).
> `VoxletStage` automatically reloads when `bundleUrl` or `bundleBytes` changes.

## 5. Sandbox Guardrails (`VoxletLimits`)

Defaults in `crates/voxlet-format/src/lib.rs`:
- `max_uncompressed_bytes`: `256 MB` (WASM runtime also configured to `256 MB`; enforced before payload expansion in `.vxc` v6 as well)
- `max_chunks`: `4096`
- `max_bricks`: `2048`
- `max_actors`: `8192`
- `max_instances_per_frame`: `65,536`
- `max_surfels`: `1024` / `max_surfel_points_per_asset`: `1,000,000` / `max_surfel_points_per_frame`: `1,500,000` (enforced before decoding Surfel LOD tiers)
- `max_morph_targets`: `64` / `max_morph_deltas_per_surfel`: `8` / `max_morph_total_deltas`: `2,000,000` / `max_drivers_per_rig`: `256` (`.vxc` v6 extension guardrails)

## 6. Cross-Platform Packaging (`xtask` + `scripts/npm-publish.mjs`)

Choose one SDK for each host. The Web player is `@voxlet/web`. For local generation and playback, import the stage from `@voxlet/web-full` and the compiler bindings from `@voxlet/web-full/wasm`. Both imports resolve to the same module. Generation alone uses `@voxlet/compiler` with the raw wasm-bindgen API. React Native uses `@voxlet/react-native-player` for playback or `@voxlet/react-native` for local generation and playback. Both register the same Expo module, so install only one. Check the target release for availability.

```bash
cargo xtask package-web                                      # -> slim render-only packages/web/wasm/*
cargo xtask package-web --compiler-only                      # -> target/wasm-compiler-only, no renderer
cargo xtask package-web --with-compiler                      # -> target/wasm-compiler, one combined module
cargo xtask package-web --with-compiler --out-dir apps/studio/wasm  # -> Studio WASM with Pixel Lab compiler exports
cargo xtask package-ios --render-only   # -> target/native-ios-player/VoxletKit.xcframework
cargo xtask package-android --render-only --skip-aar  # -> target/native-android-player
cargo xtask package-ios                 # -> target/native-ios/VoxletKit.xcframework (includes native-compiler)
cargo xtask package-android             # -> target/native-android/{jniLibs,java,consumer-rules.pro} (includes native-compiler)
pnpm run package:engine                 # -> prepare SDKs only, no CLI or MCP server
pnpm run pack:engine                    # -> inspect SDK tarballs under target/engine-pack
cargo xtask package-cli                 # -> target/cli-<os>-<cpu>/voxlet[.exe]
cargo xtask sync-licenses               # -> copies LICENSE into the source packages
pnpm run package:npm                    # -> runs host-buildable artifacts + license sync + TypeScript build
pnpm run pack:npm                       # -> verifies archive contents and executable modes
pnpm run publish:npm                    # -> packs, verifies the batch, then publishes those same tarballs
```

Both native packaging commands use the release-derived Cargo `mobile` profile. The combined SDK links the renderer and the on-device compiler into one library per architecture. Use it alone when the host needs both. The iOS archive includes a simulator slice. Android ships separate ABI archives. For app size, compare one device architecture against the same empty host.

The mobile profile optimizes for size and aborts on a Rust panic. Ordinary request errors still use the existing return values. Android keeps frame pointers but omits optional unwind tables, which can shorten native crash traces. When available, the NDK or Rust linker groups similar code and data for better download compression. The size report printed by `xtask` measures the uncompressed library, before app packaging.

The tagged release workflow requires every platform build. Local dry runs may omit unavailable targets. `target/npm-pack/release/` contains the non-npm downloads and `SHA256SUMS`. The packer checks compressed install totals and native slice sizes against the measured 1.1.0 budgets. The release job verifies uploaded checksums before publishing the same seven inspected npm tarballs. Use `pnpm run pack:engine` for only the six SDK packages and native libraries.

### Native distribution

Choose a single version and mode across the app. On [GitHub Releases](https://github.com/zhangjiadi225/voxlet/releases) check `SHA256SUMS` before extracting each archive with `tar -xf`.

| Target | Playback | Generation and playback |
| --- | --- | --- |
| iOS | `voxlet-ios-player.tar.xz` | `voxlet-ios.tar.xz` |
| Android | `voxlet-android-player-<abi>.tar.xz` | `voxlet-android-<abi>.tar.xz` |

- Swift hosts embed and sign `VoxletKit.xcframework`. The package contains arm64 device and arm64 simulator slices.
- Kotlin hosts choose `arm64-v8a` and/or `x86_64`. Add the extracted `jniLibs` directories to Gradle's JNI source set. Include the shared `java` source directory and `consumer-rules.pro` once.
- Expo and bare React Native projects with Expo modules use the same CocoaPods and Gradle hooks. The npm package pins the file and content hashes. Install Node.js, curl and tar with XZ support on the build machine. Gradle follows `android.injected.build.abi` or `reactNativeArchitectures`, defaulting to both supported ABIs. For a device-only build use `-PreactNativeArchitectures=arm64-v8a`.
- The first native build needs network access to the matching release. To prepare an offline builder, cache the contents of `$XDG_CACHE_HOME/voxlet` (default `~/.cache/voxlet`) after preparing the same platform and version. A cache hit verifies the extracted files. A missing download or wrong digest stops the build. No networking or extraction code runs inside the app.

The 1.1.0 release uses its original platform npm dependencies. Existing pinned apps keep that distribution. Remove explicit legacy native package dependencies when upgrading to the new React Native bridge.
