import { statSync } from 'node:fs';
import { loadEngine } from '../../scripts/authoring/engine.mjs';

// Only publish the requested views. The native scenes stay outside public/.
// Decode on first use during dev, and once per output for a static build.
export function cardPreviews(dir, files, render, icons = new Map()) {
  let loading;
  async function decode(file) {
    loading ??= loadEngine(dir).catch(error => {
      loading = undefined;
      throw error;
    });
    return render(await loading, file);
  }
  return {
    name: 'voxlet-card-previews',
    buildStart() {
      for (const file of files.values()) this.addWatchFile(file);
    },
    async generateBundle() {
      for (const [fileName, source] of icons) this.emitFile({ type: 'asset', fileName, source });
      for (const [fileName, file] of files) {
        this.emitFile({ type: 'asset', fileName, source: await decode(file) });
      }
    },
    configureServer(server) {
      const cache = new Map();
      server.middlewares.use(async (req, res, next) => {
        const base = server.config.base;
        const url = req.url.split('?')[0];
        if (!url.startsWith(base)) return next();
        const path = url.slice(base.length);
        if (icons.has(path)) {
          res.setHeader('Content-Type', 'image/svg+xml');
          return res.end(icons.get(path));
        }
        const file = files.get(path);
        if (!file) return next();
        try {
          const stamp = statSync(file).mtimeMs;
          if (cache.get(file)?.stamp !== stamp) cache.set(file, { stamp, bytes: await decode(file) });
          res.setHeader('Content-Type', 'image/png');
          res.end(cache.get(file).bytes);
        } catch (error) {
          next(error);
        }
      });
    },
  };
}
