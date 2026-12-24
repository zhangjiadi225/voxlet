import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const docsMediaDir = path.resolve(__dirname, '../../docs/media');
const wasmDir = path.resolve(__dirname, '../../packages/web/wasm');

const MIME_BY_EXT: Record<string, string> = {
  '.png': 'image/png',
  '.gif': 'image/gif',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
};

function mountStaticDir(server: import('vite').ViteDevServer, route: string, rootDir: string) {
  server.middlewares.use(route, (req, res, next) => {
    const cleanRel = decodeURIComponent((req.url ?? '/').split('?')[0]).replace(/^\/+/, '');
    const filePath = path.resolve(rootDir, cleanRel);
    if (!filePath.startsWith(rootDir) || !fs.existsSync(filePath)) {
      next();
      return;
    }
    const stat = fs.statSync(filePath);
    if (!stat.isFile()) {
      next();
      return;
    }
    const ext = path.extname(filePath).toLowerCase();
    res.setHeader('Content-Type', MIME_BY_EXT[ext] ?? 'application/octet-stream');
    fs.createReadStream(filePath).pipe(res);
  });
}

function copyDirFlat(srcDir: string, outDir: string) {
  if (!fs.existsSync(srcDir)) return;
  fs.mkdirSync(outDir, { recursive: true });
  for (const entry of fs.readdirSync(srcDir)) {
    const src = path.join(srcDir, entry);
    if (fs.statSync(src).isFile()) {
      fs.copyFileSync(src, path.join(outDir, entry));
    }
  }
}

/**
 * Serves `../../docs/media/*` at `/media/*` and `../../packages/web/wasm/*` at `/voxlet-wasm/*`
 * during dev (bypassing Vite 6's public/ JS dynamic-import transform error) and copies both
 * into `dist/` on build.
 */
function voxletAssetsPlugin(): Plugin {
  return {
    name: 'voxlet-shared-assets',
    configureServer(server) {
      mountStaticDir(server, '/media', docsMediaDir);
      mountStaticDir(server, '/voxlet-wasm', wasmDir);
    },
    closeBundle() {
      copyDirFlat(docsMediaDir, path.resolve(__dirname, 'dist/media'));
      copyDirFlat(wasmDir, path.resolve(__dirname, 'dist/voxlet-wasm'));
    },
  };
}

export default defineConfig({
  plugins: [react(), voxletAssetsPlugin()],
  server: {
    port: 5173,
  },
});
