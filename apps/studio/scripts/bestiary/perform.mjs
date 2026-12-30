import { BESTIARY_MOTION } from '../../src/registries/bestiaryMotion.ts';
import { pose, strikes } from './acting.mjs';
import { cast } from './landmarks.mjs';
import { articulate, wardrobe, margin, crown } from './parts.mjs';

// The two drawn gloss colours stay in the same place as the sign rebounds.
const alert = [
  '  ###  ',
  ' #+++##',
  ' #+**##',
  ' #+**##',
  ' #***##',
  ' #**## ',
  ' #**## ',
  '  ###  ',
  '       ',
  '  ##   ',
  ' #**#  ',
  ' #**#  ',
  '  ##   ',
];
const ink = { '#': 0xff49366d, '*': 0xff3873ff, '+': 0xff99ebff };
const exclamation = { width: 7, height: alert.length, pixels: alert.flatMap(row => [...row].map(ch => ink[ch])) };
const bump = x => Math.sin(Math.PI * Math.min(1, Math.max(0, x)));
function stamp(output, width, mark, x, y, scale) {
  const w = Math.round(mark.width*scale), h = Math.round(mark.height*scale);
  const left = margin + Math.round(x - w/2), top = crown + Math.round(y - h/2);
  for (let u = 0; u < w; u++) for (let v = 0; v < h; v++) {
    const sx = Math.floor((u+.5)*mark.width/w), sy = Math.floor((v+.5)*mark.height/h);
    const color = mark.pixels[sx+sy*mark.width];
    if (color) output[left+u+(top+v)*width] = color;
  }
}

function accents(frame, costume, model, action, p) {
  const { width } = costume;
  if (action === 'error') {
    const q = (p - .1) / .61;
    stamp(frame, width, exclamation, Math.min(model.neck[0]+47, width-2*margin-12), model.neck[1]-41-12*bump(q),
      Math.min(1.38, 3*bump(q)) + .42*bump(q*4));
  } else if (action === 'thinking') {
    costume.thinking.forEach((mark, i) => {
      const q = (p - .07 - .16*i) / .43;
      stamp(frame, width, mark, mark.left + mark.width/2 + 5*bump(q), mark.top + 7 - 12*q,
        Math.min(1, 2*bump(q)));
    });
  } else if (action === 'working') {
    const marks = costume.working;
    for (const [i, time] of strikes.entries()) {
      const q = (p-time)/.225;
      if (q < 0 || q >= 1 || !marks.length) continue;
      const mark = marks[i % marks.length];
      stamp(frame, width, mark, mark.left+4+8*q, mark.top+6-15*q, bump(q));
    }
  } else if (action === 'celebrate') {
    costume.celebrate.forEach((mark, i) => {
      const q = (p - .235 - .033*i) / .52;
      const dx = (mark.left - model.neck[0]) * .25;
      stamp(frame, width, mark, mark.left+mark.width/2 + (q-.5)*dx,
        mark.top + mark.height/2 + 9 - 20*q, Math.min(1, 1.35*bump(q)));
    });
  } else if (action === 'sleep') {
    costume.sleep.forEach((mark, i) => {
      const q = (p + .46 * i) % 1;
      const start = costume.sleep.at(-1);
      stamp(frame, width, mark, start.left + 13*q + 3*bump(2*q), start.top+6-27*q,
        Math.min(1, 1.25*bump(q)));
    });
  }
}

export function perform(id, drawings) {
  const model = cast[id];
  const costume = wardrobe(id, model, drawings);
  const { width, height } = costume;
  const frames = [];
  for (const clip of BESTIARY_MOTION) {
    for (let i = 0; i < clip.frames; i++) {
      const p = i / clip.frames;
      const frame = articulate(id, model, costume, pose(id, clip.id, p));
      accents(frame, costume, model, clip.id, p);
      frames.push(Buffer.from(frame.buffer));
    }
  }
  return { width, height, frames };
}
