import type { Artwork, Drawing } from '../../shared/drawing';
import type { VoxletPixelColors } from '@voxlet/web';
import { loadStudioWasm } from '../../shared/studioWasm';
import { problemText } from '../../shared/problem';
import {
  checkDrawing, prepareDrawing, prepareStudy, startEdit,
  type Candidate, type DrawingEdit,
} from './drawing';

export type SourceJob =
  | { op: 'study'; sources: Record<string, Artwork['source']>; cast: Drawing['cast'] }
  | { op: 'prepare'; artwork: Artwork; cast?: Drawing['cast'] }
  | { op: 'verify'; entries: Array<{ drawing: Drawing; bytes: Uint8Array }> };

export type EditStep =
  | { op: 'open'; drawing: Drawing; actor: string }
  | { op: 'colors'; part: string; action: string }
  | { op: 'preview'; from: string; to: string; beats: number[] }
  | { op: 'accept'; revision: string };

export type Feedback =
  | { kind: 'study'; bytes: Uint8Array; drawing?: Drawing }
  | { kind: 'prepared'; drawing: Drawing; bytes: Uint8Array }
  | { kind: 'verified' }
  | { kind: 'colors'; info: VoxletPixelColors }
  | { kind: 'preview'; sample: Omit<Candidate, 'drawing'> }
  | { kind: 'accepted'; drawing: Drawing }
  | { kind: 'error'; en: string; zh: string };

let editor: Promise<DrawingEdit> | undefined;
let info: VoxletPixelColors | undefined;
let draft: Candidate | undefined;

// One worker per open editor. Lookups, trials and acceptance all use the
// same pinned Rust generation. Unaccepted source documents stay here.
self.onmessage = async ({ data: { id, step } }: MessageEvent<{ id: number; step: EditStep | SourceJob }>) => {
  const reply = (result: Feedback) => self.postMessage({ id, ...result });
  try {
    if (step.op === 'study') {
      const prepared = await prepareStudy(await loadStudioWasm(), step.sources, step.cast);
      reply({ kind: 'study', ...prepared });
      return;
    }
    if (step.op === 'prepare') {
      const mod = await loadStudioWasm();
      const prepared = await prepareDrawing(mod, step.artwork, step.cast);
      reply({ kind: 'prepared', ...prepared });
      return;
    }
    if (step.op === 'verify') {
      const mod = await loadStudioWasm();
      for (const entry of step.entries) await checkDrawing(mod, entry.drawing, entry.bytes);
      reply({ kind: 'verified' });
      return;
    }
    if (step.op === 'open') {
      editor = loadStudioWasm().then(mod => startEdit(mod, step.drawing, step.actor));
      await editor;
      return;
    }
    const session = await editor;
    if (!session) throw Error('No active drawing');
    if (step.op === 'colors') {
      session.discard();
      draft = undefined;
      info = session.colors(step.part, step.action);
      reply({ kind: 'colors', info });
    } else if (step.op === 'preview') {
      if (!info) throw Error('No pixel ownership');
      draft = undefined;
      draft = session.preview(info, step.from, step.to, step.beats);
      const { drawing, ...sample } = draft;
      reply({ kind: 'preview', sample });
    } else {
      if (!draft || draft.revision !== step.revision) throw Error('Stale preview');
      session.accept(draft);
      reply({ kind: 'accepted', drawing: draft.drawing });
      session.close();
    }
  } catch (error) {
    reply({ kind: 'error', en: problemText(error, 'en'), zh: problemText(error, 'zh') });
  }
};
