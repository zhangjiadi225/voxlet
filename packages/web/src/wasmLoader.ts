import type { WasmVoxletModule } from '@voxlet/protocol';

/**
 * Resolve the glue within this distribution. A package-name import would make
 * the combined SDK pull in the separate playback-only package as well.
 */
export async function loadBundledVoxletWasm(): Promise<WasmVoxletModule> {
  return (await import('../wasm/voxlet_ffi.js')) as unknown as WasmVoxletModule;
}

/**
 * Returns the resolved URL for the bundled `voxlet_ffi_bg.wasm` binary relative to this package.
 */
export function resolveBundledWasmBinaryUrl(): string {
  return new URL('../wasm/voxlet_ffi_bg.wasm', import.meta.url).href;
}
