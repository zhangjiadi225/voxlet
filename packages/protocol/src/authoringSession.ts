import type { VoxletAuthorPolicy, VoxletAuthorResult, VoxletEntitySource, VoxletSessionCommand } from './authoring.js';

export interface VoxletSessionInput {
  source: VoxletEntitySource | string | {
    manifest: string;
    /** Return exactly the stored UTF-8 contents of sources/blocks/<id>.json. */
    readBlock(id: string): string | Promise<string>;
  };
  revision?: string;
  policy?: VoxletAuthorPolicy;
}

export type VoxletSessionStart =
  | { op: 'append'; sequence: number; text: string; block?: string }
  | { op: 'open'; revision?: string; policy?: VoxletAuthorPolicy };

export type VoxletSessionOpened = VoxletAuthorResult & { revision: string };

/** Old compiler modules still accept legacy edits. Never expand an unsupported
 * millisecond edit into a destructive rewrite of the source beats. */
export function checkAuthoringCommand(opened: VoxletSessionOpened, step: VoxletSessionCommand): void {
  if (step.op !== 'trial') return;
  const caps = opened.capabilities;
  for (const change of step.changes) {
    for (const edit of change.ops) {
      if (edit.op !== 'insert_key' && edit.op !== 'update_key' && edit.op !== 'remove_key') continue;
      if (!caps?.source_versions.includes(3) || !caps.key_ops.includes(edit.op)) {
        throw new Error(`Update the Voxlet compiler to use ${edit.op} (entity v3)`);
      }
      if (edit.op !== 'remove_key') {
        const kind = 'deg' in edit.key ? 'angle' : 'trs';
        if (!caps.track_kinds.includes(kind)) throw new Error(`Unsupported Voxlet track ${kind}`);
      }
    }
  }
}

/** Upload once, in order. Only the small manifest is parsed on the JS side.
 * The compiler verifies content IDs, the reconstructed revision and policy. */
export async function uploadAuthoringSource(
  { source, revision, policy }: VoxletSessionInput,
  send: (request: VoxletSessionStart) => VoxletAuthorResult | Promise<VoxletAuthorResult>
): Promise<VoxletSessionOpened> {
  let sequence = 0;
  async function append(input: string, block?: string) {
    if (typeof input !== 'string' || !input.length) throw new Error('Missing authoring input');
    for (let start = 0; start < input.length;) {
      let end = Math.min(start + 32_768, input.length);
      // JSON transports strings. Keep both halves of a Unicode scalar together.
      if (end < input.length && /[\uD800-\uDBFF]/.test(input[end - 1])) --end;
      const result = await send({ op: 'append', sequence, text: input.slice(start, end), block });
      if (result.next_sequence !== sequence + 1) throw new Error('Unexpected authoring chunk order');
      sequence++;
      start = end;
    }
  }

  if (typeof source === 'object' && 'manifest' in source) {
    const { groups } = JSON.parse(source.manifest);
    await append(source.manifest);
    const uploaded = new Set<string>();
    for (const group of groups) {
      for (const id of group.blocks) {
        if (typeof id !== 'string' || !/^[a-f0-9]{16}$/.test(id)) throw new Error('Invalid source block ID');
        if (uploaded.has(id)) continue;
        await append(await source.readBlock(id), id);
        uploaded.add(id);
      }
    }
  } else {
    await append(typeof source === 'string' ? source : JSON.stringify(source));
  }
  const opened = await send({ op: 'open', revision, policy });
  if (!opened.revision || (revision && revision !== opened.revision)) throw new Error('Invalid opened revision');
  return { ...opened, revision: opened.revision };
}
