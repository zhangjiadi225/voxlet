import { post } from './api.js';

// Lightweight domain-agnostic Chinese verb examples for quick prompting.
const VERB_EXAMPLES = [
  '染成珊瑚粉',
  '轻轻摇摆',
  '画圈浮动',
  '放大一点',
  '向右微移',
  '微微左转',
];

/**
 * Build a stable identity string for a ParticleKey so selection switches
 * can be detected reliably across updates and future 3D surface keys.
 */
function particleKeyId(key) {
  if (!key || typeof key !== 'object') {
    return '';
  }
  const asset = typeof key.asset === 'string' ? key.asset : '';
  const el = key.element;
  if (el && typeof el === 'object') {
    if (el.kind === 'pixel') {
      return `${asset}:pixel:${el.x},${el.y}`;
    }
    return `${asset}:${JSON.stringify(el)}`;
  }
  return JSON.stringify(key);
}

const SCOPE_LABELS = {
  point: '单点',
  brush: '笔刷',
  part: '整部件',
};

const WAVE_LABELS = {
  sine: '正弦',
  orbit: '轨道',
};

const MODE_TEXT_MODEL = '已连接模型配置 · 指令和当前参数将发送给模型';
const MODE_TEXT_LOCAL = '本地指令 · 可离线使用';

/**
 * Format a finite number concisely without trailing zeros.
 */
function fmtNum(value, digits = 1) {
  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return '0';
  }
  const fixed = value.toFixed(digits);
  return fixed.replace(/\.0+$/, '').replace(/(\.\d*?[1-9])0+$/, '$1');
}

/**
 * Convert an [r, g, b] byte triple to an uppercase #RRGGBB hex string.
 */
function rgbToHex(rgb) {
  if (!Array.isArray(rgb) || rgb.length < 3) {
    return '';
  }
  const hex = rgb
    .slice(0, 3)
    .map((n) => {
      const clamped = Math.max(0, Math.min(255, Math.round(Number(n) || 0)));
      return clamped.toString(16).padStart(2, '0');
    })
    .join('');
  return `#${hex.toUpperCase()}`;
}

/**
 * Build a concise, factual summary of the proposed layer's target scope and
 * key parameters so users can verify the actual payload against the summary.
 */
function formatLayerParams(layer) {
  if (!layer || typeof layer !== 'object') {
    return '';
  }

  const parts = [];
  const el = layer.key && typeof layer.key === 'object' ? layer.key.element : null;
  if (el && el.kind === 'pixel' && typeof el.x === 'number' && typeof el.y === 'number') {
    parts.push(`目标 (${el.x},${el.y})`);
  }

  if (typeof layer.radius === 'number' && Number.isFinite(layer.radius)) {
    parts.push(`半径 ${Math.round(layer.radius)}px`);
  }

  if (layer.color && typeof layer.color === 'object') {
    const scope = SCOPE_LABELS[layer.color.scope] || layer.color.scope || '单点';
    const hex = rgbToHex(layer.color.rgb);
    const mixPct =
      typeof layer.color.mix === 'number' && Number.isFinite(layer.color.mix)
        ? `${Math.round(layer.color.mix * 100)}%`
        : '';
    const colorBits = [scope, hex, mixPct ? `混合${mixPct}` : '', layer.color.tint ? '着色' : '']
      .filter(Boolean)
      .join(' ');
    parts.push(`改色 ${colorBits}`);
  }

  if (layer.shape && typeof layer.shape === 'object') {
    const shapeBits = [];
    if (Array.isArray(layer.shape.offset) && layer.shape.offset.length >= 2) {
      const [dx, dy] = layer.shape.offset;
      if (Math.abs(dx) > 1e-3 || Math.abs(dy) > 1e-3) {
        shapeBits.push(`位移(${fmtNum(dx)},${fmtNum(dy)})`);
      }
    }
    if (Array.isArray(layer.shape.scale) && layer.shape.scale.length >= 2) {
      const [sx, sy] = layer.shape.scale;
      if (Math.abs(sx - 1) > 1e-3 || Math.abs(sy - 1) > 1e-3) {
        shapeBits.push(`缩放(${fmtNum(sx, 2)},${fmtNum(sy, 2)})`);
      }
    }
    if (typeof layer.shape.angle === 'number' && Math.abs(layer.shape.angle) > 1e-3) {
      shapeBits.push(`旋转${fmtNum(layer.shape.angle)}°`);
    }
    parts.push(`形变 ${shapeBits.length ? shapeBits.join(' ') : '默认'}`);
  }

  if (layer.motion && typeof layer.motion === 'object') {
    const wave = WAVE_LABELS[layer.motion.kind] || layer.motion.kind || '正弦';
    const motionBits = [wave];
    if (Array.isArray(layer.motion.amplitude) && layer.motion.amplitude.length >= 2) {
      const [ax, ay] = layer.motion.amplitude;
      motionBits.push(`振幅(${fmtNum(ax)},${fmtNum(ay)})`);
    }
    if (typeof layer.motion.hz === 'number' && Number.isFinite(layer.motion.hz)) {
      motionBits.push(`${fmtNum(layer.motion.hz, 2)}Hz`);
    }
    if (typeof layer.motion.phase === 'number' && Math.abs(layer.motion.phase) > 1e-3) {
      motionBits.push(`相位${fmtNum(layer.motion.phase)}°`);
    }
    if (typeof layer.motion.channel === 'string' && layer.motion.channel.trim()) {
      motionBits.push(`通道:${layer.motion.channel.trim()}`);
    }
    parts.push(`运动 ${motionBits.join(' ')}`);
  }

  return parts.join(' · ');
}

