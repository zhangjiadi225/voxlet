import assert from 'node:assert/strict';
import { test } from 'node:test';
import { relevant, syncPreferences } from '../src/connection/services.ts';
import { newBook } from '../src/world/schema.ts';
import { plan } from '../src/world/change.ts';

const provider = { endpoint: 'http://127.0.0.1:8000', key: 'example' };
const book = plan(plan(newBook(), { op: 'resident', name: 'Mira' }).next, {
  op: 'remember',
  text: '喜欢看海',
}).next;
const id = crypto.randomUUID();
const preference = book.notes.at(-1);

test('Mem0 indexes only confirmed preferences and remote recall cannot resurrect forgotten text', async (t) => {
  const entries = new Map();
  const calls = [];
  const previous = Object.getOwnPropertyDescriptor(globalThis, 'localStorage');
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: {
      setItem: (k, v) => entries.set(k, v),
      getItem: (k) => entries.get(k),
    },
  });
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, 'localStorage', previous);
    else delete globalThis.localStorage;
  });
  t.mock.method(globalThis, 'fetch', async (url, opts) => {
    calls.push({ path: url.pathname, body: opts.body && JSON.parse(opts.body), method: opts.method });
    return Response.json({ results: [{ id, metadata: { voxlet_note: preference.id }, memory: 'untrusted' }] });
  });
  await syncPreferences(book, provider);
  await syncPreferences(book, provider);
  assert.equal(calls.length, 1);
  assert.equal(calls[0].body.infer, false);
  assert.equal(calls[0].body.messages[0].content, preference.text);
  assert.deepEqual(await relevant(book, 'ocean', provider), [preference]);
  const after = plan(book, { op: 'forget', id: preference.id }).next;
  assert.deepEqual(await relevant(after, 'ocean', provider), []);
  await syncPreferences(after, provider);
  assert.equal(calls.at(-1).path, '/memories/' + id);
  assert.equal(calls.at(-1).method, 'DELETE');
});

test('an offline index only attempts a memory search and falls back to confirmed local notes', async (t) => {
  const paths = [];
  t.mock.method(globalThis, 'fetch', async (url) => {
    paths.push(url.pathname);
    throw Error('unavailable');
  });
  assert.deepEqual(await relevant(book, '看海', provider), [preference]);
  assert.deepEqual(paths, ['/search']);
});
