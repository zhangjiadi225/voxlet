import assert from 'node:assert/strict';
import { test } from 'node:test';
import { openAuthoringSession, withAuthoringSession } from '../dist/authoring.js';

function compiler() {
  const sent = [], freed = [];
  const mod = {
    createAuthoringSession: () => ({
      execute(raw) {
        const step = JSON.parse(raw);
        sent.push(step.op);
        const result = step.op === 'append' ? { next_sequence: step.sequence + 1 } : { revision: 'one' };
        return {
          resultJson: JSON.stringify(result),
          paths: () => step.op === 'export' ? ['source.json'] : [],
          takeFile: () => new Uint8Array([1, 2]),
          free: () => freed.push(step.op),
        };
      },
      free: () => freed.push('session'),
    }),
  };
  return { mod, sent, freed };
}

test('an interactive authoring handle retains the same session and frees every output once', async () => {
  const { mod, sent, freed } = compiler();
  const session = await openAuthoringSession(mod, { source: '{}', revision: 'one' });
  assert.equal(session.opened.revision, 'one');
  const out = session.execute({ op: 'export', revision: 'one' });
  assert.deepEqual(out.files.get('source.json'), new Uint8Array([1, 2]));
  assert.deepEqual(sent, ['append', 'open', 'export']);
  assert.deepEqual(freed, sent);
  assert.throws(() => session.execute({ op: 'trial', changes: [{ ops: [{ op: 'insert_key' }] }] }),
    /Update the Voxlet compiler/);
  session.close();
  session.close();
  assert.throws(() => session.execute({ op: 'export', revision: 'one' }), /closed/);
  assert.deepEqual(freed, ['append', 'open', 'export', 'session']);
});

test('closing is guaranteed on a mismatched revision and on callback failure', async () => {
  const { mod, freed } = compiler();
  await assert.rejects(openAuthoringSession(mod, { source: '{}', revision: 'stale' }), /Invalid opened revision/);
  let expired;
  await assert.rejects(withAuthoringSession(mod, { source: '{}' }, async (opened, execute) => {
    expired = execute;
    assert.equal(opened.revision, 'one');
    throw Error('cancel');
  }), /cancel/);
  assert.throws(() => expired({ op: 'export', revision: 'one' }), /closed/);
  assert.deepEqual(freed, ['append', 'open', 'session', 'append', 'open', 'session']);
});
