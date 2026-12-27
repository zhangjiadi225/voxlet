import { authorEntity, withAuthoringSession, type VoxletCamera, type VoxletTake, type VoxletEntitySource } from '@voxlet/web';
import { VOXEL_3D_PLACEHOLDER_SVG, type StudioAsset } from '../../../registries';
import { loadStudioWasm } from '../../../shared/studioWasm';
import { fnv1a64Hex } from './math';
import type { CalibrationViewEntry, ReferenceImageRef } from './types';

// The selected reference belongs to the editor. Playback needs only the camera.
export type Take = VoxletTake & { calibrationViewId?: string };

export type Project = {
  source: VoxletEntitySource;
  revision: string;
  views: CalibrationViewEntry[];
  viewId: string;
  clip: string;
  takes: Take[];
  draft?: { viewId: string; calibration: string; source: VoxletEntitySource };
};

export function cameraOf(view: CalibrationViewEntry): VoxletCamera {
  const c = view.camera;
  return { target: c.target, yaw_rad: c.yawDeg * Math.PI / 180,
    pitch_rad: c.pitchDeg * Math.PI / 180, ortho_height_voxels: c.orthoHeight };
}

export async function imageReference(blob: Blob, name: string): Promise<ReferenceImageRef> {
  if (!['image/png', 'image/jpeg', 'image/webp'].includes(blob.type)) throw Error('Unsupported image');
  const image = new Image();
  const url = URL.createObjectURL(blob);
  image.src = url;
  try {
    await image.decode();
    const contentId = fnv1a64Hex(new Uint8Array(await blob.arrayBuffer()));
    return {
      contentId, name, licenseScope: 'local-authoring-only',
      naturalWidth: image.naturalWidth, naturalHeight: image.naturalHeight,
      crop: { x: 0, y: 0, width: image.naturalWidth, height: image.naturalHeight },
      previewUrl: url, blob,
    };
  } catch (error) {
    URL.revokeObjectURL(url);
    throw error;
  }
}

interface Example {
  entity_id: string;
  source_file: string;
  initial_framing: {
    model_top_z: number; model_height: number; atlases: Record<string, {top: number; bottom: number}>;
  };
  frozen_camera: {
    target: [number, number, number]; yaw_deg: number; pitch_deg: number; ortho_height: number;
    size: [number, number]; pixel_snap: boolean;
  };
  frozen_render: {
    lighting: string; detail: 'coarse' | 'full'; particle_budget: number;
    shading: string; outline: boolean; lod_bias: number;
  };
  views: Array<{
    view_id: string; role: 'holdout' | 'fit'; time_ms: number; yaw_deg: number;
    reference: { path_hint: string; content_id: string; crop_rect: [number, number, number, number] };
    landmarks: Record<string, [number, number]>;
  }>;
}

// Read only files selected together by the author. A path in a calibration
// manifest must never trigger a network fetch or expose an atlas in dist/.
export async function openLocalProject(files: File[]): Promise<Project> {
  const selected = new Map(files.map(f => [f.name, f]));
  if (selected.size !== files.length) throw Error('Duplicate file names');
  const file = (name: string) => {
    const found = selected.get(name);
    if (!found) throw Error('Select all calibration files together. Missing ' + name);
    return found;
  };
  const manifest: Example = JSON.parse(await file('calibration.json').text());
  const source: VoxletEntitySource = JSON.parse(await file(manifest.source_file).text());
  if (source.entity_id !== manifest.entity_id || !manifest.views.some(v => v.yaw_deg === 0)) {
    throw Error('Calibration requires a matching source and a front view');
  }
  const references = new Map<string, ReferenceImageRef>();
  try {
    for (const { reference: {path_hint: name} } of manifest.views) {
      if (!references.has(name)) references.set(name, await imageReference(file(name), name));
    }
    return initialProject(manifest, source, references);
  } catch (error) {
    for (const image of references.values()) if (image.previewUrl) URL.revokeObjectURL(image.previewUrl);
    throw error;
  }
}

