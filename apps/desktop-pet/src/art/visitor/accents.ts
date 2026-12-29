import { glow, type Brush } from '../pixels.ts';
import type { Director } from './director.ts';
import type { Landmarks } from './courier.ts';
import { ease } from './travel.ts';

function star(c: Brush, x: number, y: number, r: number) {
  glow(c, x, y, r * 3.4, '#ffb741c2');
  c.fillStyle = '#ffe895';
  c.beginPath();
  for (let i = 0; i < 8; i++) {
    const a = i * Math.PI * 0.25,
      reach = i % 2 ? 0.35 : 1;
    c.lineTo(x + Math.cos(a) * r * reach, y + Math.sin(a) * r * reach * 1.32);
  }
  c.fill();
  glow(c, x, y, r * 0.85, '#fffefdff');
}

export function accents(c: Brush, d: Director, frame: Landmarks, t: number, touch: number) {
  const { clip, time } = d,
    { face, lamp, hand } = frame;
  const air = Number(clip === 'hover' || clip === 'fly' || d.carrying);
  const sleep = Number(clip === 'sleep' && d.time > 3600);
  const scale = c.canvas.width / 1000;
  c.setTransform(scale, 0, 0, scale, 0, 0);
  c.clearRect(0, 0, 1000, 1000);
  c.save();
  c.globalAlpha = 1 - air * 0.86;
  c.translate(500, 908);
  c.scale(1, 0.13);
  glow(c, 0, 0, 175 - air * 59, '#18182f93');
  c.restore();
  const light = clip === 'blow' ? 1 - ease((d.phase - 0.46) * 6) : 1 - sleep * 0.8;
  if (light) glow(c, lamp.x, lamp.y, light * (110 + Math.sin(t * 4) * 11), '#ffbb4e98');
  if (clip === 'perch' || clip === 'swing') {
    const y = frame.hip.y + 40;
    const line = c.createLinearGradient(115, y, 902, y);
    line.addColorStop(0, '#ffdb8400');
    line.addColorStop(0.52, '#ffe6a8ee');
    line.addColorStop(1, '#ffdb8400');
    c.fillStyle = line;
    c.fillRect(115, y, 787, 5);
  }
  if (clip === 'read') {
    const open = ease(d.phase * 5) * ease((1 - d.phase) * 6);
    c.save();
    c.translate(hand.x + 30, hand.y - 5);
    c.scale(open, open);
    c.rotate(-0.13);
    glow(c, 0, 0, 140, '#ffd4918e');
    for (const side of [-1, 1]) {
      c.save();
      c.transform(side, -0.17, 0.12, 1, 0, 0);
      c.fillStyle = '#854634';
      c.fillRect(-3, -32, 98, 69);
      c.fillStyle = '#ffefc6';
      c.fillRect(0, -35, 89, 64);
      c.fillStyle = '#a37356';
      for (let i = 0; i < 4; i++) c.fillRect(10, -24 + i * 12, 65 - (i % 2) * 17, 3);
      c.restore();
    }
    c.fillStyle = '#fff6da';
    c.fillRect(0, -35, 86 * Math.cos(time * 0.004), 64);
    c.restore();
  }
  if (clip === 'stars' || sleep > 0.5 || air > 0.02) {
    for (let i = 0; i < 6; i++) {
      const q = (t * (sleep > 0.5 ? 0.24 : 0.57) + i / 6) % 1;
      const x = i % 2 ? 898 + 56 * Math.sin(q * 7) : 90 + 48 * Math.cos(q * 4);
      const y = sleep > 0.5 ? 560 - 216 * q : air > 0.02 ? 620 + 300 * q : 305 - 215 * q;
      star(c, x, y, (6 + i) * Math.sin(q * Math.PI));
    }
  }
  if (clip === 'reach') {
    star(c, hand.x - 22, hand.y - 25, 13 + 6 * Math.sin(t * 8));
  }
  if (touch < 1.1) {
    const a = touch / 1.1;
    star(
      c,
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
          c,
          500 + r * Math.cos(a),
          416 + 0.76 * r * Math.sin(a) + 160 * q * q,
          (10 + (i % 6)) * Math.sin(q * Math.PI)
        );
      }
  }
}
