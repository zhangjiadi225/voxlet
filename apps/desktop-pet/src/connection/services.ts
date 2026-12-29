import { invoke, isTauri } from '@tauri-apps/api/core';
import { z } from 'zod';
import { commandSchema, type Book, type Note } from '../world/schema.ts';
import { recall } from '../world/change.ts';
import type { Store } from '../world/runtime.ts';

const browserKey = 'voxlet.companion.v1';
export const storage: Store = isTauri()
  ? {
      load: () => invoke<string | null>('load_companion'),
      save: (base, publication) => invoke<void>('save_companion', { base, publication }),
    }
  : {
      async load() {
        return localStorage.getItem(browserKey);
      },
      async save(base, publication) {
        const write = () => {
          const current = localStorage.getItem(browserKey);
          if ((current ? JSON.parse(current).revision : 0) !== base) throw Error('STALE_REVISION');
          localStorage.setItem(browserKey, publication);
        };
        if (navigator.locks) await navigator.locks.request(browserKey, write);
        else write();
      },
    };

export type Service = { endpoint: string; key: string };
export type Settings = {
  mem0?: Service;
  life: boolean;
};
async function service(provider: Service, route: 'memories' | 'search' | `memories/${string}`, body: unknown) {
  const { key, endpoint } = provider;
  if (isTauri()) return invoke<unknown>('companion_service', { key, endpoint, route, body });
  const url = new URL(endpoint);
  if (
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    !(
      url.protocol === 'https:' ||
      (url.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname))
    )
  ) {
    throw Error('远程服务请使用 HTTPS。');
  }
  const remove = route.startsWith('memories/');
  url.pathname = url.pathname.replace(/\/+$/, '') + '/' + route;
  const headers = new Headers({ 'Content-Type': 'application/json' });
  if (key) headers.set('X-API-Key', key);
  const response = await fetch(url, {
    method: remove ? 'DELETE' : 'POST',
    headers,
    body: remove ? undefined : JSON.stringify(body),
    redirect: 'error',
    credentials: 'omit',
    signal: AbortSignal.timeout(6000),
  });
  if (remove && response.status === 404) return null;
  if (!response.ok) throw Error('HTTP ' + response.status);
  return remove ? null : (response.json() as Promise<unknown>);
}

const matches = z.object({
  results: z.array(
    z.object({ id: z.uuid(), metadata: z.object({ voxlet_note: z.string().optional() }).nullish() })
  ),
});
export async function relevant(book: Book, query: string, mem0?: Service): Promise<Note[]> {
  const local = recall(book.notes, query);
  if (!mem0 || !query.trim()) return local.slice(0, 8);
  try {
    const raw = await service(mem0, 'search', { query, filters: { user_id: book.id }, top_k: 8 });
    const ids = matches.parse(raw).results.map((r) => r.metadata?.voxlet_note);
    // The index supplies ranking only. Never take private text or world state from a remote hit.
    const valid = ids.flatMap((id) => book.notes.filter((n) => n.type === 'preference' && n.id === id));
    return [...new Set([...valid, ...local])].slice(0, 8);
  } catch {
    return local.slice(0, 8);
  }
}

// Mirror only explicit preferences. Keep provider identifiers (never keys or text)
// separately so an offline deletion can be retried on the next connection.
export async function syncPreferences(book: Book, provider: Service, active = () => true) {
  const url = new URL(provider.endpoint);
  const key = 'voxlet.mem0.' + book.id + '.' + url.origin + url.pathname.replace(/\/+$/, '');
  const ids = new Map(
    z.array(z.tuple([z.string(), z.uuid()])).parse(JSON.parse(localStorage.getItem(key) ?? '[]'))
  );
  const save = () => localStorage.setItem(key, JSON.stringify([...ids]));
  const notes = book.notes.filter((n) => n.type === 'preference');
  for (const [id, remote] of ids) {
    if (!active()) return;
    if (notes.some((n) => n.id === id)) continue;
    await service(provider, `memories/${remote}`, null);
    ids.delete(id);
    save();
  }
  for (const note of notes) {
    if (!active()) return;
    if (ids.has(note.id)) continue;
    const result = matches.parse(
      await service(provider, 'memories', {
        user_id: book.id,
        infer: false,
        messages: [{ role: 'user', content: note.text }],
        metadata: { voxlet_note: note.id },
      })
    );
    if (result.results.length !== 1) throw Error('Mem0 未确认索引。');
    ids.set(note.id, result.results[0].id);
    save();
  }
}

export const commandSpec = z.toJSONSchema(commandSchema, { target: 'draft-07' });
