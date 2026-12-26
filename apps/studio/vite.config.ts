import { execFile } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import catalog from './src/registries/catalog.json';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const base = (process.env.VITE_BASE_PATH ?? '/').replace(/\/?$/, '/');
const publicDir = path.join(__dirname, 'public');
const docsMediaDir = path.resolve(__dirname, '../../docs/media');
const shanhaiMediaDir = path.resolve(__dirname, '../../examples/packs/shanhai-dex/media');
const authoringDir = path.resolve(__dirname, '../../examples/authoring');
const studioWasmDir = path.resolve(__dirname, 'wasm');
const webWasmDir = path.resolve(__dirname, '../../packages/web/wasm');
const wasmFiles = ['voxlet_ffi.js', 'voxlet_ffi_bg.wasm'];
const factoryOutDir = path.resolve(__dirname, '../../examples/factory/out');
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
  '.md': 'text/plain; charset=utf-8',
  '.glb': 'model/gltf-binary',
};

// Explicit routes keep obsolete public files, unrelated docs and local videos out of Pages.
function studioFiles(wasmDir: string) {
  const files = new Map<string, string>();
  for (const name of wasmFiles) files.set(`voxlet-wasm/${name}`, path.join(wasmDir, name));
  for (const name of ['shanhai-jiuwei-sample.png', 'voxbot-sample.glb']) {
    files.set(`samples/${name}`, path.join(publicDir, 'samples', name));
  }
  for (const name of [
    'deepseek-whale-showcase.png', 'deepseek-whale-night.png',
    'deepseek-whale-idle.gif', 'deepseek-whale-coding.gif',
    'deepseek-whale-eat-rice.gif', 'deepseek-whale-pout.gif',
    'voxbot-turntable-day.png', 'voxbot-turntable-night.png',
  ]) {
    files.set(`media/${name}`, path.join(docsMediaDir, name));
  }
  const scenes = ['deepseek-whale-stage', 'voxbot-turntable-stage'];
  for (const { id } of catalog.shanhai) {
    scenes.push(`shanhai-${id}`);
    for (const time of ['day', 'night']) {
      const name = `${id}-${time}.png`;
      files.set(`shanhai-media/${name}`, path.join(shanhaiMediaDir, name));
    }
  }
  for (const id of scenes) files.set(`${id}.vxc`, path.join(publicDir, `${id}.vxc`));

  files.set('mcp-tools.json', path.join(publicDir, 'mcp-tools.json'));
  files.set('factory/factory-report.json', path.join(factoryOutDir, 'factory-report.json'));
  files.set('factory/NOTICE.md', path.resolve(factoryOutDir, '../NOTICE.md'));
  for (const id of catalog.factory) {
    files.set(`factory/bundles/${id}.vxc`, path.join(factoryOutDir, 'bundles', `${id}.vxc`));
    files.set(`factory/qa/${id}.png`, path.join(factoryOutDir, 'qa', `${id}.png`));
  }
  const sources = [...catalog.authoring, ...catalog.shanhai.map(({ id }) => `shanhai/${id}`)];
  for (const source of sources) {
    for (const name of ['entity.json', 'checks.json']) {
      const relative = `${source}/${name}`;
      const generated = relative === 'vessel/entity.json' || relative === 'flex/checks.json';
      const root = generated ? path.join(publicDir, 'authoring') : authoringDir;
      files.set(`authoring/${relative}`, path.join(root, relative));
    }
  }
  files.set('authoring/deepseek-whale/NOTICE.md', path.join(authoringDir, 'deepseek-whale/NOTICE.md'));
  files.set('LICENSE', path.resolve(__dirname, '../../LICENSE'));
  return files;
}

