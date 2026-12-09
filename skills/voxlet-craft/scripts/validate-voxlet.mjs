#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '../../..');
const coreDist = path.join(repoRoot, 'packages/core/dist/index.js');

if (!fs.existsSync(coreDist)) {
  console.error('Missing packages/core/dist/index.js. Run `pnpm --filter @voxlet/core build` first.');
  process.exit(1);
}

const core = await import(pathToFileURL(coreDist).href);

function parseArgs(argv) {
  let profile = 'freeform';
  const files = [];
  let builtin = false;

  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--builtin') {
      builtin = true;
    } else if (a === '--profile' && argv[i + 1]) {
      profile = argv[++i];
    } else if (a.startsWith('--profile=')) {
      profile = a.slice('--profile='.length);
    } else {
      files.push(a);
    }
  }
  return { profile, files, builtin };
}

function validateCharacter(ch, errors, summary, profile) {
  if (profile === 'avatar-strict') {
    const geo = core.validateCharacterGeometry(ch.views);
    summary.assetsChecked++;
    if (!geo.valid) {
      geo.errors.forEach((e) => errors.push(`[Geometry] ${ch.packId ?? ''}/${ch.id}: ${e}`));
    }
  } else {
    summary.assetsChecked++;
  }

  for (const clip of Object.values(ch.customClips ?? {})) {
    const cont = core.validateMotionClipContinuity(clip, profile);
    summary.clipsChecked++;
    if (!cont.valid) {
      cont.errors.forEach((e) => errors.push(`[Clip Seam] ${ch.id}/${clip.id}: ${e}`));
    }
  }

  if (profile === 'avatar-strict') {
    const seq = [
      { type: 'state', id: 'rest', holdMs: 350 },
      ...(ch.signatureCommands ?? []).map((cmd) => ({ type: 'command', id: cmd, holdMs: 1200 })),
      { type: 'state', id: 'rest', holdMs: 400 },
    ];
    const tr = core.validateTransitionSmoothness(ch, seq);
    summary.transitionsChecked++;
    if (!tr.valid) {
      tr.errors.forEach((e) => errors.push(`[Transition] ${ch.id}: ${e}`));
    }
  }
}

function runKernelSelfCheck(errors, summary) {
  const sampleRig = {
    id: 'kernel-selfcheck-rig',
    parts: [
      {
        id: 'base',
        offset: { x: 0, y: 0, z: 0 },
        model: {
          id: 'base-m',
          source: {
            kind: 'indexed-slices',
            dimensions: { width: 8, depth: 8, height: 4 },
            slices: [
              Array.from({ length: 8 }, () => 'aaaaaaaa'),
              Array.from({ length: 8 }, () => 'aaaaaaaa'),
            ],
            palette: { a: '#e4e4e7' },
          },
        },
      },
    ],
    clips: {
      spin: {
        id: 'spin',
        name: 'Spin',
        mode: 'loop',
        durationMs: 1000,
        blendInMs: 100,
        blendOutMs: 100,
        spinYawTurns: 1,
        keyframes: [
          { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0 },
          { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0 },
        ],
      },
    },
  };

  const rigReport = core.validateActorRig(sampleRig, 'freeform');
  summary.assetsChecked++;
  if (!rigReport.valid) errors.push(...rigReport.errors);

  const strictClipReport = core.validateMotionClipContinuity(sampleRig.clips.spin, 'avatar-strict');
  summary.clipsChecked++;
  if (!strictClipReport.valid) errors.push(...strictClipReport.errors);
}

const { profile, files, builtin } = parseArgs(process.argv.slice(2));
const errors = [];
const summary = {
  profile,
  assetsChecked: 0,
  clipsChecked: 0,
  transitionsChecked: 0,
};

if (builtin || files.length === 0) {
  runKernelSelfCheck(errors, summary);
} else {
  for (const targetPath of files) {
    const resolved = path.resolve(process.cwd(), targetPath);
    const parsed = JSON.parse(fs.readFileSync(resolved, 'utf8'));
    if (parsed.kind === 'voxlet-asset') {
      const bundle = core.parseVoxletBundle(parsed);
      const rep = core.validateActorRig(bundle.rig, profile);
      summary.assetsChecked++;
      if (!rep.valid) errors.push(...rep.errors);
    } else if (parsed.kind === 'voxlet-motion') {
      const motion = core.parseMotionBundle(parsed);
      const res = core.validateMotionClipContinuity(motion.clip, profile);
      summary.clipsChecked++;
      if (!res.valid) {
        res.errors.forEach((e) => errors.push(`[Motion Bundle] ${motion.clip.id}: ${e}`));
      }
    } else if (parsed.parts || parsed.rootModel) {
      const rep = core.validateActorRig(parsed, profile);
      summary.assetsChecked++;
      if (!rep.valid) errors.push(...rep.errors);
    } else if (parsed.source || parsed.frames) {
      const rep = core.validateVoxelModel(parsed, profile);
      summary.assetsChecked++;
      if (!rep.valid) errors.push(...rep.errors);
    } else if (parsed.views && parsed.id) {
      validateCharacter(parsed, errors, summary, profile);
    } else if (parsed.character && parsed.character.views) {
      validateCharacter(parsed.character, errors, summary, profile);
    } else if (parsed.characters) {
      for (const ch of Object.values(parsed.characters)) {
        validateCharacter(ch, errors, summary, profile);
      }
    } else if (parsed.keyframes && parsed.id) {
      const res = core.validateMotionClipContinuity(parsed, profile);
      summary.clipsChecked++;
      if (!res.valid) {
        res.errors.forEach((e) => errors.push(`[Clip] ${parsed.id}: ${e}`));
      }
    } else {
      errors.push(`Unrecognized Voxlet JSON schema in ${targetPath}`);
    }
  }
}

console.log(JSON.stringify({ ok: errors.length === 0, summary, errors }, null, 2));
if (errors.length > 0) process.exit(1);
