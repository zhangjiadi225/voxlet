import { separate } from './ink.mjs';

// Widen from the centre and only add height above the old floor. Keep the
// camera and card pivot fixed, including on frames with an airborne subject.
export const margin = 14;
export const crown = 24;
const clamp = x => Math.max(0, Math.min(1, x));
function smooth(x) {
  const t = clamp(x);
  return t * t * (3 - 2 * t);
}
const angle = Math.PI / 180;
function sample({ pixels, width, height }, x, y) {
  x = Math.round(x); y = Math.round(y);
  return x < 0 || y < 0 || x >= width || y >= height ? 0 : pixels[x + y*width];
}

// Register just the two eyes and the open jaw from the approved drawings,
// so calling never borrows the raised paws or confetti of the jump drawing.
function expression(id, drawing, poses, model, { blink, mouth, surprised }) {
  const { pixels, width } = drawing;
  if (blink) {
    for (const [x, y, w, h, dx = 0, dy = 0] of model.eyes) {
      for (let v = y; v < y+h; v++) for (let u = x; u < x+w; u++) {
        pixels[u+v*width] = sample(poses[2], u+dx, v+dy) || pixels[u+v*width];
      }
    }
  }
  if (mouth > .12) {
    const [x, y, w, h, sheet, dx, dy] = model.lips;
    const opening = Math.max(2, Math.round(h * (.24 + .76 * mouth)));
    // A startled intake of breath, inked on the same muzzle. The two
    // birds open the lower beak instead and Kun keeps its blue lip.
    if (surprised && !['bifang', 'danfeng', 'kun'].includes(id)) {
      const ring = ['.###.', '#***#', '#***#', '#***#', '#+++#', '.###.'];
      const palette = { '#': 0xff41335a, '*': 0xff4b4386, '+': 0xff8387ef };
      const center = Math.round(w/2);
      for (let v = 0; v < Math.max(4, opening); v++) for (let u = 0; u < w; u++) {
        const mark = v < opening && ring[Math.floor(v*ring.length/opening)][u-center+2];
        const fur = sample(poses[0], u < center ? x-1 : x+w, y+Math.min(v, 2));
        const k = x+u + (y+v)*width;
        pixels[k] = palette[mark] || fur || pixels[k];
      }
      return;
    }
    for (let v = 0; v < opening; v++) for (let u = 0; u < w; u++) {
      const sx = surprised ? clamp((u / w - .5) * 1.55 + .5) * (w - 1) : u;
      const sy = v * (h - 1) / (opening - 1);
      const index = x+u+(y+v)*width;
      pixels[index] = sample(poses[sheet], x+dx+sx, y+dy+sy) || pixels[index];
    }
  }
}

// Hinge a cut on the left, right or upper edge of its socket. Keep its
// root sewn to the torso. Sample in reverse to avoid holes in the ink.
function hinge(drawing, [x, y, reach, lo = 0, hi = Infinity], degrees, direction) {
  if (!degrees) return;
  const up = direction === 0;
  const { width, height, pixels } = drawing;
  const original = { ...drawing, pixels: pixels.slice() };
  const feather = 14;
  for (let v = 0; v < height; v++) {
    for (let u = 0; u < width; u++) {
      const along = up ? u : v;
      const across = up ? y-v : (u-x)*direction;
      if (across <= 0 || along <= lo || along >= hi) continue;
      const influence = smooth(across / reach) * smooth((along - lo)/feather) * smooth((hi - along)/feather);
      const arc = degrees * angle * influence;
      const c = Math.cos(arc), s = Math.sin(arc);
      pixels[u+v*width] = sample(original, x + (u-x)*c + (v-y)*s, y - (u-x)*s + (v-y)*c);
    }
  }
}

// The near wing passes in front of the dragon's moving tail. Trace the
// negative space between the two on each master before rotating either one.
function dragonWing(drawing, sheet, pivot, degrees) {
  const { width, pixels } = drawing;
  const membrane = new Uint32Array(pixels.length);
  const flying = sheet === 13, working = sheet === 9;
  const [socket, , y, span] = pivot;
  for (let x = 0; x < socket; x++) {
    const top = flying ? y - (x < 56 ? 32 : 20)
      : x < 56 ? y - 20 : x < 59 ? y - (working ? 18 : 14) : y - 9;
    const edge = flying ? (x < 39 ? 74 : 83)
      : working ? (x < 35 ? 73 : 86)
      : x < 35 ? (sheet === 6 ? 80 : 85) : 91;
    for (let v = top; v < edge; v++) {
      const i = x + v*width;
      membrane[i] = pixels[i];
      pixels[i] = 0;
    }
  }
  hinge({ ...drawing, pixels: membrane }, [socket, y, span], degrees, -1);
  return membrane;
}

// Keep the prop rigid. The keyboard edge is traced from each work drawing,
// including the independent white and black piano keys of Dijiang.
const keyboards = {
  jiuwei: [66, 110, 108, 98], huodou: [58, 109, 95, 102], feifei: [72, 101, 119, 88],
  baize: [59, 106, 89, 99], bifang: [55, 90, 82, 81], danfeng: [70, 108, 104, 97],
  yinglong: [82, 110, 121, 102], feiyi: [60, 109, 116, 97],
  dijiang: [41, 86, 96, 74], kun: [80, 89, 134, 79],
};
function instrument(id, drawing) {
  const { width, height, pixels } = drawing;
  const board = new Uint32Array(pixels.length);
  const [x, y, x2, y2] = keyboards[id];
  for (let u = x; u < width; u++) {
    const v0 = Math.round(y+(y2-y)*Math.min(1,(u-x)/(x2-x)));
    for (let v = v0; v < height; v++) {
      const i = u + v*width;
      if (!pixels[i]) continue;
      const r = pixels[i] & 255, b = pixels[i] >> 16 & 255;
      if (v < v0+6 && r > b && id !== 'yinglong' && id !== 'bifang') continue;
      board[i] = pixels[i]; pixels[i] = 0;
    }
    // Extend the top row of keys behind the raised paw. The visible
    // diagonals continue at a spacing of four pixels on the drawing.
    if (u > x+3 && u < x2) {
      for (let v = v0+5; v >= v0; v--) {
        const i = u+v*width;
        board[i] ||= board[i+4*width] || board[i+width];
      }
    }
  }
  return board;
}

