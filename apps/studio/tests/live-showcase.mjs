import assert from 'node:assert/strict';
import test from 'node:test';
import { buildAgentStateMachineSpec, pickActionsSequence } from '../src/registries/agentPresets.ts';
import { createLiveRun } from '../src/features/showcase/run.ts';
import { eventPacket, parseStoryboard, EMPTY_STORYBOARD } from '../src/playback/index.ts';
import { actionCues, playActions, playAgent } from '../src/features/showcase/sequences.ts';

function demo(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const events = [];
  const run = { ...createLiveRun(), tr: en => en, caption: () => {}, finish: text => events.push(text) };
  return { run, events, advance: ms => t.mock.timers.tick(ms) };
}

test('live presets prefer known actions, deduplicate and keep unknown actions in their original order', () => {
  assert.deepEqual(pickActionsSequence(['a', '', 'b', 'coding', 'idle', 'a', 'c'], 4),
    ['idle', 'coding', 'a', 'b']);
  const spec = buildAgentStateMachineSpec('expressive', ['Stand', 'Type'], 'thinking', false);
  assert.equal(spec.rules.find(rule => rule.state === 'coding').clip_id, 'Type');
  assert.equal(spec.rules.find(rule => rule.state === 'thinking').clip_id, 'Stand');
  assert.equal(spec.secondary_motion.breathing_amp, 0);
});

test('the first live action uses the current pose and cancelling drops the pending effects', t => {
  const { run, events, advance } = demo(t);
  playActions(run, 40, ['idle', 'wave'], (next, previous = 'rest') => {
    events.push([previous, next.clip_id]);
    return previous;
  }, mode => events.push(mode));
  advance(39);
  assert.deepEqual(events, []);
  advance(1);
  advance(1400);
  assert.deepEqual(events, [['rest', 'idle'], ['idle', 'wave']]);
  run.cancel();
  advance(10000);
  assert.equal(events.length, 2);
});

test('a live agent returns audio to zero before celebrating and stops sending commands on cancel', t => {
  const { run, events, advance } = demo(t);
  playAgent(run, 700, {
    begin: () => events.push('begin'), state: s => events.push(s), emotion: e => events.push(e),
    audio: value => events.push(value), night: () => {}, say: () => {},
  });
  advance(699);
  assert.deepEqual(events, []);
  advance(1);
  advance(6900);
  assert.deepEqual(events, ['begin', 0, 'thinking', 'idea', 'coding', 'talking', 0.75, 0, 'celebrate', 'sparkle']);
  run.cancel();
  advance(12000);
  assert.equal(events.at(-1), 'sparkle');
});

test('a late animation callback cannot restart a cancelled demo', t => {
  let pending;
  let cancelled;
  const original = { requestAnimationFrame: globalThis.requestAnimationFrame,
    cancelAnimationFrame: globalThis.cancelAnimationFrame };
  t.after(() => Object.assign(globalThis, original));
  globalThis.requestAnimationFrame = fn => { pending = fn; return 42; };
  globalThis.cancelAnimationFrame = id => { cancelled = id; };
  const run = createLiveRun();
  run.frame(() => assert.fail('stale frame'));
  run.cancel();
  assert.equal(cancelled, 42);
  pending(20);
});

test('the live action sequence round trips as ordinary cues and late-binds the actor at dispatch', () => {
  const events = actionCues(['stand', 'turn']);
  const board = parseStoryboard({ ...EMPTY_STORYBOARD, duration_ms: 8800, events });
  assert.deepEqual(board.events, events);
  assert.deepEqual(events.map(({ time_ms, event }) => [time_ms, eventPacket(event, 'host')]), [
    [0, { cmd: 'playActorClip', actor_id: 'host', clip_id: 'stand' }],
    [1400, { cmd: 'playActorClip', actor_id: 'host', clip_id: 'turn' }],
    [2800, { cmd: 'triggerShatter' }],
    [5800, { cmd: 'triggerImplode' }],
  ]);
});
