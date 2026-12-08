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

function validateCharacter(ch, errors, summary) {
  const geo = core.validateCharacterGeometry(ch.views);
  summary.charactersChecked++;
  if (!geo.valid) {
    geo.errors.forEach((e) => errors.push(`[Geometry] ${ch.packId}/${ch.id}: ${e}`));
  }

  for (const clip of Object.values(ch.customClips ?? {})) {
    const cont = core.validateMotionClipContinuity(clip);
    summary.clipsChecked++;
    if (!cont.valid) {
      cont.errors.forEach((e) => errors.push(`[Clip Seam] ${ch.id}/${clip.id}: ${e}`));
    }
  }

  const seq = [
    { type: 'state', id: 'idle', holdMs: 350 },
    { type: 'state', id: 'thinking', holdMs: 500 },
    ...(ch.signatureCommands ?? []).map((cmd) => ({ type: 'command', id: cmd, holdMs: 1200 })),
    { type: 'state', id: 'working:code', holdMs: 550 },
    { type: 'state', id: 'failed', holdMs: 550 },
    { type: 'command', id: 'wave', holdMs: 950 },
    { type: 'state', id: 'idle', holdMs: 400 },
  ];
  const tr = core.validateTransitionSmoothness(ch, seq);
  summary.transitionsChecked++;
  if (!tr.valid) {
    tr.errors.forEach((e) => errors.push(`[Transition] ${ch.id}: ${e}`));
  }
}

const args = process.argv.slice(2);
const errors = [];
const summary = {
  charactersChecked: 0,
  clipsChecked: 0,
  transitionsChecked: 0,
};

if (args.length === 0 || args.includes('--builtin')) {
  for (const clip of Object.values(core.UNIVERSAL_CLIPS)) {
    const res = core.validateMotionClipContinuity(clip);
    summary.clipsChecked++;
    if (!res.valid) {
      res.errors.forEach((e) => errors.push(`[Universal Clip] ${clip.id}: ${e}`));
    }
  }
  for (const pack of Object.values(core.BUILTIN_PACKS)) {
    for (const ch of Object.values(pack.characters)) {
      validateCharacter(ch, errors, summary);
    }
  }
} else {
  for (const targetPath of args) {
    const resolved = path.resolve(process.cwd(), targetPath);
    const parsed = JSON.parse(fs.readFileSync(resolved, 'utf8'));
    if (parsed.views && parsed.id) {
      validateCharacter(parsed, errors, summary);
    } else if (parsed.character && parsed.character.views) {
      validateCharacter(parsed.character, errors, summary);
    } else if (parsed.characters) {
      for (const ch of Object.values(parsed.characters)) {
        validateCharacter(ch, errors, summary);
      }
    } else if (parsed.keyframes && parsed.id) {
      const res = core.validateMotionClipContinuity(parsed);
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
