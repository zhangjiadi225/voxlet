import { bookSchema, commandSchema, newBook, type Ambience, type Book, type LocalCommand } from './schema.ts';
import { plan, type Plan } from './change.ts';
import { assetFor, roomOf } from '../creation/project.ts';
import { arrival, type Walk } from './space.ts';
import { hasCourier } from '../creation/courier.ts';
import { isAction } from '../art/visitor/actions.ts';
import type { Life } from '../life/index.ts';

export interface Store {
  load(): Promise<string | null>;
  save(base: number, publication: string): Promise<void>;
}
type Ticket = { id: string; digest: string; owner?: object };
type Draft = { change: Plan; command: LocalCommand; source: string; ticket?: Ticket };
export type Snapshot = {
  book: Book;
  error: string;
  busy: boolean;
  draft?: Draft;
  performance?: { actor: string; action: string; fromMenu?: boolean };
  generation?: number;
  preview?: { place?: string; state: 'preparing' | 'ready' | 'failed'; reason?: string };
  motion?: { walk: Walk; start: number; world: Book['world']; presented?: (ok: boolean) => void };
  atmosphere: Ambience;
};
const detail = (e: unknown) => (e instanceof Error ? e.message : String(e));
const read = (raw: string | null) => (raw === null ? newBook() : bookSchema.parse(JSON.parse(raw)));

