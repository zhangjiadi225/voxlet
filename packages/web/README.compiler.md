# @voxlet/compiler

Generate Voxlet scenes in a browser with WebAssembly. This package runs without React or a graphics device and contains no player.

```sh
npm install --save-exact @voxlet/compiler
```

```js
import init, { craftPixelToVxc } from '@voxlet/compiler';

await init();
const bytes = craftPixelToVxc(JSON.stringify({
  palette: { X: '#FFCC55' }, frames: [['.X.', 'XXX', '.X.']],
}));
const file = new File([bytes], 'spark.vxc');
```

Keep the recipe for future edits. To create and play a scene in the same React app, use `@voxlet/web-full`.

[Integration guide](https://github.com/zhangjiadi225/voxlet/blob/main/docs/INTEGRATION.md) · [Editable sources](https://github.com/zhangjiadi225/voxlet/blob/main/docs/AUTHORING.md)
