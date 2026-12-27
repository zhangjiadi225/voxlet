import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const docsMediaDir = path.resolve(__dirname, '../../docs/media');
const shanhaiMediaDir = path.resolve(__dirname, '../../examples/packs/shanhai-dex/media');
const studioWasmDir = path.resolve(__dirname, 'wasm');
const webWasmDir = path.resolve(__dirname, '../../packages/web/wasm');
const wasmDir = fs.existsSync(path.join(studioWasmDir, 'voxlet_ffi.js')) ? studioWasmDir : webWasmDir;
const factoryOutDir = path.resolve(__dirname, '../../showcase/factory/out');
const videoShowcaseDir = process.env.VOXLET_VIDEO_SHOWCASE_DIR
  ? path.resolve(process.env.VOXLET_VIDEO_SHOWCASE_DIR)
  : path.resolve(__dirname, 'public/video-showcase');

const MIME_BY_EXT: Record<string, string> = {
  '.png': 'image/png',
  '.gif': 'image/gif',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.mp4': 'video/mp4',
  '.webm': 'video/webm',
  '.mov': 'video/quicktime',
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
    const contentType = MIME_BY_EXT[ext] ?? 'application/octet-stream';
    res.setHeader('Content-Type', contentType);
    res.setHeader('Accept-Ranges', 'bytes');

    const rangeHeader = req.headers.range;
    if (rangeHeader && /^bytes=\d*-\d*$/.test(rangeHeader)) {
      const [startStr, endStr] = rangeHeader.replace(/^bytes=/, '').split('-');
      const start = startStr ? Number(startStr) : 0;
      const end = endStr ? Math.min(Number(endStr), stat.size - 1) : stat.size - 1;
      if (Number.isNaN(start) || Number.isNaN(end) || start > end || start >= stat.size) {
        res.statusCode = 416;
        res.setHeader('Content-Range', `bytes */${stat.size}`);
        res.end();
        return;
      }
      res.statusCode = 206;
      res.setHeader('Content-Range', `bytes ${start}-${end}/${stat.size}`);
      res.setHeader('Content-Length', String(end - start + 1));
      fs.createReadStream(filePath, { start, end }).pipe(res);
      return;
    }

    res.setHeader('Content-Length', String(stat.size));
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
    config(_, { command }) {
      // Vite resolves even the unused SDK fallback while serving Studio from a fresh checkout.
      if (command === 'serve' && !hasBundledWasm && wasmDir === studioWasmDir) {
        return { resolve: { alias: { '@voxlet/web/wasm': path.join(studioWasmDir, 'voxlet_ffi.js') } } };
      }
    },
    configureServer(server) {
      mountStaticDir(server, '/media', docsMediaDir);
      mountStaticDir(server, '/shanhai-media', shanhaiMediaDir);
      mountStaticDir(server, '/voxlet-wasm', wasmDir);
      mountStaticDir(server, '/factory', factoryOutDir);
      mountStaticDir(server, '/video-showcase', videoShowcaseDir);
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

const hasBundledWasm = fs.existsSync(path.join(webWasmDir, 'voxlet_ffi.js'));

// Both the stage and the editing worker use Studio's own /voxlet-wasm loader.
const external = hasBundledWasm ? [] : ['@voxlet/web/wasm'];

export default defineConfig({
  base: process.env.VITE_BASE_PATH ?? '/',
  plugins: [voxletAssetsPlugin(), react()],
  optimizeDeps: {
    exclude: hasBundledWasm ? [] : ['@voxlet/web', '@voxlet/web/wasm'],
  },
  build: { rollupOptions: { external } },
  worker: { format: 'es', rollupOptions: { external } },
  server: {
    port: 5173,
  },
});
