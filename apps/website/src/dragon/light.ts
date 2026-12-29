import { projectWorld, type VoxletObservedFrame, type VoxletEffects } from '@voxlet/web-full/runtime';

// Use the wick's actual joint for the upcoming frame, including camera motion.
export function lanternGlow(frame: VoxletObservedFrame, lights: VoxletEffects, actor: string, scale: number, power: number, tint=0xff9720) {
  const wick = frame.actors.find(a => a.id === actor)?.bones.find(b => b.id === 'wick');
  const uv = wick && projectWorld(frame, wick.position);
  if (!uv) return;
  const x = uv[0] * lights.width, y = uv[1] * lights.height;
  lights.ellipse(x, y, 13 * scale, 13 * scale, { color: tint, alpha: .37 * power, falloff: 2 });
  lights.ellipse(x, y, 5 * scale, 5 * scale, { color: 0xffec95, alpha: .36 * power, falloff: 2 });
  return [x,y] as const;
}
