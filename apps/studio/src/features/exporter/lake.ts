import { duskStops, lakeArt } from '../../registries/featured/lake.ts';

// The live stage uses CSS behind the transparent GPU canvas. Draw the same
// layers at output resolution when recording an opaque still or timeline.
export async function lakeCanvas({ width, height }: { width: number; height: number }) {
  const lake = new Image();
  lake.src = lakeArt;
  await lake.decode();
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw Error('Cannot composite the lake background');
  const scale = Math.max(width / lake.naturalWidth, height / lake.naturalHeight);
  const w = lake.naturalWidth * scale, h = lake.naturalHeight * scale;
  const tint = ctx.createLinearGradient(0, 0, 0, height);
  for (const [offset, color] of duskStops) tint.addColorStop(offset, color);

  const draw = (source: HTMLCanvasElement, night?: number) => {
    if (night === undefined) {
      ctx.clearRect(0, 0, width, height);
    } else {
      ctx.drawImage(lake, (width - w) / 2, (height - h) / 2, w, h);
      ctx.globalAlpha = 1 - night;
      ctx.fillStyle = tint;
      ctx.fillRect(0, 0, width, height);
      ctx.globalAlpha = 1;
    }
    // Stills use the live stage's fitted dimensions. For a square export
    // the foreground may be wide, even though the backdrop fills the frame.
    const dx = Math.round((width - source.width) / 2);
    const dy = Math.round((height - source.height) / 2);
    ctx.drawImage(source, dx, dy);
    return canvas;
  };
  return { canvas, draw };
}
