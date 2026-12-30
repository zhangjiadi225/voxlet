import assert from 'node:assert/strict';
import test from 'node:test';
import { buildAgentStateMachineSpec, pickActionsSequence } from '../src/registries/agentPresets.ts';
import { eventPacket, parseStoryboard, EMPTY_STORYBOARD } from '../src/playback/index.ts';
import { actionCues, playActions } from '../src/features/showcase/sequences.ts';

test('live presets prefer known actions, deduplicate and keep unknown actions in their original order', () => {
  assert.deepEqual(pickActionsSequence(['a', '', 'b', 'coding', 'idle', 'a', 'c'], 4),
    ['idle', 'coding', 'a', 'b']);
  const spec = buildAgentStateMachineSpec('expressive', ['Stand', 'Type'], 'thinking', false);
  assert.equal(spec.rules.find(rule => rule.state === 'coding').clip_id, 'Type');
  assert.equal(spec.rules.find(rule => rule.state === 'thinking').clip_id, 'Stand');
  assert.equal(spec.secondary_motion.breathing_amp, 0);
});

test('stopping a chain when changing actors cancels the remaining clips and particles', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const events = [];
  const stop = playActions(['idle', 'wave', 'sit'], cue => events.push(cue.clip_id),
    cue => events.push(cue.kind), () => events.push('done'));
  t.mock.timers.tick(1400);
  assert.deepEqual(events, ['idle', 'wave']);
  stop();
  t.mock.timers.tick(14000);
  assert.deepEqual(events, ['idle', 'wave']);
});

test('a chain animates only the selected actor and finishes once', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const events = [];
  playActions(['idle', 'fly'], cue => events.push(eventPacket(cue, 'bird').actor_id),
    cue => events.push(cue.kind), () => events.push('done'));
  t.mock.timers.tick(8800);
  assert.deepEqual(events, ['bird', 'bird', 'trigger_shatter', 'trigger_implode', 'done']);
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