// User controls and connected agents share one writer.
// Decisions are checked against the accepted publication, never a preview.
export class Desktop {
  private store: Store;
  private value: Snapshot;
  // Read only on observe. Frame ticks must never publish or rewrite the world.
  visitor?: () => { ready: boolean; clip: string; model?: string; peeking?: boolean; unavailable?: boolean };
  daily?: () => ReturnType<Life['publicState']>;
  private listeners = new Set<() => void>();
  private readFrame?: () => string;
  private timer?: ReturnType<typeof setTimeout>;
  private outcomes = new Map<string, { status: string; digest: string }>();
  constructor(store: Store, book: Book) {
    this.store = store;
    this.value = { book, busy: false, error: '', atmosphere: {} };
  }
  static async open(store: Store) {
    return new Desktop(store, read(await store.load()));
  }
  snapshot = () => this.value;
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  };
  private update(patch: Partial<Snapshot>) {
    this.value = { ...this.value, ...patch };
    this.listeners.forEach((fn) => fn());
  }
  clearError = () => this.update({ error: '' });
  fail = (error: unknown) =>
    this.update({
      error:
        detail(error) === 'STALE_REVISION'
          ? '世界已有更新，请重新操作。'
          : detail(error) === 'BUSY'
            ? '先完成当前操作吧。'
            : detail(error),
    });
  finishPerformance(request: NonNullable<Snapshot['performance']>) {
    if (this.value.performance === request) this.update({ performance: undefined });
  }
  private finishTicket(ticket: Ticket, status: string) {
    // Terminal session-only outcomes are bounded just like saved receipts.
    if (this.outcomes.size >= 128) this.outcomes.delete(this.outcomes.keys().next().value!);
    this.outcomes.set(ticket.id, { status, digest: ticket.digest });
  }
  status(id: string) {
    const receipt = this.value.book.receipts.find((r) => r.id === id);
    if (receipt) return { status: 'applied', revision: receipt.revision };
    if (this.value.draft?.ticket?.id === id)
      return { status: this.value.busy ? 'running' : 'pending', preview: this.value.preview };
    return { status: this.outcomes.get(id)?.status ?? 'unknown' };
  }
  // A stale renderer can neither approve nor expose another proposal.
  inspect(place: string) {
    const { draft, busy, preview } = this.value;
    if (
      busy ||
      draft?.command.op !== 'compose' ||
      preview?.state !== 'ready' ||
      preview.place === place ||
      !draft.change.next.world.creation?.places.some((p) => p.id === place)
    )
      return;
    this.readFrame = undefined;
    this.update({ preview: { state: 'preparing', place } });
  }
  rendered(draft: Draft, result: string | (() => string), place = draft.change.next.world.here) {
    if ((this.value.preview?.place ?? draft.change.next.world.here) !== place) return;
    if (this.value.draft !== draft || this.value.busy || draft.command.op !== 'compose') return;
    const failed = typeof result === 'string';
    this.readFrame = failed ? undefined : result;
    this.update({
      preview: failed ? { state: 'failed', place, reason: result.slice(0, 500) } : { state: 'ready', place },
    });
  }
  owned(id: string, owner: object) {
    const ticket = this.value.draft?.ticket;
    return !!ticket && ticket.id === id && ticket.owner === owner && !this.value.busy;
  }
  frame(id: string, owner: object) {
    if (!this.owned(id, owner)) throw Error('FORBIDDEN');
    if (!this.readFrame) throw Error('FRAME_UNAVAILABLE');
    return this.readFrame();
  }
  cancel = () => {
    if (this.value.busy) return;
    const ticket = this.value.draft?.ticket;
    if (ticket) this.finishTicket(ticket, 'declined');
    this.readFrame = undefined;
    this.update({ draft: undefined, preview: undefined, error: '' });
  };
  async submit(input: LocalCommand, review = false, source = '', ticket?: Ticket, base?: number) {
    const { book, busy, draft } = this.value;
    if (ticket) {
      const saved = book.receipts.find((r) => r.id === ticket.id);
      const pending = draft?.ticket?.id === ticket.id ? draft.ticket : undefined;
      const prior = saved ?? pending ?? this.outcomes.get(ticket.id);
      if (pending && pending.owner !== ticket.owner) throw Error('ID_REUSED');
      if (prior && prior.digest !== ticket.digest) throw Error('ID_REUSED');
      const status = this.status(ticket.id);
      if (status.status !== 'unknown') return status;
    }
    if (base !== undefined && base !== book.revision) throw Error('STALE_REVISION');
    if (busy || draft) throw Error('BUSY');
    const c =
      input.op === 'forget' || input.op === 'revise'
        ? input
        : commandSchema.parse(JSON.parse(JSON.stringify(input)));
    if (c.op === 'perform') {
      const art = book.world.creation;
      if (hasCourier(book.world) && (c.actor === 'visitor' || c.actor === 'resident')) {
        if (!isAction(c.action)) throw Error('UNKNOWN_ACTION');
        if (this.visitor?.().unavailable) throw Error('VISITOR_UNAVAILABLE');
      } else {
        const instance =
          c.actor === 'resident' ? art?.resident : roomOf(book.world)?.objects.find((o) => o.id === c.actor);
        if (!instance || !art) throw Error('UNKNOWN_ACTOR');
        const { source } = assetFor(book.library, art, instance.asset);
        if (c.action !== '__rest' && !Object.hasOwn(source.actions ?? {}, c.action))
          throw Error('UNKNOWN_ACTION');
      }
      this.update({
        performance: {
          actor: c.actor,
          action: c.action,
          ...(!ticket && c.actor === 'visitor' ? { fromMenu: true } : {}),
        },
        error: '',
      });
      if (ticket) this.finishTicket(ticket, 'temporary');
      return { status: 'temporary' };
    }
    if (c.op === 'atmosphere') {
      clearTimeout(this.timer);
      const { op, ...ambient } = c;
      this.update({
        performance: undefined,
        atmosphere: { ...this.value.atmosphere, ...ambient },
        error: '',
      });
      if (typeof document !== 'undefined')
        this.timer = setTimeout(() => this.update({ atmosphere: {} }), 30 * 60 * 1000);
      if (ticket) this.finishTicket(ticket, 'temporary');
      return { status: 'temporary' };
    }
    const change = plan(book, c);
    const preview = c.op === 'compose' ? { state: 'preparing' as const } : undefined;
    this.update({
      draft: { command: c, change, source, ticket },
      performance: undefined,
      preview,
      error: '',
    });
    if (review || preview) return { status: 'pending' };
    return this.accept();
  }
  private async walk(walk: Walk, world: Book['world']) {
    // Hidden tray windows can stop receiving animation frames. Simulate the
    // remaining path without painting, so the agent still gets a receipt.
    if (document.hidden || !walk.duration) return;
    const start = performance.now();
    await new Promise<void>((resolve) => {
      let raf = 0;
      let deadline: ReturnType<typeof setTimeout> | undefined;
      let done = false;
      function finish() {
        if (done) return;
        done = true;
        clearTimeout(deadline);
        cancelAnimationFrame(raf);
        document.removeEventListener('visibilitychange', visibility);
        resolve();
      }
      function visibility() {
        if (document.hidden) finish();
      }
      // A new room has to compile and paint before its entry walk can run.
      // Never hold a receipt forever if the webview stops painting.
      function presented(ok: boolean) {
        if (!ok) {
          finish();
          return;
        }
        if (raf || done) return;
        const end = performance.now() + walk.duration;
        function tick(now: number) {
          if (now >= end) finish();
          else raf = requestAnimationFrame(tick);
        }
        raf = requestAnimationFrame(tick);
      }
      document.addEventListener('visibilitychange', visibility);
      deadline = setTimeout(finish, walk.duration + 3500);
      this.update({ motion: { walk, world, start, presented: world.creation ? presented : undefined } });
      if (!world.creation) presented(true);
    });
  }
  accept = async () => {
    const { draft, busy, book } = this.value;
    if (!draft || busy) throw Error('BUSY');
    if (draft.command.op === 'compose' && this.value.preview?.state !== 'ready')
      throw Error('PREVIEW_REQUIRED');
    this.readFrame = undefined;
    const { change, ticket } = draft;
    const { next, walk } = change;
    this.update({ busy: true, preview: undefined, error: '' });
    try {
      if (walk && typeof document !== 'undefined' && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
        // New furniture exists in the walking preview. Crossing a doorway
        // first leaves the old view, then enters the destination from its gate.
        const world = walk.travel || draft.command.op !== 'furnish' ? book.world : next.world;
        await this.walk(walk, world);
        if (walk.travel) await this.walk(arrival(next.world, book.world.here), next.world);
      }
      if (ticket)
        next.receipts = [
          ...book.receipts.slice(-127),
          { id: ticket.id, digest: ticket.digest, revision: next.revision },
        ];
      const now = Date.now();
      next.notes = next.notes.map((n) => (n.revision === next.revision ? { ...n, at: now } : n));
      const publication = bookSchema.parse(next);
      await this.store.save(book.revision, JSON.stringify(publication));
      this.update({
        book: publication,
        draft: undefined,
        motion: undefined,
        busy: false,
        atmosphere:
          draft.command.op === 'house' || draft.command.op === 'compose'
            ? {}
            : walk || draft.command.op === 'use'
              ? { weather: this.value.atmosphere.weather }
              : this.value.atmosphere,
      });
      return { status: 'applied', revision: next.revision };
    } catch (error) {
      if (ticket) this.finishTicket(ticket, 'failed');
      const reset = { busy: false, motion: undefined, draft: undefined };
      if (detail(error) === 'STALE_REVISION') {
        try {
          const current = read(await this.store.load());
          this.update({
            ...reset,
            generation: (this.value.generation ?? 0) + 1,
            book: current,
            error: '世界已有更新，已载入最新版，请重新操作。',
          });
        } catch {
          this.update({ ...reset, error: '读取新存档失败，请重新打开应用。' });
        }
      } else {
        this.update({ ...reset, error: '保存失败，仍保留上次的世界。' });
      }
      throw error;
    }
  };
}
