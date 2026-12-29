# @voxlet/web-full

Create and play scenes in a React 18+ web app. Generation and playback share a WebAssembly module. Playback requires WebGPU.

```sh
npm install --save-exact @voxlet/web-full
```

```tsx
import { VoxletStage } from '@voxlet/web-full';
import init, { craftPixelToVxc } from '@voxlet/web-full/wasm';

await init();
const scene = craftPixelToVxc(JSON.stringify({
  palette: { X: '#FFCC55' }, frames: [['.X.', 'XXX', '.X.']],
}));

export function Spark() {
  return <VoxletStage bundleBytes={scene} style={{ width: 160, height: 160 }} />;
}
```

Run this module in the browser with top-level await support. Use `@voxlet/web` for playback alone or `@voxlet/compiler` for generation alone.

[Web integration](https://github.com/zhangjiadi225/voxlet/blob/main/docs/INTEGRATION.md)
