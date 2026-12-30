// Build a silent pair from Studio's own butterfly. The first file is the
// animated scene, the second is a fresh GPU reconstruction of that exact MP4.
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const studio = fileURLToPath(new URL('..', import.meta.url));
const cli = resolve(process.env.VOXLET_BIN || join(studio, '../../target/debug/voxlet'));
const scene = join(studio, 'public/playground/featured-particle.vxc');
const dest = resolve(process.env.VOXLET_VIDEO_SHOWCASE_DIR || join(studio, 'public/video-showcase'));
const media = { sourceUrl: 'eclipse.mp4', particleUrl: 'eclipse-dense.mp4', thumbnail: 'eclipse.png' };
const width = 960, height = 540, fps = 25;
// Three complete 1,640 ms wing beats. Start the eclipse after the first
// downstroke and finish it before the last glide across the loop boundary.
const board = {
  id: 'eclipse', title: 'Eclipse', aspect: 'custom', transparent_bg: true, fps, duration_ms: 4920,
  events: [
    { time_ms: 0, event: { kind: 'play_clip', actor_id: 'subject', clip_id: 'flight' } },
    { time_ms: 800, event: { kind: 'play_actor_particles', actor_id: 'subject', motion: 'eclipse', duration_ms: 3520 } },
  ],
};
const frames = board.duration_ms * fps / 1000;

export function checkClock({ streams, frames: samples }) {
  const [video] = streams;
  if (streams.length !== 1 || video.codec_type !== 'video' || video.width !== width ||
      video.height !== height || samples.length !== frames || Number(video.duration) !== board.duration_ms / 1000 ||
      samples.some(({ pts_time }, i) => Number(pts_time) !== i / fps)) {
    throw Error('The eclipse tracks must have the same dimensions and frame times, with no audio');
  }
}

export function measureComparison(render, quality) {
  // Reject an accidental source-reference pass even if its image looks exact.
  const counts = Object.fromEntries(Array.from(render.matchAll(/\b([a-z_]+)=(\d+)/g),
    ([, key, count]) => [key, Number(count)]));
  const particlesPerFrame = counts.particles / frames;
  if (counts.aligned_dense !== frames || counts.source_ref !== 0 || particlesPerFrame !== width * height)
    throw Error('Missing full-resolution GPU particle samples');
  const ssim = Number(quality.match(/SSIM .*?All:([0-9.]+)/)?.[1]);
  const psnrDb = Number(quality.match(/PSNR .*?average:([0-9.]+)/)?.[1]);
  if (!Number.isFinite(psnrDb) || !Number.isFinite(ssim)) throw Error('Missing video comparison metrics');
  return { particlesPerFrame, ssim, psnrDb };
}

function generate(work) {
  const run = (...args) => execFileSync(cli, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] });
  const script = join(work, 'score.json');
  const project = join(work, 'eclipse.vxvideo');
  const master = join(work, 'wings.mov');
  const original = join(work, media.sourceUrl);
  const particle = join(work, media.particleUrl);
  writeFileSync(script, JSON.stringify(board));
  run('check', scene);
  run('render-video', scene, '--out', master, '--storyboard', script, '--clock', 'exact',
    '--width', String(width), '--height', String(height), '--upscale', '1');
  // Particle wings cover about one third of the solid surface per pixel.
  // Ease into that exposure before frame 21 and out after frame 107.
  execFileSync('ffmpeg', ['-nostdin', '-v', 'error', '-i', master, '-vf',
    "format=yuv420p,fade=t=out:s=15:n=8:enable='lte(n,20)',fade=t=in:s=105:n=9:enable='gte(n,108)'",
    '-an', '-c:v', 'libx264', '-crf', '17', '-movflags', '+faststart', original]);
  run('video', 'open', original, '--out', project);
  const render = run('video', 'render', project, '--out', particle, '--dense-particles');
  for (const file of [original, particle]) {
    const meta = execFileSync('ffprobe', ['-v', 'error', '-show_entries',
      'stream=codec_type,width,height,duration:frame=pts_time', '-of', 'json', file]);
    checkClock(JSON.parse(meta));
  }
  // Compare decoded video files, including both encoding passes.
  const quality = spawnSync('ffmpeg', ['-nostdin', '-hide_banner', '-i', original, '-i', particle,
    '-filter_complex', '[0:v]split[a][b];[1:v]split[c][d];[a][c]psnr;[b][d]ssim', '-f', 'null', '-'],
    { encoding: 'utf8' });
  if (quality.status !== 0) throw quality.error ?? Error(quality.stderr);
  execFileSync('ffmpeg', ['-v', 'error', '-ss', '2.4', '-i', original, '-frames:v', '1',
    '-vf', 'scale=480:-2:flags=lanczos', join(work, media.thumbnail)]);
  return {
    id: board.id, label: 'Eclipse · 日蚀', notice: 'MIT · Voxlet Studio', specBadge: fps + ' FPS', ...media,
    fps, resolution: `${width}×${height}`, ...measureComparison(render, quality.stderr),
  };
}

function prepare() {
  const manifest = join(dest, 'manifest.json');
  const prior = existsSync(manifest) && JSON.parse(readFileSync(manifest, 'utf8'));
  // Keep custom catalogues intact. Only refresh the pair created here.
  if (prior && prior.items.length &&
      (!prior.eclipseBuild || prior.items.length !== 1 || prior.items[0].id !== board.id)) return;
  const eclipseBuild = createHash('sha256').update(readFileSync(scene)).update(readFileSync(new URL(import.meta.url)))
    .update(String(statSync(cli).mtimeMs)).digest('hex');
  const files = Object.values(media);
  if (prior?.eclipseBuild === eclipseBuild && prior.items.length &&
      files.every(name => statSync(join(dest, name), { throwIfNoEntry: false })?.size)) return;
  mkdirSync(dest, { recursive: true });
  const work = mkdtempSync(join(dest, '.eclipse-'));
  try {
    const item = generate(work);
    writeFileSync(join(work, 'manifest.json'), JSON.stringify({ items: [item], eclipseBuild }, null, 2) + '\n');
    // Publish the manifest last, after both tracks have passed the checks.
    for (const file of [...files, 'manifest.json']) renameSync(join(work, file), join(dest, file));
    console.log('Checked video pair', item.label, item.resolution, item.particlesPerFrame, 'particles/frame');
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) prepare();
