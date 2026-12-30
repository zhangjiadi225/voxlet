import { readFileSync, writeFileSync } from 'node:fs';
import { original } from '../originals.mjs';
import { bones, skins, groups, normals, mul, add, dot, unit, turn, qmul, rotate, sub } from './geometry.mjs';

const scale = 1 / 560;
const metre = (p) => mul(p, scale);
function uint(n) {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
}
const padded = (b, space = 0) => Buffer.concat([b, Buffer.alloc((4 - (b.length % 4)) % 4, space)]);

// Keep inverse bind transforms and animation samples in the same units. The
// neutral mesh is Y-up with no extra conversion node above the root joint.
export function save(file, frames, fps, cues) {
  // Author long chains in local space, then record their segment transforms
  // relative to a common attachment. This avoids multiplying a stack of
  // tiny packing errors all the way to the tip. Keep the wing root scale.
  const rig = [...bones.values()].map((b) => ({ ...b }));
  for (const prefix of ['tail', 'scarf.L', 'scarf.R', 'plait.L', 'plait.R', 'wing.L', 'wing.R']) {
    const chain = prefix.startsWith('wing')
      ? ['wing', 'fan', 'tip'].map((k) => bones.get(k + prefix.slice(-2)))
      : [...bones.values()].filter((b) => b.name.startsWith(prefix));
    const anchor = bones.get(chain[0].parent);
    for (const bone of chain) {
      rig[bone.id].parent = anchor.name;
      rig[bone.id].offset = sub(bone.pivot, anchor.pivot);
    }
    for (const frame of frames) {
      let q = turn(),
        p = [0, 0, 0],
        scale = 1;
      for (const b of chain) {
        p = add(p, rotate(q, mul(b.offset, scale)));
        scale *= frame[b.name].scale?.[0] ?? 1;
        q = qmul(q, frame[b.name].rotation);
        frame[b.name] = { translation: sub(p, rig[b.id].offset), rotation: q, scale: [scale, scale, scale] };
      }
    }
  }
  const data = {
    asset: { version: '2.0', generator: 'Voxlet • 星桥信使' },
    extensionsUsed: ['KHR_materials_unlit'],
    scene: 0,
    scenes: [{ nodes: [0, rig.length] }],
    nodes: [],
    meshes: [{ name: '星桥信使', primitives: [] }],
    skins: [],
    materials: [],
    textures: [],
    images: [],
    samplers: [{ wrapS: 33071, wrapT: 33071 }],
    animations: [],
    bufferViews: [],
    accessors: [],
    extras: { fps, cues },
  };
  const parts = [];
  let size = 0;
  function view(bytes) {
    const bytesView = { buffer: 0, byteOffset: size, byteLength: bytes.length };
    const b = padded(bytes);
    parts.push(b);
    size += b.length;
    return data.bufferViews.push(bytesView) - 1;
  }
  function accessor(values, width, type = 5126, bounds = false) {
    const arr = new { 5126: Float32Array, 5123: Uint16Array, 5125: Uint32Array }[type](values);
    if (arr.some((x) => !Number.isFinite(x)))
      throw Error('Non-finite value in accessor ' + data.accessors.length);
    const a = {
      bufferView: view(Buffer.from(arr.buffer)),
      componentType: type,
      count: values.length / width,
      type: { 1: 'SCALAR', 2: 'VEC2', 3: 'VEC3', 4: 'VEC4', 16: 'MAT4' }[width],
    };
    if (bounds) {
      a.min = Array(width).fill(Infinity);
      a.max = Array(width).fill(-Infinity);
      arr.forEach((v, i) => {
        const j = i % width;
        a.min[j] = Math.min(a.min[j], v);
        a.max[j] = Math.max(a.max[j], v);
      });
    }
    return data.accessors.push(a) - 1;
  }
  data.nodes = rig.map(({ name, offset }) => {
    const children = rig.filter((b) => b.parent === name).map((b) => b.id);
    const wing = /^(wing|fan|tip)\./.test(name);
    // Spread the relaxed arms at sampling time to avoid merging palms
    // with the dark trousers. The animation owns the final shoulder pose.
    const arm = name.startsWith('arm.');
    const sign = name.endsWith('L') ? 1 : -1;
    const rotation = arm ? turn(0, 0, sign * 29) : turn(0, sign * 38);
    const root = wing ? rig[bones.get('wing.' + name.at(-1)).id].offset : null;
    const translation = metre(wing ? add(root, rotate(rotation, sub(offset, root))) : offset);
    return {
      name,
      ...(wing || arm ? { rotation } : {}),
      translation,
      ...(children.length ? { children } : {}),
    };
  });
  data.nodes.push({ mesh: 0, skin: 0, name: 'courier' });
  data.skins.push({
    name: 'courier',
    joints: rig.map((b) => b.id),
    skeleton: 0,
    inverseBindMatrices: accessor(
      rig.flatMap((b) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, ...mul(b.pivot, -scale), 1]),
      16
    ),
  });
  const atlas = new Map();
  for (const [key, b] of skins) {
    const mat = {
      name: key,
      extensions: { KHR_materials_unlit: {} },
      doubleSided: true,
      pbrMetallicRoughness: { metallicFactor: 0, roughnessFactor: 1 },
    };
    const pbr = mat.pbrMetallicRoughness;
    const [label, boost] = key.split('/');
    if (label.startsWith('#')) {
      pbr.baseColorFactor = [
        ...label
          .slice(1)
          .match(/../g)
          .map((s) => (parseInt(s, 16) / 255) ** 2.2),
        1,
      ];
    } else {
      if (!atlas.has(label)) {
        const raw = readFileSync(original('artwork/star-courier/art', label + '.png'));
        const source = data.images.push({ name: label, bufferView: view(raw), mimeType: 'image/png' }) - 1;
        atlas.set(label, {
          index: data.textures.push({ source, sampler: 0 }) - 1,
          w: raw.readUInt32BE(16),
          h: raw.readUInt32BE(20),
        });
      }
      const { index, w, h } = atlas.get(label);
      pbr.baseColorTexture = { index };
      mat.emissiveTexture = { index };
      mat.emissiveFactor = Array(3).fill(+(boost ?? 0.22));
      b.uv = b.uv.map((v, i) => v / (i % 2 ? h : w));
    }
    const material = data.materials.push(mat) - 1;
    data.meshes[0].primitives.push({
      material,
      mode: 4,
      attributes: {
        POSITION: accessor(metre(b.p), 3, 5126, true),
        NORMAL: accessor(normals(b), 3),
        TEXCOORD_0: accessor(b.uv, 2),
        JOINTS_0: accessor(b.j, 4, 5123),
        WEIGHTS_0: accessor(b.w, 4),
      },
      indices: accessor(b.faces, 1, b.p.length / 3 > 65535 ? 5125 : 5123),
    });
  }
  function chapter(frames, name, duration = (frames.length - 1) / fps) {
    const anim = { name, samplers: [], channels: [] };
    const input = accessor(
      frames.map((_, i) => (i * duration) / (frames.length - 1)),
      1,
      5126,
      true
    );
    for (const { id, name, offset } of rig) {
      for (const path of ['rotation', 'translation', 'scale']) {
        const base = path === 'rotation' ? [0, 0, 0, 1] : path === 'scale' ? [1, 1, 1] : [0, 0, 0];
        const values = frames.map((frame) => frame[name]?.[path] ?? base);
        if (values.every((v) => v.every((n, i) => n === base[i]))) continue;
        let prev = base;
        const track = values.flatMap((a) => {
          if (path === 'translation') return metre(add(offset, a));
          if (path === 'scale') return a;
          prev = unit(dot(prev, a) < 0 ? mul(a, -1) : a);
          return prev;
        });
        const sampler =
          anim.samplers.push({ input, interpolation: 'LINEAR', output: accessor(track, base.length) }) - 1;
        anim.channels.push({ sampler, target: { node: id, path } });
      }
    }
    data.animations.push(anim);
    return anim.channels.length;
  }
  const tracks = cues.length
    ? cues.map(([t, label, id, ms], i) => {
        const end = cues[i + 1]?.[0] ?? frames.length / fps;
        if (id) return chapter(frames.slice(Math.round(t * fps), Math.round(end * fps)), id, ms / 1000);
        return chapter(
          frames.slice(Math.round(t * fps), Math.round(end * fps) + 1),
          '0' + (i + 1) + ' ' + label
        );
      })
    : [chapter(frames, 'Starbridge')];
  data.buffers = [{ byteLength: size }];
  const header = padded(Buffer.from(JSON.stringify(data)), 32);
  writeFileSync(
    file,
    Buffer.concat([
      Buffer.from('glTF'),
      uint(2),
      uint(28 + header.length + size),
      uint(header.length),
      Buffer.from('JSON'),
      header,
      uint(size),
      Buffer.from('BIN\0'),
      ...parts,
    ])
  );
  console.log(file, {
    joints: rig.length,
    sections: groups.length,
    triangles: [...skins.values()].reduce((a, b) => a + b.faces.length / 3, 0),
    tracks,
    duration: (frames.length - 1) / fps,
  });
}
