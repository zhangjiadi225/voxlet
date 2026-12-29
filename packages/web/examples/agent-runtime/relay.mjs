import {
  authorEntity, beginVoxletTurn, createVoxletController, createVoxletTurnTools,
  loadBundledVoxletWasm, recordVoxletSession, replayVoxletSession, sendEffectCommand, stepObserved, voxletSessionSourceId,
} from '@voxlet/web/runtime';
import { ARRIVE, RELAY_ACTORS, RELAY_PREFIX, RELEASE, TURN, relaySetup } from './setup.mjs';

export const PERIOD = 1600;
const COLORS = [0x52deff, 0xffba61];

// The MIT pack names four idle frames. Read the original pixels exactly once.
// This canvas only assembles the input sheet. The scene itself is drawn by Voxlet.
async function buildSource(module) {
  const sheet = document.createElement('canvas');
  let ctx;
  for (let i = 0; i < 4; i++) {
    const response = await fetch('./cards/shanhai_jiuwei_f0' + i + '.png');
    if (!response.ok) throw new Error('Missing Jiuwei frame ' + i);
    const image = await createImageBitmap(await response.blob());
    try {
      if (i === 0) {
        sheet.width = 4 * image.width;
        sheet.height = image.height;
        ctx = sheet.getContext('2d');
      }
      if (image.width * 4 !== sheet.width || image.height !== sheet.height) throw new Error('Mismatched frame sizes');
      ctx.drawImage(image, i * image.width, 0);
    } finally {
      image.close();
    }
  }
  const bytes = ctx.getImageData(0, 0, sheet.width, sheet.height).data;
  const hex = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));
  return compileRelay(module, { size: [sheet.width, sheet.height], rgba_hex: Array.from(bytes, b => hex[b]).join('') });
}

export function compileRelay(module, pixels) {
  const plan = authorEntity(module, {
    op: 'sprite_plan', ...pixels, options: { grid: [4, 1], frame_ms: 200 },
  }).result;
  // The source pack establishes the order, rights and one complete drawing per cell.
  // For an unknown sheet return this plan for review before confirming any assignments.
  if (plan.cells.length !== 4 || plan.cells.some(cell => !cell.silhouette) || !plan.region_options) {
    throw new Error('Expected four visible Jiuwei frames');
  }
  const options = structuredClone(plan.region_options);
  options.confirm.entity_id = 'jiuwei-relay';
  options.confirm.license = 'MIT';
  options.confirm.clip.action = TURN;
  const source = authorEntity(module, { op: 'regions', ...pixels, options }).result.candidate;
  if (!source) throw new Error('The sprite assignments did not produce an editable source');
  source.representations.pixels.world_height = 26;
  const output = authorEntity(module, { op: 'build', source, rep: 'pixels' });
  const bundle = output.files.get(output.result.primary_vxc_path);
  if (!bundle) throw new Error('Missing compiled preview');
  return { bundle, source, plan };
}

function effects(ids, sender, startMs) {
  const from = { actor: ids[sender], offset: [0, 0, 13] };
  const to = { actor: ids[1 - sender], offset: [0, 0, 13] };
  const color = COLORS[sender];
  return {
    op: 'play', id: 'relay', startMs,
    tracks: [
      ...ids.map(actor => ({
        at: { actor }, color: 0x06091d, durationMs: PERIOD, alpha: 0.6,
        effect: { kind: 'shadow', width: 12, length: 8, height: 18, light: [0.45, 0.2, -1] },
      })),
      { at: from, color, durationMs: 640, fadeOutMs: 220, depth: 0,
        effect: { kind: 'trail', width: 4, historyMs: 180 } },
      { at: from, color, durationMs: 640, fadeInMs: 280, fadeOutMs: 160, alpha: 0.7,
        effect: { kind: 'glow', radius: 48 } },
      { at: from, color, delayMs: RELEASE, durationMs: 400, fadeInMs: 60, fadeOutMs: 160,
        effect: { kind: 'beam', to, width: 2, glow: 8 } },
      { at: to, color, delayMs: ARRIVE, durationMs: 440, depth: 0,
        effect: { kind: 'burst', count: 24, radius: 68, width: 2, seed: 17 } },
      { at: to, color, delayMs: ARRIVE, durationMs: 560, depth: 0,
        effect: { kind: 'shockwave', radius: 64, width: 2 } },
    ],
  };
}

