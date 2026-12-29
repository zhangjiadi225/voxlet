import { creationUnavailable } from './support.ts';
import type { SceneRequest } from './scene.ts';

export function compile(requests: SceneRequest[], signal: AbortSignal) {
  return new Promise<Uint8Array>((resolve, reject) => {
    const issue = creationUnavailable();
    if (issue) throw Error(issue);
    const worker = new Worker(new URL('./compiler.worker.ts', import.meta.url), { type: 'module' });
    const abort = () => end('已取消。');
    const timeout = setTimeout(() => end('合成超时，请降低源稿复杂度后重试。'), 45000);
    function end(error?: string, bytes?: Uint8Array) {
      clearTimeout(timeout);
      signal.removeEventListener('abort', abort);
      worker.terminate();
      if (bytes) resolve(bytes);
      else reject(Error(error ?? '合成失败。'));
    }
    signal.addEventListener('abort', abort, { once: true });
    worker.onmessage = ({ data }) => end(data.error, data.bytes);
    worker.onerror = (e) => end(e.message || '无法启动桌面创作组件。');
    try {
      worker.postMessage(requests);
    } catch (e) {
      end(String(e));
    }
  });
}
