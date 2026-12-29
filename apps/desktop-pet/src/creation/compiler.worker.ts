// The worker receives only a portable scene request. It has no local path,
// provider, grant, user program or token. It is terminated after the job.
import { authorEntity, loadBundledVoxletWasm } from '@voxlet/web/runtime';
import type { SceneRequest } from './scene.ts';

self.onmessage = async ({ data }: MessageEvent<SceneRequest[]>) => {
  try {
    const module = await loadBundledVoxletWasm();
    if (!module.authorEntity) throw Error('未安装桌面创作组件，请准备带编译器的 Voxlet 模块。');
    await module.default?.();
    let bytes: Uint8Array | undefined;
    for (const request of data) {
      try {
        const result = authorEntity(module, request);
        const scene = result.files.get('scene.vxc');
        if (!scene?.length) throw Error('没有生成可播放的场景。');
        bytes ??= scene;
      } catch (e) {
        throw Error(request.cast.id + ' · ' + String(e));
      }
    }
    if (!bytes) throw Error('没有可用的场景。');
    self.postMessage({ bytes }, { transfer: bytes.buffer instanceof ArrayBuffer ? [bytes.buffer] : [] });
  } catch (e) {
    self.postMessage({ error: String(e).slice(0, 500) });
  }
};
