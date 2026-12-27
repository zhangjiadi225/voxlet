import {
  authorEntity, beginVoxletTurn, createVoxletController, createVoxletTurnTools,
  loadBundledVoxletWasm, sendEffectCommand, stepObserved,
} from '@voxlet/web/runtime';

export const PERIOD = 1600;
const TURN = 'turn';
const RELEASE = 400;
const ARRIVE = 640;
const COLORS = [0x52deff, 0xffba61];

// The MIT pack names four views. Read the original pixels exactly once.
// This canvas only assembles the input sheet. The scene itself is drawn by Voxlet.
async function buildSource(module) {
  const sheet = document.createElement('canvas');
  let ctx;
  for (let i = 0; i < 4; i++) {
    const response = await fetch('./cards/voxbot_dir4_f' + i + '.png');
    if (!response.ok) throw new Error('Missing VoxBot view ' + i);
    const image = await createImageBitmap(await response.blob());
    try {
      if (i === 0) {
        sheet.width = 4 * image.width;
        sheet.height = image.height;
        ctx = sheet.getContext('2d');
      }
      if (image.width * 4 !== sheet.width || image.height !== sheet.height) throw new Error('Mismatched view sizes');
      ctx.drawImage(image, i * image.width, 0);
    } finally {
      image.close();
    }
  }
  const bytes = ctx.getImageData(0, 0, sheet.width, sheet.height).data;
  const hex = Array.from({ length: 256 }, (_, i) => i.toString(16).padStart(2, '0'));
  const pixels = { size: [sheet.width, sheet.height], rgba_hex: Array.from(bytes, b => hex[b]).join('') };
  const plan = authorEntity(module, {
    op: 'sprite_plan', ...pixels, options: { grid: [4, 1], frame_ms: 200 },
  }).result;
  // The source pack establishes the order, rights and one complete drawing per cell.
  // For an unknown sheet return this plan for review before confirming any assignments.
  if (plan.cells.length !== 4 || plan.cells.some(cell => !cell.silhouette) || !plan.region_options) {
    throw new Error('Expected four visible VoxBot views');
  }
  const options = structuredClone(plan.region_options);
  options.confirm.entity_id = 'voxbot-relay';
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
  const { bundle, source, plan } = await buildSource(module);
  const engine = await module.WasmVoxletEngine.createOnCanvas(canvas, 2);
  const controller = createVoxletController(engine);
  const send = packet => engine.sendPacket(JSON.stringify(packet));
  try {
    engine.loadVxc(bundle);
    const state = controller.observeActors({ catalog: true });
    if (!state.ok) throw new Error(state.reason);
    const template = state.actors[0];
    if (!template?.clips.includes(TURN)) throw new Error('Missing turn action');
    const ids = [template.id, 'relay-right'];
    const rest = template.requestedClip;
    send({ cmd: 'setPaused', paused: true });
    // These four views are authored as discrete drawings. Hold each drawing
    // through the cut between idle and turn. Placement still eases over 480 ms.
    send({ cmd: 'setTransitionConfig', clip_morph: false, subframe_smooth: false,
      duration_ms: 480, p1x: 0.22, p1y: 1, p2x: 0.36, p2y: 1, arc_strength: 0 });
    send({ cmd: 'setCamera', target: [0, 0, 13], yaw_rad: 0, pitch_rad: 0.28, ortho_height_voxels: 40 });
    send({ cmd: 'setRenderStyle', transparent_bg: true, sprite_lighting: 0, parallax_strength: 0, dof_strength: 0 });
    send({ cmd: 'setActorTransform', actor_id: ids[0], position: [-20, 0, 0], yaw: 0 });
    send({ cmd: 'spawnActor', template_id: ids[0], actor_id: ids[1], position: [16, 0, 0], yaw: 0 });
    for (const actor_id of ids) {
      send({ cmd: 'setClipMarkers', actor_id, clip_id: TURN, markers: [
        { name: 'release', time_ms: RELEASE }, { name: 'arrival', time_ms: ARRIVE },
      ] });
    }
    return {
      source, plan, ids, rest,
      begin(sender) {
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
              sendEffectCommand(engine, effects(ids, sender, start));
            }
            return reply;
          },
        };
      },
      advance: milliseconds => stepObserved(engine, milliseconds),
      dispose: () => engine.free(),
    };
  } catch (error) {
    engine.free();
    throw error;
  }
}
