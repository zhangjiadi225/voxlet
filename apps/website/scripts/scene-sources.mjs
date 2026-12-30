import { createReadStream, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { gzipSync } from 'node:zlib';
import { unzipSync } from 'fflate';

const archive = new URL('../assets/first-light-sources.zip', import.meta.url);
function extract(zip, paths) {
  const files = unzipSync(zip, { filter: entry => paths.has(entry.name) });
  return path => {
    if (!files[path]) throw Error('Missing archived website entity ' + path);
    return Buffer.from(files[path]);
  };
}

// Distance shots, the sill wipe and fallback playback composite the same
// individual cels on Canvas. The unused reverse angle is director-only.
export function windowSources(editing = false) {
  const zip = readFileSync(archive);
  const instances = 'settings/instances.json';
  const actors = JSON.parse(extract(zip, new Set([instances]))(instances));
  const sections = ['窗与房间', '窗边女孩'];
  if (editing) sections.push('望向远方');
  const cast = Object.values(actors).filter(actor => sections.includes(actor.section));
  const file = actor => 'objects/stage/' + actor.asset + '.json';
  const read = extract(zip, new Set(cast.map(file)));
  return cast.map(actor => ({ section: actor.section, source: JSON.parse(read(file(actor))) }));
}

function windowIndex(editing) {
  return JSON.stringify(windowSources(editing).map(({ section, source }) => {
    const { canvas, live } = source.representations.stage;
    return { section, actor: live.actor, id: source.entity_id, title: source.display_name, canvas };
  }));
}

const cels = 'art/window.json';
export function sceneSources(artwork) {
  return {
    name: 'first-light-sources',
    generateBundle() {
      this.emitFile({ type: 'asset', fileName: cels, source: windowIndex(false) });
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = req.url.split('?')[0];
        if (path.endsWith('/' + cels) || path.endsWith('/__edit/window.json')) {
          const data = windowIndex(path.endsWith('/__edit/window.json'));
          res.setHeader('Content-Type', 'application/json');
          if (!req.headers['accept-encoding']?.includes('gzip')) return res.end(data);
          res.setHeader('Content-Encoding', 'gzip');
          return res.end(gzipSync(data, { level: 1 }));
        }
        if (path.endsWith('/__edit/walker.json')) {
          const file = 'objects/actors/walker.json';
          res.setHeader('Content-Type', 'application/json');
          return res.end(extract(readFileSync(archive), new Set([file]))(file));
        }
        // Opt-in local director only. Never expose the backup tree to Vite
        // or place originals in the public directory or the build.
        const match = artwork && path.match(/\/__edit\/(home|greeting|courier)\.png$/);
        if (!match) return next();
        if (!['127.0.0.1', '::1', '::ffff:127.0.0.1'].includes(req.socket.remoteAddress)) {
          res.statusCode = 403;
          return res.end();
        }
        res.setHeader('Content-Type', 'image/png');
        res.setHeader('Cache-Control', 'private, no-store');
        res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
        createReadStream(resolve(artwork, 'apps/website/public/art', match[1] + '.png'))
          .on('error', () => { res.statusCode = 404; res.end(); }).pipe(res);
      });
    },
  };
}
