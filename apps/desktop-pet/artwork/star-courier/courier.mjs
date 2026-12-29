import { uniform } from './uniform.mjs';
import { portrait } from './portrait.mjs';
import { dragon } from './dragon.mjs';
import { save } from './glb.mjs';
import { pose } from './performance.mjs';
import { duration, cues, fps, stage } from './beats.mjs';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';

const destination = process.argv[2];
if (!destination) throw Error('Specify an existing folder for the review model.');
uniform();
portrait();
dragon();
const times = Array.from({ length: duration * fps + 1 }, (_, i) => i / fps);
save(join(destination, 'courier.glb'), times.map(pose), fps, cues);
writeFileSync(
  join(destination, 'travel.json'),
  JSON.stringify({ cues, fps, duration, positions: times.map(stage) })
);
