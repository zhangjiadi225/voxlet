// A development host for the example. Only explicitly listed build products
// and sample inputs are served. There is no command endpoint or file upload.
import { createServer } from 'node:http';
import { readFile, access } from 'node:fs/promises';
import { extname } from 'node:path';
import { buildReader, readCards } from '../../../../examples/packs/shanhai-dex/cards.mjs';

const root = new URL('../../../../', import.meta.url);
const files = new Map();
for (const item of ['index.html', 'screen.css', 'main.mjs', 'relay.mjs', 'setup.mjs']) {
  files.set('/' + item, new URL(item, import.meta.url));
}
files.set('/', files.get('/index.html'));
// Check the runtime graph as well as its entry points. A stale dist/ can
// contain index.js without any of the newer controller or effect modules.
const required = {
  web: [
    'runtime', 'bundle', 'wasmLoader', 'authoring', 'frame', 'gestures', 'control', 'turnTools', 'effects',
    'recording/index', 'recording/session', 'recording/edits', 'recording/inputs', 'recording/format',
    'recording/replay', 'recording/clock', 'recording/storyboard',
  ],
  protocol: ['index', 'tools', 'control', 'effects', 'livePicking', 'authoring', 'authoringSession'],
};
const missing = [];
for (const [pkg, modules] of Object.entries(required)) {
  const path = 'packages/' + pkg + '/dist/';
  const dir = new URL(path, root);
  for (const module of modules) {
    const name = module + '.js';
    files.set('/' + pkg + '/' + name, new URL(name, dir));
  }
}
for (const name of ['voxlet_ffi.js', 'voxlet_ffi_bg.wasm']) {
  files.set('/wasm/' + name, new URL('target/wasm-compiler/' + name, root));
}
await Promise.all([...new Set(files.values())].map(async url => {
  try {
    await access(url);
  } catch (err) {
    if (err.code !== 'ENOENT') throw err;
    missing.push(url.pathname.slice(root.pathname.length));
  }
}));
if (missing.length) {
  console.error([
    'Voxlet 双席接力启动失败，缺少以下开发产物或示例文件',
    ...missing.sort().map(path => '  ' + path),
    '请按 docs/AGENT_RUNTIME.md 准备网页包和带编译器的 WebAssembly 开发产物后重试。',
  ].join('\n'));
  process.exit(1);
}
// Expose only the four source cells that compileRelay needs. Keep the
// decoded drawings in memory so there is no public artwork directory.
buildReader();
const { pack, images } = readCards('jiuwei');
const idle = new Map(pack.cards[0].frames.slice(0, 4).map(name => ['/' + name, images.get(name)]));
const types = {
  '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm',
  '.html': 'text/html; charset=utf-8', '.css': 'text/css', '.png': 'image/png',
};

createServer(async (req, res) => {
  const file = files.get(req.url);
  const frame = idle.get(req.url);
  if (req.method !== 'GET' || (!file && !frame)) return res.writeHead(404).end();
  try {
    const data = frame ?? await readFile(file);
    res.writeHead(200, { 'Content-Type': types[extname(file?.pathname ?? req.url)], 'Cache-Control': 'no-store' });
    res.end(data);
  } catch {
    res.writeHead(500).end('File not available');
  }
}).listen(4174, '127.0.0.1', () => console.log('Voxlet    http://127.0.0.1:4174/'));
