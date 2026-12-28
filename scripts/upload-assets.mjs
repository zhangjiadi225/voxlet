import { execFileSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { join } from 'node:path';
import release from '../packages/distribution/release.cjs';

const repo = 'zhangjiadi225/voxlet';

function gh(...args) {
  return execFileSync('gh', args, { encoding: 'utf8' }).trim();
}

// Never replace a file referenced by an already published npm manifest.
// A retry can complete a partial upload if every existing byte still matches.
export function publishReleaseAssets(dir, version) {
  const tag = 'v' + version;
  const head = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim();
  if (gh('api', `repos/${repo}/commits/${tag}`, '--jq', '.sha') !== head) {
    throw new Error(`Release tag ${tag} must point to ${head}`);
  }
  const assets = () => JSON.parse(gh('api', `repos/${repo}/releases/tags/${tag}`));
  const names = readdirSync(dir);
  const files = names.map(name => join(dir, name));
  const digests = new Map(names.map((name, i) => [name, 'sha256:' + release.sha256(files[i])]));
  function pending(info) {
    if (info.draft) throw new Error(`Publish the draft release ${tag} before publishing npm packages`);
    const remote = new Map(info.assets.map(a => [a.name, a.digest]));
    return names.filter(name => {
      if (!remote.has(name)) return true;
      if (remote.get(name) !== digests.get(name)) throw new Error('Conflicting release asset ' + name);
      return false;
    });
  }
  const id = gh('api', '--paginate', `repos/${repo}/releases`, '--jq',
    `.[] | select(.tag_name == ${JSON.stringify(tag)}) | .id`);
  if (id) {
    const missing = pending(assets());
    if (missing.length) gh('release', 'upload', tag, '-R', repo, ...missing.map(name => join(dir, name)));
  } else {
    gh('release', 'create', tag, '-R', repo, '--verify-tag', '--title', 'Voxlet ' + version,
      '--generate-notes', ...files);
  }
  if (pending(assets()).length) throw new Error('Release upload incomplete');
}
