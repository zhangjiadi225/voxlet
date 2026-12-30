import { omitUnusedPlayer } from '../vite/wasm.mjs';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import { homedir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const desktopWasm = path.resolve(__dirname, 'wasm');
const wasmDir = fs.existsSync(path.join(desktopWasm, 'voxlet_ffi.js'))
  ? desktopWasm
  : path.resolve(__dirname, '../../packages/web/wasm');

function favicon(): Plugin {
  return {
    name: 'voxlet-pet-favicon',
    buildStart() {
      const cargoBin = path.join(process.env.CARGO_HOME || path.join(homedir(), '.cargo'), 'bin');
      execFileSync('cargo', ['run', '--locked', '--quiet', '--manifest-path', 'src-tauri/icons/Cargo.toml'], {
        cwd: __dirname,
        env: { ...process.env, PATH: [process.env.PATH, cargoBin].join(path.delimiter) },
        stdio: 'inherit',
      });
    },
  };
}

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
    if (!filePath.startsWith(rootDir + path.sep) || !fs.existsSync(filePath)) {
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

function voxletWasmAssetsPlugin(): Plugin {
  return {
    name: 'voxlet-desktop-pet-assets',
    enforce: 'pre',
    resolveId(id) {
      if (id === '../wasm/voxlet_ffi.js') {
        return hasBundledWasm ? path.join(wasmDir, 'voxlet_ffi.js') : '\0missing-voxlet-wasm';
      }
    },
    load(id) {
      if (id === '\0missing-voxlet-wasm') {
        return 'export default function init() { throw new Error("未安装 Voxlet WASM，无法播放 .vxc 文件") }';
      }
    },
    configureServer(server) {
      mountStaticDir(server, '/voxlet-wasm', wasmDir);
    },
  };
}

const hasBundledWasm = fs.existsSync(path.join(wasmDir, 'voxlet_ffi.js'));

const hasAuthoring =
  hasBundledWasm &&
  fs.existsSync(path.join(wasmDir, 'voxlet_ffi_bg.wasm')) &&
  fs.readFileSync(path.join(wasmDir, 'voxlet_ffi.js'), 'utf8').includes('authorEntity');

export default defineConfig({
  define: { __DESKTOP_AUTHORING__: JSON.stringify(hasAuthoring) },
  plugins: [react(), favicon(), voxletWasmAssetsPlugin(), omitUnusedPlayer()],
  worker: { format: 'es', plugins: () => [voxletWasmAssetsPlugin()] },
  // A fresh workspace can open the offline companion without prebuilding SDK distributions.
  resolve: {
    alias: {
      '@voxlet/web/runtime': path.resolve(__dirname, '../../packages/web/src/runtime.ts'),
      '@voxlet/web': path.resolve(__dirname, '../../packages/web/src/index.ts'),
      '@voxlet/protocol': path.resolve(__dirname, '../../packages/protocol/src/index.ts'),
    },
  },
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 5174,
    strictPort: true,
  },
  optimizeDeps: { exclude: ['@voxlet/web'] },
  build: { target: 'esnext' },
});
