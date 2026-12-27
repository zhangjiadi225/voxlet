import type { VoxletCamera } from '@voxlet/web';

type Point = VoxletCamera['target'];

// Same orthographic axes as CameraState::ortho_basis, with positive depth towards
// the viewer. Express the three coordinates in units of the original frame height.
export function framing(camera: VoxletCamera) {
  const { target, yaw_rad, pitch_rad, ortho_height_voxels: height } = camera;
  const sy = Math.sin(yaw_rad), cy = Math.cos(yaw_rad);
  const sp = Math.sin(pitch_rad), cp = Math.cos(pitch_rad);
  const right = [cy, sy, 0];
  const up = [-sy * sp, cy * sp, cp];
  const front = [sy * cp, -cy * cp, sp];
  const point = (x: number, y: number, z: number): Point =>
    target.map((v, i) => v + (x * right[i] + y * up[i] + z * front[i]) * height) as Point;
  const project = (origin: Point): Point => [right, up, front].map(axis =>
    axis.reduce((sum, a, i) => sum + a * (origin[i] - target[i]), 0) / height) as Point;
  return { point, project };
}
