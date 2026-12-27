import type { EditStep, Feedback } from './editor.worker';

type Pending = { step: EditStep; respond?: (reply: Feedback) => void };

/** WASM trial runs are synchronous inside the worker. Keep just the newest
 * pending request while one runs, so a drag never builds a backlog of edits. */
export function editRequests(worker: Worker) {
  let serial = 0;
  let running: Pending | undefined;
  let pending: Pending | undefined;
  function send() {
    if (!pending || running) return;
    running = pending;
    pending = undefined;
    worker.postMessage({ id: ++serial, step: running.step });
  }
  worker.onmessage = ({ data }: MessageEvent<Feedback & { id: number }>) => {
    if (!running || data.id !== serial) return;
    const done = running;
    running = undefined;
    done.respond?.(data);
    send();
  };
  return (step: EditStep, respond: (reply: Feedback) => void) => {
    const item: Pending = { step, respond };
    pending = item;
    send();
    return () => {
      if (pending === item) pending = undefined;
      item.respond = undefined;
    };
  };
}
