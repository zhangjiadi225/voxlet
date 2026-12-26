import { useEffect, useRef, useState } from 'react';
import { projectFile, type Command, type Reply, type Workspace } from './session';

export type Send = (message: Command) => Promise<Reply>;

// A single edit is in flight per session. A second trial cannot overtake an acceptance.
export function useCompiler(workspace: Workspace | undefined, rep: string) {
  const sessionOpen = useRef(false);
  const worker = useRef<Worker | null>(null);
  const locked = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useEffect(() => () => {
    worker.current?.terminate();
    worker.current = null;
  }, []);

  const post: Send = message => new Promise((resolve, reject) => {
    const instance = worker.current ??= new Worker(new URL('./compiler.worker.ts', import.meta.url), { type: 'module' });
    instance.onmessage = ({ data }) => {
      if (data.error) return reject(new Error(data.error));
      if (message.kind === 'open') sessionOpen.current = true;
      resolve(data.reply);
    };
    instance.onerror = event => {
      instance.terminate();
      worker.current = null;
      sessionOpen.current = false;
      reject(new Error(event.message || 'Compiler stopped. Retry to restore the project.'));
    };
    instance.postMessage(message);
  });

  const send: Send = async message => {
    // A new worker has no Rust session. Replay the checked base and pending
    // operation before retrying, without accepting or losing an in-flight edit.
    if (message.kind === 'step' && !sessionOpen.current && workspace) {
      await post({ kind: 'open', project: projectFile(workspace, rep) });
    }
    return post(message);
  };

  async function run<T>(task: (send: Send) => Promise<T>) {
    if (locked.current) return;
    locked.current = true;
    setBusy(true);
    setError('');
    try {
      return await task(send);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      locked.current = false;
      setBusy(false);
    }
  }
  return { busy, error, run, setError };
}

export type Run = ReturnType<typeof useCompiler>['run'];
