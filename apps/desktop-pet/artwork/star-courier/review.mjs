// Assemble a self-contained review document. Nothing is loaded remotely,
// and no app or engine dependency is added to the desktop distribution.
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
const dir = process.argv[2],
  three = process.argv[3];
const get = (file) => readFileSync(join(three, file), 'utf8');
function moduleUrl(file) {
  const source = get(file)
    .replaceAll("'./three.core.js'", "'three-core'")
    .replaceAll("'../utils/BufferGeometryUtils.js'", "'geometry-utils'")
    .replaceAll("'../utils/SkeletonUtils.js'", "'skeleton-utils'");
  return 'data:text/javascript;base64,' + Buffer.from(source).toString('base64');
}
const imports = {
  'three-core': moduleUrl('build/three.core.js'),
  three: moduleUrl('build/three.module.js'),
  'geometry-utils': moduleUrl('examples/jsm/utils/BufferGeometryUtils.js'),
  'skeleton-utils': moduleUrl('examples/jsm/utils/SkeletonUtils.js'),
  'courier-loader': moduleUrl('examples/jsm/loaders/GLTFLoader.js'),
};
const page = readFileSync(new URL('viewer.html', import.meta.url), 'utf8')
  .replace('IMPORTS', JSON.stringify({ imports }))
  .replace('TRAVEL_DATA', readFileSync(join(dir, 'travel.json'), 'utf8'))
  .replace('COURIER_DATA', readFileSync(join(dir, 'courier.glb')).toString('base64'));
writeFileSync(join(dir, 'Starbridge.html'), page + '\n<!-- Three.js\n' + get('LICENSE') + '\n-->');
