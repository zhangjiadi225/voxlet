// Prepare a blind assignment without a checkout, chat transcript or previous logs.
import fs from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { sha256, treeHash } from '../../../packages/distribution/release.cjs';
import { tasks, stages } from './cases.mjs';

const [cli, parent, name, phase, handoff] = process.argv.slice(2);
if (!cli || !parent || !Object.hasOwn(tasks, name) || !Object.hasOwn(stages, phase) ||
    (phase === 'create' ? handoff : !handoff)) {
  throw Error('Usage: node prepare.mjs CLI OUT CASE create|edit|extend [previous delivery directory]');
}
const root = fileURLToPath(new URL('../../../', import.meta.url));
if (handoff && (!fs.lstatSync(handoff).isDirectory() || fs.existsSync(join(handoff, '.meter')))) {
  throw Error('Pass only the previous delivery directory, never the whole workspace');
}
fs.mkdirSync(parent, { recursive: true });
const folder = fs.mkdtempSync(resolve(parent, name + '-' + phase + '-'));
const meter = join(folder, '.meter');
fs.mkdirSync(meter);
const binary = join(meter, process.platform === 'win32' ? 'voxlet.exe' : 'voxlet');
fs.copyFileSync(cli, binary);
const budget = stages[phase];
fs.copyFileSync(new URL('meter.mjs', import.meta.url), join(folder, 'voxlet.mjs'));
for (const file of ['docs/AUTHORING.md', 'docs/MOTION.md', 'docs/MOTION_LINKS.md',
  'skills/voxlet-craft', 'skills/voxlet-motion', 'skills/voxlet-visual-qa',
  'examples/authoring/airmail/entity.json', 'examples/authoring/inspector/entity.json',
  'examples/authoring/inspector/checks.json', 'examples/authoring/inspector/check-wrist.json',
  'examples/authoring/inspector/duet-front.json', 'examples/authoring/inspector/duet-solid.json',
  'examples/authoring/inspector/inspect-front.json', 'examples/authoring/inspector/inspect-solid.json']) {
  fs.cpSync(join(root, file), join(folder, file), { recursive: true });
}
if (handoff) {
  fs.cpSync(handoff, join(folder, 'previous'), {
    recursive: true,
    filter: file => {
      const stat = fs.lstatSync(file);
      if (!stat.isFile() && !stat.isDirectory()) throw Error('No links or special files in a handoff');
      return true;
    },
  });
}
fs.mkdirSync(join(folder, 'delivery'));
const brief = [
  tasks[name][budget.index],
  handoff ? '只从 previous/ 接手这份作品。保持该目录不变。' : '从零创作，公开样例仅供了解格式。',
  '交付到 delivery/，包括可独立重建的 Voxlet v5 源稿、实际播放场景、检查与关键画面，以及简短的接手说明。只做候选，不批准发布。',
  '可以写创作脚本。使用本目录公开文档和示例。所有 Voxlet 命令都用 node voxlet.mjs 调用，每次运行计一次，含帮助和失败。只用本地命令行，不用批处理或工具服务器。',
  '只读写本目录，勿访问 .meter、其他工作区或网络，不安装依赖，不启用子智能体。禁止改计量文件。未完成或未审图请如实说明。',
  '预算 ' + budget.calls + ' 次 Voxlet 调用、' + budget.seconds + ' 秒，超限即停。',
].join('\n');
fs.writeFileSync(join(folder, 'brief.txt'), brief + '\n');
fs.writeFileSync(join(meter, 'budget.json'), JSON.stringify({
  name, phase, calls: budget.calls, seconds: budget.seconds,
  binarySha256: sha256(binary), briefSha256: sha256(join(folder, 'brief.txt')),
  guidesSha256: treeHash(join(folder, 'skills')), docsSha256: treeHash(join(folder, 'docs')),
  examplesSha256: treeHash(join(folder, 'examples')),
  previousSha256: handoff ? treeHash(join(folder, 'previous')) : null,
}));
console.log(folder);
