import { packProject, unpackProject } from './archive';
import type { StudioProject } from './sources';

export interface SavedWork { id: string; title: string; created: number; size: number }

// List lightweight titles without reading the scene binaries. The two writes
// commit together, and saving always adds a new version, even for the same title.
async function transaction<T>(
  mode: IDBTransactionMode,
  issue: (titles: IDBObjectStore, files: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  const db = await new Promise<IDBDatabase>((resolve, reject) => {
    const open = indexedDB.open('voxlet-studio-projects', 1);
    open.onupgradeneeded = () => {
      open.result.createObjectStore('titles', { keyPath: 'id' });
      open.result.createObjectStore('files');
    };
    open.onerror = () => reject(open.error);
    open.onsuccess = () => resolve(open.result);
  });
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(['titles', 'files'], mode);
      tx.onabort = () => reject(tx.error ?? Error('Storage unavailable'));
      try {
        const result = issue(tx.objectStore('titles'), tx.objectStore('files'));
        tx.oncomplete = () => resolve(result.result);
      } catch (error) {
        tx.abort();
        reject(error);
      }
    });
  } finally {
    db.close();
  }
}

export async function listWorks() {
  const items = await transaction<SavedWork[]>('readonly', titles => titles.getAll());
  return items.sort((a, b) => b.created - a.created);
}

export async function saveWork(project: StudioProject, signal: AbortSignal) {
  const blob = await packProject(project, 'local');
  const summary: SavedWork = {
    id: crypto.randomUUID(), created: Date.now(), title: project.title, size: blob.size,
  };
  await transaction('readwrite', (titles, files) => {
    signal.throwIfAborted();
    files.add(blob, summary.id);
    return titles.add(summary);
  });
  return summary;
}

export async function openWork(id: string) {
  const file = await transaction<Blob | undefined>('readonly', (_, files) => files.get(id));
  if (!file) throw Error('Project file missing');
  return unpackProject(file);
}

export async function removeWork(id: string) {
  await transaction('readwrite', (titles, files) => {
    files.delete(id);
    return titles.delete(id);
  });
}
