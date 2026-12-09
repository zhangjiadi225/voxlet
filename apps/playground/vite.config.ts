import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoAssetsDir = path.resolve(__dirname, '../../assets');

const MIME_MAP: Record<string, string> = {
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.webp': 'image/webp',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.md': 'text/markdown; charset=utf-8',
};

function serveRepoAssets(): Plugin {
  return {
    name: 'voxlet-serve-repo-assets',
    configureServer(server) {
      server.middlewares.use('/assets', (req, res, next) => {
        const cleanPath = (req.url ?? '/').split('?')[0];
        const rel = decodeURIComponent(cleanPath).replace(/^\/+/, '');
        const resolved = path.resolve(repoAssetsDir, rel);
        if (!resolved.startsWith(repoAssetsDir + path.sep)) {
          res.statusCode = 403;
          res.end('Forbidden');
          return;
        }
        if (!fs.existsSync(resolved) || fs.statSync(resolved).isDirectory()) {
          next();
          return;
        }
        const ext = path.extname(resolved).toLowerCase();
        res.setHeader('Content-Type', MIME_MAP[ext] ?? 'application/octet-stream');
        fs.createReadStream(resolved).pipe(res);
      });
    },
  };
}

export default defineConfig({
  plugins: [react(), serveRepoAssets()],
  resolve: {
    alias: {
      '@voxlet/core': path.resolve(__dirname, '../../packages/core/src/index.ts'),
      '@voxlet/web': path.resolve(__dirname, '../../packages/web/src/index.ts'),
    },
  },
});
