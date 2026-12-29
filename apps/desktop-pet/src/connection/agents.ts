import { Channel, invoke } from '@tauri-apps/api/core';
import { courier, courierAsset, hasCourier } from '../creation/courier.ts';
import { actions } from '../art/visitor/actions.ts';
import { z } from 'zod';
import { assetFor } from '../creation/project.ts';
import { creationUnavailable } from '../creation/support.ts';
import { key, maxDocumentBytes } from '../creation/schema.ts';
import { commandSchema } from '../world/schema.ts';
import { requiresReview } from '../world/change.ts';
import { observe } from '../world/space.ts';
import type { Desktop } from '../world/runtime.ts';
import { commandSpec, relevant, type Settings } from './services.ts';

const operation = z.string().regex(/^[a-zA-Z0-9_.-]{1,64}$/);
const request = z.discriminatedUnion('method', [
  z.strictObject({ method: z.literal('capabilities') }),
  z.strictObject({ method: z.literal('observe') }),
  z.strictObject({
    method: z.literal('activity'),
    state: z.enum(['thinking', 'coding', 'creating', 'waiting', 'done', 'error', 'idle']),
  }),
  z.strictObject({
    method: z.literal('source'),
    revision: z.int().nonnegative(),
    asset: z.union([key, z.literal(courierAsset)]).optional(),
    place: key.optional(),
  }),
  z.strictObject({ method: z.literal('frame'), operationId: operation }),
  z.strictObject({ method: z.literal('withdraw'), operationId: operation }),
  z.strictObject({ method: z.literal('recall'), query: z.string().max(280) }),
  z.strictObject({ method: z.literal('status'), operationId: operation }),
  z.strictObject({
    method: z.literal('act'),
    operationId: operation,
    baseRevision: z.int().nonnegative(),
    command: commandSchema,
  }),
]);
export type Grant = { name: string; play: boolean; edit: boolean; memory: boolean };
export type Link = Grant & {
  token: string;
  url: string;
  revoke: () => Promise<void>;
};

