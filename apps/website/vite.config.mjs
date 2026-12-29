import { resolve } from 'node:path';
import { defineConfig } from 'vite';

export default defineConfig(({ command }) => {
  // Test an existing compiler-enabled engine locally without changing the published site.
  const local = command === 'serve' && process.env.VOXLET_WASM_DIR;
  return {
    base: process.env.VITE_BASE_PATH || './',
    build: { rollupOptions: { input: { main: 'index.html', character: 'character.html' } } },
    // All imports are ESM. Serve the original glue and matching WASM together.
    optimizeDeps: { noDiscovery: true },
    resolve: {
      alias: local ? [
        { find: /^@voxlet\/web-full\/wasm\/voxlet_ffi_bg\.wasm(?=\?|$)/, replacement: resolve(local, 'voxlet_ffi_bg.wasm') },
        { find: /^@voxlet\/web-full\/wasm$/, replacement: resolve(local, 'voxlet_ffi.js') },
      ] : [],
    },
  };
});
