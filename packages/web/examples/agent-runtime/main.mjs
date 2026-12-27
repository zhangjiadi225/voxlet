import { decide, openRelay, PERIOD } from './relay.mjs';

const select = selector => document.querySelector(selector);
const status = select('#status');
const toggle = select('#toggle');
const next = select('#next');
const order = select('#order');
const save = select('#save');
const log = select('#log');
const tickMs = 20;
const maxCatchUpSteps = 4;
const maxRedraws = 3;
const names = ['蓝方', '橙方'];
const seconds = ms => (ms / 1000).toFixed(2) + ' s';
let relay;
let playing = false;
let timer;
let last;
let sceneMs = 0;
let round = 0;
let nextSender = 0;
let redrawsLeft = 0;

function record(timeMs, side, text) {
  const row = document.createElement('li');
  const time = document.createElement('time');
  time.textContent = seconds(timeMs);
  const actor = document.createElement('strong');
  actor.textContent = names[side];
  actor.style.setProperty('--team', side ? 'var(--amber)' : 'var(--blue)');
  row.append(time, actor, document.createTextNode(text));
  log.prepend(row);
  while (log.children.length > 4) log.lastElementChild.remove();
}

function startTurn() {
  const sender = order.value === 'alternate' ? nextSender : Number(order.value);
  const turn = relay.begin(sender);
  // Each policy sees only its own tools. Arrival order does not determine playback.
  for (const i of [1, 0]) decide(turn.tools[i], sender, i, relay.rest);
  const result = turn.commit();
  if (!result.complete) throw new Error('动作被跳过，请检查优先级');
  nextSender = 1 - sender;
  select('#receipt').textContent = '已受理 ' + result.accepted + ' 条 · 生效 ' + result.applied + ' 条';
  select('#round').textContent = '第 ' + (++round) + ' 轮';
  select('#blue').textContent = sender ? '蓝方 · 接收' : '蓝方 · 发起';
  select('#amber').textContent = sender ? '橙方 · 发起' : '橙方 · 接收';
  select('progress').style.setProperty('--sender', sender ? 'var(--amber)' : 'var(--blue)');
  record(sceneMs, sender, '开始转身');
}

function render(dt) {
  const { frame, events } = relay.advance(dt);
  sceneMs += dt;
  // The clock can advance during a surface recreation. Never retry a positive step.
  for (const event of events) {
    if (event.event === 'clipMarker') {
      record(event.at_ms, relay.ids.indexOf(event.actor_id), event.name === 'release' ? '发射标记' : '抵达标记');
    } else if (event.event === 'clipEnded' && event.clip_id === 'turn') {
      record(event.at_ms, relay.ids.indexOf(event.actor_id), '转身结束');
    }
  }
  if (frame) {
    select('#clock').textContent = seconds(frame.timeMs);
    select('#frame').textContent = 'F ' + String(frame.frameId).padStart(4, '0');
    select('progress').value = frame.timeMs - (round - 1) * PERIOD;
  }
  return !!frame;
}

function advance(dt = tickMs) {
  if (sceneMs === round * PERIOD) startTurn();
  redrawsLeft = render(dt) ? 0 : maxRedraws;
}

function scheduleFrame() {
  if (!document.hidden && (playing || redrawsLeft > 0)) timer = requestAnimationFrame(frameLoop);
}

function resetTimer() {
  cancelAnimationFrame(timer);
  last = undefined;
  scheduleFrame();
}

function setPlaying(value) {
  playing = value;
  resetTimer();
  toggle.textContent = value ? '暂停' : '继续';
  status.textContent = '两席本地策略 · ' + (value ? '观战中' : '已暂停');
}

function fail(error) {
  redrawsLeft = 0;
  setPlaying(false);
  status.textContent = '已停止';
  const failure = select('#failure');
  failure.hidden = false;
  failure.textContent = error instanceof Error ? error.message : String(error);
  toggle.disabled = next.disabled = order.disabled = true;
}

function frameLoop(now) {
  if (document.hidden) return;
  try {
    if (playing) {
      // Keep every simulated tick. Bound the work after a long visible stall
      // and carry the fractional wall-clock remainder into the next frame.
      last ??= now;
      const due = Math.floor((now - last) / tickMs);
      const steps = Math.min(due, maxCatchUpSteps);
      for (let i = 0; i < steps; i++) advance();
      last += due * tickMs;
    } else if (redrawsLeft > 0) {
      // The paused clock may sit exactly on a turn boundary. Only re-present
      // the current state, without opening a turn or repeating the step.
      if (render(0)) redrawsLeft = 0;
      else if (--redrawsLeft === 0) status.textContent = '已暂停 · 画面暂不可用，可单帧推进或继续';
    }
    scheduleFrame();
  } catch (error) {
    fail(error);
  }
}

document.addEventListener('visibilitychange', resetTimer);
toggle.addEventListener('click', () => setPlaying(!playing));
next.addEventListener('click', () => {
  try {
    advance();
    setPlaying(false);
  } catch (error) {
    fail(error);
  }
});
save.addEventListener('click', () => {
  const file = new Blob([JSON.stringify(relay.source, null, 2)], { type: 'application/json' });
  const link = document.createElement('a');
  link.href = URL.createObjectURL(file);
  link.download = 'voxbot-relay.json';
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
});
addEventListener('pagehide', event => {
  redrawsLeft = 0;
  setPlaying(false);
  if (!event.persisted) relay?.dispose();
});

try {
  if (!navigator.gpu) throw new Error('此示例需要支持 WebGPU 的本地浏览器');
  relay = await openRelay(select('canvas'));
  const { grid, canvas } = relay.plan;
  select('#sheet').textContent = 'VoxBot · MIT · ' + grid.join(' × ') + ' 帧 · 每帧 ' + canvas.join(' × ') + ' px';
  select('progress').max = PERIOD;
  toggle.disabled = next.disabled = order.disabled = save.disabled = false;
  advance(0);
  setPlaying(!matchMedia('(prefers-reduced-motion: reduce)').matches);
} catch (error) {
  fail(error);
}
