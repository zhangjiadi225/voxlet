declare module '*/wasm/voxlet_ffi.js' {
  import type { WasmVoxletModule } from '@voxlet/protocol';
  const init: WasmVoxletModule['default'];
  export const authorEntity: WasmVoxletModule['authorEntity'];
  export const WasmVoxletEngine: WasmVoxletModule['WasmVoxletEngine'];
  export default init;
}
