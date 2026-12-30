import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { createServer } from 'vite';

// Render the real components before effects run. A browser would already
// request any poster included here, even if a later frame hid it.
test('only the engine occupies the stage while navigation keeps its covers', async t => {
  const server = await createServer({
    root: fileURLToPath(new URL('../', import.meta.url)),
    configFile: false, appType: 'custom', server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true },
  });
  t.after(() => server.close());
  const { Playground } = await server.ssrLoadModule('/src/features/playground/index.tsx');
  const { App } = await server.ssrLoadModule('/src/App.tsx');
  const { StageViewport } = await server.ssrLoadModule('/src/features/viewport/StageViewport.tsx');
  const render = (component, props) => renderToStaticMarkup(createElement(component, props));

  globalThis.window = { matchMedia: () => ({ matches: false }) };
  t.after(() => { delete globalThis.window; delete navigator.gpu; });
  for (const gpu of [undefined, {}]) {
    Object.defineProperty(navigator, 'gpu', { value: gpu, configurable: true });
    const playground = render(Playground, { show: 'particle', autoplay: false });
    assert.match(playground, /<nav class="pg-reel"[^>]*>.*<img/);
    const studio = render(App, { initialAsset: 'deepseek-whale-stage' });
    const scene = playground.match(/<section class="pg-work".*?<\/section>/s)[0];
    const viewport = studio.match(/<main\b.*?<\/main>/s)[0];
    for (const area of [scene, viewport]) {
      assert.match(area, gpu ? /Loading scene/ : /WebGPU is unavailable/);
      assert.doesNotMatch(area, /<img/);
    }
  }

  const selectedAsset = { category: '2d-sprite', dayImage: 'cover.png', bundleUrl: 'scene.vxc' };
  const stage = issue => render(StageViewport, { selectedAsset, issue, clips: [], stageRef: { current: null } });
  const error = stage({ message: 'Unable to load' });
  assert.match(error, /Retry/);
  assert.doesNotMatch(error, /<img|<canvas/);
  assert.match(stage('missing'), /no scene data/);
  const ready = stage(null);
  assert.match(ready, /<canvas/);
  assert.doesNotMatch(ready, /<img|Loading scene/);
});
