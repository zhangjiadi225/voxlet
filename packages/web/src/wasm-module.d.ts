declare module '@voxlet/web/wasm' {
  import type { WasmVoxletModule } from '@voxlet/protocol';
  const init: WasmVoxletModule['default'];
  export const authorEntity: WasmVoxletModule['authorEntity'];
  export const WasmVoxletEngine: WasmVoxletModule['WasmVoxletEngine'];
  export default init;
}
