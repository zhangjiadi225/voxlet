import {
  authorEntity, withAuthoringSession,
  type VoxletEntitySource, type VoxletSessionCommand, type VoxletSessionInput, type VoxletWebAuthoringOutput,
  type WasmMediaSession, type WasmVoxletModule,
} from '@voxlet/web';
import { assetUrl } from '../../shared/assetUrl';
import { verifyBuild } from './session';
import type { Command, Product, Project, Reply, Trial, Version, Workspace } from './session';

type Execute = (command: VoxletSessionCommand) => VoxletWebAuthoringOutput;
let session: { execute: Execute; close: () => void } | undefined;
let compiler: Promise<WasmVoxletModule> | undefined;
let media: WasmMediaSession | undefined;

async function init() {
  const url = assetUrl('voxlet-wasm/voxlet_ffi.js');
  const wasm: WasmVoxletModule = await import(/* @vite-ignore */ url);
  if (!wasm.default || !wasm.createAuthoringSession || !wasm.authorEntity) {
    throw new Error('Studio compiler unavailable · 请安装 wasm-bindgen 和 wasm32 目标后运行 pnpm run playground');
  }
  await wasm.default();
  return wasm;
}

// Read the engine's own export, including large point tables stored in content-addressed blocks.
// Only used for the editor. The session keeps the checked compilation and resolves every mutation.
function snapshot(execute: Execute, revision: string): Version {
  const output = execute({ op: 'export', revision });
  const { result, files } = output;
  const read = (path: string) => {
    const bytes = files.get(path);
    if (!bytes) throw new Error(`Missing file ${path}`);
    return JSON.parse(new TextDecoder().decode(bytes));
  };
  const products: Record<string, Product> = read('entity-build.json').representations;
  const manifest = read(`sources/${revision}.json`);
  const source: VoxletEntitySource = manifest.source_chunks ? manifest.source : manifest;
  if (manifest.source_chunks) {
    for (const group of manifest.groups) {
      const rep = source.representations[group.rep];
      if (rep.kind !== 'surface') throw new Error('Missing surface');
      const shape = rep.nodes[group.part].patches?.[group.patch].shape;
      if (shape?.kind !== 'points') throw new Error('Missing point table');
      for (const block of group.blocks) {
        for (const [id, point] of Object.entries(read(`sources/blocks/${block}.json`))) {
          Object.defineProperty(shape.points, id, { value: point, enumerable: true });
        }
      }
    }
  }
  if (!result.policy || !result.checks?.policy_id || !result.checks.artifacts || result.revision !== revision) throw new Error('Invalid revision export');
  for (const product of Object.values(products)) {
    if (product.asset.revision !== revision || !files.has(product.vxc_path)) {
      throw new Error('Incomplete revision export');
    }
  }
  return { ...output, source, products, revision, policy: result.policy };
}

function stage(execute: Execute, command: Trial): Reply {
  const output = execute(command);
  const revision = output.result.candidate_revision;
  if (!revision) return output;
  try {
    const version = snapshot(execute, revision);
    return { ...output, draft: { version, command, report: output.result } };
  } catch (err) {
    execute({ op: 'discard', candidate_revision: revision });
    throw err;
  }
}

function open(module: WasmVoxletModule, project: Project): Promise<Reply> {
  const hasSource = 'source' in project;
  const input: VoxletSessionInput = hasSource ? {
    revision: project.revision, policy: project.policy, source: project.source,
  } : {
    revision: project.revision,
    policy: project.policy,
    source: {
      manifest: project.manifest,
      async readBlock(id) {
        const file = project.blocks.get(id);
        if (!file) throw new Error(`Missing source block · 缺少分块 ${id}.json`);
        // Preserve the original UTF-8 bytes, including any unexpected BOM.
        return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(await file.arrayBuffer());
      },
    },
  };
  // A failed import must leave the existing compiler session usable.
  return new Promise((resolve, reject) => {
    void withAuthoringSession(module, input, async (opened, execute) => {
      const base = snapshot(execute, opened.revision);
      if (hasSource && project.revision) {
        if (!project.build) throw new Error('Missing project checks or artifacts');
        verifyBuild(base, project.build);
      }
      const workspace: Workspace = { base, path: hasSource ? project.path : undefined };
      if (hasSource && project.pending) {
        const { command, revision } = project.pending;
        if (command.op !== 'trial' && command.op !== 'repair') throw new Error('Invalid draft');
        workspace.draft = stage(execute, command).draft;
        if (!workspace.draft || workspace.draft.version.revision !== revision) throw new Error('Draft replay mismatch');
        verifyBuild(workspace.draft.version, project.pending.build);
      }
      session?.close();
      await new Promise<void>((close) => {
        session = { execute, close };
        resolve({ workspace, result: workspace.draft?.report ?? opened, files: new Map() });
      });
    }).catch(reject);
  });
}

async function run(message: Command): Promise<Reply> {
  const module = await (compiler ??= init().catch(err => { compiler = undefined; throw err; }));
  switch (message.kind) {
    case 'media': {
      if (!module.createMediaSession) throw new Error('Update the Studio compiler for media sessions');
      let plan: string;
      if ('manifest' in message) {
        const next = module.createMediaSession(await message.manifest.text());
        media?.free();
        media = next;
        plan = media.planJson();
      } else {
        if (!media) throw new Error('Reopen the media manifest · 请重新打开媒体清单');
        plan = media.sendPacket(JSON.stringify(message.packet));
      }
      return { files: new Map([['plan.json', new TextEncoder().encode(plan)]]), result: {} };
    }
    case 'open': return open(module, message.project);
    case 'step': {
      if (!session) throw new Error('Reopen the project');
      const { command } = message;
      return command.op === 'trial' || command.op === 'repair'
        ? stage(session.execute, command)
        : session.execute(command);
    }
    case 'run': return authorEntity(module, message.request);
    case 'pixel': {
      if (!module.craftPixelToVxc) throw new Error('Missing craftPixelToVxc');
      return { files: new Map([['scene.vxc', module.craftPixelToVxc(message.recipe)]]), result: {} };
    }
  }
}

self.onmessage = ({ data }: MessageEvent<Command>) => {
  void run(data).then(
    reply => self.postMessage({ reply }),
    error => self.postMessage({ error: String(error) })
  );
};
