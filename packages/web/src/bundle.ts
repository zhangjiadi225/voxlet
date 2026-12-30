// A transport recipe only. The engine, editor and exported projects still
// receive one self-contained VXC, including its original checksummed directory.
interface Recipe {
  size: number;
  sha256: string;
  files: [name: string, bytes: number][];
  runs: [index: number, start: number, bytes: number][];
}

const positive = (n: number) => Number.isSafeInteger(n) && n > 0;
const digest = /^[0-9a-f]{64}$/;
const part = /^(geometry|motion|morph|scene)-[0-9a-f]{64}\.bin$/;

/** Rebuild a portable scene from immutable sibling files. No URLs or paths
 * are accepted from a recipe. Validate every copy before starting any I/O. */
export async function assembleVoxletBundle(
  recipe: unknown, read: (name: string, size: number) => Promise<Uint8Array>,
): Promise<Uint8Array> {
  const { size, sha256, files, runs } = (recipe ?? {}) as Recipe;
  // Bound both the download and the output by the engine's default 256 MiB
  // budget. Grouping by ownership keeps fan-out independent of tier count.
  if (!positive(size) || size > 256 * 1024 * 1024 || typeof sha256 !== 'string' || !digest.test(sha256) ||
    !Array.isArray(files) || !files.length || files.length > 64 || !Array.isArray(runs) || runs.length > size) {
    throw Error('Invalid VXC recipe');
  }
  const names = new Set<string>();
  let total = 0;
  for (const file of files) {
    if (!Array.isArray(file) || file.length !== 2 || typeof file[0] !== 'string' ||
      !part.test(file[0]) || names.has(file[0]) || !positive(file[1]) || (total += file[1]) > size) {
      throw Error('Invalid VXC part');
    }
    names.add(file[0]);
  }
  // Copy each response directly to its final offsets, without keeping the
  // whole set of downloaded buffers alongside the assembled scene.
  const copies = files.map(() => [] as [number, number, number][]);
  let offset = 0;
  for (const run of runs) {
    if (!Array.isArray(run) || run.length !== 3) throw Error('Invalid VXC range');
    const [index, start, length] = run;
    if (!Number.isInteger(index) || !files[index] || !Number.isInteger(start) || start < 0 ||
      !positive(length) || start + length > files[index][1] || offset + length > size) {
      throw Error('Invalid VXC range');
    }
    copies[index].push([start, length, offset]);
    offset += length;
  }
  if (offset !== size || copies.some(list => !list.length)) throw Error('Incomplete VXC recipe');
  const bytes = new Uint8Array(size);
  await Promise.all(files.map(async ([name, size], i) => {
    const data = await read(name, size);
    if (data.byteLength !== size) throw Error('Incorrect VXC part length');
    for (const [start, length, offset] of copies[i]) bytes.set(data.subarray(start, start + length), offset);
  }));
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  if (Array.from(hash, v => v.toString(16).padStart(2, '0')).join('') !== sha256) {
    throw Error('VXC assembly checksum mismatch');
  }
  return bytes;
}

/** A normal binary URL is still a single fetch. Only explicit .vxc.json
 * recipes opt in to content-addressed parts and cross-scene HTTP caching. */
export async function fetchVoxletBundle(url: string, signal?: AbortSignal): Promise<Uint8Array> {
  const response = await fetch(url, { signal });
  if (!response.ok) throw Error(`HTTP ${response.status} loading ${url}`);
  if (!url.split(/[?#]/, 1)[0].endsWith('.vxc.json')) return new Uint8Array(await response.arrayBuffer());
  const base = new URL(response.url || url, globalThis.location?.href);
  const recipe = await response.json();
  signal?.throwIfAborted();
  const bytes = await assembleVoxletBundle(recipe, async (name, size) => {
    const src = new URL('parts/' + name, base);
    const res = await fetch(src, { signal, cache: 'force-cache', redirect: 'error' });
    if (!res.ok) throw Error(`HTTP ${res.status} loading ${name}`);
    if (!res.headers.has('content-encoding') && res.headers.has('content-length') &&
      Number(res.headers.get('content-length')) !== size) throw Error('Incorrect VXC part length');
    return new Uint8Array(await res.arrayBuffer());
  });
  signal?.throwIfAborted();
  return bytes;
}
