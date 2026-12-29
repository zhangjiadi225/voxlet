# @voxlet/react-native

Generate and play Voxlet scenes on iOS and Android in a React Native app with Expo modules. Install one Voxlet native package per app. Rebuild the native app after installation. Expo Go lacks the native module.

```sh
npm install --save-exact @voxlet/react-native
```

```tsx
import { VoxletView, craftPixelToVxc } from '@voxlet/react-native';

export async function createSpark(uri: string) {
  await craftPixelToVxc({
    palette: { X: '#FFCC55' }, frames: [['.X.', 'XXX', '.X.']],
  }, uri);
}

export function Spark({ uri }: { uri: string }) {
  return <VoxletView bundleUri={uri} style={{ width: 160, height: 160 }} />;
}
```

Pass a writable local file path ending in `.vxc` to `createSpark`, then mount `Spark` with the same path after creation completes. The first native build downloads matching libraries from GitHub Releases.

[Native setup and caching](https://github.com/zhangjiadi225/voxlet/blob/main/docs/INTEGRATION.md#native-distribution)
