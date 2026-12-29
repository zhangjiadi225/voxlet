import assert from 'node:assert/strict';
import { test } from 'node:test';
import { adoptSession } from '../src/features/projects/session/pairing.ts';

function editing() {
  const source = { bytes: new Uint8Array([1]), localOnly: true };
  const original = { sourceId: 'A' };
  const current = { source, bytes: source.bytes, original, cut: { ...original }, undo: original };
  const controls = {
    session: current,
    setSession: doc => { controls.session = doc; },
    setPendingSession: doc => { controls.pendingSession = doc; },
  };
  const other = { sourceId: 'B' };
  const pending = { original: other, cut: other, problem: 'Missing .vxc' };
  assert.equal(adoptSession(controls, pending), false);
  return { controls, current, pending };
}

test('finishing a recording retires the previous import before another scene can be opened', () => {
  const { controls } = editing();
  const source = { bytes: new Uint8Array([3]), localOnly: false };
  const take = { sourceId: 'C' };
  assert.equal(adoptSession(controls, { original: take, cut: take, bytes: source.bytes }, source), true);
  assert.equal(controls.pendingSession, undefined);
  assert.equal(controls.session.original, take);
  assert.equal(controls.session.source, source);
});

test('a failed pairing keeps the active edit, its original, undo and source', () => {
  const { controls, current, pending } = editing();
  assert.equal(controls.session, current);
  assert.equal(controls.pendingSession, pending);
});

test('a capture that produces no take leaves the existing repair available', () => {
  const { controls, current, pending } = editing();
  assert.equal(adoptSession(controls, undefined), false);
  assert.equal(controls.session, current);
  assert.equal(controls.pendingSession, pending);
});

test('editing or undoing the active take also retires a stale repair and preserves source restrictions', () => {
  const { controls, current, pending } = editing();
  const edit = { ...current, cut: { sourceId: 'A' }, undo: current.cut };
  assert.ok(adoptSession(controls, edit));
  assert.equal(controls.pendingSession, undefined);
  assert.equal(controls.session.cut, edit.cut);
  assert.equal(controls.session.source, current.source);
  assert.equal(adoptSession(controls, pending), false);
  assert.ok(adoptSession(controls, { ...edit, cut: edit.undo, undo: undefined }));
  assert.equal(controls.pendingSession, undefined);
  assert.equal(controls.session.cut, current.cut);
  assert.equal(controls.session.source.localOnly, true);
});
