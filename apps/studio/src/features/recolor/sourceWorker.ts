import { ProjectProblem } from '../../shared/problem';
import type { Drawing } from '../../shared/drawing';
import type { Feedback, SourceJob } from './editor.worker';

export const createEditorWorker = () => new Worker(new URL('./editor.worker.ts', import.meta.url), { type: 'module' });

/** Compiling all the representations of a source and verifying its checks
 * can take longer than a frame. Abort also stops a synchronous WASM compile. */
export async function runSourceJob(step: SourceJob, signal: AbortSignal) {
  signal.throwIfAborted();
  const worker = createEditorWorker();
  let abort: (() => void) | undefined;
  try {
    return await new Promise<Feedback>((resolve, reject) => {
      abort = () => reject(signal.reason);
      signal.addEventListener('abort', abort, { once: true });
      worker.onerror = e => reject(Error(e.message || 'Worker error'));
      worker.onmessageerror = () => reject(new ProjectProblem('Unreadable editor response', '无法读取源稿编辑结果。'));
      worker.onmessage = ({ data }: MessageEvent<Feedback>) => {
        if (data.kind === 'error') reject(new ProjectProblem(data.en, data.zh));
        else resolve(data);
      };
      worker.postMessage({ id: 0, step });
    });
  } finally {
    if (abort) signal.removeEventListener('abort', abort);
    worker.terminate();
  }
}

export async function verifyDrawings(sources: Array<{ drawing?: Drawing; bytes: Uint8Array }>, signal: AbortSignal) {
  const entries = sources.flatMap(({ drawing, bytes }) => drawing ? [{ drawing, bytes }] : []);
  if (!entries.length) return;
  const checked = await runSourceJob({ op: 'verify', entries }, signal);
  if (checked.kind !== 'verified') throw Error('Source verification failed');
}
