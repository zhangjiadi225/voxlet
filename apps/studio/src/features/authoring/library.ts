import { serializeAuthoringJson, type VoxletAuthorPolicy, type VoxletEntitySource } from '@voxlet/web';
import { assetUrl } from '../../shared';
import type { ManifestProject, Project, SourceProject, Workspace } from './session';
import { projectFile } from './session';

const supported = (v: unknown) => v === 2 || v === 3;

export async function loadCatalog(path: string): Promise<SourceProject> {
  async function read(file: string) {
    const response = await fetch(assetUrl(`authoring/${path}/${file}.json`));
    if (!response.ok) throw new Error(`${path}/${file}.json · HTTP ${response.status}`);
    return response.json();
  }
  const [source, policy] = await Promise.all([read('entity'), read('checks')]);
  return { path, source, policy };
}

export async function importFiles(files: File[], pending?: ManifestProject): Promise<Project> {
  const inputs = files.filter(file => file.name !== 'checks.json');
  const checks = files.find(file => file.name === 'checks.json');
  if (files.length - inputs.length > 1) throw new Error('Choose only one checks.json · 只能选择一份 checks.json');
  const policy = checks ? JSON.parse(await checks.text()) as VoxletAuthorPolicy : pending?.policy;
  if (checks && (!policy || typeof policy !== 'object' || Array.isArray(policy))) {
    throw new Error('Invalid checks.json · 检查文件格式无效');
  }
  if (pending) {
    // A native blocks directory can contain many revisions. Keep only this
    // manifest's files, and allow replacing a damaged block after a failed open.
    const blocks = new Map(pending.blocks);
    let matched = false;
    for (const file of inputs) {
      const id = file.name.match(/^([a-f0-9]{16})\.json$/)?.[1];
      if (id && pending.required.has(id)) {
        blocks.set(id, file);
        matched = true;
      }
    }
    if (!matched && !checks) throw new Error('No matching blocks · 未选中清单所需的分块文件');
    return { ...pending, policy, blocks };
  }
  if (inputs.length !== 1) throw new Error('Choose one project, entity.json or source manifest · 请选择一份项目、实体或源清单');
  const text = await inputs[0].text();
  const data = JSON.parse(text);
  if (data?.source_chunks !== undefined) {
    const valid = (id: unknown): id is string => typeof id === 'string' && /^[a-f0-9]{16}$/.test(id);
    if (!supported(data.schema_version) || data.source_chunks !== 1 || !valid(data.revision) ||
        data.source?.schema_version !== data.schema_version || !Array.isArray(data.groups) || !data.groups.length) {
      throw new Error('Invalid source manifest · 源清单格式无效');
    }
    const required = new Set<string>();
    for (const group of data.groups) {
      if (!Array.isArray(group?.blocks) || !group.blocks.length || !group.blocks.every(valid)) {
        throw new Error('Invalid source block list · 源清单分块列表无效');
      }
      for (const id of group.blocks) required.add(id);
    }
    return { manifest: text, revision: data.revision, required, blocks: new Map(), policy };
  }
  if (supported(data?.source?.schema_version) && data.policy && data.revision && data.build) {
    if (files.length > 1) throw new Error('A project already includes its checks');
    return data;
  }
  if (!supported(data?.schema_version) || !data.representations) throw new Error('Expected entity.json v2 or v3');
  return { source: data as VoxletEntitySource, policy: policy ?? {} };
}

export function download(name: string, body: unknown) {
  const binary = body instanceof Uint8Array;
  const blob = new Blob([binary ? new Uint8Array(body) : serializeAuthoringJson(body, 2)], {
    type: binary ? 'application/octet-stream' : 'application/json',
  });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1500);
}

const STORE = 'versions';
type RecordKey = [number, string, string, string];

async function transaction<T>(mode: IDBTransactionMode, action: (store: IDBObjectStore) => IDBRequest<T>) {
  const db = await new Promise<IDBDatabase>((resolve, reject) => {
    const open = indexedDB.open('voxlet-studio', 1);
    open.onupgradeneeded = () => open.result.createObjectStore(STORE);
    open.onsuccess = () => resolve(open.result);
    open.onerror = () => reject(open.error);
  });
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(STORE, mode);
      const request = action(tx.objectStore(STORE));
      tx.oncomplete = () => resolve(request.result);
      tx.onabort = () => reject(tx.error ?? new Error('Storage unavailable'));
    });
  } finally {
    db.close();
  }
}

// Persist the same checked project as file export. Regenerate outputs from its source
// on restore so history never becomes a second source of playable bytes or approvals.
export async function saveVersion(workspace: Workspace, rep: string) {
  const current = workspace.draft?.version ?? workspace.base;
  const key: RecordKey = [Date.now(), current.source.entity_id, current.revision, workspace.draft ? 'draft' : 'base'];
  await transaction('readwrite', store => store.add(projectFile(workspace, rep), key));
}

export async function historyKeys() {
  return (await transaction('readonly', store => store.getAllKeys()) as RecordKey[]).reverse();
}

export async function loadVersion(key: RecordKey): Promise<SourceProject> {
  const entry = await transaction('readonly', store => store.get(key));
  if (!entry?.build || (entry.pending?.revision ?? entry.revision) !== key[2]) throw new Error('Missing saved version');
  return entry;
}

export async function deleteVersion(key: RecordKey) {
  await transaction('readwrite', store => store.delete(key));
}
