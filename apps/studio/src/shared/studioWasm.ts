import type { WasmVoxletModule } from '@voxlet/web';
import { assetUrl } from './assetUrl';

export function hasWebGPU() {
  return typeof navigator !== 'undefined' && 'gpu' in navigator && !!navigator.gpu;
}

// Studio's viewport and offline authoring sessions share a compiler-enabled module.
let studio: Promise<WasmVoxletModule> | undefined;
export function loadStudioWasm(): Promise<WasmVoxletModule> {
  studio ??= (async () => {
    const resp = await fetch(assetUrl('voxlet-wasm/voxlet_ffi.js'));
    if (!resp.ok) throw new Error(`HTTP ${resp.status} loading voxlet_ffi.js`);
    const blobUrl = URL.createObjectURL(new Blob([await resp.text()], { type: 'application/javascript' }));
    try {
      const mod = await import(/* @vite-ignore */ blobUrl) as WasmVoxletModule;
      await mod.default?.(assetUrl('voxlet-wasm/voxlet_ffi_bg.wasm'));
      return mod;
    } finally {
      URL.revokeObjectURL(blobUrl);
    }
  })().catch(error => {
    studio = undefined;
    throw error;
  });
  return studio;
}
