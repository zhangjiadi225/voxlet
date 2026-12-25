import type { WasmVoxletModule } from '@voxlet/protocol';

/**
 * Loads the bundled wasm-bindgen WebGPU glue module shipped inside `@voxlet/web`.
 * Uses a static package specifier so Vite, Rollup, Webpack 5, Next.js, and native ESM
 * can resolve and serve `voxlet_ffi.js` alongside `voxlet_ffi_bg.wasm`.
 */
export async function loadBundledVoxletWasm(): Promise<WasmVoxletModule> {
  return (await import('@voxlet/web/wasm')) as unknown as WasmVoxletModule;
}

/**
 * Returns the resolved URL for the bundled `voxlet_ffi_bg.wasm` binary relative to this package.
 */
export function resolveBundledWasmBinaryUrl(): string {
  return new URL('../wasm/voxlet_ffi_bg.wasm', import.meta.url).href;
}
