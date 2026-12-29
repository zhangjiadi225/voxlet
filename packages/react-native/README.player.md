# @voxlet/react-native-player

Play existing `.vxc` scenes on iOS and Android in a React Native app with Expo modules. Install one Voxlet native package per app. Choose `@voxlet/react-native` instead if you need on-device compilation.

```sh
npm install --save-exact @voxlet/react-native-player
```

```tsx
import { VoxletView } from '@voxlet/react-native-player';

export function Avatar({ uri }: { uri: string }) {
  return <VoxletView bundleUri={uri} style={{ width: 240, height: 240 }} />;
}
```

Pass a local scene file URI. Rebuild the native app after installation. Expo Go lacks the native module. The first native build fetches the matching playback libraries from GitHub Releases.

[Build a scene](https://github.com/zhangjiadi225/voxlet/#quick-start) · [Native setup](https://github.com/zhangjiadi225/voxlet/blob/main/docs/INTEGRATION.md#native-distribution)
