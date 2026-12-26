import type { VoxletAuthorRequest, VoxletAuthorResult, WasmVoxletModule } from '@voxlet/protocol';

export interface VoxletWebAuthoringOutput {
  result: VoxletAuthorResult;
  files: Map<string, Uint8Array>;
}

/** Works without a canvas, including in a worker. The caller initializes the
 * compiler-enabled WASM module and owns all returned bytes. */
export function authorEntity(
  module: Pick<WasmVoxletModule, 'authorEntity'>,
  request: VoxletAuthorRequest
): VoxletWebAuthoringOutput {
  if (!module.authorEntity) {
    throw new Error('Voxlet authoring requires a module built with web-compiler');
  }
  const output = module.authorEntity(JSON.stringify(request));
  try {
    const result: VoxletAuthorResult = JSON.parse(output.resultJson);
    const files = new Map<string, Uint8Array>();
    for (const path of output.paths()) {
      const bytes = output.takeFile(path);
      if (!bytes) throw new Error(`Missing Voxlet authoring file ${path}`);
      files.set(path, bytes);
    }
    return { result, files };
  } finally {
    output.free();
  }
}
