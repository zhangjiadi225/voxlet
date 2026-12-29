// Source preview and file output for agents. Only imported by the dev URL
// ?director. All permanent edits are made in the website source tree.
import type { LiveStage } from './engine';
import { walkX } from './engine/source';
import type { Landscape } from './landscape';
import { entity as island } from './landscape/geometry';
import { layout } from './landscape/layout';
import { source as landscapeSource } from './landscape/native';
import type { Stage } from './stage';
import { compose, entity as drawing } from './stage/native';
import { performanceScene } from './stage/greeting';
import { record } from './stage/motion';
import { direction, shots } from './story/shots';
import type { Transport } from './story/transport';

// Return bytes directly so a batch export needs no browser download permissions.
function asFile(name: string, data: unknown) {
  if (data === undefined) throw Error('Unavailable export: ' + name);
  if (data instanceof Blob) return data;
  return data instanceof Uint8Array
    ? new Blob([new Uint8Array(data)], { type: 'application/octet-stream' })
    : new Blob([JSON.stringify(data) + '\n'], { type: 'application/json' });
}

export function attach(transport: Transport, stage: Stage, landscape: Landscape, live?: LiveStage) {
  const { cast } = stage;
  const greeting = () => performanceScene(cast);
  const files = {
    'welcome.vxc': () => stage.bytes,
    'welcome.json': () => ({
      scene: stage.source(), placement: cast.edits, instances: Object.fromEntries(cast.actors),
    }),
    'greeting.vxc': () => compose(greeting()),
    'greeting.json': () => greeting().sources.greeting,
    'after-rain.vxc': () => live?.scene?.bytes,
    'after-rain.json': () => live?.scene && { scene: live.scene.request, direction },
    'landscape.vxc': () => landscape.bytes,
    'landscape.json': () => ({ scene: landscapeSource(landscape.models), layout }),
    'performance.json': () => record(cast),
    'stride.webp': async () => {
      if (!live?.scene) throw Error('Courier scene unavailable');
      const { renderStride } = await import('./dragon/sheet');
      return renderStride(live.scene.bytes, 'walker', walkX);
    },
  };

  Object.assign(window, { voxlet: {
    chapters: Object.fromEntries(shots.map(s => [s.name, s.ms])),
    files: Object.keys(files),
    inspect: () => live?.inspect(),
    async seek(ms: number) {
      if (!Number.isFinite(ms)) throw Error('Expected milliseconds');
      transport.seek(ms);
      await new Promise<number>(resolve => requestAnimationFrame(resolve));
      return transport.ms;
    },
    async file(name: keyof typeof files) {
      if (!Object.hasOwn(files, name)) throw Error('Unknown file: ' + name);
      return asFile(name, await files[name]());
    },
    // Read a single editable source by catalog id without exporting the scene.
    entity(id: string) {
      const part = cast.sources.get(id);
      if (part) return drawing(part);
      const model = landscape.models.find(m => m.asset.id === id);
      if (model) return island(model);
      if (id === 'greeting') return files['greeting.json']();
      if (id === 'walker' || id === 'ember') return live?.scene?.request.sources[id];
      throw Error('Unknown entity: ' + id);
    },
  } });
}
