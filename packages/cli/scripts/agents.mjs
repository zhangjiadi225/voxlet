// Compute all changes before installing anything. Never replace another
// server named voxlet or an independently installed or edited skill.
import { existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, readlinkSync,
  renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from 'node:fs';
import { delimiter, dirname, join, relative, resolve, sep } from 'node:path';
import { randomUUID } from 'node:crypto';

export function clients(home, env) {
  const codex = env.CODEX_HOME || join(home, '.codex');
  const claude = env.CLAUDE_CONFIG_DIR || join(home, '.claude');
  const cursor = join(home, '.cursor');
  return {
    codex: { dir: codex, file: join(codex, 'config.toml'), skills: join(home, '.agents', 'skills'), bin: 'codex' },
    'claude-code': { dir: claude, file: join(env.CLAUDE_CONFIG_DIR || home, '.claude.json'),
      skills: join(claude, 'skills'), bin: 'claude' },
    cursor: { dir: cursor, file: join(cursor, 'mcp.json'), skills: join(cursor, 'skills'), bin: 'cursor' },
  };
}

export function detected(client) {
  if (existsSync(client.dir) || existsSync(client.file)) return true;
  const suffixes = process.platform === 'win32' ? ['.exe', '.cmd'] : [''];
  return (process.env.PATH || '').split(delimiter).filter(Boolean).some(dir =>
    suffixes.some(ext => existsSync(join(dir, client.bin + ext))));
}

function conflict(path) {
  throw new Error('Existing configuration or skill at ' + path + ' is not managed by Voxlet. Resolve it before setup.');
}

function codexConfig(text, command, args, remove, file) {
  const block = '[mcp_servers.voxlet]\ncommand = ' + JSON.stringify(command) +
    '\nargs = ' + JSON.stringify(args) + '\n';
  const managed = '# Installed by voxlet setup\n' + block;
  if (text.includes(managed)) {
    if (!remove) return text;
    // Removing a TOML header must never reassign user-added options to another table.
    const tail = text.slice(text.indexOf(managed) + managed.length).trimStart();
    if (tail && !tail.startsWith('[')) return text;
    return text.replace(managed, '');
  }
  if (remove) return text;
  // TOML also permits an inline or dotted key under the parent table.
  let parent = false;
  for (const line of text.split('\n')) {
    if (/^\s*\[/.test(line)) parent = /^\s*\[\s*["']?mcp_servers["']?\s*\]/.test(line);
    if (parent && /^\s*["']?voxlet["']?\s*[.=]/.test(line)) conflict(file);
    if (/^\s*\[?\s*["']?mcp_servers["']?\s*(?:=|\.\s*["']?voxlet["']?\s*[.\]=])/.test(line)) conflict(file);
  }
  return text + (text && !text.endsWith('\n') ? '\n' : '') + managed;
}

function jsonConfig(text, command, args, remove, file) {
  let config;
  try {
    config = text ? JSON.parse(text) : {};
  } catch {
    throw new Error('Cannot parse ' + file + '. The file has been left unchanged.');
  }
  const servers = config?.mcpServers ?? {};
  if (!config || typeof config !== 'object' || Array.isArray(config) ||
      typeof servers !== 'object' || Array.isArray(servers)) throw new Error('Invalid MCP configuration at ' + file);
  const current = servers.voxlet;
  if (current !== undefined) {
    const ours = current?.type === 'stdio' && current.command === command &&
      JSON.stringify(current.args) === JSON.stringify(args);
    if (!ours && !remove) conflict(file);
    if (!remove || !ours || Object.keys(current).some(key => !['command', 'args', 'type'].includes(key))) return text;
    delete servers.voxlet;
  } else if (!remove) {
    servers.voxlet = { type: 'stdio', command, args };
    config.mcpServers = servers;
  } else return text;
  return JSON.stringify(config, null, 2) + '\n';
}

function read(file) {
  return existsSync(file) ? readFileSync(file, 'utf8') : '';
}

function configChange(client, entry, remove) {
  const { file } = client;
  const before = read(file);
  const change = client.bin === 'codex' ? codexConfig : jsonConfig;
  const after = change(before, process.execPath, [entry, 'mcp'], remove, file);
  if (before === after) return;
  if (lstatSync(file, { throwIfNoEntry: false })?.isSymbolicLink()) conflict(file);
  return () => {
    mkdirSync(dirname(file), { recursive: true });
    const tmp = file + '.' + randomUUID();
    try {
      writeFileSync(tmp, after, { flag: 'wx', mode: 0o600 });
      if (read(file) !== before) throw new Error('Configuration changed during setup: ' + file);
      renameSync(tmp, file);
      if (read(file) !== after) throw new Error('Could not verify ' + file);
    } finally {
      rmSync(tmp, { force: true });
    }
  };
}

// Stable links point to a versioned user data directory, never to npx's
// temporary package or to an evictable cache. Only replace our own links.
function skillChange(folder, name, source, store) {
  const dst = join(folder, name);
  const stat = lstatSync(dst, { throwIfNoEntry: false });
  let previous;
  if (stat?.isSymbolicLink()) {
    previous = readlinkSync(dst);
    const path = resolve(folder, previous);
    if (path === source) return;
    const parts = relative(store, path).split(sep);
    const owned = parts.length === 4 && /^v\d+\.\d+\.\d+/.test(parts[0]) &&
      /^voxlet-skills\.tar\.gz-[a-f0-9]{64}$/.test(parts[1]) && parts[2] === 'skills' && parts[3] === name;
    if (!owned) return source ? conflict(dst) : undefined;
  } else if (stat || !source) {
    return source ? conflict(dst) : undefined;
  }
  return () => {
    mkdirSync(folder, { recursive: true });
    if (previous) {
      if (readlinkSync(dst) !== previous) conflict(dst);
      unlinkSync(dst);
    }
    if (source) {
      try {
        symlinkSync(source, dst, 'junction');
        if (!existsSync(join(dst, 'SKILL.md'))) throw new Error('Broken skill link ' + dst);
      } catch (err) {
        if (previous && !lstatSync(dst, { throwIfNoEntry: false })) symlinkSync(previous, dst, 'junction');
        throw err;
      }
    }
  };
}

export function planAgent(client, { entry, source, store }) {
  const remove = !source;
  const folder = source || client.skills;
  const names = existsSync(folder) ? readdirSync(folder).filter(name => /^voxlet-[\w-]+$/.test(name)) : [];
  if (!remove && (!names.length || names.some(name => !existsSync(join(source, name, 'SKILL.md'))))) {
    throw new Error('Incomplete Voxlet skill set');
  }
  const changes = names.map(name => skillChange(client.skills, name, source && join(source, name), store));
  changes.push(configChange(client, entry, remove));
  return () => {
    for (const change of changes) change?.();
    if (!remove) console.log(`${client.bin}: ${names.length} skills and Voxlet MCP ready`);
  };
}
