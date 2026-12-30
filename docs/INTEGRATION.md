# Voxlet Host Integration & Cross-Platform Packaging

Start with a [two-frame star](../README.md#quick-start) or a [compiled Jiuwei scene](../examples/README.md). Pass the `.vxc` to the [web player](#web-playback) or [React Native view](#react-native-and-expo). Use a `.vxpack` as [compiler input](CLI.md#7-voxlet-pack-build) when building another scene.

For Swift and Kotlin, see [native distribution](#native-distribution). Review the [platform checks](../README.md#platform-evidence) before choosing a target. The examples below use [Voxlet 1.3.0](../CHANGELOG.md). The [1.2.0 release](https://github.com/zhangjiadi225/voxlet/releases/tag/v1.2.0) predates [per-actor particle motions](EFFECTS.md#particle-animation-on-a-single-actor).

## Commands and events

Use the types exported by the installed `@voxlet/protocol` package. The [TypeScript definitions](../packages/protocol/src/index.ts) describe the current branch and the [simulation](../crates/voxlet-sim/src/packet.rs) handles actor commands.

- `VoxletHostPacket` controls scene playback. The web and React Native components accept a single `packet` or a `packets` array. In an MCP session use `voxlet_send_packet` for that session’s scene.
- `VoxletMediaPacket` controls the native `.vxasset` and `.vxvideo` media runtime, including frame seeking, layer transforms and reconstruction.
- `VoxletEngineEvent` describes the events delivered to `onEvents`. Check the `event` field before reading a payload.

Run `npx voxlet inspect public/actor.vxc --summary --json` to find the actor and clip IDs. For the star, the following command selects its idle animation.

```ts
import type { VoxletHostPacket } from '@voxlet/protocol';

const idle: VoxletHostPacket = {
  cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'idle',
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

## React Native and Expo

Install one [native package](#native-distribution) and rebuild your app with Expo modules. Pass a local scene URI and a poster URI to this component. The example expects an actor named `hero_sprite`. Use a static image in lists to avoid starting a live renderer for each row.

```tsx
import { Image } from 'react-native';
import { VoxletView } from '@voxlet/react-native';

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

To generate scenes in the app, use [the combined package](../packages/react-native/README.md). Its compiler functions include the following.

- `isVoxletNativeAvailable()` — true only when the Expo module AND Rust native library are loaded (false in Expo Go or unsupported 32-bit Android ABIs)
- `craftPixelToVxc(recipe, outVxcPath, { posterPngPath?, posterSize? })` — L0 zero-image pixel grid → `.vxc` + optional CPU transparent `poster.png`
- `convertImageToVxc(inputPath, outVxcPath, { posterPngPath?, posterSize?, targetHeight?, mode?, paletteColors?, grid?, autoSlice?, clips?, fps?, ... })` — single PNG/JPEG/WebP or spritesheet → `.vxc` + optional `poster.png`
- `convertMeshToVxc(inputPath, outVxcPath, { resolution?, representation?, surfelOutline?, retargetPresets?, attachModularSockets? })` — `.glb`/`.vrm`/`.obj` → `.vxc`
- `inspectVxcBundle(vxcPath)` & `validateVxcBundle(vxcPath, strictSpatial?)` — offline metadata & structural/spatial validation
- `VOXLET_AGENT_TOOLS`, `VOXLET_MOBILE_AVATAR_SYSTEM_PROMPT` (from `@voxlet/protocol`) & `createVoxletNativeToolExecutor({ outputDir, onPacket })` (from `@voxlet/react-native`) — tool definitions and an executor for agents running in the app

## Web playback

Install `@voxlet/web` in a React project. Serve `public/actor.vxc` at the root URL and make sure the browser supports WebGPU and the bundler serves WebAssembly files.

```tsx
import { VoxletStage } from '@voxlet/web';

export function WebStage() {
  return (
    <VoxletStage
      bundleUrl="/actor.vxc"
      style={{ width: 240, height: 240 }}
      fallback={<span>Scene unavailable</span>}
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

## Resource limits (`VoxletLimits`)

Defaults in `crates/voxlet-format/src/lib.rs`:
- `max_uncompressed_bytes`: `256 MB` (WASM runtime also configured to `256 MB`; enforced before payload expansion in `.vxc` as well)
- `max_chunks`: `4096`
- `max_bricks`: `2048`
- `max_actors`: `8192`
- `max_instances_per_frame`: `65,536`
- `max_surfels`: `1024` / `max_surfel_points_per_asset`: `1,000,000` / `max_surfel_points_per_frame`: `1,500,000` (enforced before decoding Surfel LOD tiers)
- `max_morph_targets`: `64` / `max_morph_deltas_per_surfel`: `8` / `max_morph_total_deltas`: `2,000,000` / `max_drivers_per_rig`: `256` (`.vxc` extension guardrails)

## Cross-platform packaging (`xtask` + `scripts/npm-publish.mjs`)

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

The tagged release workflow requires every platform build. Local dry runs may omit unavailable targets. `target/npm-pack/release/` contains the non-npm downloads and `SHA256SUMS`. The packer checks compressed install totals and native slice sizes against the [size budgets](../scripts/release-assets.mjs). The release job verifies uploaded checksums before publishing the same seven inspected npm tarballs. Use `pnpm run pack:engine` for only the six SDK packages and native libraries.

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

Install a single React Native bridge. It resolves the matching native libraries without separate platform npm packages.
