import { createReadStream, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { gzipSync } from 'node:zlib';
import { unzipSync } from 'fflate';
import { catalog } from '../src/landscape/catalog.ts';
import { fragmentSamples, readEntity } from '../src/landscape/geometry.ts';

const archive = new URL('../assets/first-light-sources.zip', import.meta.url);
function extract(zip, paths) {
  const files = unzipSync(zip, { filter: entry => paths.has(entry.name) });
  return path => {
    if (!files[path]) throw Error('Missing archived website entity ' + path);
    return Buffer.from(files[path]);
  };
}

// The visitor binds the director's actor order to the native scene.
// Only the editor needs to reconstruct individual drawings for export.
function instances(zip) {
  const path = 'settings/instances.json';
  return extract(zip, new Set([path]))(path);
}

export function windowSources() {
  const zip = readFileSync(archive);
  const actors = JSON.parse(instances(zip));
  const sections = ['港湾', '窗与房间', '窗边女孩', '望向远方', '片尾'];
  const cast = Object.values(actors).filter(actor => sections.includes(actor.section));
  const file = actor => 'objects/stage/' + actor.asset + '.json';
  const read = extract(zip, new Set(cast.map(file)));
  return cast.map(actor => ({ section: actor.section, source: JSON.parse(read(file(actor))) }));
}

function windowIndex() {
  return JSON.stringify(windowSources().map(({ section, source }) => {
    const { canvas, live } = source.representations.stage;
    return { section, actor: live.actor, id: source.entity_id, title: source.display_name, canvas };
  }));
}

function mark() {
  const steps = [0, 1, 2].map(i => `M${5 + 9*i} ${22 - 9*i}h9v9h-9z`);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36">
    <rect width="36" height="36" rx="7" fill="#081936"/>
    <path d="${steps.join('')}" fill="#fff6e4"/>
  </svg>`;
}

// Sample in source order before shipping. Only the director needs every
// editable point. The landscape itself is always drawn from the VXC.
export function islandSources(editing = false) {
  const file = asset => 'objects/islands/' + asset.id + '.json';
  const read = extract(readFileSync(archive), new Set(catalog.map(file)));
  return Object.fromEntries(catalog.map(asset => {
    const source = JSON.parse(read(file(asset)));
    return [asset.id, editing ? source : fragmentSamples(readEntity(asset, source))];
  }));
}

const cast = 'art/instances.json';
const fragments = 'art/fragments.json';
export function sceneSources(artwork) {
  return {
    name: 'first-light-sources',
    generateBundle() {
      this.emitFile({ type: 'asset', fileName: 'mark.svg', source: mark() });
      this.emitFile({ type: 'asset', fileName: cast, source: instances(readFileSync(archive)) });
      this.emitFile({ type: 'asset', fileName: fragments, source: JSON.stringify(islandSources()) });
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = req.url.split('?')[0];
        if (path.endsWith('/mark.svg')) {
          res.setHeader('Content-Type', 'image/svg+xml');
          return res.end(mark());
        }
        let data;
        if (path.endsWith('/' + cast)) data = instances(readFileSync(archive));
        else if (path.endsWith('/__edit/window.json')) data = windowIndex();
        else if (path.endsWith('/' + fragments)) data = JSON.stringify(islandSources());
        else if (path.endsWith('/__edit/islands.json')) data = JSON.stringify(islandSources(true));
        if (data) {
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
        const match = artwork && path.match(/\/__edit\/((?:home|greeting|courier)\.png|(?:harbor|horizon|islands)\.webp)$/);
        if (!match) return next();
        if (!['127.0.0.1', '::1', '::ffff:127.0.0.1'].includes(req.socket.remoteAddress)) {
          res.statusCode = 403;
          return res.end();
        }
        res.setHeader('Content-Type', match[1].endsWith('.webp') ? 'image/webp' : 'image/png');
        res.setHeader('Cache-Control', 'private, no-store');
        res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
        createReadStream(resolve(artwork, 'apps/website/public/art', match[1]))
          .on('error', () => { res.statusCode = 404; res.end(); }).pipe(res);
      });
    },
  };
}
