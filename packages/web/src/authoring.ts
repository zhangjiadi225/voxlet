import {
  checkAuthoringCommand,
  uploadAuthoringSource,
  type VoxletAuthorRequest,
  type VoxletAuthorResult,
  type VoxletSessionCommand,
  type VoxletSessionInput,
  type VoxletSessionOpened,
  type WasmAuthoringOutput,
  type WasmVoxletModule,
} from '@voxlet/protocol';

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
  return readOutput(module.authorEntity(JSON.stringify(request)));
}

/** The handle and its retained generations live only as long as the callback. */
export async function withAuthoringSession<T>(
  module: Pick<WasmVoxletModule, 'createAuthoringSession'>,
  input: VoxletSessionInput,
  use: (opened: VoxletSessionOpened, execute: (step: VoxletSessionCommand) => VoxletWebAuthoringOutput) => T | Promise<T>
): Promise<T> {
  if (!module.createAuthoringSession) throw new Error('Authoring sessions require web-compiler');
  const session = module.createAuthoringSession();
  const send = (step: object) => readOutput(session.execute(JSON.stringify(step)));
  try {
    const opened = await uploadAuthoringSource(input, step => send(step).result);
    return await use(opened, step => {
      checkAuthoringCommand(opened, step);
      return send(step);
    });
  } finally {
    session.free();
  }
}

function readOutput(output: WasmAuthoringOutput): VoxletWebAuthoringOutput {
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
