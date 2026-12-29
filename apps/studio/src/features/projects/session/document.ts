import {
  validateVoxletSession, voxletSessionStoryboard, voxletSessionTimeline,
  type VoxletSessionRecording as Recording, type VoxletSessionReplacement, type VoxletStoryboardSequence as Board,
  type WasmVoxletModule,
} from '@voxlet/web/runtime';
import { parseStoryboard } from '../../../playback/storyboard.ts';
import { MAX_PROJECT_BYTES } from '../archive.ts';
import { createSessionPerformance, editSessionPerformance, verifySessionSource } from '../sessionPerformance.ts';
import { exportFrames, frameSize } from '../sequence.ts';

/** A recording stays separate from the project and from its source bytes.
 * The current cut changes only after its entire suffix has been accepted. */
export interface SessionDocument {
  title: string;
  original: Recording;
  cut: Recording;
  undo?: Recording;
  bytes?: Uint8Array;
  problem?: string;
}

export function newSessionDocument(title: string, raw: unknown): SessionDocument {
  const original = validateVoxletSession(raw);
  return { title, original, cut: original };
}

export function sessionFile(recording: Recording) {
  return new Blob([JSON.stringify(validateVoxletSession(recording))], { type: 'application/json' });
}

export async function openSessionDocument(
  mod: WasmVoxletModule, files: File[], existing: SessionDocument | undefined,
  loaded: Uint8Array | undefined, signal: AbortSignal,
): Promise<SessionDocument> {
  signal.throwIfAborted();
  const source = files.find(f => /\.vxc$/i.test(f.name));
  const history = files.find(f => /\.json$/i.test(f.name));
  if (!files.length || files.length !== Number(!!source) + Number(!!history)) {
    throw Error('Select one .session.json and optionally its .vxc');
  }
  if (files.some(f => f.size > MAX_PROJECT_BYTES)) throw Error('Session input exceeds 256 MiB');
  const doc = history ? newSessionDocument(
    history.name.replace(/(?:\.session)?\.json$/i, ''), JSON.parse(await history.text()),
  ) : existing;
  if (!doc) throw Error('Open a session recording first');
  signal.throwIfAborted();
  try {
    const paired = existing?.cut.sourceId === doc.cut.sourceId ? existing.bytes : undefined;
    const bytes = source ? new Uint8Array(await source.arrayBuffer()) : paired ?? loaded;
    if (!bytes?.byteLength) throw Error('Missing .vxc');
    await verifySessionSource(mod, bytes, doc.cut, signal);
    signal.throwIfAborted();
    return { ...doc, bytes, problem: undefined };
  } catch (error) {
    signal.throwIfAborted();
    // A failed rebind must not sever an already verified pair.
    if (!history && existing?.bytes) throw error;
    return { ...doc, bytes: undefined, problem: String(error) };
  }
}

export async function recut(
  mod: WasmVoxletModule, doc: SessionDocument, seq: number,
  change: VoxletSessionReplacement, signal: AbortSignal,
): Promise<SessionDocument> {
  if (!doc.bytes) throw Error('Missing .vxc');
  const cut = await editSessionPerformance(mod, doc.bytes, doc.cut, seq, change, signal);
  signal.throwIfAborted();
  return { ...doc, cut, undo: doc.cut };
}

export function undoSession(doc: SessionDocument): SessionDocument {
  return doc.undo ? { ...doc, cut: doc.undo, undo: undefined } : doc;
}

export function sessionInputs(data: Recording) {
  const { times, durationMs } = voxletSessionTimeline(data);
  const inputs: Array<{ seq: number; time: number; label: string; change: VoxletSessionReplacement }> = [];
  for (const row of data.entries) {
    if (row.op === 'step') continue;
    const { op, seq } = row;
    const time = times[seq];
    if (row.op === 'host') {
      const { actorId, edit } = row;
      inputs.push({ seq, time, label: actorId + ' · ' + edit.cmd, change: { op: 'host', actorId, edit } });
    } else if (row.op === 'act' && row.packets.length) {
      const { packets } = row;
      const label = packets.map(p => p.actor_id + ' · ' + p.cmd).join(', ');
      inputs.push({ seq, time, label, change: { op: 'act', packets } });
    } else if (op === 'effect') {
      inputs.push({ seq, time, label: row.command.op, change: { op, command: row.command } });
    }
  }
  return { inputs, durationMs };
}

/** Conversion is a separate, explicit copy. Unrepresentable inputs and
 * runtime-only actors remain in the original recording. */
export function sessionBoard(data: Recording, board: Board, actors: string[]) {
  const { events, durationMs, issues } = voxletSessionStoryboard(data, actors);
  if (durationMs > 60_000) issues.push({ seq: data.count, timeMs: durationMs, reason: 'Storyboard exceeds 60 s' });
  const copy = events.length && Number.isSafeInteger(durationMs) && durationMs <= 60_000
    ? parseStoryboard({ ...board, duration_ms: durationMs, events }) : undefined;
  return { copy, issues };
}

export async function exportSessionFrames(
  mod: WasmVoxletModule, doc: SessionDocument, board: Board, signal: AbortSignal,
  progress: (done: number, total: number) => void,
) {
  if (!doc.bytes) throw Error('Missing .vxc');
  const player = await createSessionPerformance(mod, doc.bytes, doc.cut, frameSize(board.aspect), signal);
  try {
    const sequence = { ...board, duration_ms: player.durationMs, events: [] };
    const result = await exportFrames(player, sequence, signal, progress);
    // The last frame covers a half-open interval. Verify all remaining
    // receipts, including inputs at the end, without encoding another image.
    player.seek(player.durationMs);
    return result;
  } finally {
    player.close();
  }
}