export function wardrobe(id, model, drawings) {
  const poses = drawings.map(p => ({ ...p, pixels: p.pixels.slice() }));
  const work = model.work.sheet;
  const marks = {};
  for (const key of new Set([6, 10, 13, 14, 16, 17, work])) marks[key] = separate(poses[key]);
  if (id === 'danfeng') {
    // Combine the near strike from 10 and far strike from 9. Register at
    // the shoulder so either feather tip can reach the stationary keys.
    separate(poses[9]);
    const { width, pixels } = poses[work];
    for (let y = 56; y <= 106; y++) {
      for (let x = Math.max(85, 158-y); x < width; x++) pixels[x+y*width] = poses[9].pixels[x+y*width];
    }
  }
  const board = instrument(id, poses[work]);
  const { width, height } = poses[0];
  const bubbles = marks[6].filter(m => m.left > width/2).sort((a, b) => b.top - a.top);
  return {
    width: width + 2*margin, height: height + crown, board, poses,
    thinking: bubbles, celebrate: marks[14], working: marks[10], sleep: marks[17],
  };
}

function reach(u, v, [x, y, tipX, tipY]) {
  const dx = u - x, dy = v - y, a = tipX - x, b = tipY - y;
  const len = Math.hypot(a, b);
  const along = (dx*a + dy*b) / len;
  const across = Math.abs(dx*b - dy*a) / len;
  return smooth(along / len) * smooth((len+11-along)/8) * smooth((13-across)/7);
}

export function articulate(id, cast, wardrobe, pose) {
  const { poses, width, height, board } = wardrobe;
  const { sheet, lift, jump, hands, turn, lean } = pose;
  const work = !!hands;
  const key = work ? cast.work.sheet : sheet;
  const source = poses[key];
  const cloth = { ...source, pixels: source.pixels.slice() };
  const rig = work ? cast.work : sheet === 13 ? cast.air : sheet === 16 ? cast.nap :
    sheet === 15 ? cast.bow : cast;
  const { neck: [neckX, neckY], crest, tail, wings, backX } = rig;
  if (key === 0) expression(id, cloth, poses, cast, pose);
  const wing = id === 'yinglong' && wings && dragonWing(cloth, key, wings, pose.wing);
  if (tail) hinge(cloth, tail, pose.tail, -1);
  if (crest) hinge(cloth, crest, pose.ear, 0);
  if (wings) {
    const [left, right, y, span, top, bottom] = wings;
    if (wing) {
      for (let i = 0; i < wing.length; i++) cloth.pixels[i] ||= wing[i];
    } else hinge(cloth, [left, y, span, top, bottom], pose.wing, -1);
    hinge(cloth, [right, y, span, top, bottom], -pose.wing, 1);
  }
  const out = new Uint32Array(width * height);
  const floor = work ? keyboards[id][1] : cast.floor;
  const lead = id === 'kun' ? 52 : 34;
  const left = neckX - lead;
  const gravity = sheet === 13 ? cast.floor - Math.floor(source.pixels.findLastIndex(Boolean) / source.width) : 0;
  for (let y = -crown; y < source.height; y++) {
    const v = y + jump - gravity;
    if (v < -18) continue;
    const torso = smooth((floor - v - 5) / (floor - neckY - 5));
    const nod = smooth((neckY + 10 - v) / 19);
    for (let x = -margin; x < source.width+margin; x++) {
      const k = x + margin + (y+crown)*width;
      if (work && x >= 0 && x < source.width && y >= 0) out[k] = board[x+y*source.width];
      const head = smooth((x-left+9)/17);
      const twist = nod * head * turn * angle;
      const u = x - torso * lean;
      let h = v + torso * lift;
      if (backX) h += pose.back * torso * smooth(1 - Math.abs(x - backX)/32);
      const c = Math.cos(twist), s = Math.sin(twist);
      let sx = neckX + (u-neckX)*c + (h-neckY)*s;
      let sy = neckY - (u-neckX)*s + (h-neckY)*c;
      if (rig.palms) {
        for (const tip of rig.palms) sy += .145 * pose.wing * reach(sx, sy, tip);
      }
      if (pose.chin) {
        const pressure = reach(sx, sy, cast.chin) * pose.chin;
        sx += pressure*.55; sy += pressure;
      }
      if (work && v > neckY-10) {
        for (let i = 0; i < 2; i++) {
          const pressure = reach(x, y, rig.hands[i]);
          const depth = id === 'yinglong' ? 6 : id === 'bifang' ? 4 : 2.4;
          sy += pressure * (3.1 - (3.1+depth)*hands[i]);
          sx += pressure * (1 - hands[i]) * (i ? -2 : 2);
        }
      }
      out[k] = sample(cloth, sx, sy) || out[k];
    }
  }
  return out;
}