export async function handle(
  desktop: Desktop,
  grant: Grant,
  raw: unknown,
  settings: Settings,
  active: () => boolean
) {
  const parsed = request.safeParse(raw);
  if (!parsed.success)
    return { ok: false, error: 'INVALID_REQUEST', fields: parsed.error.issues.map((i) => i.path) };
  const call = parsed.data;
  const { book, atmosphere, busy, draft } = desktop.snapshot();
  if (!active()) return { ok: false, error: 'REVOKED' };
  switch (call.method) {
    case 'capabilities':
      return {
        ok: true,
        version: 1,
        scopes: { play: grant.play, edit: grant.edit, memory: grant.memory },
        creation: {
          sourceVersion: 5,
          direction: [
            'locomotion',
            'behavior',
            'place.framing',
            'use.approach',
            'use.sequence',
            'use.objectSequence',
            'use.camera',
            'use.activity',
            'use.holdMs',
          ],
          unavailable: creationUnavailable(),
          endpoint: '/v1/compose',
          maxDocumentBytes,
          edit: grant.edit,
          methods: grant.edit ? ['source', 'frame', 'withdraw'] : [],
          description:
            'Use act with op compose. Supply editable entity sources, unrestricted direction, and named 3D instances. Omit resident to keep the current companion, including the built-in dragon. Use look to tint her coat, braids or wings. First place is home. Reuse asset IDs to update all uses. One object row replaces that instance. Omitted instances stay.',
        },
        commandSpec,
      };
    case 'activity':
      if (!grant.play) throw Error('FORBIDDEN');
      if (typeof window !== 'undefined')
        window.dispatchEvent(new CustomEvent('voxlet-activity', { detail: call.state }));
      return { ok: true, status: 'temporary' };
    case 'observe':
      return {
        ok: true,
        revision: book.revision,
        worldId: book.id,
        busy,
        pending: !!draft,
        ...observe(book.world),
        life: desktop.daily?.(),
        ...(hasCourier(book.world)
          ? {
              companion: {
                kind: 'starbridge-3d',
                actor: 'resident',
                ...(book.world.creation?.resident ?? courier),
                actions: Object.keys(actions),
                desktop: !!desktop.visitor,
              },
              ...(!book.world.creation || desktop.visitor
                ? { visitor: { actor: 'visitor', actions: Object.keys(actions), ...desktop.visitor?.() } }
                : {}),
            }
          : {}),
        atmosphere,
      };
    case 'source': {
      if (!grant.edit) throw Error('FORBIDDEN');
      if (call.revision !== book.revision) throw Error('STALE_REVISION');
      const art = book.world.creation;
      if (call.asset === courierAsset && !call.place && hasCourier(book.world))
        return {
          ok: true,
          revision: book.revision,
          builtIn: true,
          resident: art?.resident ?? courier,
          locomotion: art?.locomotion,
          behavior: art?.behavior,
          actions: Object.keys(actions),
        };
      if (!art || !!call.asset === !!call.place) throw Error('EXPECTED_ONE_SOURCE');
      if (call.asset) {
        const { revision: assetRevision, ...asset } = assetFor(book.library, art, call.asset);
        return { ok: true, revision: book.revision, assetRevision, asset };
      }
      const place = art.places.find((p) => p.id === call.place);
      if (!place) throw Error('UNKNOWN_PLACE');
      return { ok: true, revision: book.revision, place };
    }
    case 'frame':
      if (!grant.edit) throw Error('FORBIDDEN');
      return { ok: true, mimeType: 'image/png', data: desktop.frame(call.operationId, grant) };
    case 'withdraw':
      if (!grant.edit || !desktop.owned(call.operationId, grant)) throw Error('FORBIDDEN');
      desktop.cancel();
      return { ok: true, status: 'declined' };
    case 'status': {
      const result = desktop.status(call.operationId);
      if ('preview' in result && !desktop.owned(call.operationId, grant))
        return { ok: true, status: result.status };
      return { ok: true, ...result };
    }
    case 'recall': {
      if (!grant.memory) throw Error('FORBIDDEN');
      const hits = await relevant(book, call.query, settings.mem0);
      const current = desktop.snapshot().book;
      if (!active()) throw Error('REVOKED');
      return { ok: true, notes: hits.filter((n) => current.notes.some((i) => i.id === n.id)) };
    }
    case 'act': {
      const c = call.command;
      const review = requiresReview(c);
      if (c.op === 'remember' ? !grant.memory : review ? !grant.edit : !grant.play) throw Error('FORBIDDEN');
      const bytes = new TextEncoder().encode(JSON.stringify(c));
      if (c.op === 'compose' && bytes.length > maxDocumentBytes) throw Error('INVALID_SIZE');
      const digest = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)))
        .map((b) => b.toString(16).padStart(2, '0'))
        .join('');
      if (!active()) throw Error('REVOKED');
      const result = await desktop.submit(
        c,
        review,
        grant.name,
        { id: call.operationId, digest, owner: grant },
        call.baseRevision
      );
      return { ok: true, ...result };
    }
  }
}

export async function connect(desktop: Desktop, grant: Grant, settings: () => Settings): Promise<Link> {
  const channel = new Channel<{ id: string; body: unknown }>();
  let active = true;
  channel.onmessage = async ({ id, body }) => {
    const result = await handle(desktop, grant, body, settings(), () => active).catch((e) => ({
      ok: false,
      error: e instanceof Error ? e.message : 'UNAVAILABLE',
    }));
    await invoke('answer_agent', { id, result }).catch(() => {});
  };
  const { token, url } = await invoke<{ token: string; url: string }>('connect_agent', {
    channel,
    edit: grant.edit,
  });
  return {
    ...grant,
    token,
    url,
    revoke: async () => {
      active = false;
      if (desktop.snapshot().draft?.ticket?.owner === grant) desktop.cancel();
      await invoke('disconnect_agent', { token });
    },
  };
}
