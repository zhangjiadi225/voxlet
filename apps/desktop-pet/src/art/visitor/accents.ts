import type { VoxletEffects } from '@voxlet/web/runtime';
import type { Director } from './director.ts';
import type { Landmarks } from './courier.ts';
import { ease } from './travel.ts';

function star(fx: VoxletEffects, x: number, y: number, r: number) {
  if (r <= 0.01) return;
  fx.ellipse(x, y, r * 3.4, r * 3.4, { color: 0xffb741, alpha: 0xc2 / 255, falloff: 1 });
  fx.star(x, y, r, r * 1.32, { color: 0xffe895 });
  fx.ellipse(x, y, r * 0.85, r * 0.85, { color: 0xfffefd, alpha: 1, falloff: 1 });
}

export function accents(fx: VoxletEffects, d: Director, frame: Landmarks, t: number, touch: number) {
  fx.clear();
  const { clip, time } = d;
  const { face, lamp, hand } = frame;
  const air = Number(clip === 'hover' || clip === 'fly' || d.carrying);
  const sleep = Number(clip === 'sleep' && d.time > 3600);
  const shadowR = 175 - air * 59;
  fx.ellipse(500, 908, shadowR, shadowR * 0.13, {
    color: 0x18182f,
    alpha: (0x93 / 255) * (1 - air * 0.86),
    falloff: 1,
  });
  const light = clip === 'blow' ? 1 - ease((d.phase - 0.46) * 6) : 1 - sleep * 0.8;
  if (light > 0) {
    const r = light * (110 + Math.sin(t * 4) * 11);
    fx.ellipse(lamp.x, lamp.y, r, r, { color: 0xffbb4e, alpha: 0x98 / 255, falloff: 1 });
  }
  if (clip === 'perch' || clip === 'swing') {
    const y = frame.hip.y + 40;
    const steps = 64;
    const segW = 787 / steps;
    for (let i = 0; i < steps; i++) {
      const f = (i + 0.5) / steps;
      const p = f <= 0.52 ? f / 0.52 : (1 - f) / 0.48;
      const g = Math.round(0xdb + (0xe6 - 0xdb) * p);
      const b = Math.round(0x84 + (0xa8 - 0x84) * p);
      fx.rect(115 + (i + 0.5) * segW, y + 2.5, segW, 5, {
        color: 0xff0000 | (g << 8) | b,
        alpha: (0xee / 255) * p,
      });
    }
  }
  if (clip === 'read') {
    const open = ease(d.phase * 5) * ease((1 - d.phase) * 6);
    if (open > 0.001) {
      const ox = hand.x + 30;
      const oy = hand.y - 5;
      const cosA = Math.cos(-0.13);
      const sinA = Math.sin(-0.13);
      const toWorld = (lx: number, ly: number): [number, number] => {
        const sx = lx * open;
        const sy = ly * open;
        return [ox + sx * cosA - sy * sinA, oy + sx * sinA + sy * cosA];
      };
      const shearedRect = (
        side: number,
        rx: number,
        ry: number,
        rw: number,
        rh: number,
        color: number,
        strips: number
      ) => {
        const sh = rh / strips;
        const thickness = (sh * Math.abs(side + 0.0204) * open) / Math.hypot(1, 0.17);
        for (let s = 0; s < strips; s++) {
          const ly = ry + (s + 0.5) * sh;
          const [wx0, wy0] = toWorld(side * rx + 0.12 * ly, -0.17 * rx + ly);
          const [wx1, wy1] = toWorld(side * (rx + rw) + 0.12 * ly, -0.17 * (rx + rw) + ly);
          fx.segment(wx0, wy0, wx1, wy1, thickness, { color });
        }
      };
      fx.ellipse(ox, oy, 140 * open, 140 * open, { color: 0xffd491, alpha: 0x8e / 255, falloff: 1 });
      for (const side of [-1, 1]) {
        shearedRect(side, -3, -32, 98, 69, 0x854634, 24);
        shearedRect(side, 0, -35, 89, 64, 0xffefc6, 24);
        for (let i = 0; i < 4; i++) {
          shearedRect(side, 10, -24 + i * 12, 65 - (i % 2) * 17, 3, 0xa37356, 1);
        }
      }
      const pw = 86 * Math.cos(time * 0.004);
      if (Math.abs(pw) > 0.01) {
        const [cx, cy] = toWorld(pw / 2, -3);
        fx.rect(cx, cy, Math.abs(pw) * open, 64 * open, { color: 0xfff6da, rotation: -0.13 });
      }
    }
  }
  if (clip === 'stars' || sleep > 0.5 || air > 0.02) {
    for (let i = 0; i < 6; i++) {
      const q = (t * (sleep > 0.5 ? 0.24 : 0.57) + i / 6) % 1;
      const x = i % 2 ? 898 + 56 * Math.sin(q * 7) : 90 + 48 * Math.cos(q * 4);
      const y = sleep > 0.5 ? 560 - 216 * q : air > 0.02 ? 620 + 300 * q : 305 - 215 * q;
      star(fx, x, y, (6 + i) * Math.sin(q * Math.PI));
    }
  }
  if (clip === 'reach') {
    star(fx, hand.x - 22, hand.y - 25, 13 + 6 * Math.sin(t * 8));
  }
  if (touch >= 0 && touch < 1.1) {
    const a = touch / 1.1;
    star(
      fx,
      face.x - 252 * Math.cos(Math.PI * a),
      face.y - 160 * Math.sin(Math.PI * a),
      19 * Math.sin(Math.PI * a)
    );
  }
  if (clip === 'celebrate' || clip === 'spin' || clip === 'jump') {
    const q = (d.phase - 0.28) / 0.65;
    if (q > 0 && q < 1)
      for (let i = 0; i < 17; i++) {
        const a = (i * Math.PI * 2) / 17;
        const r = 192 + 215 * (1 - (1 - q) ** 2) + (i % 4) * 20;
        star(
          fx,
          500 + r * Math.cos(a),
          416 + 0.76 * r * Math.sin(a) + 160 * q * q,
          (10 + (i % 6)) * Math.sin(q * Math.PI)
        );
      }
  }
}
