# Voxlet Host Integration & Cross-Platform Packaging

Single source of truth for TS message types: [`packages/protocol/src/index.ts`](../../../packages/protocol/src/index.ts).

## 1. `VoxletHostPacket` Commands

Send lightweight JSON packets from JS/Swift/Kotlin to the dedicated Rust `wgpu` thread:

```ts
export type VoxletHostPacket =
  | { cmd: 'setNightBlend'; value: number }       // 0.0 (day) .. 1.0 (night)
  | { cmd: 'panCamera'; dx: number; dy: number }
  | { cmd: 'zoomCamera'; factor: number }
  | { cmd: 'orbitCamera'; dyaw: number; dpitch: number }
  | { cmd: 'selectPreset'; id: string }
  | { cmd: 'setTourPlaying'; playing: boolean }
  | { cmd: 'setPaused'; paused: boolean }
  | { cmd: 'setTimeScale'; scale: number }
  | { cmd: 'seekTimeMs'; time_ms: number }
  | { cmd: 'playActorClip'; actor_id: string; clip_id: string }; // actor_id: "*" targets all actors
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
      wasmModuleLoader={() => import(/* @vite-ignore */ '/wasm/voxlet_ffi.js') as Promise<WasmVoxletModule>}
      bundleUrl="/deepseek-whale-stage.vxc"
      pixelUpscale={1}
      interactive
      onEvents={(evs) => console.log(evs)}
    />
  );
}
```

> `VoxletStage` automatically reloads when `bundleUrl` or `bundleBytes` changes.

## 5. Sandbox Guardrails (`VoxletLimits`)

Defaults in `crates/voxlet-format/src/lib.rs`:
- `max_uncompressed_bytes`: `256 MB`
- `max_chunks`: `4096`
- `max_bricks`: `2048`
- `max_actors`: `8192`
- `max_instances_per_frame`: `65,536`

## 6. Cross-Platform Packaging (`xtask`)

```bash
# iOS dynamic xcframework (isolates Rust DWARF unwind tables from Hermes)
cargo xtask package-ios
# -> packages/react-native/.cache/ios/VoxletKit.xcframework

# Android ABI slices (requires Android NDK/SDK)
cargo xtask package-android
# -> native/android/src/main/jniLibs/{arm64-v8a,x86_64}/libvoxlet_ffi.so

# WebAssembly + WebGPU glue (install `wasm-bindgen-cli` for JS glue)
cargo xtask package-web
# -> packages/web/wasm/{voxlet_ffi.js,voxlet_ffi_bg.wasm,...}
```
