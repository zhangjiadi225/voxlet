import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmDir = path.resolve(__dirname, '../../packages/web/wasm');
const mediaDir = path.resolve(__dirname, '../../docs/media');

const MIME_BY_EXT: Record<string, string> = {
  '.js': 'application/javascript; charset=utf-8',
  '.mjs': 'application/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.vxc': 'application/octet-stream',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.gif': 'image/gif',
  '.webp': 'image/webp',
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

function voxletWasmAssetsPlugin(): Plugin {
  return {
    name: 'voxlet-desktop-pet-assets',
    configureServer(server) {
      mountStaticDir(server, '/voxlet-wasm', wasmDir);
      mountStaticDir(server, '/media', mediaDir);
    },
    closeBundle() {
      copyDirFlat(wasmDir, path.resolve(__dirname, 'dist/voxlet-wasm'));
    },
  };
}

const hasBundledWasm = fs.existsSync(path.join(wasmDir, 'voxlet_ffi.js'));

export default defineConfig({
  plugins: [react(), voxletWasmAssetsPlugin()],
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 5174,
    strictPort: true,
  },
  build: {
    target: 'esnext',
    rollupOptions: {
      // Allow CI builds without prebuilt WASM binaries; runtime falls back cleanly.
      external: hasBundledWasm ? [] : ['@voxlet/web/wasm'],
    },
  },
});
