import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { isDeepStrictEqual, parseArgs } from 'node:util';
import { clients, detected, planAgent } from './agents.mjs';
import { pkg, releasePayload } from './resolve-binary.mjs';

function npm(...args) {
  const options = { encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] };
  if (process.platform !== 'win32') return execFileSync('npm', args, options).trim();
  // Use npm's Node entry point on Windows, without passing any paths to a shell.
  const npmCli = process.env.npm_execpath?.endsWith('npm-cli.js') ? process.env.npm_execpath :
    join(process.execPath, '..', 'node_modules', 'npm', 'bin', 'npm-cli.js');
  return execFileSync(process.execPath, [npmCli, ...args], options).trim();
}

function main(operation, args) {
  const { values: { agent } } = parseArgs({ args, options: { agent: { type: 'string' } } });
  if (!['setup', 'update', 'uninstall'].includes(operation) || (operation === 'uninstall' && agent)) {
    throw new Error('Expected setup or update [--agent codex|claude-code|cursor], or uninstall');
  }
  const home = homedir();
  const all = clients(home, process.env);
  const targets = Object.entries(all).filter(([name, client]) =>
    agent ? name === agent : operation === 'uninstall' || detected(client));
  if (!targets.length) throw new Error('Choose a client with --agent codex, --agent claude-code or --agent cursor.');

  const global = join(npm('root', '--global'), '@voxlet', 'cli');
  const entry = join(global, 'bin', 'voxlet.mjs');
  const store = join(home, '.voxlet');
  if (operation === 'update') {
    // Let the new release install its own verified binaries and skills.
    npm('install', '--global', '--ignore-scripts', '@voxlet/cli@latest');
    execFileSync(process.execPath, [entry, 'setup', ...args], { stdio: 'inherit' });
    return;
  }

  const source = operation === 'setup' ? join(releasePayload('voxlet-skills.tar.gz', { store }), 'skills') : undefined;
  const plans = targets.map(([, client]) => planAgent(client, { entry, source, store }));
  if (operation === 'uninstall') {
    for (const apply of plans) apply();
    npm('uninstall', '--global', '--ignore-scripts', '@voxlet/cli');
    console.log('Removed managed integrations and global Voxlet CLI. Cached downloads were retained.');
    return;
  }

  // npx may delete its temporary executable after exit. MCP always starts the
  // persistent launcher through an absolute node path, without shell lookup.
  function installed() {
    if (!existsSync(entry)) return false;
    const meta = JSON.parse(readFileSync(join(global, 'package.json'), 'utf8'));
    return meta.version === pkg.version && isDeepStrictEqual(meta.voxletAssets, pkg.voxletAssets);
  }
  if (!installed()) npm('install', '--global', '--ignore-scripts', '--prefer-offline', '@voxlet/cli@' + pkg.version);
  if (!installed()) throw new Error('Could not verify the global Voxlet launcher at ' + entry);
  execFileSync(process.execPath, [entry, 'mcp', '--help'], { stdio: 'ignore' });
  for (const apply of plans) apply();
  console.log(`Voxlet ${pkg.version} installed. Restart the selected clients to pick up new tools.`);
}

try {
  main(process.argv[2], process.argv.slice(3));
} catch (err) {
  console.error('[voxlet] ' + err.message);
  process.exitCode = 1;
}
