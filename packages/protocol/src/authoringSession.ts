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
  const caps = opened.capabilities;
  if (step.op === 'identity_draft' && !caps?.identity_draft) {
    throw new Error('Update the Voxlet compiler to inspect draft identities');
  }
  if ((step.op === 'save_identity' || step.op === 'identity_bindings' || step.op === 'restore_identity') &&
      !caps?.identity_persistence) {
    throw new Error('Update the Voxlet compiler to persist particle identities');
  }
  if (step.op === 'identity_partition' && !caps?.identity_partition) {
    throw new Error('Update the Voxlet compiler to partition saved identities');
  }
  if ((step.op === 'identity_match' || step.op === 'identity_link') && !caps?.identity_action_match) {
    throw new Error('Update the Voxlet compiler to match saved identities across actions');
  }
  if (step.op === 'identity_catalog' && !caps?.identity_trial?.length) {
    throw new Error('Update the Voxlet compiler to inspect saved identity targets');
  }
  if (step.op === 'identity_trial') {
    const edit = step.edit;
    const kind = edit.kind;
    if (!caps?.identity_trial?.includes(kind)) {
      throw new Error(`Update the Voxlet compiler to stage ${kind} identity edits`);
    }
    if ((edit.kind === 'coordinate' || edit.kind === 'relay') &&
        (!Array.isArray(edit.members) || edit.members.length === 0)) {
      throw new Error(`${kind} identity edit requires nonempty members`);
    }
    if (edit.kind === 'deform' && !edit.drawing && !edit.surface) {
      throw new Error('Deform identity edit requires drawing and/or surface');
    }
    if ((edit.kind === 'flow' || edit.kind === 'coordinate') && !edit.drawing && !edit.surface) {
      throw new Error(`${kind} identity edit requires drawing and/or surface`);
    }
  }
  if (step.op === 'query' && step.request.op === 'identity' && !caps?.identity?.includes(step.request.table.links.kind)) {
    throw new Error('Update the Voxlet compiler to query particle identities');
  }
  if (step.op === 'query' && step.request.op === 'identity_migration' &&
      !caps?.identity_migration?.includes(step.request.transition.kind)) {
    throw new Error('Update the Voxlet compiler to migrate particle identities');
  }
  if (step.op === 'query' && step.request.op === 'shape_math') {
    const kind = step.request.task.kind;
    if (!caps?.shape_math?.includes(kind)) {
      throw new Error(`Update the Voxlet compiler to query ${kind} geometry`);
    }
  }
  if (step.op === 'shape_trial') {
    for (const task of step.tasks) {
      if (!caps?.shape_trial?.includes(task.kind)) {
        throw new Error(`Update the Voxlet compiler to stage ${task.kind} geometry`);
      }
      if (task.kind === 'form' && task.input?.target?.kind === 'coverage' && !caps?.identity_form_coverage) {
        throw new Error('Update the Voxlet compiler to stage coverage form geometry');
      }
    }
  }
  if (step.op !== 'trial') return;
  for (const change of step.changes) {
    for (const edit of change.ops) {
      if (edit.op === 'paint_cells' && !caps?.appearance_ops?.includes(edit.op)) {
        throw new Error('Update the Voxlet compiler to paint source cells');
      }
      if (edit.op !== 'insert_key' && edit.op !== 'update_key' && edit.op !== 'remove_key') continue;
      if (!caps?.source_versions.includes(5) || !caps.key_ops.includes(edit.op)) {
        throw new Error(`Update the Voxlet compiler to use ${edit.op}`);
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
