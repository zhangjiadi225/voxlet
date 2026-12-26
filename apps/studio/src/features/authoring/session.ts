import type {
  VoxletAuthorPolicy, VoxletAuthorRequest, VoxletAuthorResult, VoxletEntitySource,
  VoxletMediaPacket, VoxletSessionCommand, VoxletWebAuthoringOutput,
} from '@voxlet/web';

export type Trial = Extract<VoxletSessionCommand, { op: 'trial' | 'repair' }>;
export type Query = Extract<VoxletSessionCommand, { op: 'query' }>['request'];
export type Scene = Extract<VoxletAuthorRequest, { op: 'scene' }>;

interface BuildIdentity {
  policy_id: string;
  artifacts: Record<string, string>;
}

export interface DocumentInput {
  source: VoxletEntitySource;
  policy: VoxletAuthorPolicy;
  revision?: string;
  path?: string;
}

// Reopen a draft only by replaying the operation on the pinned base, never as an accepted source.
export interface SourceProject extends DocumentInput {
  rep?: string;
  build?: BuildIdentity;
  pending?: { command: Trial; revision: string; build: BuildIdentity };
}

// File handles survive structured cloning. The worker reads only the requested
// blocks and the engine verifies them before this becomes an editable project.
export interface ManifestProject {
  manifest: string;
  revision: string;
  required: Set<string>;
  blocks: Map<string, File>;
  policy?: VoxletAuthorPolicy;
  rep?: never;
}

export type Project = SourceProject | ManifestProject;

export interface Product {
  vxc_path: string;
  resolution: string;
  clip_ids: string[];
  asset: { actor_id: string; locations_path: string; pack_path: string; revision: string; artifact: string };
}

export interface Version extends VoxletWebAuthoringOutput {
  source: VoxletEntitySource;
  revision: string;
  policy: VoxletAuthorPolicy;
  products: Record<string, Product>;
}

export interface Workspace {
  base: Version;
  path?: string;
  draft?: { version: Version; command: Trial; report: VoxletAuthorResult };
}

export type Command =
  | { kind: 'media'; manifest: File }
  | { kind: 'media'; packet: VoxletMediaPacket }
  | { kind: 'open'; project: Project }
  | { kind: 'step'; command: VoxletSessionCommand }
  | { kind: 'run'; request: Extract<VoxletAuthorRequest, { op: 'scene' | 'split' | 'regions' }> }
  | { kind: 'pixel'; recipe: string };

export interface Reply extends VoxletWebAuthoringOutput {
  workspace?: Workspace;
  draft?: Workspace['draft'];
}

function identity(version: Version): BuildIdentity {
  const checks = version.result.checks!;
  return { policy_id: checks.policy_id as string, artifacts: checks.artifacts as Record<string, string> };
}

export function verifyBuild(version: Version, expected: BuildIdentity) {
  const actual = identity(version);
  if (!expected || actual.policy_id !== expected.policy_id ||
      Object.keys(actual.artifacts).length !== Object.keys(expected.artifacts).length ||
      Object.entries(actual.artifacts).some(([key, id]) => expected.artifacts[key] !== id)) {
    throw new Error('Rebuilt project has different checks or artifacts · 项目检查策略或编译产物已改变');
  }
}

export function projectFile(workspace: Workspace, rep: string): SourceProject {
  const { base, path, draft } = workspace;
  return {
    source: base.source, policy: base.policy, revision: base.revision, build: identity(base), rep, path,
    pending: draft && { command: draft.command, revision: draft.version.revision, build: identity(draft.version) },
  };
}
