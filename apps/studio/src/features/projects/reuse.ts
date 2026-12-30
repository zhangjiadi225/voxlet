import type {
  VoxletCamera, VoxletInspectionMeta as Meta, VoxletStoryboardEvent as Cue, VoxletStoryboardSequence as Board,
} from '@voxlet/web';
import { ProjectProblem } from '../../shared/problem.ts';
import type { StudioProject } from './sources.ts';
import { framing, parseCamera, parseStoryboard, record } from '../../playback/index.ts';

type Subject = { actor: string; camera: VoxletCamera };

function rebind(from: Subject, to: Subject) {
  const scale = to.camera.ortho_height_voxels / from.camera.ortho_height_voxels;
  const oldFrame = framing(from.camera);
  const newFrame = framing(to.camera);
  return (item: Cue): Cue => {
    const { event } = item;
    if ('actor_id' in event && event.actor_id && event.actor_id === from.actor)
      return { ...item, event: { ...event, actor_id: to.actor } };
    if (event.kind === 'spawn_particle_burst' || event.kind === 'set_particle_emitter') {
      if (scale === 1 && from.camera.yaw_rad === to.camera.yaw_rad && from.camera.pitch_rad === to.camera.pitch_rad &&
          from.camera.target.every((value, i) => value === to.camera.target[i])) return item;
      return { ...item, event: {
        ...event, origin: newFrame.point(...oldFrame.project(event.origin)), speed: event.speed * scale,
        gravity: event.gravity * scale, size: event.size * scale,
      } };
    }
    return item;
  };
}

/** Rebind only the interval owned by this morph, preserving all user-edited timing and colors. */
export function changeDestination(board: Board, index: number, key: string, from: Meta | null, to: Meta): Board {
  const cue = board.events[index];
  if (cue?.event.kind !== 'cross_form_morph') throw Error('Select a morph');
  const events = board.events.slice();
  events[index] = { ...cue, event: { ...cue.event, target_bundle_path: key } };
  if (from?.camera && to.camera) {
    const move = rebind({ actor: from.actorId, camera: from.camera }, { actor: to.actorId, camera: to.camera });
    for (let i = index + 1; i < events.length && events[i].event.kind !== 'cross_form_morph'; i++)
      events[i] = move(events[i]);
  }
  return { ...board, events };
}

/** A gallery cut and its named animation belong to the original cast. When
 * applying the effect to a different subject, express every light in the
 * opening frame so reuseBoard can place all shots in one destination view. */
export function galleryEffects(work: StudioProject, cameras: Map<number, VoxletCamera>): Board {
  const events: Cue[] = [];
  for (const [i, cue] of work.board.events.entries()) {
    const { kind } = cue.event;
    if (kind === 'play_actor_particles') events.push(cue);
    if (kind === 'spawn_particle_burst' || kind === 'set_particle_emitter') {
      const camera = cameras.get(i);
      if (!camera) throw Error('Missing particle camera');
      events.push(rebind({ actor: work.scene.actor, camera }, work.scene)(cue));
    }
  }
  return { ...work.board, events };
}

/** Copy only the performance. Preserve the active subject, framing and initial state. */
export function reuseBoard(work: StudioProject, current: StudioProject, placement?: Subject & { id: string }): Board {
  if (!work.board.events.length) throw new ProjectProblem('No cues in this project', '该作品尚未添加分镜。');
  const move = rebind(work.scene, placement ?? current.scene);
  let onPrimary = true;
  const events = work.board.events.map(item => {
    const { event } = item;
    if (event.kind === 'cross_form_morph') {
      onPrimary = event.target_bundle_path === work.primary.id;
      return onPrimary ? { ...item, event: { ...event, target_bundle_path: placement?.id ?? current.primary.id } } : item;
    }
    // A morph brings its own destination, with its own actor IDs and coordinate system.
    return onPrimary ? move(item) : item;
  });
  return parseStoryboard({
    ...work.board, events, aspect: current.board.aspect, transparent_bg: current.board.transparent_bg,
  });
}

