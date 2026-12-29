# @voxlet/protocol

TypeScript types and JSON helpers for commands and events shared by the Voxlet web and React Native players. The players already depend on this package. Install it directly when importing protocol types or writing a host.

```sh
npm install --save-exact @voxlet/protocol
```

```ts
import { encodeVoxletPacket, type VoxletHostPacket } from '@voxlet/protocol';

const play: VoxletHostPacket = {
  cmd: 'playActorClip', actor_id: 'hero_sprite', clip_id: 'idle',
};
const json = encodeVoxletPacket(play);
```

Use `voxlet inspect actor.vxc --summary --json` to find the actor and clip IDs for your scene. Pass the object to a React player or use the string for a native JSON interface.

[Commands and events](https://github.com/zhangjiadi225/voxlet/blob/main/docs/INTEGRATION.md)
