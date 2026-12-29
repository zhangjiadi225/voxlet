# @voxlet/web

Play a compiled Voxlet scene in React 18+ with WebGPU. Serve your `actor.vxc` at the site root. The package includes the WebAssembly player. Your bundler must serve its `.wasm` file.

```sh
npm install --save-exact @voxlet/web
```

```tsx
import { VoxletStage } from '@voxlet/web';

export function Avatar() {
  return <VoxletStage bundleUrl="/actor.vxc" style={{ width: 240, height: 240 }}
    fallback={<span>WebGPU player unavailable</span>} />;
}
```

[Create actor.vxc](https://github.com/zhangjiadi225/voxlet/#quick-start) · [Player controls](https://github.com/zhangjiadi225/voxlet/blob/main/docs/INTEGRATION.md)

For in-browser asset generation and playback together, install `@voxlet/web-full` instead.