/**
 * Format the planner summary text and actual layer parameters for #proposal.
 * Strips redundant English "(offline)" tags so offline summaries stay clean.
 */
function formatProposalSummary(summary, layer) {
  const rawSummary = typeof summary === 'string' ? summary.trim() : '';
  const cleanSummary = rawSummary.replace(/\s*[（(]\s*offline\s*[)）]\s*$/i, '').trim();
  const headline = cleanSummary || '已生成编辑建议。';
  const details = formatLayerParams(layer);
  if (!details) {
    return headline;
  }
  return `${headline}\n参数：${details}`;
}

/**
 * Mount a persistent mode indicator right next to the first h2/h3 in .assistant.
 */
function mountModeIndicator(instructionEl) {
  const container = instructionEl.closest('.assistant');
  if (!container) {
    return null;
  }
  const heading = container.querySelector('h2, h3');
  if (!heading) {
    return null;
  }

  const modeEl = document.createElement('small');
  modeEl.className = 'muted';
  modeEl.textContent = MODE_TEXT_LOCAL;
  heading.insertAdjacentElement('afterend', modeEl);
  return modeEl;
}

/**
 * Attach lightweight Chinese verb example buttons inside the .assistant container
 * without introducing any extra DOM IDs.
 */
function mountVerbExamples(instructionEl, onPick) {
  const container = instructionEl.closest('.assistant');
  if (!container) {
    return [];
  }

  if (!instructionEl.placeholder) {
    instructionEl.placeholder = '输入轻量编辑指令，例如：染成珊瑚粉、轻轻摇摆、放大一点';
  }

  const bar = document.createElement('div');
  bar.className = 'assistant-examples';
  bar.setAttribute('aria-label', '快捷指令示例');

  const buttons = VERB_EXAMPLES.map((phrase) => {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'assistant-example';
    btn.textContent = phrase;
    btn.addEventListener('click', () => onPick(phrase));
    bar.appendChild(btn);
    return btn;
  });

  instructionEl.insertAdjacentElement('afterend', bar);
  return buttons;
}

/**
 * Initialize the AI assistant panel, wired to POST /plan with strict
 * revision + particle identity locking before acceptance.
 */
