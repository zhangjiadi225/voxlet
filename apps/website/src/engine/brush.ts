import type { VoxletEffects } from '@voxlet/web-full/runtime';

export type LightBrush = Pick<VoxletEffects, 'clear' | 'ellipse' | 'rect' | 'segment'>;

export function flatBrush(ctx: CanvasRenderingContext2D): LightBrush {
  const colors = new Map<number, string>();
  function css(color: number) {
    if (!colors.has(color)) colors.set(color, '#' + color.toString(16).padStart(6, '0'));
    return colors.get(color)!;
  }
  return {
    clear() { ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height); },
    ellipse(x, y, rx, ry, { color, alpha = 1, falloff }) {
      ctx.globalAlpha = Math.min(1, alpha);
      if (falloff) {
        const gradient = ctx.createRadialGradient(x, y, 0, x, y, rx);
        gradient.addColorStop(0, css(color));
        gradient.addColorStop(.5, css(color) + '40');
        gradient.addColorStop(1, css(color) + '00');
        ctx.fillStyle = gradient;
      } else ctx.fillStyle = css(color);
      ctx.beginPath();
      ctx.ellipse(x, y, rx, ry, 0, 0, Math.PI * 2);
      ctx.fill();
    },
    rect(x, y, w, h, { color, alpha = 1, rotation = 0 }) {
      ctx.globalAlpha = Math.min(1, alpha);
      ctx.fillStyle = css(color);
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate(rotation);
      ctx.fillRect(-w / 2, -h / 2, w, h);
      ctx.restore();
    },
    segment(x, y, u, v, width, { color, alpha = 1 }) {
      ctx.globalAlpha = Math.min(1, alpha);
      ctx.strokeStyle = css(color);
      ctx.lineWidth = width;
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(u, v);
      ctx.stroke();
    },
  };
}

// The original artwork faces right. Only its transparent pass is mirrored.
// All scene effects, including asymmetrical drawings, use screen coordinates.
export function leftFacing(batch:LightBrush,w:number):LightBrush{
  return {
    clear:()=>batch.clear(),
    ellipse:(x,y,rx,ry,style)=>batch.ellipse(w-x,y,rx,ry,style),
    rect:(x,y,width,height,style)=>batch.rect(w-x,y,width,height,
      style.rotation?{...style,rotation:-style.rotation}:style),
    segment:(x,y,u,v,width,style)=>batch.segment(w-x,y,w-u,v,width,style),
  };
}
