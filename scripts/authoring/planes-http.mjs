#!/usr/bin/env node
// Optional local CLI adapter. Only the invoking environment selects the server.
// Requests carry actual PNG bytes, never local paths or credentials from a project.
import { readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

const [, , request, reply] = process.argv;
const dir = dirname(request);
const input = JSON.parse(await readFile(request, 'utf8'));
const endpoint = new URL(process.env.VOXLET_PLANES_URL);
if (endpoint.protocol !== 'https:' &&
    !(endpoint.protocol === 'http:' && ['localhost', '127.0.0.1', '[::1]'].includes(endpoint.hostname))) {
  throw Error('Use HTTPS or a local model server');
}
const encode = name => readFile(join(dir, name), 'base64');
input.source = await encode(input.source);
for (const part of input.parts ?? []) {
  part.mask = await encode(part.mask);
  if (part.image !== undefined) part.image = await encode(part.image);
}
for (const [id, name] of Object.entries(input.targets ?? {})) input.targets[id] = await encode(name);
const headers = { 'content-type': 'application/json' };
if (process.env.VOXLET_PLANES_TOKEN) headers.authorization = 'Bearer ' + process.env.VOXLET_PLANES_TOKEN;
const response = await fetch(endpoint, {
  method: 'POST', headers, body: JSON.stringify(input), redirect: 'error',
});
if (!response.ok) throw Error(input.stage + ' failed with HTTP ' + response.status);
const data = await response.json();
if (data.protocol !== input.protocol) throw Error('Wrong model protocol');
let n = 0;
async function save(png) {
  if (typeof png !== 'string' || !png.startsWith('iVBORw0KGgo')) throw Error('Expected a base64 PNG');
  const filename = input.stage + '-' + n++ + '.png';
  await writeFile(join(dir, filename), Buffer.from(png, 'base64'), { flag: 'wx' });
  return filename;
}
if (input.stage === 'segment') {
  for (const part of data.parts) part.mask = await save(part.mask);
  for (const [id, pixels] of Object.entries(data.targets ?? {})) data.targets[id] = await save(pixels);
} else {
  for (const [id, pixels] of Object.entries(data.fills)) data.fills[id] = await save(pixels);
}
await writeFile(reply, JSON.stringify(data), { flag: 'wx' });
