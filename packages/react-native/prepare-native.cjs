// Build-time only. Metro never imports this file from the application.
const { existsSync } = require('node:fs');
const { join } = require('node:path');
const pkg = require('./package.json');

function prepare(platform, abi) {
  if (platform !== 'ios' && platform !== 'android') throw new Error('Invalid Voxlet platform');
  const suffix = pkg.name.endsWith('-player') ? '-player' : '';
  if (pkg.private) {
    // Only the unpublished source workspace may consume cargo xtask outputs.
    const dir = join(__dirname, '../../target/native-' + platform + suffix);
    const required = platform === 'ios' ? 'VoxletKit.xcframework/Info.plist'
      : 'jniLibs/' + abi + '/libvoxlet_ffi.so';
    if (!existsSync(join(dir, required))) throw new Error('Run cargo xtask package-' + platform);
    return dir;
  }
  const arch = platform === 'android' ? '-' + abi : '';
  return require('./release.cjs').acquire(pkg, 'voxlet-' + platform + suffix + arch + '.tar.xz');
}

if (require.main === module) {
  process.stdout.write(prepare(process.argv[2], process.argv[3]));
}
module.exports = prepare;
