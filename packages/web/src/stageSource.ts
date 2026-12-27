import type { VoxletHostPacket } from '@voxlet/protocol';

/** One declarative source selection. The engine may still contain the previous
 * scene until the new one loads, so engine existence alone never grants access. */
export class StageSource {
  private status: 'waiting' | 'ready' | 'failed' = 'waiting';
  private request: AbortController | null = null;
  private pending: { packet: VoxletHostPacket; declarative: boolean }[] = [];

  constructor(private readonly input: string | Uint8Array | null) {}

  get ready(): boolean {
    return this.status === 'ready';
  }

  defer(packet: VoxletHostPacket, declarative = false): boolean {
    if (this.status !== 'waiting') return false;
    if (this.pending.length >= 256) this.pending.shift();
    this.pending.push({ packet, declarative });
    return true;
  }

  reset(firstSelection?: StageSource) {
    // An initially empty stage can receive commands before its first URL or
    // bytes arrive. React will enqueue the current prop packets again itself.
    if (this.input === null && firstSelection && firstSelection.input !== null) {
      for (const { packet, declarative } of this.pending) {
        if (!declarative) firstSelection.defer(packet);
      }
    }
    this.request?.abort();
    this.request = null;
    this.status = 'waiting';
    this.pending = [];
  }

  /** Only a successful load unlocks the scene. A direct import supersedes
   * commands for an outstanding URL, but may supply the first scene itself. */
  finish(paused: boolean, direct = false): VoxletHostPacket[] {
    const queued = direct && this.input !== null ? [] : this.pending.map(entry => entry.packet);
    this.reset();
    this.status = 'ready';
    return [{ cmd: 'setPaused', paused }, ...queued];
  }

  /** A successful sampling-only update can also restore a hidden canvas.
   * A stage with no scene or a superseded request cannot. */
  async load(
    install: (bytes?: Uint8Array) => void,
    retryPacket?: VoxletHostPacket | null,
    retryPackets?: readonly VoxletHostPacket[] | null,
  ): Promise<boolean> {
    if (this.ready || this.input === null) {
      install();
      return this.ready;
    }
    this.request?.abort();
    const request = new AbortController();
    this.request = request;
    const retry = this.status === 'failed';
    this.status = 'waiting';
    // A failed selection discarded the whole queue. React won't dispatch
    // unchanged props again. Restore just the current props, never old edits.
    if (retry) {
      if (retryPacket) this.defer(retryPacket, true);
      for (const packet of retryPackets ?? []) this.defer(packet, true);
    }
    try {
      let data = this.input;
      if (typeof data === 'string') {
        const response = await fetch(data, { signal: request.signal });
        if (!response.ok) throw new Error(`HTTP ${response.status} loading ${data}`);
        data = new Uint8Array(await response.arrayBuffer());
      }
      if (request.signal.aborted) return false;
      install(data);
      return this.ready;
    } catch (err) {
      if (request.signal.aborted) return false;
      this.status = 'failed';
      this.pending = [];
      throw err;
    } finally {
      if (this.request === request) this.request = null;
    }
  }
}