// Local deterministic policies use the exact same two tools as an external agent.
// The app assigns the sender. Each seat independently observes and submits for itself.
export function decide(tools, sender, id, rest) {
  const call = (name, args) => {
    const reply = tools.callTool(name, args);
    const data = JSON.parse(reply.content[0].text);
    if (reply.isError) throw new Error(data.reason);
    return data;
  };
  const state = call('voxlet_observe_turn');
  const self = state.actors.find(actor => actor.id === state.actorId);
  const active = id === sender;
  const side = Math.sign(self.position[0]);
  const packets = [
    { cmd: 'setActorTransform', position: [side * (active ? 12 : 20), 0, 0],
      yaw: 0, scale: active ? 1.08 : 0.92, duration_ms: 480 },
    { cmd: 'playActorSequence', clips: active ? [TURN, rest] : [rest], priority: 1 },
  ];
  return call('voxlet_submit_turn', { cursor: state.cursor, seatToken: state.seatToken, packets });
}

export async function openRelay(canvas) {
  const module = await loadBundledVoxletWasm();
  await module.default();
  return mountRelay(canvas, { module, ...await buildSource(module) });
}

// Keep the compiled bytes for a new engine. Snapshotting the two poses alone
// would miss the in-flight moves, clip queues, marker subscriptions and trails.
export async function mountRelay(canvas, asset, { record = false, replay } = {}) {
  const { module, bundle, source, plan } = asset;
  const engine = await module.WasmVoxletEngine.createOnCanvas(canvas, 2);
  const host = createVoxletController(engine);
  try {
    engine.loadVxc(bundle);
    const state = host.observeActors({ catalog: true });
    if (!state.ok) throw new Error(state.reason);
    const setup = relaySetup(state.actors);
    const ids = RELAY_ACTORS;
    const rest = state.actors[0].requestedClip;
    for (const packet of setup) engine.sendPacket(packet);
    let session, frames;
    if (record || replay) {
      const sourceId = RELAY_PREFIX + await voxletSessionSourceId(bundle, setup);
      if (replay) frames = replayVoxletSession(engine, sourceId, replay);
      else session = recordVoxletSession(engine, sourceId);
    }
    return {
      source, bundle, plan, ids, rest, frames,
      restart: (nextCanvas, options) => mountRelay(nextCanvas, asset, options),
      get recording() { return !!session; },
      finishRecording() {
        const recording = session.finish();
        session = undefined;
        return recording;
      },
      releaseSpring() {
        // Host-only. No seat can submit this edit, even for its own actor.
        if (!session) throw Error('Start recording before adding a spring');
        const result = session.edit(ids[0], { cmd: 'setActorJointSprings', joints: [
          { bone_id: 'sprite_body', axis: [0, 1, 0], rest_deg: 0, initial_deg: 12,
            max_deg: 12, frequency_hz: 2.5, damping_ratio: 0.35 },
        ] });
        if (!result.ok) throw Error(result.reason);
        return session.stepObserved(0);
      },
      begin(sender) {
        const controller = session?.controller ?? host;
        const turn = beginVoxletTurn(controller, ids);
        const start = turn.seats[0].observe().timeMs;
        return {
          tools: turn.seats.map(createVoxletTurnTools),
          cancel: turn.cancel,
          commit() {
            const reply = turn.commit();
            if (!reply.ok) throw new Error(reply.reason);
            // Only arm this visual cue for a confirmed turn action. A model can pass.
            const actor = controller.observeActors({ actorIds: [ids[sender]] });
            if (reply.complete && actor.ok && actor.actors[0].requestedClip === TURN &&
                actor.actors[0].sequence?.index === 0 && actor.actors[0].clockMs === 0) {
              const command = effects(ids, sender, start);
              if (session) session.sendEffectCommand(command);
              else sendEffectCommand(engine, command);
            }
            return reply;
          },
        };
      },
      redraw() {
        if (!this.frames) return this.advance(0);
        // An unrecorded step, even at zero, could drain replay events.
        const preview = JSON.parse(engine.previewObserved(0));
        return { frame: preview?.frame ?? null, events: [] };
      },
      advance: ms => session ? session.stepObserved(ms) : stepObserved(engine, ms),
      dispose: () => engine.free(),
    };
  } catch (error) {
    engine.free();
    throw error;
  }
}
