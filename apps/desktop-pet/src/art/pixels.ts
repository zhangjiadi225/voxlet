export type Brush = CanvasRenderingContext2D;
export function mix(a: string, b: string, portion: number) {
  const channel = (s: string, offset: number) => parseInt(s.slice(offset, offset + 2), 16);
  return (
    '#' +
    [1, 3, 5]
      .map((n) =>
        Math.round(channel(a, n) * (1 - portion) + channel(b, n) * portion)
          .toString(16)
          .padStart(2, '0')
      )
      .join('')
  );
}
export const shade = (s: string, p = 0.32) => mix(s, '#24182d', p);
export const light = (s: string, p = 0.32) => mix(s, '#ffefbf', p);
export function rect(c: Brush, x: number, y: number, width: number, height: number, color: string) {
  c.fillStyle = color;
  c.fillRect(Math.round(x), Math.round(y), Math.round(width), Math.round(height));
}
export function oval(c: Brush, x: number, y: number, w: number, h: number, color: string) {
  for (let i = -h; i <= h; i++) {
    const side = Math.round(w * Math.sqrt(1 - (i / (h + 0.3)) ** 2));
    rect(c, x - side, y + i, side * 2 + 1, 1, color);
  }
}
export function box(c: Brush, x: number, y: number, w: number, h: number, color: string) {
  rect(c, x - 1, y - 1, w + 2, h + 2, shade(color, 0.68));
  rect(c, x, y, w, h, color);
  rect(c, x, y, w, 1, light(color, 0.53));
  rect(c, x + w - 2, y + 1, 2, h - 1, shade(color, 0.23));
  rect(c, x, y + h - 2, w, 2, shade(color, 0.38));
}
export function glow(c: Brush, x: number, y: number, radius: number, color: string) {
  const gradient = c.createRadialGradient(x, y, 0, x, y, radius);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, color.slice(0, 7) + '00');
  c.fillStyle = gradient;
  c.fillRect(x - radius, y - radius, radius * 2, radius * 2);
}
