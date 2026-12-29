import type { Action } from '../art/visitor/actions.ts';
import type { Mood, Note } from '../world/schema.ts';
import type { Creation } from '../creation/schema.ts';
import { choose, type Intent } from './choose.ts';
import { elapse, fresh, memorySchema, remember, type Memory } from './memory.ts';
import type { LifeStorage } from './storage.ts';

export { invited, moodAction, reasons, type Intent } from './choose.ts';
export { night } from './memory.ts';

// This owns one companion's clock. Only renderers know when an action *finishes*.
// World proposals and their revision clock stay completely independent.
export class Life {
  private store: LifeStorage;
  private profile: string;
  private revision = 0;
  private opening?: Promise<void>;
  private writes = Promise.resolve();
  private blocked = false;
  private sleeping = false;
  private updated = 0;
  private written = 0;
  state: Memory;
  ready = false;
  error = '';
  enabled: boolean;
  active?: Intent;
  lastChoice?: Intent;
  next?: Action;

  constructor(profile: string, store: LifeStorage, enabled: boolean, now = Date.now()) {
    this.store = store;
    this.profile = profile;
    this.state = fresh(now);
    this.enabled = enabled;
  }

  open(now = Date.now()) {
    return (this.opening ??= this.store
      .load(this.profile)
      .then((row) => {
        if (row !== null) {
          if (!Array.isArray(row) || row.length !== 2 || !Number.isSafeInteger(row[0]) || row[0] < 1)
            throw Error('Invalid daily record');
          this.state = memorySchema.parse(JSON.parse(row[1]));
          this.revision = row[0];
          if (this.enabled) elapse(this.state, now, true);
          else this.state.at = now;
        }
      })
      .catch(() => {
        this.blocked = true;
        this.error = '日常记录暂时读不到。本次的活动只在这里保留，原记录未改动。';
      })
      .finally(() => {
        this.ready = true;
      }));
  }

  private checkpoint() {
    if (this.blocked || !this.ready) return;
    const id = ++this.updated;
    this.writes = this.writes
      .then(async () => {
        // Coalesce bursts while retaining the most recent complete checkpoint.
        if (this.blocked || id !== this.updated) return;
        await this.store.save(this.profile, this.revision, JSON.stringify(this.state));
        this.revision++;
        this.written = id;
        this.error = '';
      })
      .catch((error) => {
        if (String(error).includes('STALE_LIFE')) this.blocked = true;
        this.error = this.blocked
          ? '另一扇窗口已更新日常，请重新打开应用。'
          : '日常暂时无法保存，下次活动时会重试。';
      });
  }
  settled() {
    return this.writes;
  }

  setEnabled(enabled: boolean, now: number) {
    if (this.enabled === enabled) return;
    if (this.enabled) this.progress(now);
    this.state.at = now;
    this.enabled = enabled;
    this.cancel();
    this.checkpoint();
  }
  progress(now: number, resting = this.sleeping) {
    if (!this.enabled || !this.ready) return;
    elapse(this.state, now, resting || now - this.state.at > 120000);
  }
  heartbeat(now: number) {
    if (!this.ready || !this.enabled || now - this.state.at < 60000) return;
    this.progress(now);
    this.checkpoint();
  }

  decide(now: number, notes: Note[], options?: Action[], mood?: Mood, behavior?: Creation['behavior']) {
    if (!this.ready || !this.enabled) return;
    this.progress(now);
    const intent = choose(this.state, now, notes, options, this.next, mood, Math.random, behavior);
    this.next = undefined;
    return intent;
  }
  begin(intent: Intent, now: number) {
    this.progress(now);
    this.cancel();
    if (intent.action !== 'idle') this.active = intent;
  }
  cancel() {
    this.sleeping = false;
    this.active = undefined;
    this.next = undefined;
  }
  asleep(now: number) {
    if (this.sleeping || this.active?.action !== 'sleep') return;
    this.progress(now);
    this.sleeping = true;
  }
  finish(now: number, place?: string) {
    const intent = this.active;
    this.progress(now);
    this.cancel();
    // Playback-only permissions and transient bridge cues cannot write history.
    if (!intent || !this.enabled || !this.ready || intent.source === 'agent' || intent.source === 'signal')
      return;
    remember(this.state, { at: now, action: intent.action, source: intent.source, place });
    this.lastChoice = intent;
    this.next = intent.then;
    this.checkpoint();
  }
  pet(now: number) {
    if (!this.enabled || !this.ready) return;
    this.progress(now);
    const last = this.state.lastTouch;
    remember(this.state, { at: now, action: 'pet', source: 'touch' });
    if (this.state.lastTouch !== last) {
      this.lastChoice = undefined;
      this.checkpoint();
    }
  }

  reset(now: number) {
    if (this.blocked || !this.ready) return this.settled();
    this.state = fresh(now);
    this.lastChoice = undefined;
    this.cancel();
    this.checkpoint();
    return this.settled();
  }

  publicState() {
    const { energy, joy, curiosity, bond, knowledge } = this.state;
    return {
      enabled: this.enabled,
      ready: this.ready,
      storage: this.error
        ? 'unavailable'
        : !this.ready
          ? 'loading'
          : this.written !== this.updated
            ? 'saving'
            : this.revision
              ? 'saved'
              : 'new',
      energy: Math.round(energy),
      joy: Math.round(joy),
      curiosity: Math.round(curiosity),
      bond: Math.round(bond),
      knowledge,
      activity: this.active?.action ?? 'idle',
      mood: this.sleeping
        ? 'sleep'
        : energy < 30
          ? 'quiet'
          : joy >= 74
            ? 'happy'
            : curiosity > 68
              ? 'think'
              : 'idle',
    };
  }
}
