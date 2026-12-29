import { z } from 'zod';
import { actions, type Action } from '../art/visitor/actions.ts';

const value = z.number().min(0).max(100);
const action = z.enum(Object.keys(actions) as [Action, ...Action[]]);
const timestamp = z.int().min(0).max(8640000000000000);
const experience = z.strictObject({
  at: timestamp,
  action: z.union([action, z.literal('pet')]),
  source: z.enum(['self', 'menu', 'touch', 'agent', 'signal']),
  place: z.string().max(96).optional(),
});
const routine = z.strictObject({
  at: timestamp,
  // Reinforcement is local to this part of the day, not an instruction.
  period: z.int().min(0).max(3),
  action,
  strength: value,
});
export const memorySchema = z.strictObject({
  version: z.literal(1),
  at: timestamp,
  energy: value,
  joy: value,
  curiosity: value,
  bond: value,
  knowledge: z.int().nonnegative(),
  lastTouch: timestamp.optional(),
  recent: z.array(experience).max(32),
  routines: z.array(routine).max(100),
});
export type Memory = z.infer<typeof memorySchema>;
export type Experience = z.infer<typeof experience>;
export type Source = Experience['source'];
export const fresh = (at: number): Memory => ({
  version: 1,
  at,
  energy: 78,
  joy: 64,
  curiosity: 63,
  bond: 10,
  knowledge: 0,
  recent: [],
  routines: [],
});
const hour = 3600000;
const clamp = (n: number) => Math.max(0, Math.min(100, n));
export const period = (at: number) => Math.floor(new Date(at).getHours() / 6);
export const night = (at: number) => {
  const h = new Date(at).getHours();
  return h >= 23 || h < 6;
};

// Closed time is quiet time. No simulated clicks, books or journeys. A clock
// rollback never applies negative time, and a long absence cannot cost trust.
export function elapse(m: Memory, at: number, resting: boolean) {
  const hours = Math.min(12, Math.max(0, at - m.at) / hour);
  m.at = at;
  m.energy = clamp(m.energy + hours * (resting ? 20 : -3));
  m.curiosity = clamp(m.curiosity + hours * 7);
  m.joy = 62 + (m.joy - 62) * Math.exp(-hours / 3);
}

export function weight(r: Memory['routines'][number], at: number) {
  return r.strength * 0.5 ** (Math.max(at - r.at, 0) / (14 * 24 * hour));
}

function reinforce(m: Memory, action: Action, at: number) {
  if (action === 'idle' || action === 'return') return;
  const slot = period(at);
  const prev = m.routines.find((r) => r.period === slot && r.action === action);
  if (prev && at >= prev.at && at - prev.at < 30000) return;
  const strength = Math.min(5, (prev ? weight(prev, at) : 0) + 1);
  // Reinforced entries move to the end. Keep enough room for this one
  // even after separate morning, afternoon, evening and night routines.
  m.routines = m.routines.filter((r) => r !== prev && weight(r, at) > 0.1).slice(-99);
  m.routines.push({ at, period: slot, action, strength });
}

// Energy, pleasure and curiosity are affected by a *finished* activity.
// Interrupting a book before the closing page does not teach a lesson.
const effects: Record<Action, [number, number, number]> = {
  ribbon: [0.4, 0.3, 0.5],
  cuddle: [1, 0.2, 1],
  stretch: [1, 1, 1],
  yawn: [0.5, 0, 0],
  swing: [-0.4, 0.5, 1],
  tail: [-0.5, 1, 1],
  stars: [-0.3, 0.6, -2],
  daydream: [1.2, 0.1, 2],
  chase: [-2, 2, 1],
  reach: [-0.2, 1, 0.2],
  shy: [0.3, 0, 0],
  read: [-2, 0.5, -10],
  think: [-1, 0.2, -4],
  lantern: [-0.5, 0.3, -2],
  blow: [0, 0, 0],
  sleep: [28, 1, 2],
  wake: [0, 0.5, 0],
  jump: [-2, 2, 1],
  spin: [-2, 2, 1],
  celebrate: [-2, 2, 1],
  rise: [-0.2, 0, 0],
  walk: [-2, 0.6, 2],
  run: [-2.8, 1.4, 1],
  glance: [-2.8, 1.7, 1],
  hover: [-0.6, 0.4, 1],
  fly: [-2, 1, -1],
  peek: [-1, 1.5, 0.3],
  return: [0, 0, 0],
  sit: [0.5, 0, 0],
  perch: [1, 0.4, 1],
  idle: [0, 0, 0],
};
export function remember(m: Memory, event: Experience) {
  const { action, source, at } = event;
  if (action === 'idle' || action === 'return') return;
  if (action === 'pet') {
    if (m.lastTouch !== undefined && at >= m.lastTouch && at - m.lastTouch < 30000) return;
    m.bond = clamp(m.bond + (!m.lastTouch || at - m.lastTouch > hour ? 2 : 0.3));
    m.lastTouch = at;
    m.joy = clamp(m.joy + 4);
  } else {
    const [energy, joy, curiosity] = effects[action];
    m.energy = clamp(m.energy + energy);
    // Excitement settles between activities. Otherwise even quiet days
    // converge to permanent maximum happiness after the first few minutes.
    const baseline = 58 + m.bond * 0.08 + m.energy * 0.09;
    m.joy = clamp(m.joy + (baseline - m.joy) * 0.04 + joy - 0.62);
    m.curiosity = clamp(m.curiosity + curiosity);
    if (action === 'read') m.knowledge++;
    if (source === 'menu') reinforce(m, action, at);
  }
  m.recent = [event, ...m.recent.slice(0, 31)];
}
