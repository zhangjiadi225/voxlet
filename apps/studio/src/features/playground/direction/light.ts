// Thin, screen-space light trails over the engine's depth-tested geometry.
// All coordinates are fractions of the image height about the frame centre.
export const ice = '#6be8ff', gold = '#ffbd54', white = '#fffdf2';
export const turn = Math.PI * 2;
export const clamp = (v: number) => Math.max(0, Math.min(1, v));
export const ramp = (v: number, a: number, b: number) => clamp((v - a) / (b - a));
export function ease(v: number, a: number, b: number) {
  const t = ramp(v, a, b);
  return t * t * (3 - 2 * t);
}
export const pulse = (t: number, at: number, span: number) => Math.exp(-(((t - at) / span) ** 2));
export function seed(i: number) {
  const n = Math.sin(i * 731.97 + 27.3) * 43758.5453;
  return n - Math.floor(n);
}
export type Pen = CanvasRenderingContext2D;

export function resizeLights(canvas: HTMLCanvasElement) {
  const width = Math.round(canvas.clientWidth * devicePixelRatio);
  const height = Math.round(canvas.clientHeight * devicePixelRatio);
  if (width === canvas.width && height === canvas.height) return false;
  canvas.width = width;
  canvas.height = height;
  return true;
}

export function beginLights(c: Pen) {
  const { width, height } = c.canvas;
  c.clearRect(0, 0, width, height);
  c.save();
  c.setTransform(height, 0, 0, height, width / 2, height / 2);
  c.globalCompositeOperation = 'lighter';
}

export function glow(c: Pen, x: number, y: number, radius: number, color: string, alpha: number) {
  if (alpha < .01 || radius <= 0) return;
  const g = c.createRadialGradient(x, y, 0, x, y, radius);
  g.addColorStop(0, white);
  g.addColorStop(.09, color);
  g.addColorStop(.35, color + '65');
  g.addColorStop(1, color + '00');
  c.globalAlpha = clamp(alpha);
  c.fillStyle = g;
  c.fillRect(x - radius, y - radius, radius * 2, radius * 2);
}

export function flare(c: Pen, x: number, y: number, size: number, color: string, power = 1) {
  if (power < .01) return;
  glow(c, x, y, Math.min(.44, size * .55), color, power);
  c.save();
  c.translate(x, y);
  c.scale(size, Math.min(size * .75, .108));
  const g = c.createLinearGradient(-1, 0, 1, 0);
  g.addColorStop(0, color + '00');
  g.addColorStop(.36, color);
  g.addColorStop(.48, white);
  g.addColorStop(.52, white);
  g.addColorStop(.64, color);
  g.addColorStop(1, color + '00');
  c.fillStyle = g;
  c.beginPath();
  c.moveTo(-1, 0);
  c.quadraticCurveTo(0, -.012, 0, -.27);
  c.quadraticCurveTo(0, -.012, 1, 0);
  c.quadraticCurveTo(0, .012, 0, .27);
  c.quadraticCurveTo(0, .012, -1, 0);
  c.fill();
  c.restore();
}

export function stroke(c: Pen, color: string, width: number, opacity: number) {
  c.strokeStyle = color;
  c.lineWidth = width;
  c.globalAlpha = clamp(opacity);
  c.stroke();
}
