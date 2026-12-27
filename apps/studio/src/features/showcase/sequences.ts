import type { VoxletAgentState, VoxletStoryboardEvent, VoxletStoryboardEventKind } from '@voxlet/web';
import type { LiveShowcase, StudioAsset } from '../../registries';
import type { Showcase } from './run';

export const ACTION_DURATION_MS = 680;

export function demoTarget(
  id: Exclude<LiveShowcase, 'morph'>, current: StudioAsset, available: StudioAsset[], clipCount: number,
) {
  const usable = id === 'actions' ? clipCount >= 2
    : id === 'agent' ? current.id.startsWith('shanhai-') : current.category === '2.5d-layer';
  return usable ? current : available.find(a => a.id === 'shanhai-jiuwei') ?? current;
}

type Clip = Extract<VoxletStoryboardEventKind, { kind: 'play_clip' }>;
export type ShatterOrImplode = Extract<VoxletStoryboardEventKind, { kind: 'trigger_shatter' | 'trigger_implode' }>;

/** A blank actor resolves to the current performer, just like an unbound project cue. */
export function actionCues(clips: string[]) {
  const beat = 1400;
  const end = Math.max(1, clips.length) * beat;
  return [
    ...clips.map((clip_id, i) => ({
      time_ms: i * beat, event: { kind: 'play_clip' as const, actor_id: '', clip_id },
    })),
    { time_ms: end, event: { kind: 'trigger_shatter' } },
    { time_ms: end + 3000, event: { kind: 'trigger_implode' } },
  ] satisfies VoxletStoryboardEvent[];
}

export function playActions(
  run: Showcase, start: number, clips: string[],
  play: (event: Clip, previous?: string) => string,
  effect: (event: ShatterOrImplode) => void,
) {
  const cues = actionCues(clips);
  cues.forEach(({ time_ms, event }, i) => {
    run.after(start + time_ms, () => {
      if (event.kind === 'play_clip') {
        const previous = play(event, clips[i - 1]);
        const label = run.tr('Action Chain', '动作连播');
        const move = previous ? `${previous} → ${event.clip_id}` : event.clip_id;
        const lead = previous ? '' : run.tr(' smooth lead-in', ' 平滑切入');
        run.caption(`${label} ${i + 1}/${clips.length} · ${move} (${ACTION_DURATION_MS} ms${lead})`);
        return;
      }
      effect(event);
      run.caption(event.kind === 'trigger_shatter'
        ? run.tr('Particle Shatter · Universal GPU VFX (2D / 2.5D / 3D)', '粒子炸开 · 全素材通用 GPU 特效（2D / 2.5D / 3D）')
        : run.tr('Singularity Implode · Universal particle convergence VFX', '归于一点 · 全素材通用粒子聚拢特效'));
    });
  });
  run.after(start + cues[cues.length - 1].time_ms + 3000, () => run.finish('Multi-action chaining + particle VFX'));
}

export function playMorph(run: Showcase, switchTo: (target: string, style: number) => void) {
  const step = (id: string, style: number, en: string, zh: string) => {
    run.caption(run.tr(en, zh));
    switchTo(id, style);
  };
  step('shanhai-jiuwei', 0, '1/4 · Nine-Tailed Fox (2.5D) — Flow particle stream', '1/4 · 九尾小灵狐 (2.5D) — 流散粒子过渡');
  run.after(1800, () => step('shanhai-yinglong', 1, '2/4 · Winged Yinglong (2.5D) — Vortex spiral morph', '2/4 · 云翼小应龙 (2.5D) — 旋涡螺旋变形'));
  run.after(4400, () => step('voxbot-3d-stage', 2, '3/4 · VoxBot 3D · Reform 2.5D → 3D', '3/4 · 三维机器人 · 2.5D → 3D 粒子重构'));
  run.after(7000, () => step('shanhai-baize', 0, '4/4 · Jade Baize (2.5D) — Flow 3D → 2.5D return', '4/4 · 白泽小玉兽 (2.5D) — 3D → 2.5D 流散回归'));
  run.after(9300, () => run.finish('Cross-asset particle morph'));
}

interface AgentControls {
  begin: () => void;
  state: (value: VoxletAgentState) => void;
  emotion: (value: string) => void;
  audio: (level: number) => void;
  night: (value: number) => void;
  say: (text: string, emoji: string, durationMs: number) => void;
}

export function playAgent(run: Showcase, start: number, agent: AgentControls) {
  const { tr, caption, after } = run;
  after(start, () => {
    agent.begin();
    agent.night(0);
    agent.audio(0);
    agent.state('thinking');
    agent.emotion('idea');
    agent.say(tr('Analyzing voxel scene...', '正在分析体素场景...'), '💡', 2100);
    caption(tr('Agent 1/5 · Thinking — Idea burst & speech bubble', '智能体 1/5 · 思考 — 灵感粒子与气泡'));
  });
  after(start + 2300, () => {
    agent.state('coding');
    agent.say(tr('Compiling .vxc...', '正在编译 .vxc...'), '⚡', 2100);
    caption(tr('Agent 2/5 · Coding — Compiling .vxc bundle', '智能体 2/5 · 编程 — 编译 .vxc 场景包'));
  });
  after(start + 4600, () => {
    agent.state('talking');
    agent.audio(0.75);
    agent.say(tr('Hello from Voxlet!', '你好，欢迎使用 Voxlet！'), '💬', 2100);
    caption(tr('Agent 3/5 · Talking — 75% lip-sync audio & speech bubble', '智能体 3/5 · 说话 — 75% 口型同步与对话气泡'));
  });
  after(start + 6900, () => {
    agent.audio(0);
    agent.state('celebrate');
    agent.emotion('sparkle');
    agent.say(tr('Ship it! ✨', '发布完成！✨'), '🎉', 1900);
    caption(tr('Agent 4/5 · Celebrate — Sparkle & love emotion burst', '智能体 4/5 · 庆祝 — 闪耀与爱心粒子爆发'));
  });
  after(start + 7550, () => agent.emotion('love'));
  after(start + 9100, () => {
    agent.state('sleeping');
    agent.emotion('sleepy');
    agent.night(1);
    agent.say(tr('Zzz... night aura on', '晚安... 夜间微光已开启'), '💤', 2200);
    caption(tr('Agent 5/5 · Sleeping — Night emissive aura & rest', '智能体 5/5 · 休眠 — 夜间自发光与静息状态'));
  });
  after(start + 11500, () => run.finish('Agent interaction flow'));
}

export function playNightTour(run: Showcase, start: number, begin: () => void, night: (value: number) => void) {
  run.caption(run.tr('HD-2D · Lighting 85% · Parallax 45% · DoF 42% · Transitioning to Night',
    'HD-2D · 光照 85% · 视差 45% · 景深 42% · 渐入夜景'));
  run.after(start, () => {
    begin();
    const from = performance.now();
    const step = (now: number) => {
      const u = Math.min(1, (now - from) / 3200);
      night(u < 0.5 ? 2 * u * u : 1 - Math.pow(-2 * u + 2, 2) / 2);
      if (u < 1) run.frame(step);
      else run.caption(run.tr('HD-2D Night Tour · 2.5D depth parallax & night emissive glow',
        'HD-2D 夜景巡航 · 2.5D 景深视差与夜间自发光'));
    };
    run.frame(step);
  });
  run.after(start + 9200, () => run.finish('HD-2D night tour'));
}
