import { anchor, owner, poses } from '../landscape/layout';
import { embers } from '../journey';
import { returningStar } from '../stage/overlook';
import type { LightBrush } from './brush';
import { direction, ease, overlook, screenPoint, windowLight, type Frame, type Point } from '../story/shots';

// Water and windows use the corresponding actor's projected coordinates.
const channel: Point[] = [
  [1517,976], [1470,867], [1324,797], [1145,739], [944,698],
  [886,654], [980,605], [940,578], [790,554],
];
const windows: Point[] = [
  windowLight, [665,194], [691,287], [683,339], [742,342], [595,274], [749,399],
  [613,344], [526,288], [581,367], [515,342], [501,381], [504,435], [627,492],
  [426,296], [473,416], [368,349], [350,387], [362,444], [260,353], [209,324], [154,345],
];

const buildings = windows.map(point => owner(point).id);

// Seeded spacing keeps a seek or a quality adjustment from reshuffling the river.
const noise = (i: number) => Math.abs(Math.sin(i * 78.233 + 1.71) * 43758.5453) % 1;
const gold = 0xffb848;

function flow(batch: LightBrush, f: Frame, line: Point[], strength: number) {
  const t = f.reduced ? 0 : f.time * .00012;
  for (let i = 0; i < direction.particles; i++) {
    const depth = noise(i * 2);
    const u = (noise(i + 73) + t * (.35 + depth * .45)) % 1;
    const sample = u * (line.length - 1);
    const k = Math.floor(sample);
    const a = line[Math.max(0, k - 1)], b = line[k], c = line[k + 1], d = line[Math.min(k + 2, line.length - 1)];
    const v = sample - k;
    const coordinate = (axis: number) => {
      const before = (c[axis] - a[axis]) / 2;
      const after = (d[axis] - b[axis]) / 2;
      return b[axis] + (c[axis] - b[axis]) * v * v * (3 - 2 * v)
        + v * (1 - v) * ((1 - v) * before - v * after);
    };
    const spread = (1 - u) * (8 + 65 * depth ** 3);
    const [x, y] = screenPoint(f.view, [
      coordinate(0) + Math.sin(i + t * 9) * spread,
      coordinate(1) + Math.cos(i * 7 + t * 6) * spread,
    ]);
    const r = Math.max(1, (1.5 + 10 * depth ** 5) * (1 - u) * f.view.scale);
    const alpha = Math.min(.92, (.5 + .4 * Math.sin(t * 29 + i)) * strength) * ease(0, .05, u) * ease(1, .8, u);
    const color = i % 8 ? 0xffebac : 0xaedbff;
    if (r > 3) batch.ellipse(x, y, r * 3, r * 3, { color: gold, alpha: alpha * .55, falloff: 2 });
    batch.rect(x, y, r, r, { color, alpha, rotation: depth * 1.2 + t * 2 });
  }
}

// The window and the lantern stay lit after the hand-off. The returning
// speck uses the stage actor's actual projection, including placement edits.
function afterglow(batch: LightBrush, f: Frame) {
  const { width, height, time, reduced, finale, cubeY, cubeSize, spinAge } = f;
  const power = direction.light;
  const t = reduced ? 0 : time / 1000;
  if (f.light) {
    const [x, y] = f.star;
    const r = height * .076;
    const [u,v] = returningStar(f, finale.flight);
    for(let i=1; i<=36; i++) {
      const d = i/37;
      const progress = finale.flight - .32 * d;
      if (progress < 0) break;
      const [px,py] = returningStar(f, progress);
      const scatter = r * .5 * d;
      const size = r * (.035 + .08 * (1-d)**3);
      batch.rect(px + x - u + (noise(i)-.5)*scatter, py + y - v + (noise(i+12)-.5)*scatter, size, size,
        { color: i%3 ? 0xffeda5 : gold, alpha: power * f.light * (1-d), rotation: d*4 });
    }
    batch.ellipse(x, y, r, r, { color: gold, alpha: .86 * f.light * power, falloff: 1.7 });
    batch.ellipse(x, y, r * .41, r * .41, { color: 0xffec98, alpha: .8 * f.light * power, falloff: 2 });
  }
  const { rise, lit } = finale;
  const a = f.road;
  if (!rise || !a) return;
  const reach = a.scale * 11;
  if (f.lantern) batch.ellipse(...f.lantern, reach, reach,
    { color: gold, alpha: rise * power * direction.wick * (.54 + .08 * Math.sin(4 * t)), falloff: 2 });

  // A handful of slow sparks hang over the bridge, at different depths.
  for (let i = 0; i < 55; i++) {
    const u = (noise(i + 53) + t * (.045 + .115 * noise(i))) % 1;
    const x = width * (.25 + .5 * noise(i + 43)) + Math.sin(i + u * 6) * height * .016;
    const y = a.ground - height * u * (.12 + noise(i + 22) * .29);
    const r = Math.max(1, height * (.0017 + .0036 * noise(i + 63) ** 3));
    const alpha = rise * power * Math.sin(u * Math.PI) * (.49 + .31 * Math.sin(2 * t + i));
    if (r > 2) batch.ellipse(x, y, 5*r, 5*r, { color: gold, alpha: .52 * alpha, falloff: 2 });
    batch.rect(x, y, r, r, { color: 0xffda87, alpha });
  }
  if (!lit) return;
  const cx = width / 2;
  const pulse = ease(0, 130, spinAge) * (1 - ease(130, 620, spinAge));
  const strength = power * lit * (.8 + .08 * Math.cos(2 * t) + .6 * pulse);
  batch.ellipse(cx, cubeY, cubeSize * 2.65, cubeSize * 2.65, { color: 0xff8926, alpha: strength * .54, falloff: 2 });
  batch.ellipse(cx, cubeY, cubeSize, cubeSize, { color: gold, alpha: strength * .64, falloff: 1.7 });

  // Light travels out along two arcs from the pixel on arrival and on tap.
  const wave = Math.min(spinAge, finale.wave * 1300);
  const span = Math.min(height,width);
  for (let i = 0; i < 112; i++) {
    const d = noise(i + 101);
    const u = .07 + .91 * noise(i + 81);
    const x = cx + (i % 2 ? 1 : -1) * (cubeSize * .57 + u * width * .39);
    const y = cubeY + span * (.098 * u * u - .061 * Math.sin(Math.PI * u)
      + (.03 + u * .115) * (d - .5) + .004 * Math.sin(t + i));
    const delay = wave - u * 645;
    const flash = ease(0, 137, delay) * (1 - ease(137, 605, delay));
    const v = .5 + .5 * Math.sin(t * (1 + d) + i * 7);
    const alpha = power * lit * (.08 + .53 * v ** 3 + flash * .85);
    const r = Math.max(1, cubeSize * (.022 + .031 * noise(i + 72) + .046 * flash));
    const color = i % 4 ? 0xffdc99 : 0xfff8de;
    batch.rect(x, y, r, r, { color, alpha });
    if (i % 11 === 0) {
      batch.ellipse(x, y, r * 7, r * 7, { color: gold, alpha: .53 * alpha, falloff: 2 });
      batch.rect(x, y, r * .65, r * 4, { color, alpha });
      batch.rect(x, y, r * 3.2, r * .65, { color, alpha });
    }
  }
}

