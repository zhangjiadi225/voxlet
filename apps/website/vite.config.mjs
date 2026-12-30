import { omitUnusedPlayer } from '../vite/wasm.mjs';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { sceneSources } from './scripts/scene-sources.mjs';

export default defineConfig(({ command, isPreview }) => {
  const local = process.env.VOXLET_WASM_DIR || fileURLToPath(new URL('./wasm/', import.meta.url));
  const artwork = command === 'serve' && !isPreview && process.env.VOXLET_ARTWORK_DIR;
  const provided = name => artwork && existsSync(resolve(artwork, 'apps/website/public/art', name));
  return {
    base: process.env.VITE_BASE_PATH || './',
    plugins: [sceneSources(artwork), omitUnusedPlayer()],
    // The standalone dev server only serves the story. Pages hosts both apps.
    define: {
      'import.meta.env.LOCAL_ARTWORK': JSON.stringify(!!provided('courier.png')),
      'import.meta.env.LOCAL_SCENERY': JSON.stringify(!!provided('harbor.webp')),
      'import.meta.env.PLAYGROUND_URL': JSON.stringify(
        command === 'serve' ? 'https://zhangjiadi225.github.io/voxlet/playground/#gallery' : './playground/#gallery',
      ),
    },
    build: { rollupOptions: { input: { main: 'index.html', character: 'character.html' } } },
    // All imports are ESM. Serve the original glue and matching WASM together.
    optimizeDeps: { noDiscovery: true },
    resolve: {
      // The runtime also exposes a relative loader for the playback SDK.
      // Resolve both entry points to the same local compiler-enabled build.
      alias: [
        { find: /^(?:#voxlet-binary|\.\.\/wasm\/voxlet_ffi_bg\.wasm)(?=\?|$)/, replacement: resolve(local, 'voxlet_ffi_bg.wasm') },
        { find: /^(?:#voxlet-engine|\.\.\/wasm\/voxlet_ffi\.js)$/, replacement: resolve(local, 'voxlet_ffi.js') },
      ],
    },
  };
});
