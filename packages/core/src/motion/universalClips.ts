import type { MotionClip } from '../types.js';
import { REST_POSE } from '../types.js';

export const UNIVERSAL_CLIPS: Record<string, MotionClip> = {
  idle: {
    id: 'idle',
    name: 'Idle 静息',
    mode: 'loop',
    durationMs: 2800,
    blendInMs: 220,
    blendOutMs: 220,
    expression: 'neutral',
    prop: null,
    semanticColor: 'primary',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 0.5, dx: 0, dy: -0.45, tilt: 0, scaleX: 0.98, scaleY: 1.03, stretchZ: 1, yaw: REST_POSE.yaw + 0.06, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
    ],
    effects: [],
    reduceMotionPose: { ...REST_POSE },
  },

  thinking: {
    id: 'thinking',
    name: 'Thinking 推理',
    mode: 'loop',
    durationMs: 2400,
    blendInMs: 200,
    blendOutMs: 220,
    expression: 'focused',
    prop: null,
    semanticColor: 'info',
    spinYawTurns: 1,
    keyframes: [
      { t: 0, dx: 0, dy: -1.6, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
      { t: 0.25, dx: 0, dy: -2.8, tilt: 0.06, scaleX: 0.97, scaleY: 1.04, stretchZ: 1.06, yaw: 0, ease: 'easeInOutSine' },
      { t: 0.5, dx: 0, dy: -1.6, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
      { t: 0.75, dx: 0, dy: -2.8, tilt: -0.06, scaleX: 0.97, scaleY: 1.04, stretchZ: 1.06, yaw: 0, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: -1.6, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
    ],
    effects: [
      { type: 'orbits', count: 2, radiusRatio: 0.58, speed: 3.2, color: 'info' },
      { type: 'badge', kind: 'dots' },
    ],
    reduceMotionPose: { dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0 },
  },

  'working:search': {
    id: 'working:search',
    name: 'Working · 检索',
    mode: 'loop',
    durationMs: 1800,
    blendInMs: 180,
    blendOutMs: 200,
    expression: 'focused',
    prop: 'search',
    semanticColor: 'info',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
      { t: 0.25, dx: 2.0, dy: -0.9, tilt: 0.14, scaleX: 0.97, scaleY: 1.05, stretchZ: 1, yaw: 0.78, ease: 'easeInOutSine' },
      { t: 0.5, dx: 0, dy: 0, tilt: 0, scaleX: 1.03, scaleY: 0.97, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
      { t: 0.75, dx: -2.0, dy: -0.9, tilt: -0.14, scaleX: 0.97, scaleY: 1.05, stretchZ: 1, yaw: -0.78, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
    ],
    effects: [{ type: 'radar_arcs', waves: 2, speed: 1.15, color: 'info' }],
    reduceMotionPose: { dx: 0, dy: 0, tilt: 0.08, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0.45 },
  },

  'working:code': {
    id: 'working:code',
    name: 'Working · 编码',
    mode: 'loop',
    durationMs: 760,
    blendInMs: 140,
    blendOutMs: 180,
    expression: 'focused',
    prop: 'code',
    semanticColor: 'success',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: -0.34, ease: 'easeOutCubic' },
      { t: 0.26, dx: 0, dy: 0.5, tilt: -0.11, scaleX: 1.16, scaleY: 0.80, stretchZ: 0.88, yaw: -0.44, ease: 'easeInOutCubic' },
      { t: 0.52, dx: 0, dy: -3.4, tilt: 0.14, scaleX: 0.93, scaleY: 1.13, stretchZ: 1.08, yaw: -0.22, ease: 'easeOutCubic' },
      { t: 0.78, dx: 0, dy: 0.2, tilt: -0.04, scaleX: 1.09, scaleY: 0.90, stretchZ: 0.96, yaw: -0.34, ease: 'easeOutCubic' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: -0.34, ease: 'easeOutCubic' },
    ],
    effects: [{ type: 'code_sparks', count: 4, color: 'success' }],
    reduceMotionPose: { dx: 0, dy: 0.3, tilt: -0.08, scaleX: 1.06, scaleY: 0.94, stretchZ: 0.96, yaw: -0.34 },
  },

  streaming: {
    id: 'streaming',
    name: 'Streaming 输出',
    mode: 'loop',
    durationMs: 1400,
    blendInMs: 160,
    blendOutMs: 180,
    expression: 'neutral',
    prop: null,
    semanticColor: 'success',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0.24, ease: 'easeInOutSine' },
      { t: 0.25, dx: 0, dy: -0.7, tilt: 0.04, scaleX: 0.97, scaleY: 1.05, stretchZ: 1.02, yaw: 0.40, ease: 'easeInOutSine' },
      { t: 0.5, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0.24, ease: 'easeInOutSine' },
      { t: 0.75, dx: 0, dy: -0.7, tilt: -0.04, scaleX: 0.97, scaleY: 1.05, stretchZ: 1.02, yaw: 0.08, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0.24, ease: 'easeInOutSine' },
    ],
    effects: [{ type: 'progress_arc', speed: 4.4, arcRadians: Math.PI * 1.15, color: 'success' }],
    reduceMotionPose: { dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0.24 },
  },

  'awaiting-approval': {
    id: 'awaiting-approval',
    name: 'Awaiting Approval 审批',
    mode: 'loop',
    durationMs: 1350,
    blendInMs: 160,
    blendOutMs: 180,
    expression: 'alert',
    prop: null,
    semanticColor: 'warning',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeOutCubic' },
      { t: 0.16, dx: 0, dy: -4.8, tilt: 0.08, scaleX: 0.90, scaleY: 1.15, stretchZ: 1.06, yaw: 0, ease: 'easeOutCubic' },
      { t: 0.34, dx: 0, dy: 0.3, tilt: -0.04, scaleX: 1.16, scaleY: 0.84, stretchZ: 0.92, yaw: 0, ease: 'easeOutCubic' },
      { t: 0.48, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
      { t: 0.74, dx: 0, dy: -0.45, tilt: 0.05, scaleX: 0.99, scaleY: 1.02, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0, ease: 'easeInOutSine' },
    ],
    effects: [
      { type: 'pulse_ring', speed: 0.95, color: 'warning' },
      { type: 'badge', kind: 'alert' },
    ],
    reduceMotionPose: { dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: 0 },
  },

  'completed-unread': {
    id: 'completed-unread',
    name: 'Completed 完成未读',
    mode: 'loop',
    durationMs: 1600,
    blendInMs: 140,
    blendOutMs: 200,
    expression: 'happy',
    prop: null,
    semanticColor: 'success',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 0.25, dx: 0, dy: -1.1, tilt: 0.05, scaleX: 0.96, scaleY: 1.06, stretchZ: 1.03, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 0.5, dx: 0, dy: 0, tilt: 0, scaleX: 1.04, scaleY: 0.96, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 0.75, dx: 0, dy: -0.9, tilt: -0.05, scaleX: 0.97, scaleY: 1.05, stretchZ: 1.02, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
    ],
    effects: [
      { type: 'shockwave', durationMs: 950, color: 'success' },
      { type: 'confetti', count: 12 },
      { type: 'badge', kind: 'check' },
    ],
    reduceMotionPose: { ...REST_POSE },
  },

  failed: {
    id: 'failed',
    name: 'Failed 失败塌陷',
    mode: 'loop',
    durationMs: 1500,
    blendInMs: 240,
    blendOutMs: 240,
    expression: 'dizzy',
    prop: null,
    semanticColor: 'error',
    keyframes: [
      { t: 0, dx: 0, dy: 2.2, tilt: -0.24, scaleX: 1.18, scaleY: 0.78, stretchZ: 0.80, yaw: 0.22, ease: 'easeInOutSine' },
      { t: 0.5, dx: -0.25, dy: 2.45, tilt: -0.26, scaleX: 1.20, scaleY: 0.76, stretchZ: 0.78, yaw: 0.22, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 2.2, tilt: -0.24, scaleX: 1.18, scaleY: 0.78, stretchZ: 0.80, yaw: 0.22, ease: 'easeInOutSine' },
    ],
    effects: [
      { type: 'pulse_ring', speed: 1.4, color: 'error' },
      { type: 'badge', kind: 'error' },
    ],
    reduceMotionPose: { dx: 0, dy: 2.2, tilt: -0.24, scaleX: 1.18, scaleY: 0.78, stretchZ: 0.80, yaw: 0.22 },
  },

  sleeping: {
    id: 'sleeping',
    name: 'Sleeping 休眠',
    mode: 'loop',
    durationMs: 3200,
    blendInMs: 260,
    blendOutMs: 260,
    expression: 'sleepy',
    prop: null,
    semanticColor: 'accent',
    keyframes: [
      { t: 0, dx: 0, dy: 1.0, tilt: 0.08, scaleX: 1.06, scaleY: 0.92, stretchZ: 0.94, yaw: 0.2, ease: 'easeInOutSine' },
      { t: 0.5, dx: 0, dy: 1.5, tilt: 0.12, scaleX: 1.10, scaleY: 0.88, stretchZ: 0.90, yaw: 0.2, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 1.0, tilt: 0.08, scaleX: 1.06, scaleY: 0.92, stretchZ: 0.94, yaw: 0.2, ease: 'easeInOutSine' },
    ],
    effects: [{ type: 'zzz_float' }],
    reduceMotionPose: { dx: 0, dy: 1.1, tilt: 0.08, scaleX: 1.06, scaleY: 0.92, stretchZ: 0.94, yaw: 0.2 },
  },

  // Universal One-Shot Trigger Clips (anchored cleanly at REST_POSE at start & end)
  celebrate: {
    id: 'celebrate',
    name: 'Celebrate 欢呼旋转',
    mode: 'once',
    durationMs: 900,
    blendInMs: 120,
    blendOutMs: 180,
    expression: 'happy',
    prop: null,
    semanticColor: 'success',
    spinYawTurns: 1,
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
      { t: 0.18, dx: 0, dy: 0.9, tilt: 0, scaleX: 1.18, scaleY: 0.80, stretchZ: 0.90, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
      { t: 0.5, dx: 0, dy: -5.6, tilt: 0.12, scaleX: 0.91, scaleY: 1.16, stretchZ: 1.10, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 0.82, dx: 0, dy: 0.4, tilt: -0.05, scaleX: 1.10, scaleY: 0.90, stretchZ: 0.95, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
    ],
    effects: [
      { type: 'shockwave', durationMs: 900, color: 'success' },
      { type: 'confetti', count: 12 },
    ],
    reduceMotionPose: { ...REST_POSE },
  },

  wave: {
    id: 'wave',
    name: 'Wave 挥手致意',
    mode: 'once',
    durationMs: 850,
    blendInMs: 130,
    blendOutMs: 170,
    expression: 'happy',
    prop: null,
    semanticColor: 'primary',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 0.25, dx: -1.1, dy: -1.4, tilt: -0.22, scaleX: 0.96, scaleY: 1.06, stretchZ: 1.04, yaw: 0.15, ease: 'easeInOutSine' },
      { t: 0.5, dx: 1.1, dy: -2.0, tilt: 0.22, scaleX: 0.95, scaleY: 1.07, stretchZ: 1.04, yaw: -0.15, ease: 'easeInOutSine' },
      { t: 0.75, dx: -0.9, dy: -1.2, tilt: -0.18, scaleX: 0.97, scaleY: 1.04, stretchZ: 1.02, yaw: 0.15, ease: 'easeInOutSine' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
    ],
    effects: [],
    reduceMotionPose: { ...REST_POSE },
  },

  jump: {
    id: 'jump',
    name: 'Jump 弹跳',
    mode: 'once',
    durationMs: 650,
    blendInMs: 90,
    blendOutMs: 150,
    expression: 'happy',
    prop: null,
    semanticColor: 'primary',
    keyframes: [
      { t: 0, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
      { t: 0.2, dx: 0, dy: 0.8, tilt: 0, scaleX: 1.18, scaleY: 0.80, stretchZ: 0.88, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
      { t: 0.55, dx: 0, dy: -5.2, tilt: 0.06, scaleX: 0.90, scaleY: 1.16, stretchZ: 1.08, yaw: REST_POSE.yaw, ease: 'easeInOutSine' },
      { t: 0.82, dx: 0, dy: 0.5, tilt: 0, scaleX: 1.14, scaleY: 0.85, stretchZ: 0.92, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
      { t: 1, dx: 0, dy: 0, tilt: 0, scaleX: 1, scaleY: 1, stretchZ: 1, yaw: REST_POSE.yaw, ease: 'easeOutCubic' },
    ],
    effects: [{ type: 'confetti', count: 6 }],
    reduceMotionPose: { ...REST_POSE },
  },
};

export const CORE_STATE_IDS = [
  'idle',
  'thinking',
  'working:search',
  'working:code',
  'streaming',
  'awaiting-approval',
  'completed-unread',
  'failed',
  'sleeping',
] as const;

export const DEFAULT_PRIORITY_ORDER: string[] = [
  'awaiting-approval',
  'failed',
  'working:code',
  'working:search',
  'thinking',
  'streaming',
  'completed-unread',
  'sleeping',
  'idle',
];

export function aggregateStates(
  states: string[],
  priorityOrder: string[] = DEFAULT_PRIORITY_ORDER
): string {
  if (states.length === 0) return 'idle';
  for (const prio of priorityOrder) {
    if (states.includes(prio)) return prio;
  }
  return states[0] || 'idle';
}