export const PARTICLE_EFFECT = 'voxlet-particle-effect';

/** Extract editable cues in [start, end). Carry the active emitter setting,
 * never an invisible snapshot of particles born before the cut. */
export function particleSegment(board: Board, cameras: Map<number, VoxletCamera>, start: number, end: number) {
  if (!Number.isInteger(start) || !Number.isInteger(end) || start < 0 || end > board.duration_ms || end <= start)
    throw new ProjectProblem('Choose a valid effect range.', '请选择有效的粒子片段起止时间。');
  const events: Cue[] = [];
  let camera: VoxletCamera | undefined;
  let active = -1;
  let shotChanged = false;
  const add = (index: number, time: number) => {
    const source = cameras.get(index);
    if (!source) throw Error('Missing particle camera');
    if (shotChanged) throw new ProjectProblem(
      'Choose a range within one shot.', '所选粒子跨越变形或机位切换，请截取同一镜头内的部分。');
    camera ??= source;
    events.push({ time_ms: time, event: board.events[index].event });
  };
  for (const [index, { event, time_ms }] of board.events.entries()) {
    if (time_ms >= end) break;
    if (event.kind === 'cross_form_morph' || event.kind === 'camera_preset') {
      if (events.length || active >= 0) shotChanged = true;
      if (event.kind === 'cross_form_morph') active = -1;
      if (!events.length && active < 0) shotChanged = false;
      continue;
    }
    if (event.kind !== 'set_particle_emitter' && event.kind !== 'spawn_particle_burst') continue;
    if (time_ms >= start) {
      if (!events.length && active >= 0 && !(time_ms === start && event.kind === 'set_particle_emitter')) add(active, 0);
      if (event.kind === 'spawn_particle_burst' || event.enabled || active >= 0) add(index, time_ms - start);
    }
    if (event.kind === 'set_particle_emitter') active = event.enabled ? index : -1;
  }
  if (!events.length && active >= 0) add(active, 0);
  if (active >= 0) {
    const emitter = board.events[active].event;
    if (emitter.kind === 'set_particle_emitter') {
      events.push({ time_ms: end - start - 1, event: { ...emitter, enabled: false } });
    }
  }
  if (!camera || !events.some(({ event }) => event.kind === 'spawn_particle_burst' ||
      (event.kind === 'set_particle_emitter' && event.enabled))) throw new ProjectProblem(
    'No particles start in this range.', '此时间段内没有瞬发粒子或运行中的发射器。');
  // Do not include the original work's title, actor, asset paths or other tracks.
  const cues = parseStoryboard({ ...board, id: 'particles', title: 'Particles', duration_ms: end - start, events });
  return { ...cues, kind: PARTICLE_EFFECT, version: 1, camera };
}

export function reuseParticleEffect(input: unknown, current: Board, camera?: VoxletCamera) {
  const raw = record(input, 'effect');
  if (raw.kind !== PARTICLE_EFFECT || raw.version !== 1)
    throw new ProjectProblem('Choose a Voxlet particle effect.', '请选择 Voxlet 导出的粒子效果文件。');
  if (!camera) throw new ProjectProblem('Wait for the camera to load.', '请等待当前素材的机位加载完毕。');
  const source = parseCamera(raw.camera);
  const board = parseStoryboard(raw);
  let active = false;
  let visible = false;
  for (const { event } of board.events) {
    if (event.kind === 'set_particle_emitter') active = event.enabled;
    else if (event.kind !== 'spawn_particle_burst') throw Error('Unexpected particle effect cue');
    if (event.kind === 'spawn_particle_burst' || active) visible = true;
  }
  if (!visible || active) throw Error('Incomplete particle effect');
  const move = rebind({ actor: '', camera: source }, { actor: '', camera });
  return parseStoryboard({
    ...board, id: 'particles', title: 'Particles', events: board.events.map(move),
    aspect: current.aspect, transparent_bg: current.transparent_bg,
  });
}
