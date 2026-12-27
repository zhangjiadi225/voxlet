import { useCallback, useEffect, useRef, useState } from 'react';
import type { EditStep, Feedback } from './editor.worker';
import type { Drawing } from '../../shared/drawing';
import { createEditorWorker } from './sourceWorker';
import { editRequests } from './requests';

/** The visible settings own the current request. Old results may finish in
 * the worker, but only the request still on screen can expose its candidate. */
export function useDrawingEditor(drawing: Drawing, actor: string) {
  const channel = useRef<ReturnType<typeof editRequests> | null>(null);
  const [failure, setFailure] = useState('');
  useEffect(() => {
    let editor: Worker | undefined;
    try {
      editor = createEditorWorker();
      channel.current = editRequests(editor);
      const step: EditStep = { op: 'open', drawing, actor };
      editor.onerror = event => setFailure(event.message || 'Worker error');
      editor.onmessageerror = () => setFailure('Unreadable editor response');
      editor.postMessage({ id: 0, step });
      setFailure('');
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
    }
    return () => {
      channel.current = null;
      editor?.terminate();
    };
  }, [drawing, actor]);

  const request = useCallback((step: EditStep, respond: (reply: Feedback) => void) =>
    channel.current?.(step, respond), []);

  return { request, failure };
}

export function useEditResult(request: ReturnType<typeof useDrawingEditor>['request'], step?: EditStep) {
  const [result, setResult] = useState<{ step: EditStep; reply: Feedback }>();
  useEffect(() => {
    if (!step) return;
    const run = () => request(step, reply => setResult({ step, reply }));
    if (step.op !== 'preview') return run();
    // Coalesce rapid changes before the next compile.
    let cancel: (() => void) | undefined;
    const timeout = window.setTimeout(() => { cancel = run(); }, 130);
    return () => { clearTimeout(timeout); cancel?.(); };
  }, [request, step]);
  return step && result?.step === step ? result.reply : undefined;
}
