// Scan the tracked tree, including the contents of the three archive formats.
// Dynamic image encoders and protocol checks for short prefixes are allowed.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { brotliDecompressSync } from 'node:zlib';

const image = /\.(?:a?png|webp|jpe?g|gif|avif|bmp|ico|icns|svgz?|tiff?|heic)$/i;
const binary = /\x89PNG\r\n\x1a\n\0\0\0\rIHDR|GIF8[79]a.{4}|RIFF.{4}WEBPVP8[ XL]|\xff\xd8\xff[\xe0\xe1]\x00.(?:Exif|JFIF)/s;
const embedded = /data:image\/svg\+xml(?:;utf8)?,|(?:iVBORw0KGgo|R0lGOD[lh]|UklGR.{6}XRUJQ|\/9j\/4[QA]|data:image\/[-+.\w]+;base64,)[A-Za-z0-9+/]{18}/;

function inspect(path, bytes) {
  const data = bytes.toString('latin1');
  if (image.test(path) || binary.test(data) || embedded.test(data)) {
    console.error('Keep original artwork local and commit reusable Voxlet data:', path);
    process.exitCode = 1;
  }
}

function archive(path, tool, list, extract) {
  const names = execFileSync(tool, [list, path], { encoding: 'utf8' }).trimEnd().split('\n');
  for (const name of names) {
    if (tool === 'tar' && !/^featured-[a-z0-9-]+\.vxc$/.test(name)) {
      throw Error('Unexpected featured scene: ' + name);
    }
    if (image.test(name)) throw Error('Archived artwork: ' + path + '/' + name);
  }
  // Pipe members to stdout without unpacking files into the checkout.
  inspect(path, execFileSync(tool, [extract, path], { maxBuffer: 256 * 1024 * 1024 }));
}

const paths = execFileSync('git', ['ls-files', '-z'], { encoding: 'utf8' }).split('\0').filter(Boolean);
for (const path of paths) {
  if (path.endsWith('.zip')) archive(path, 'unzip', '-Z1', '-p');
  else if (path.endsWith('.tar.xz')) archive(path, 'tar', '-tf', '-xOf');
  else if (path.endsWith('.br')) inspect(path.slice(0, -3), brotliDecompressSync(readFileSync(path)));
  else inspect(path, readFileSync(path));
}
console.log('Inspected', paths.length, 'tracked files including archive contents.');
