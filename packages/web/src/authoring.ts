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

/** Preserve signed zero in source revisions, including quaternion components
 * generated from negative hinge angles. JSON.stringify normally loses the sign. */
export function serializeAuthoringJson(value: unknown, indent?: number): string {
  const raw = (JSON as JSON & { rawJSON?: (text: string) => unknown }).rawJSON;
  let token: string | undefined;
  const text = JSON.stringify(value, (_, v) => {
    if (!Object.is(v, -0)) return v;
    if (raw) return raw('-0.0');
    // Older browsers lack rawJSON. Only replace the complete quoted token.
    return token ??= crypto.randomUUID();
  }, indent);
  return token ? text.replaceAll(JSON.stringify(token), '-0.0') : text;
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
  return readOutput(module.authorEntity(serializeAuthoringJson(request)));
}

/** The handle and its retained generations live only as long as the callback. */
export async function withAuthoringSession<T>(
  module: Pick<WasmVoxletModule, 'createAuthoringSession'>,
  input: VoxletSessionInput,
  use: (opened: VoxletSessionOpened, execute: (step: VoxletSessionCommand) => VoxletWebAuthoringOutput) => T | Promise<T>
): Promise<T> {
  if (!module.createAuthoringSession) throw new Error('Authoring sessions require web-compiler');
  const session = module.createAuthoringSession();
  const send = (step: object) => readOutput(session.execute(serializeAuthoringJson(step)));
  try {
    const { source } = input;
    const upload = typeof source === 'object' && !('manifest' in source)
      ? { ...input, source: serializeAuthoringJson(source) } : input;
    const opened = await uploadAuthoringSource(upload, step => send(step).result);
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
