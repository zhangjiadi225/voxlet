import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const docsMediaDir = path.resolve(__dirname, '../../docs/media');
const shanhaiMediaDir = path.resolve(__dirname, '../../examples/packs/shanhai-dex/media');
const wasmDir = path.resolve(__dirname, '../../packages/web/wasm');
const factoryOutDir = path.resolve(__dirname, '../../examples/factory/out');

const MIME_BY_EXT: Record<string, string> = {
  '.png': 'image/png',
  '.gif': 'image/gif',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.json': 'application/json; charset=utf-8',
  '.vxc': 'application/octet-stream',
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
      mountStaticDir(server, '/shanhai-media', shanhaiMediaDir);
      mountStaticDir(server, '/voxlet-wasm', wasmDir);
      mountStaticDir(server, '/factory', factoryOutDir);
    },
    closeBundle() {
      copyDirFlat(docsMediaDir, path.resolve(__dirname, 'dist/media'));
      copyDirFlat(shanhaiMediaDir, path.resolve(__dirname, 'dist/shanhai-media'));
      copyDirFlat(wasmDir, path.resolve(__dirname, 'dist/voxlet-wasm'));
      if (fs.existsSync(factoryOutDir)) {
        const outFactory = path.resolve(__dirname, 'dist/factory');
        fs.mkdirSync(outFactory, { recursive: true });
        const rep = path.join(factoryOutDir, 'factory-report.json');
        if (fs.existsSync(rep)) fs.copyFileSync(rep, path.join(outFactory, 'factory-report.json'));
        copyDirFlat(path.join(factoryOutDir, 'bundles'), path.join(outFactory, 'bundles'));
        copyDirFlat(path.join(factoryOutDir, 'qa'), path.join(outFactory, 'qa'));
      }
    },
  };
}

const hasBundledWasm = fs.existsSync(path.join(wasmDir, 'voxlet_ffi.js'));

export default defineConfig({
  base: process.env.VITE_BASE_PATH ?? '/',
  plugins: [react(), voxletAssetsPlugin()],
  build: {
    rollupOptions: {
      // Studio provides its own `/voxlet-wasm` loader; allow CI builds without prebuilt WASM.
      external: hasBundledWasm ? [] : ['@voxlet/web/wasm'],
    },
  },
  server: {
    port: 5173,
  },
});
