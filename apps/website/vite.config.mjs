import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import { sceneSources } from './scripts/scene-sources.mjs';

export default defineConfig(({ command, isPreview }) => {
  // Test an existing compiler-enabled engine locally without changing the published site.
  const local = command === 'serve' && process.env.VOXLET_WASM_DIR;
  const artwork = command === 'serve' && !isPreview && process.env.VOXLET_ARTWORK_DIR;
  return {
    base: process.env.VITE_BASE_PATH || './',
    plugins: [sceneSources(artwork)],
    // The standalone dev server only serves the story. Pages hosts both apps.
    define: {
      'import.meta.env.LOCAL_ARTWORK': JSON.stringify(!!artwork),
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