function initialProject(manifest: Example, source: VoxletEntitySource,
                        references: Map<string, ReferenceImageRef>): Project {
  const c = manifest.frozen_camera;
  const r = manifest.frozen_render;
  if (r.detail !== 'full' && r.detail !== 'coarse') throw Error('Unknown surface detail');
  // Match render-qa's bounds. Do not record a raw, full-scale comparison
  // against a differently shaded or resized reference.
  if (c.size.length !== 2 || !c.size.every(n => Number.isInteger(n) && n >= 16 && n <= 4096) ||
      r.shading !== 'raw' || r.outline !== false || r.lod_bias !== 1) {
    throw Error('Expected a raw, unoutlined 1× calibration with dimensions between 16 and 4096');
  }
  const views: CalibrationViewEntry[] = manifest.views.map(v => {
    const [x, y, width, height] = v.reference.crop_rect;
    const image = references.get(v.reference.path_hint);
    if (!image || image.contentId !== v.reference.content_id) throw Error('Reference content changed');
    // All atlas cells use the training image's scale. Holdout landmarks cannot change framing.
    const framing = manifest.initial_framing;
    const { top, bottom } = framing.atlases[image.name];
    const px = c.size[1] / c.ortho_height;
    const scale = px * framing.model_height / (bottom - top);
    const tx = c.size[0] / 2 - (x + width / 2) * scale;
    const ty = c.size[1] / 2 - (framing.model_top_z - c.target[2]) * px - (y + top) * scale;
    return {
      viewId: v.view_id, framing: { tx, ty, scale, rotationRad: 0 }, yawDeg: v.yaw_deg, timeMs: v.time_ms, role: v.role,
      label: String(v.yaw_deg) + '°', opacity: 0.45, visible: false, locked: false,
      camera: {
        projection: 'orthographic', parallax: 0, pixelSnap: c.pixel_snap, size: c.size,
        target: c.target, yawDeg: c.yaw_deg, pitchDeg: c.pitch_deg, orthoHeight: c.ortho_height,
        lighting: r.lighting, detail: r.detail, particleBudget: r.particle_budget,
      },
      reference: { ...image, crop: { x, y, width, height }, licenseScope: 'project_local' },
      fit: null,
      anchors: Object.entries(v.landmarks).map(([id, [ix, iy]]) => ({
        id, label: id, visible: true,
        role: v.role === 'holdout' || ['nose_tip', 'chin'].includes(id) ? 'validation' : 'fit',
        imagePx: { x: ix, y: iy },
        // Seed draggable targets from the crop. They are not visual evidence.
        canvasPx: { x: ix * scale + tx, y: iy * scale + ty },
      })),
    };
  });
  return { source, revision: '', views, viewId: views.find(v => v.yawDeg === 0)!.viewId, clip: 'turn_live', takes: [] };
}

export function calibrationRecord(project: Project) {
  return {
    schema_version: 1, entity_id: project.source.entity_id, entity_revision: project.revision,
    views: Object.fromEntries(project.views.map(v => {
      const ref = v.reference;
      return [v.viewId, {
        view_id: v.viewId, role: v.role, yaw_deg: v.yawDeg, time_ms: v.timeMs,
        camera: {
          target: v.camera.target, yaw_deg: v.camera.yawDeg, pitch_deg: v.camera.pitchDeg,
          ortho_height: v.camera.orthoHeight, size: v.camera.size, parallax: 0, pixel_snap: v.camera.pixelSnap,
        },
        render: { lighting: v.camera.lighting, shading: 'raw', outline: false, detail: v.camera.detail,
          lod_bias: 1, particle_budget: v.camera.particleBudget },
        reference: ref && {
          content_id: ref.contentId, path_hint: ref.name, license_scope: ref.licenseScope,
          natural_size: [ref.naturalWidth, ref.naturalHeight],
          crop_rect: [ref.crop.x, ref.crop.y, ref.crop.width, ref.crop.height],
        },
        // Reference labels are part of calibration, including fixed holdout
        // targets. They never substitute for independent rendered observations.
        anchors: v.anchors.map(a => ({
          id: a.id, role: a.role, visible: a.visible,
          image_px: [a.imagePx.x, a.imagePx.y], canvas_px: [a.canvasPx.x, a.canvasPx.y],
        })),
        locked: v.locked,
        locked_transform: v.locked && v.fit ? {
          tx: v.fit.tx, ty: v.fit.ty, scale: v.fit.scale, rotation_rad: v.fit.rotationRad,
        } : null,
      }];
    })),
  };
}

