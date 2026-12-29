import type { Action } from '../art/visitor/actions.ts';
import type { Mood, Note } from '../world/schema.ts';
import type { Creation } from '../creation/schema.ts';
import { night, period, weight, type Memory, type Source } from './memory.ts';

export const reasons = {
  night: '夜深了，熄灯睡觉',
  tired: '有点累了，歇一会儿',
  curious: '想学点新东西',
  cheerful: '想活动一下，换换心情',
  familiar: '想陪你玩一会儿',
  quiet: '安静地放松一下',
  move: '想换个地方活动一下',
  habit: '这个时段常和你一起做的事',
  preference: '记得你喜欢这样',
  practice: '再回想一下读过的内容',
  follow: '接着完成刚才的打算',
  variety: '换件有趣的事做',
  routine: '按设定的日常节奏活动',
  menu: '你刚刚选的动作',
  agent: '收到外部伙伴的邀请',
  signal: '跟着此刻的心情',
  touch: '在回应你',
};
export type Intent = { action: Action; source: Source; reason: keyof typeof reasons; then?: Action };
export const invited = (action: Action, source: Exclude<Source, 'self'>): Intent => ({
  action,
  source,
  reason: source,
});

const cues: Partial<Record<Action, RegExp>> = {
  read: /读书|看书|阅读|翻书|笔记|学习|\bread(?:ing)?\b|\bbooks?\b/i,
  fly: /飞行|飞一圈|飞来飞去|飞走|飞翔|\bfly/i,
  glance: /回头看|回望|回眸|\bglance\b/i,
  run: /跑步|小跑|奔跑|\brun/i,
  peek: /躲起来|探头|躲猫猫|捉迷藏|\bpeek/i,
  hover: /悬停|漂浮|浮空|\bhover/i,
  walk: /散步|走动|遛弯|走走|出门|探索|旅行|\bwalk(?:ing)?\b/i,
  stars: /星星|星空|观星|\bstars?\b/i,
  lantern: /提灯|灯火|点灯|暖光|\blanterns?\b/i,
  stretch: /伸懒腰|拉伸|\bstretch/i,
  tail: /尾巴|\btail\b/i,
  daydream: /安静|发呆|放空|宁静|\bquiet\b/i,
  think: /思考|动脑|\bthink/i,
  perch: /窗边|窗沿|窗台|\bwindow\b/i,
  spin: /转圈|跳舞|\bdanc|\bspin/i,
  jump: /蹦|跳跃|跳起来|跳来跳去|\bjump/i,
  celebrate: /庆祝|撒星|庆贺|\bcelebrat/i,
  cuddle: /抱膝|抱抱|\bcuddle/i,
  ribbon: /头发|发带|梳头|\bhair\b/i,
  swing: /晃脚|荡腿|\bswing/i,
  reach: /击掌|牵手|打招呼|招手|\bhigh five\b/i,
};
const like = /喜欢|偏好|爱看|常常|希望|想要|最爱|爱读|多点|多些|\b(?:love|like|prefer|enjoy)\b/i;
const avoid =
  /别再|不要|讨厌|不爱|不想|不喜欢|不希望|别总|少点|少些|\b(?:avoid|hate|dislike|never|no|don't|not)\b/i;
const timeWords = [
  /凌晨|深夜/,
  /上午|早上|清晨|\bmorning/i,
  /下午|午后|\bafternoon/i,
  /晚上|傍晚|夜晚|\bevening/i,
];

// Resolve only known activity words in accepted preferences. No saved text
// becomes a command, and neither edits nor deletions leave a cached copy.
export function preferences(notes: Note[], now: number) {
  const matches = new Map<Action, boolean>();
  const slot = period(now);
  for (const note of notes) {
    if (note.type !== 'preference') continue;
    for (const part of note.text.split(/[，,。.!！?？；;\n]|但是|但|而且|\bbut\b/i)) {
      const negative = avoid.test(part);
      if (!negative && !like.test(part)) continue;
      if (timeWords.some((re) => re.test(part)) && !timeWords[slot].test(part)) continue;
      for (const [action, re] of Object.entries(cues))
        if (re.test(part)) matches.set(action as Action, !negative);
    }
  }
  return matches;
}

export const activities: Action[] = [
  'ribbon',
  'cuddle',
  'stretch',
  'yawn',
  'swing',
  'tail',
  'stars',
  'daydream',
  'read',
  'think',
  'lantern',
  'jump',
  'spin',
  'celebrate',
  'walk',
  'run',
  'glance',
  'hover',
  'fly',
  'peek',
  'perch',
  'reach',
  'sleep',
];
const response: Partial<Record<Mood, Action>> = {
  read: 'read',
  think: 'think',
  quiet: 'cuddle',
  sleep: 'sleep',
  happy: 'celebrate',
  talk: 'reach',
};
export function moodAction(mood?: Mood) {
  return mood && response[mood];
}

const pairs: Partial<Record<Action, Action>> = {
  read: 'think',
  fly: 'hover',
  peek: 'reach',
  yawn: 'sleep',
  stretch: 'walk',
  lantern: 'stars',
  spin: 'celebrate',
};
export function choose(
  m: Memory,
  now: number,
  notes: Note[],
  options: Action[] = activities,
  follow?: Action,
  mood?: Mood,
  random = Math.random,
  behavior?: Creation['behavior']
): Intent | undefined {
  const wishes = preferences(notes, now);
  const slot = period(now);
  const blocked = new Set<Action>();
  const biases = new Map<Action, number>();
  for (const rule of behavior?.rules ?? []) {
    if (rule.period && rule.period !== ['night', 'morning', 'afternoon', 'evening'][slot]) continue;
    if (m.energy < (rule.minEnergy ?? 0) || m.energy > (rule.maxEnergy ?? 100)) continue;
    const a = rule.action;
    const cooldown = rule.cooldownMs ?? 0;
    if (
      rule.enabled === false ||
      (cooldown && m.recent.some((e) => e.action === a && now >= e.at && now - e.at < cooldown))
    )
      blocked.add(a);
    if (rule.bias !== undefined) biases.set(a, rule.bias);
  }
  const can = (a: Action) => options.includes(a) && wishes.get(a) !== false && !blocked.has(a);
  const self = (action: Action, reason: Intent['reason'], then?: Action): Intent => ({
    action,
    reason,
    source: 'self',
    then: then && can(then) ? then : undefined,
  });
  const recent = m.recent.filter((e) => e.action !== 'pet' && now - e.at >= 0 && now - e.at < 180000);
  const last = recent[0]?.action;
  const tired = m.energy <= 34;
  if (night(now) && can('sleep')) return self('sleep', 'night');
  if (follow === 'sleep' && can('sleep') && m.energy < 38) return self('sleep', 'tired');
  if (tired && can('sleep'))
    return can('yawn') && last !== 'yawn' ? self('yawn', 'tired', 'sleep') : self('sleep', 'tired');
  if (
    follow &&
    follow !== 'sleep' &&
    can(follow) &&
    !tired &&
    (m.energy >= 35 || !['walk', 'celebrate'].includes(follow))
  )
    return self(follow, 'follow');
  let best: Intent | undefined;
  let high = -Infinity;
  for (const a of options) {
    if (!can(a) || a === 'sleep' || a === 'idle') continue;
    const rest = ['stretch', 'cuddle', 'perch', 'daydream', 'yawn'].includes(a);
    const active = ['walk', 'run', 'glance', 'fly', 'peek', 'jump', 'spin', 'celebrate'].includes(a);
    const social = ['swing', 'tail', 'peek', 'glance', 'reach', 'celebrate'].includes(a);
    if (m.energy < 35 && active) continue;
    const index = recent.findIndex((e) => e.action === a);
    let score = random() * 14 - (index === -1 ? 0 : Math.max(0, 9 - index) * 4);
    let reason: Intent['reason'] = 'variety',
      strongest = 0;
    const bias = (points: number, why: Intent['reason']) => {
      score += points;
      if (points > strongest) {
        strongest = points;
        reason = why;
      }
    };
    if (rest) bias((48 - m.energy) * 0.55, 'tired');
    if (a === 'yawn') score -= m.energy > 35 ? 40 : 0;
    if (active) bias((m.energy - 58) * 0.24, 'move');
    if (['walk', 'run', 'glance', 'fly', 'peek'].includes(a)) {
      const interval = recent.find((e) => ['walk', 'run', 'glance', 'fly', 'peek'].includes(e.action));
      if (!interval || now - interval.at > 65000) bias(a === 'fly' || a === 'peek' ? 10 : 7, 'move');
      else if (now - interval.at < 26000) score -= 26;
    }
    if (a === 'hover') bias(5, 'move');
    if (a === 'read') bias((m.curiosity - 43) * 0.6, 'curious');
    if (a === 'think') bias(Math.min(9, Math.sqrt(m.knowledge) * 1.6), 'practice');
    if (a === 'stars' || a === 'lantern') bias(slot === 3 ? 11 : 0, 'quiet');
    if (social) bias((m.bond - 15) * 0.14, 'familiar');
    if (a === 'tail' || a === 'swing' || active) bias(Math.max(0, 64 - m.joy) * 0.7, 'cheerful');
    if (a === moodAction(mood)) bias(12, 'signal');
    const habit = m.routines.find((r) => r.action === a && r.period === slot);
    if (habit) bias(Math.min(24, weight(habit, now) * 9), 'habit');
    if (wishes.get(a)) bias(26, 'preference');
    bias(biases.get(a) ?? 0, 'routine');
    if (score > high) {
      const next = pairs[a];
      high = score;
      best = self(
        a,
        reason,
        next && (next !== 'sleep' || m.energy < 38) && !recent.slice(0, 5).some((e) => e.action === next)
          ? next
          : undefined
      );
    }
  }
  return best;
}
