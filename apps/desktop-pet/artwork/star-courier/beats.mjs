import { mix, smooth, tau, clamp } from './geometry.mjs';

// Eight chapters, one continuous clock. Time is seconds, travel is in
// model space. Separate traveled distance from framing, even for the exit.
export const cues = [
  [0, '风从哪里来', '站立 · 换重心'],
  [3.2, '听见脚步', '正面 · 侧面 · 背面'],
  [8.4, '出发', '预备 · 起跑 · 刹停'],
  [12.8, '你叫我吗', '奔跑 · 回望'],
  [16.6, '借一阵风', '展翼 · 悬停 · 落地'],
  [22.8, '躲一下', '跑出屏幕 · 探头'],
  [28.6, '轻一点', '鼠标提起 · 放下'],
  [33.4, '晚安', '坐下 · 蜷睡'],
];
export const duration = 40;
export const fps = 30;
export const gate = (t, a, b, c, d) => smooth(t, a, b) * (1 - smooth(t, c, d));
export const pulse = (t, c, r) => Math.exp(-(((t - c) / r) ** 2));
export function ease(t, keys) {
  let i = 1;
  while (i < keys.length - 1 && keys[i][0] < t) i++;
  const [a, x] = keys[i - 1],
    [b, y] = keys[i];
  return mix(x, y, smooth(t, a, b));
}
// Time and tangents from the D runner. The original cycle is 640 ms for
// 516 px. Rescale travel by the ratio of boot heights in the two plates.
export const stride = 900;
export const cycle = 0.64;
const paths = [
  [9.06, 4, 1],
  [13.21, 4, 1],
  [23.04, 2, 1],
  [26.88, 1.5, -1],
];
function run(t, [start, steps, dir]) {
  const ramp = 0.32,
    end = start + steps * cycle + ramp;
  const local = t - start,
    coast = end - t;
  const speed = smooth(local, 0, ramp) * smooth(coast, 0, ramp);
  const progress = (x) => {
    const a = clamp(x / ramp);
    return ramp * a * a * a * (1 - 0.5 * a);
  };
  const time =
    local < ramp ? progress(local) : coast < ramp ? steps * cycle - progress(coast) : local - ramp / 2;
  return {
    dir,
    start,
    end,
    speed,
    steps,
    phase: time / cycle,
    distance: ((dir * time) / cycle) * stride,
    crouch: pulse(t, start - 0.04, 0.15) + 0.83 * pulse(t, end - 0.02, 0.14),
    brake: gate(t, end - 0.56, end - 0.24, end - 0.04, end + 0.31),
  };
}
export function beat(t) {
  const runs = paths.map((r) => run(t, r));
  const action = runs.find((r) => t >= r.start - 0.44 && t <= r.end + 0.42) ?? runs[0];
  const { phase, speed, dir, crouch, brake } = action;
  const glance = gate(t, 13.98, 14.37, 14.95, 15.41);
  const turn = 360 * smooth(t, 3.69, 7.74);
  const heading =
    ease(t, [
      [0, 33],
      [2.9, 29],
      [3.63, 0],
      [7.74, 0],
      [8.4, 27],
      [9.1, 78],
      [11.65, 78],
      [12.45, 42],
      [12.82, 43],
      [13.3, 81],
      [15.8, 81],
      [16.6, 43],
      [17.53, 17],
      [18.69, -23],
      [20.2, 23],
      [21.42, 54],
      [22.5, 40],
      [23.11, 88],
      [24.37, 88],
      [25.06, -18],
      [26.55, -18],
      [26.96, -87],
      [27.99, -87],
      [28.59, 18],
      [29.7, 13],
      [30.4, -8],
      [31.1, 26],
      [31.85, 10],
      [32.75, 25],
      [33.58, 32],
      [35.18, 39],
      [38.3, 22],
    ]) + turn;
  const peek = gate(t, 24.97, 25.43, 26.37, 26.69);
  const flight = gate(t, 17.53, 18.16, 21.12, 21.8);
  const spread = gate(t, 16.86, 17.59, 21.94, 22.67);
  const flap = ((t - 17.62) * tau) / 0.79;
  const flightLift = flight * (358 + 32 * Math.cos(flap - 1.1) + 38 * Math.sin((t - 18.2) * 2.9));
  const pickup = gate(t, 29.54, 30.04, 31.91, 32.38);
  const carried = gate(t, 29.61, 30.12, 31.95, 32.46);
  const pickLift = ease(t, [
    [29.49, 0],
    [30.13, 295],
    [30.6, 236],
    [31.38, 330],
    [31.97, 177],
  ]);
  const down = clamp((t - 31.97) / 0.36);
  const sit = smooth(t, 33.87, 35.56),
    sleep = smooth(t, 35.84, 38.01);
  const charge = pulse(t, 17.43, 0.21),
    impact = pulse(t, 21.82, 0.145) + pulse(t, 32.39, 0.145);
  const lift = flightLift + pickLift * (1 - down * down);
  const shift = gate(t, 0.37, 1.19, 1.81, 2.71) - 0.15;
  const breath = Math.sin((t * tau) / 2.56);
  const wind = gate(t, 17.2, 17.69, 21.61, 22.31);
  const walkTurn = gate(t, 3.69, 4.39, 7.12, 7.74);
  return {
    t,
    runs,
    speed,
    phase,
    dir,
    crouch,
    brake,
    glance,
    turn,
    heading,
    peek,
    flight,
    spread,
    flap,
    pickup,
    carried,
    sit,
    sleep,
    charge,
    impact,
    lift,
    shift,
    breath,
    wind,
    walkTurn,
  };
}

// Follow the subject during the first two runs. Keep the real right edge
// fixed in frame for the third. The gesture path also drives the pointer.
export function stage(t) {
  const b = beat(t),
    [start, look, vanish, back] = b.runs;
  const ground = start.distance + look.distance + vanish.distance + back.distance;
  const camera = start.distance + look.distance;
  const lead = gate(t, 8.39, 9.58, 10.57, 12.04) + gate(t, 12.82, 13.74, 14.63, 16.16);
  const comeback = ease(t, [
    [24.72, 0],
    [25.4, -435],
    [26.34, -439],
    [26.78, -447],
    [28.41, -450],
  ]);
  const drag =
    ease(t, [
      [29.47, 0],
      [30.23, -226],
      [31.33, 236],
      [32.23, -6],
    ]) -
    20 * smooth(t, 31.9, 32.32);
  const height =
    1190 +
    gate(t, 8.4, 9.31, 15.73, 16.81) * 140 +
    gate(t, 16.87, 17.84, 21.56, 22.71) * 745 +
    gate(t, 22.84, 23.62, 27.95, 28.56) * 116 +
    gate(t, 28.88, 29.85, 32.33, 33.26) * 392 -
    smooth(t, 34.4, 37.68) * 320;
  const center = height * 0.415 + 16 - 38 * b.sit;
  const x =
    ground -
    camera +
    comeback +
    drag -
    296 * lead +
    58 * (1 - b.speed) * (1 - b.peek) +
    b.flight * Math.sin((t - 18.66) * 1.73) * 178;
  return {
    x,
    height,
    center,
    road: ground + comeback + drag - x,
    lift: b.lift,
    heading: b.heading,
    cue: cues.findLastIndex(([start]) => start <= t),
    pickup: b.pickup,
    peek: b.peek,
  };
}
