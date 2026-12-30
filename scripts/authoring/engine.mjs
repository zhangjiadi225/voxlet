import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

// Use the same bindings as the app. Reading a card needs neither a canvas nor a GPU.
export async function loadEngine(dir) {
  const wasm = await import(pathToFileURL(resolve(dir, 'voxlet_ffi.js')).href);
  wasm.initSync({ module: readFileSync(resolve(dir, 'voxlet_ffi_bg.wasm')) });
  return wasm.WasmVoxletEngine;
}