// Both fixed-camera controls use a v3 source with no live view corrections.
export async function compileControls(source: VoxletEntitySource): Promise<Uint8Array> {
  if (source.schema_version !== 4) throw Error('Missing live driver source');
  const { params, drivers, direction_variants, ...base } = structuredClone(source);
  delete base.actions?.turn_live;
  const model = base.representations.solid;
  if (model.kind !== 'surface') throw Error('Missing surface');
  delete model.morph_targets;
  const fixed: VoxletEntitySource = { ...base, schema_version: 3 };
  const { result, files } = authorEntity(await loadStudioWasm(), { op: 'build', source: fixed, rep: 'solid' });
  const bytes = files.get(result.primary_vxc_path ?? '');
  if (!bytes) throw Error('Missing control scene');
  return bytes;
}

export async function compileProject(p: Project): Promise<StudioAsset> {
  return withAuthoringSession(await loadStudioWasm(), { source: p.source, revision: p.revision || undefined },
    ({ revision }, execute) => {
      p.revision = revision;
      execute({ op: 'save_calibration', project: calibrationRecord(p) });
      const { result, files } = execute({ op: 'export', revision });
      const path = (result.build as { primary_vxc_path: string }).primary_vxc_path;
      const bundleBytes = files.get(path);
      if (!bundleBytes) throw Error('Compiler returned no playable scene');
      const front = p.views.find(v => v.yawDeg === 0)?.reference;
      const cover = front?.previewUrl || VOXEL_3D_PLACEHOLDER_SVG;
      return {
        id: 'calibration-' + revision, category: '3d-voxel', actorId: p.source.entity_id,
        label: p.source.display_name ?? p.source.entity_id, specBadge: '3D · ' + p.views.length + ' views',
        dayImage: cover, nightImage: cover, bundleBytes, clips: [], upscale: 1,
        coverScale: front?.previewUrl ? front.naturalWidth / front.crop.width : 1,
        defaultPreset: 'overview', defaultDragMode: 'orbit', notice: 'Local calibration project',
      };
    });
}

// Save the editor source, local reference blobs and take, never the generated scene.
// IndexedDB structured clone retains a single copy of the shared atlas across views.
async function storage<T>(mode: IDBTransactionMode, query: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('voxlet-calibration', 1);
    request.onupgradeneeded = () => request.result.createObjectStore('revisions', { autoIncrement: true });
    request.onerror = () => reject(request.error);
    request.onsuccess = () => resolve(request.result);
  });
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction('revisions', mode);
      const request = query(tx.objectStore('revisions'));
      tx.oncomplete = () => resolve(request.result);
      tx.onabort = () => reject(tx.error);
    });
  } finally {
    db.close();
  }
}

export async function calibrationId(p: Project): Promise<string> {
  const module = await loadStudioWasm();
  return withAuthoringSession(module, { source: p.source, revision: p.revision }, (_, execute) => {
    const id = execute({ op: 'save_calibration', project: calibrationRecord(p) }).result.calibration_revision;
    if (typeof id !== 'string') throw Error('Missing calibration revision');
    return id;
  });
}

export async function saveProject(p: Project) {
  const id = await calibrationId(p);
  if (p.draft && p.draft.calibration !== id) throw Error('Draft belongs to a previous calibration');
  const snapshot = { ...p, views: p.views.map(v => ({
    ...v, reference: v.reference && { ...v.reference, previewUrl: undefined },
  })) };
  const version = await storage('readwrite', store => store.add({ id, snapshot }));
  return { id, version: Number(version) };
}

export async function listRevisions() {
  return (await storage('readonly', store => store.getAllKeys())).map(Number).reverse();
}

export async function restoreProject(version: number): Promise<Project> {
  const saved = await storage('readonly', store => store.get(version));
  if (!saved) throw Error('No saved calibration');
  const p: Project = saved.snapshot;
  if (await calibrationId(p) !== saved.id || (p.draft && p.draft.calibration !== saved.id)) {
    throw Error('Stale calibration or draft');
  }
  const verified = new Map<string, ReferenceImageRef>();
  for (const view of p.views) {
    const image = view.reference;
    if (!image) continue;
    if (!verified.has(image.contentId) && image.blob) {
      const loaded = await imageReference(image.blob, image.name).catch(() => null);
      if (loaded?.contentId === image.contentId) verified.set(image.contentId, loaded);
      else if (loaded?.previewUrl) URL.revokeObjectURL(loaded.previewUrl);
    }
    image.previewUrl = verified.get(image.contentId)?.previewUrl;
    image.missing = !image.previewUrl;
  }
  return p;
}
