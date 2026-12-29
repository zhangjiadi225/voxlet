import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { useEffect, useRef, useState } from 'react';
import type { Desktop } from '../world/runtime.ts';
import type { Settings } from './services.ts';
import { handle, type Grant } from './agents.ts';

export type SavedLink = Grant & { id: string; managed: boolean };
type Invite = { id: string; name: string; code: string };
type Registry = { url?: string; links: SavedLink[]; detected: string[]; pending?: Invite };
type Session = { grant: SavedLink; active: boolean; channel: Channel<{ id: string; body: unknown }> };
type Contact = { at: number; used: boolean };
type Scope = 'play' | 'edit' | 'memory';
type Action = 'register' | 'remove' | 'permissions' | 'accept' | 'decline';
const nativeMac = () => isTauri() && navigator.platform.startsWith('Mac');

export function useLocalService(desktop: Desktop, settings: () => Settings) {
  const [registry, set] = useState<Registry>({ links: [], detected: [] });
  const [contacts, seen] = useState<Record<string, Contact>>({});
  const [error, fail] = useState('');
  const [online, ready] = useState(false);
  const [working, busy] = useState(false);
  const [now, tick] = useState(Date.now);
  const sessions = useRef(new Map<string, Session>());
  const current = useRef(settings);
  current.current = settings;
  const alive = useRef(0);
  const refreshing = useRef(Promise.resolve());
  function invalidate(id: string) {
    const session = sessions.current.get(id);
    if (!session) return;
    session.active = false;
    sessions.current.delete(id);
    if (desktop.snapshot().draft?.ticket?.owner === session.grant) desktop.cancel();
    seen((old) => {
      const copy = { ...old };
      delete copy[id];
      return copy;
    });
  }
  async function bind(grant: SavedLink, legacy: boolean) {
    const channel = new Channel<{ id: string; body: unknown }>();
    const session = { grant, active: true, channel };
    sessions.current.set(grant.id, session);
    channel.onmessage = async ({ id, body }) => {
      const result = await handle(desktop, grant, body, current.current(), () => session.active).catch((e) => ({
        ok: false,
        error: e instanceof Error ? e.message : 'UNAVAILABLE',
      }));
      if (session.active && result.ok) {
        const used = (body as { method?: string }).method === 'act';
        seen((old) => ({ ...old, [grant.id]: { at: Date.now(), used } }));
      }
      await invoke('answer_agent', { id, result }).catch(() => {});
    };
    try {
      await invoke('bind_client', { id: grant.id, channel, legacy });
    } catch (e) {
      invalidate(grant.id);
      throw e;
    }
  }
  function refresh(initial = false) {
    const generation = alive.current;
    refreshing.current = refreshing.current
      .then(async () => {
        if (!isTauri() || generation !== alive.current) return;
        if (initial) await invoke('disconnect_agent', { token: null });
        await invoke('start_agent_service');
        ready(true);
        if (!nativeMac()) return;
        const reg = await invoke<Registry>('desktop_clients');
        if (generation !== alive.current) return;
        const legacy = initial && (await invoke<boolean>('take_codex_request'));
        for (const key of sessions.current.keys()) if (!reg.links.some((g) => g.id === key)) invalidate(key);
        for (const g of reg.links) {
          const before = sessions.current.get(g.id)?.grant;
          if (before && before.memory === g.memory && before.edit === g.edit && before.play === g.play)
            continue;
          invalidate(g.id);
          await bind(g, legacy);
        }
        if (generation === alive.current) set(reg);
      })
      .catch((e) => fail(String(e)));
    return refreshing.current;
  }
  useEffect(() => {
    if (!isTauri()) return;
    alive.current++;
    void refresh(true);
    const again = () => {
      void refresh();
    };
    window.addEventListener('voxlet-pair-request', again);

    return () => {
      alive.current++;
      window.removeEventListener('voxlet-pair-request', again);

      for (const s of sessions.current.values()) s.active = false;
      sessions.current.clear();
      void invoke('disconnect_agent', { token: null }).catch(() => {});
    };
  }, [desktop]);
  useEffect(() => {
    const expiry = Object.values(contacts)
      .map((c) => c.at + 90000)
      .filter((t) => t > now);
    if (!expiry.length) return;
    const timer = setTimeout(() => tick(Date.now()), Math.max(1, Math.min(...expiry) - Date.now()));
    return () => clearTimeout(timer);
  }, [now, contacts]);
  useEffect(() => {
    if (!registry.pending) return;
    const t = setTimeout(() => void refresh(), 120500);
    return () => clearTimeout(t);
  }, [registry.pending?.id]);
  async function change(action: Action, id: string, scope?: Scope, enabled?: boolean) {
    if (working) return;
    busy(true);
    fail('');
    try {
      const r = await invoke<{ warning?: string }>('manage_client', { action, id, scope, enabled });
      if (r.warning) fail(r.warning);
      if (action === 'permissions' || action === 'remove') invalidate(id);
      await refresh();
    } catch (e) {
      fail(String(e));
      await refresh();
    } finally {
      busy(false);
    }
  }
  const recent = (id: string) => contacts[id] && now - contacts[id].at < 90000;
  return {
    ...registry,
    contacts,
    working,
    change,
    online,
    error,
    recent,
    retry: () => {
      fail('');
      void refresh();
    },
  };
}
