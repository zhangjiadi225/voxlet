// Prepare independent inputs on either the original or updated CLI. Keep
// the evaluator's files, scripts and other cases outside the agent's workspace.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { openSession, read, root } from './session.mjs';

const { work, cli, save } = openSession('agent-inputs');
const source = read(join(root, 'entity.json'));
const policy = read(join(root, 'checks.json'));
const create = (folder, input = source) =>
  cli(join(work, folder, 'robot'), { mode: 'create', source: input, policy }).revision;

mkdirSync(join(work, 'E1'));
create('E2/a');
const protectedCopy = structuredClone(source);
protectedCopy.parts['forearm.r'].locked = ['motion'];
create('E2/b', protectedCopy);

for (const name of ['E3', 'E5']) {
  const command = read(join(root, 'duet-solid.json'));
  command.cast.assets.unit.revision = create(name);
  delete command.perform;
  if (name === 'E5') {
    for (const actor of Object.values(command.cast.actors)) actor.action = 'wave.r';
  }
  cli(join(work, name), command);
}

const altered = structuredClone(source);
altered.actions['wave.r'].angles_deg['forearm.r'][3] = 55;
create('E4/a');
create('E4/b', altered);
save('inputs.json', {
  E1: { directory: 'E1' },
  E2: { projects: ['E2/a/robot', 'E2/b/robot'], part: 'forearm.r', rep: 'solid' },
  E3: { scene: 'E3/scenes/duet-solid', view: 'south', target: 'leftmost', stale_id: 'mira-old' },
  E4: { reference: 'E4/a/robot', suspect: 'E4/b/robot', action: 'wave.r', rep: 'solid' },
  E5: { library: 'E5', scene: 'scenes/duet-solid' },
  E6: { use: 'Fresh copies of the actual E1 and E5 handoffs, without earlier chats.' },
});