export function setupAssistant(ctx) {
  const instructionEl = document.getElementById('instruction');
  const proposeBtn = document.getElementById('propose');
  const proposalEl = document.getElementById('proposal');
  const acceptBtn = document.getElementById('accept');
  const discardBtn = document.getElementById('discard');

  if (!instructionEl || !proposeBtn || !proposalEl || !acceptBtn || !discardBtn) {
    return;
  }

  const defaultProposeLabel = proposeBtn.textContent.trim() || '生成建议';
  const defaultAcceptLabel = acceptBtn.textContent.trim() || '应用';
  const modeEl = mountModeIndicator(instructionEl);

  let pending = null;
  let busy = false;
  let busyMode = '';

  function syncMode() {
    if (!modeEl) {
      return;
    }
    const modelEnabled = Boolean(ctx.meta && ctx.meta.model_enabled);
    modeEl.textContent = modelEnabled ? MODE_TEXT_MODEL : MODE_TEXT_LOCAL;
  }

  const exampleButtons = mountVerbExamples(instructionEl, (phrase) => {
    if (busy) {
      return;
    }
    const current = instructionEl.value.trim();
    instructionEl.value = current ? `${current}，${phrase}` : phrase;
    instructionEl.focus();
  });

  function hasSelection() {
    return Boolean(ctx.state && ctx.state.selection && ctx.state.selection.key);
  }

  function currentBase() {
    return ctx.state && typeof ctx.state.base === 'number' ? ctx.state.base : null;
  }

  function currentKeyId() {
    return particleKeyId(ctx.state && ctx.state.selection ? ctx.state.selection.key : null);
  }

  function setProposalMessage(text, isMuted = false) {
    proposalEl.textContent = text;
    proposalEl.classList.toggle('muted', isMuted);
  }

  function syncButtons() {
    const selectable = hasSelection();
    const hasPending = Boolean(pending);

    proposeBtn.disabled = busy || !selectable;
    proposeBtn.textContent = busy && busyMode === 'propose' ? '生成中...' : defaultProposeLabel;

    acceptBtn.hidden = !hasPending;
    acceptBtn.disabled = busy || !hasPending;
    acceptBtn.textContent = busy && busyMode === 'accept' ? '应用中...' : defaultAcceptLabel;

    discardBtn.hidden = !hasPending;
    discardBtn.disabled = busy || !hasPending;

    for (const btn of exampleButtons) {
      btn.disabled = busy || !selectable;
    }
  }

  function clearPending(message = '', isMuted = true) {
    pending = null;
    if (message) {
      setProposalMessage(message, isMuted);
    }
    syncButtons();
  }

  function isProposalFresh(expectedBase, expectedKeyId, proposedLayer) {
    if (expectedBase === null || !expectedKeyId) {
      return false;
    }
    if (currentBase() !== expectedBase) {
      return false;
    }
    if (currentKeyId() !== expectedKeyId) {
      return false;
    }
    if (proposedLayer && particleKeyId(proposedLayer.key) !== expectedKeyId) {
      return false;
    }
    return true;
  }

  async function handlePropose() {
    if (busy) {
      return;
    }

    const text = instructionEl.value.trim();
    if (!text) {
      ctx.note('请输入编辑指令', true);
      instructionEl.focus();
      return;
    }

    const layer = ctx.getLayer();
    const lockedBase = currentBase();
    const lockedKeyId = particleKeyId(layer ? layer.key : null);
    if (!layer || !lockedKeyId || lockedBase === null) {
      ctx.note('请先在画布或面板中选择一个粒子', true);
      return;
    }

    pending = null;
    busy = true;
    busyMode = 'propose';
    setProposalMessage('正在分析指令并生成建议...', true);
    syncButtons();

    try {
      const result = await post('/plan', { text, layer });
      if (!result || !result.layer || !particleKeyId(result.layer.key)) {
        throw new Error('建议结果缺少有效的粒子图层');
      }

      // Guard against selection switches or edits that occurred while /plan was in flight.
      if (!isProposalFresh(lockedBase, lockedKeyId, result.layer)) {
        clearPending('当前选区或编辑版本已变化，建议已过期，请重新生成。', true);
        ctx.note('选区或版本已变化，已忽略过期建议', true);
        return;
      }

      pending = {
        base: lockedBase,
        keyId: lockedKeyId,
        layer: result.layer,
        summary: result.summary || '',
        engine: result.engine || '',
      };
      setProposalMessage(formatProposalSummary(pending.summary, pending.layer), false);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      clearPending(`生成建议失败：${msg}`, true);
      ctx.note(`生成建议失败：${msg}`, true);
    } finally {
      busy = false;
      busyMode = '';
      syncButtons();
    }
  }

  async function handleAccept() {
    if (busy || !pending) {
      return;
    }

    const candidate = pending;
    if (!isProposalFresh(candidate.base, candidate.keyId, candidate.layer)) {
      clearPending('当前选区或编辑版本已变化，已阻止过期建议应用。', true);
      ctx.note('选区或版本已变化，已阻止过期建议应用', true);
      return;
    }

    busy = true;
    busyMode = 'accept';
    syncButtons();

    try {
      // Pass the locked base revision explicitly so the backend also rejects stale applies.
      await ctx.send(
        {
          op: 'apply',
          base: candidate.base,
          layers: [candidate.layer],
        },
        true,
      );
      pending = null;
      const appliedSummary = (candidate.summary || '')
        .replace(/\s*[（(]\s*offline\s*[)）]\s*$/i, '')
        .trim();
      setProposalMessage(`已应用：${appliedSummary || '建议已生效'}`, true);
      ctx.note('已应用建议');
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      pending = null;
      setProposalMessage(`采纳失败：${msg}`, true);
      ctx.note(`采纳建议失败：${msg}`, true);
    } finally {
      busy = false;
      busyMode = '';
      syncButtons();
    }
  }

  function handleDiscard() {
    if (busy) {
      return;
    }
    clearPending('已放弃当前建议。', true);
  }

  proposeBtn.addEventListener('click', handlePropose);
  acceptBtn.addEventListener('click', handleAccept);
  discardBtn.addEventListener('click', handleDiscard);
  instructionEl.addEventListener('keydown', (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      handlePropose();
    }
  });

  ctx.onUpdate((reply) => {
    // Only invalidate a pending proposal when the edit revision or selected particle changes.
    // Playback ticks (step/pose/seek) keep base and selection unchanged.
    if (pending) {
      const nextBase = reply && typeof reply.base === 'number' ? reply.base : null;
      const nextKeyId = particleKeyId(reply && reply.selection ? reply.selection.key : null);
      if (nextBase !== pending.base || nextKeyId !== pending.keyId) {
        pending = null;
        if (!busy) {
          setProposalMessage('选区或编辑版本已变更，已取消过期建议。', true);
        }
      }
    }
    syncMode();
    syncButtons();
  });

  // Ensure initial mode label and hidden/disabled states match the contract.
  syncMode();
  setProposalMessage('选择粒子后输入指令，例如“染成珊瑚粉”或“轻轻摇摆”。', true);
  syncButtons();
}
