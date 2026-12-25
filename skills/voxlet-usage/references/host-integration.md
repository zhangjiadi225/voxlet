# Voxlet Host Integration & Cross-Platform Packaging

Single source of truth for TS message types: [`packages/protocol/src/index.ts`](../../../packages/protocol/src/index.ts).
Contract-tested against Rust: [`crates/voxlet-sim/src/packet.rs`](../../../crates/voxlet-sim/src/packet.rs).

## 1. `VoxletHostPacket` Commands (All 16)

Send lightweight JSON packets from JS/Swift/Kotlin to the dedicated Rust `wgpu` thread:

```ts
export type VoxletHostPacket =
  | { cmd: 'setNightBlend'; value: number }
  | { cmd: 'panCamera'; dx: number; dy: number }
  | { cmd: 'zoomCamera'; factor: number }
  | { cmd: 'orbitCamera'; dyaw: number; dpitch: number }
  | { cmd: 'selectPreset'; id: string }
  | { cmd: 'setTourPlaying'; playing: boolean }
  | { cmd: 'setPaused'; paused: boolean }
  | { cmd: 'setTimeScale'; scale: number }
  | { cmd: 'seekTimeMs'; time_ms: number }
  | { cmd: 'playActorClip'; actor_id: string; clip_id: string }
  | {
      cmd: 'seekActorClip';
      actor_id: string;
      clip_id: string;
      progress: number;
      frame_index?: number | null;
    }
  | { cmd: 'setShatter'; amount: number }
  | { cmd: 'triggerShatter' }
  | { cmd: 'setImplode'; amount: number }
  | { cmd: 'triggerImplode' }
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
    };
```

## 2. `VoxletEngineEvent` Callbacks

```ts
export type VoxletEngineEvent =
  | { event: 'ready'; bundle_id: string; chunks: number; bricks: number; actors: number }
  | { event: 'directorCueChanged'; cue_id: string; active: boolean }
  | { event: 'presetReached'; id: string };
```

## 3. React Native / Expo (`@voxlet/react-native`)

Uses native `CAMetalLayer` (iOS) / `TextureView` (Android) driven on a dedicated Rust render thread:

```tsx
import { VoxletView } from '@voxlet/react-native';

export function DeepSeekWidget({ state }: { state: 'idle' | 'coding' | 'eat_rice' | 'pout' }) {
  return (
    <VoxletView
      style={{ width: 160, height: 160 }}
      bundleUri="file:///.../deepseek-whale-stage.vxc"
      packet={{ cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: state }}
      interactive={true}
      paused={false}
      onEvents={(evs) => console.log(evs)}
      onFailure={(msg) => console.warn(msg)}
    />
  );
}
```

## 4. Web (`@voxlet/web` — WASM + WebGPU)

```tsx
import { useRef } from 'react';
import { VoxletStage, type VoxletStageHandle, type WasmVoxletModule } from '@voxlet/web';

export function WebStage() {
  const ref = useRef<VoxletStageHandle | null>(null);
  return (
    <VoxletStage
      ref={ref}
      wasmModuleLoader={() => import(/* @vite-ignore */ '/voxlet-wasm/voxlet_ffi.js') as Promise<WasmVoxletModule>}
      wasmBinaryUrl="/voxlet-wasm/voxlet_ffi_bg.wasm"
      bundleUrl="/deepseek-whale-stage.vxc"
      pixelUpscale={2}
      defaultDragMode="pan"
      interactive
      onEvents={(evs) => console.log(evs)}
    />
  );
}
```

> `VoxletStage` automatically reloads when `bundleUrl` or `bundleBytes` changes. On subpaths such as GitHub Pages (`/voxlet/`), resolve URLs via `assetUrl(...)` (`apps/studio/src/shared/assetUrl.ts`).

## 5. Sandbox Guardrails (`VoxletLimits`)

Defaults in `crates/voxlet-format/src/lib.rs`:
- `max_uncompressed_bytes`: `256 MB` (WASM runtime also configured to `256 MB`)
- `max_chunks`: `4096`
- `max_bricks`: `2048`
- `max_actors`: `8192`
- `max_instances_per_frame`: `65,536`

## 6. Cross-Platform Packaging (`xtask`)

```bash
cargo xtask package-ios      # -> packages/react-native/.cache/ios/VoxletKit.xcframework
cargo xtask package-android  # -> native/android/src/main/jniLibs/{arm64-v8a,x86_64}/libvoxlet_ffi.so
cargo xtask package-web      # -> packages/web/wasm/{voxlet_ffi.js,voxlet_ffi_bg.wasm,...}
```
