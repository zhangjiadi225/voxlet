import { glow, type Brush } from '../pixels.ts';

function ember(c: Brush, x: number, y: number, size: number) {
  c.fillStyle = '#ffbe44';
  c.fillRect(x - size / 2, y - size / 2, size, size);
  c.fillStyle = '#fffedd';
  c.fillRect(x - size * 0.35, y - size * 0.35, size * 0.7, size * 0.7);
}

// Use the same timing for the eyes, spark trail and light on the floor.
export function flightProgress(tap: number) {
  return (tap - 0.11) / 0.62;
}

export function reflection(c: Brush, t: number, flash: number) {
  c.save();
  c.translate(1048, 1116);
  c.scale(1, 0.24);
  glow(c, 0, 0, 244, '#ff9c3599');
  c.globalAlpha = 0.42 + flash * 0.56;
  glow(c, 0, 26, 174, '#ffcd6bb8');
  c.fillStyle = '#ffcf71';
  for (let i = 0; i < 12; i++) {
    c.globalAlpha = (0.19 + 0.1 * Math.sin(t * 3 + i * 2.8)) * (1 + flash);
    c.fillRect(Math.sin(i * 11) * 118 - 24, 36 + i * 14, 21 + (i % 4) * 12, 12);
  }
  c.restore();
}

export function lights(
  c: Brush,
  t: number,
  flight: number,
  flash: number,
  finger: DOMPoint,
  sleeping: boolean
) {
  const x = finger.x - 7;
  const y = finger.y - 35 + Math.sin(t * 3.2) * 8;
  const pulse = 0.5 + Math.sin(t * 4.7) * 0.31 + Math.sin(t * 7.6) * 0.19;

  c.save();
  c.globalAlpha = sleeping ? 0.38 : 1;
  glow(c, x, y, 90 + 18 * pulse, '#ff8e19b0');
  glow(c, x, y, 44, '#ffca51da');
  ember(c, x, y, 31 + 4 * pulse);
  for (let i = 0; i < 5; i++) {
    const age = (i / 5 + t * 0.55) % 1;
    c.globalAlpha = Math.sin(age * Math.PI) * (sleeping ? 0.18 : 0.9);
    ember(c, x + Math.sin(i * 7.2 + t * 1.7) * (26 + age * 44), y - age * 68, 9 + (i % 3) * 3);
  }
  if (flight > 0 && flight < 1.28) {
    for (let i = 7; i >= 0; i--) {
      const a = flight - i * 0.04;
      if (a < 0 || a > 1) continue;
      const px = x + (1048 - x) * a;
      const py = y + (855 - y) * a - 100 * Math.sin(Math.PI * 2 * a);
      c.globalAlpha = 1 - i * 0.1;
      glow(c, px, py, i === 0 ? 102 : 38, '#ffbb3cdc');
      ember(c, px, py, 35 - i * 4);
    }
  }
  c.restore();

  c.save();
  c.globalAlpha = 0.55 + pulse * 0.4;
  glow(c, 1048, 855, 220 + flash * 95, '#ff920e69');
  glow(c, 1048, 850 - pulse * 18, 96 + pulse * 22, '#ffeb84b8');
  c.globalAlpha = flash;
  glow(c, 1048, 848, 190, '#fff6afe8');
  c.restore();
}