function mountStudioFiles(server: import('vite').ViteDevServer, files: Map<string, string>) {
  const videoReady = process.env.VOXLET_STUDIO_FETCH_VIDEO === '1' && new Promise<boolean>((resolve) => {
    execFile('bash', [path.join(__dirname, 'scripts/prepare-video.sh')], (error) => {
      if (error) server.config.logger.warn(`Optional video previews unavailable: ${error.message}`);
      resolve(!error);
    });
  });
  server.middlewares.use(base, async (req, res, next) => {
    const relative = (req.url ?? '/').split('?')[0].replace(/^\/+/, '');
    let filePath = files.get(relative);
    if (relative.startsWith('video-showcase/')) {
      if (relative === 'video-showcase/manifest.json' && videoReady && !(await videoReady)) {
        res.setHeader('Content-Type', 'application/json');
        res.end('{"items":[]}');
        return;
      }
      let filename: string;
      try {
        filename = decodeURIComponent(relative.slice('video-showcase/'.length));
      } catch {
        res.statusCode = 400;
        res.end();
        return;
      }
      const video = path.resolve(videoShowcaseDir, filename);
      if (video.startsWith(videoShowcaseDir + path.sep)) filePath = video;
    }
    if (!filePath || !fs.existsSync(filePath)) {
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

function wasmResolution(glue: string, build: boolean): Plugin {
  return {
    name: 'voxlet-wasm-resolution',
    enforce: 'pre',
    // @voxlet/web's optional dynamic import is resolved by Vite even when Studio
    // supplies a loader. Share its selected glue, including in a Studio-only checkout.
    resolveId(id) {
      if (id !== '@voxlet/web/wasm') return;
      if (build) return { id: `${base}voxlet-wasm/voxlet_ffi.js`, external: true };
      return fs.existsSync(glue) ? glue : '\0voxlet-wasm-unavailable';
    },
    load(id) {
      if (id === '\0voxlet-wasm-unavailable') return "throw new Error('WebAssembly unavailable');";
    },
  };
}

function checkFactoryCatalog(files: Map<string, string>) {
  const report = JSON.parse(fs.readFileSync(files.get('factory/factory-report.json')!, 'utf8'));
  for (const id of ['deepseek_whale', ...catalog.factory]) {
    const job = report.jobs.find((entry: { id: string }) => entry.id === id);
    const route = id === 'deepseek_whale' ? 'deepseek-whale-stage.vxc' : `factory/bundles/${id}.vxc`;
    const size = fs.statSync(files.get(route)!, { throwIfNoEntry: false })?.size;
    if (!job?.check_ok || !size || size !== job.vxc_bytes) {
      throw new Error(`Studio catalog and bundle disagree for ${id}`);
    }
  }
}

function voxletAssetsPlugin(files: Map<string, string>, pages: boolean): Plugin {
  return {
    name: 'voxlet-shared-assets',
    configureServer(server) {
      mountStudioFiles(server, files);
    },
    writeBundle() {
      if (pages) checkFactoryCatalog(files);
      for (const [name, src] of files) {
        if (!fs.statSync(src, { throwIfNoEntry: false })?.size) {
          if (pages) throw new Error(`Missing required Studio asset: ${src}`);
          continue;
        }
        const dest = path.join(__dirname, 'dist', name);
        fs.mkdirSync(path.dirname(dest), { recursive: true });
        fs.copyFileSync(src, dest);
      }
    },
  };
}

export default defineConfig(({ mode, command }) => {
  const pages = mode === 'pages';
  const hasCompiler = !process.env.VOXLET_STUDIO_RENDER_ONLY &&
    wasmFiles.every((name) => fs.existsSync(path.join(studioWasmDir, name)));
  const files = studioFiles(pages || hasCompiler ? studioWasmDir : webWasmDir);
  const resolveWasm = () => wasmResolution(files.get('voxlet-wasm/voxlet_ffi.js')!, command === 'build');
  return {
    base,
    publicDir: false,
    plugins: [resolveWasm(), voxletAssetsPlugin(files, pages), react()],
    worker: { format: 'es', plugins: () => [resolveWasm()] },
    optimizeDeps: { exclude: ['@voxlet/web', '@voxlet/web/wasm'] },
    server: { port: 5173 },
  };
});
