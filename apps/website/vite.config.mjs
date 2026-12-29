import { resolve } from 'node:path';
import { defineConfig } from 'vite';

export default defineConfig(({ command }) => {
  // Test an existing compiler-enabled engine locally without changing the published site.
  const local = command === 'serve' && process.env.VOXLET_WASM_DIR;
  return {
    base: process.env.VITE_BASE_PATH || './',
    // The standalone dev server only serves the story. Pages hosts both apps.
    define: {
      'import.meta.env.PLAYGROUND_URL': JSON.stringify(
        command === 'serve' ? 'https://zhangjiadi225.github.io/voxlet/playground/#gallery' : './playground/#gallery',
      ),
    },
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
