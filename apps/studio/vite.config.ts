import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const docsMediaDir = path.resolve(__dirname, '../../docs/media');

const MIME_BY_EXT: Record<string, string> = {
  '.png': 'image/png',
  '.gif': 'image/gif',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
};

/**
 * Serves `../../docs/media/*` at `/media/*` during dev and copies it into `dist/media/`
 * on build, avoiding duplicate binary blobs inside git.
 */
function voxletSharedMediaPlugin(): Plugin {
  return {
    name: 'voxlet-shared-media',
    configureServer(server) {
      server.middlewares.use('/media', (req, res, next) => {
        const cleanRel = decodeURIComponent((req.url ?? '/').split('?')[0]).replace(/^\/+/, '');
        const filePath = path.resolve(docsMediaDir, cleanRel);
        if (!filePath.startsWith(docsMediaDir) || !fs.existsSync(filePath)) {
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
    },
    closeBundle() {
      if (!fs.existsSync(docsMediaDir)) return;
      const outDir = path.resolve(__dirname, 'dist/media');
      fs.mkdirSync(outDir, { recursive: true });
      for (const entry of fs.readdirSync(docsMediaDir)) {
        const src = path.join(docsMediaDir, entry);
        if (fs.statSync(src).isFile()) {
          fs.copyFileSync(src, path.join(outDir, entry));
        }
      }
    },
  };
}

export default defineConfig({
  plugins: [react(), voxletSharedMediaPlugin()],
  server: {
    port: 5173,
  },
});