export function paintLight(batch: LightBrush, f: Frame) {
  batch.clear();
  const { shot, portrait, view, time, reduced, width, height } = f;
  const power = direction.light;
  if (shot === 3) {
    if (f.road) embers(batch, f, f.road);
    return;
  }
  if (power <= 0) return;
  const glow = (point: Point, size: number, alpha: number) => {
    const [x, y] = screenPoint(view, point);
    const r = size * view.scale;
    batch.ellipse(x, y, r, r, { color: gold, alpha: alpha * power, falloff: 2 });
  };
  const flicker = reduced ? 1 : .88 + .08 * Math.sin(time / 219) + .04 * Math.sin(time / 81);
  if (shot <= 2) {
    if (f.light){
      const [x,y]=f.star,r=Math.min(width,height)*.114;
      batch.ellipse(x,y,r,r,{color:gold,alpha:f.light*power*.86*flicker,falloff:2});
      batch.ellipse(x,y,r*.33,r*.33,{color:0xffe994,alpha:f.light*power*.83,falloff:1.5});
    }
  } else {
    f.road?.assemble?.(batch);
    // Continue the night sky past the painting's feathered edges on tall phones.
    if (portrait) {
      for (let i = 0; i < 128; i++) {
        const y = noise(i + 320) * height;
        const v = (y - view.y) / view.scale;
        const edge = Math.max(ease(150, 0, v), ease(780, 941, v));
        if (!edge) continue;
        const r = .8 + 1.6 * noise(i + 170) ** 4;
        const alpha = edge * (reduced ? .5 : .44 + .2 * Math.sin(time / 950 + i)) * power;
        batch.rect(noise(i) * width, y, r, r, { color: i % 4 ? 0xaacaff : 0xffdf9f, alpha });
      }
    }
    if (!poses.get('river')!.hidden) flow(batch, f, channel.map(p=>anchor('river',p)), power);
    windows.forEach((origin, i) => {
      const id = buildings[i];
      if(poses.get(id)!.hidden)return;
      const point=anchor(id,origin);
      const phase = reduced ? 0 : i * 42;
      const since=f.ms-overlook-3600-phase;
      const strength=ease(0,270,since)*(1-ease(390,1150,since));
      const echo = f.spinAge - 310 - phase * .84;
      const response = ease(0, 240, echo) * (1 - ease(240, 915, echo));
      const shimmer = f.finale.rise * (i ? .055 + .048 * Math.cos(time / 1400 + i) : .58);
      const alpha = Math.min(1, strength + response + shimmer);
      if (alpha < .01) return;
      const [x, y] = screenPoint(view, point);
      const r = view.scale * (i ? 6 : 12);
      glow(point, i ? 48 : 88, .94 * alpha * direction.windows);
      batch.rect(x, y, r, 1.3 * r, { color: 0xffedb4, alpha: alpha * power * direction.windows });
    });
    afterglow(batch, f);
  }
}
