// Transport controls: play/pause loop, clock display, blink sequence, mood, and wind.

const SETTLE_MS = 2500;
const MOOD_TRANSITION_SEC = 0.22;
const MIN_DT = 0.016;
const MAX_DT = 0.25;
const BLINK_MAX_DT = 0.06;
const CUSTOM_MOOD = "__custom__";

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const round2 = (v) => Math.round(v * 100) / 100;
const round3 = (v) => Math.round(v * 1000) / 1000;

function hasBlinkChannels(meta) {
  const raw = meta?.channels;
  if (Array.isArray(raw)) {
    return raw.includes("blink_l") || raw.includes("blink_r");
  }
  if (raw && typeof raw === "object") {
    return (
      Object.prototype.hasOwnProperty.call(raw, "blink_l") ||
      Object.prototype.hasOwnProperty.call(raw, "blink_r")
    );
  }
  return false;
}

function isPositiveBlink(value) {
  return typeof value === "number" && Number.isFinite(value) && value > 0;
}

export function setupTransport(ctx) {
  const playBtn = document.getElementById("play");
  const clockEl = document.getElementById("clock");
  const blinkBtn = document.getElementById("blink");
  const moodEl = document.getElementById("mood");
  const windEl = document.getElementById("wind");

  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

  // Snapshot initial static mood options so preset filtering preserves localized labels and order.
  const baseMoodOptions = moodEl
    ? Array.from(moodEl.options)
        .filter((opt) => opt.value !== CUSTOM_MOOD)
        .map((opt) => ({ value: opt.value, label: opt.textContent || opt.value }))
    : [];

  let playing = false;
  let inFlight = false;
  let moodDirty = false;
  let windDirty = false;
  let pendingTransition = 0;
  let settleUntil = 0;
  let lastTickAt = 0;
  let rafId = 0;
  let blinkSeq = null;
  let blinkSupported = false;
  let needsBlinkRelease = false;
  let hasSyncedInitial = false;
  let generation = 0;

  function readWind() {
    if (!windEl) return 0;
    const raw = Number(windEl.value);
    return Number.isFinite(raw) ? round2(clamp(raw, -1, 1)) : 0;
  }

  function updateClock(time) {
    if (!clockEl) return;
    const t = typeof time === "number" && Number.isFinite(time) ? time : 0;
    clockEl.textContent = `${t.toFixed(2)}s`;
  }

  function syncUI() {
    if (playBtn) {
      playBtn.classList.toggle("active", playing);
      playBtn.setAttribute("aria-pressed", String(playing));
      playBtn.textContent = playing ? "暂停" : "播放";
    }
    if (blinkBtn) {
      blinkBtn.disabled = !blinkSupported || Boolean(blinkSeq);
    }
  }

  function setCustomMoodOption(show) {
    if (!moodEl) return;
    let opt = moodEl.querySelector(`option[value="${CUSTOM_MOOD}"]`);
    if (show) {
      if (!opt) {
        opt = document.createElement("option");
        opt.value = CUSTOM_MOOD;
        opt.textContent = "自定义";
        opt.disabled = true;
        opt.hidden = true;
        moodEl.appendChild(opt);
      }
    } else if (opt) {
      opt.remove();
    }
  }

  function syncPresets(presets) {
    if (!moodEl || !Array.isArray(presets)) return;
    const allowed = new Set(presets.filter((name) => typeof name === "string" && name.length > 0));
    const prevValue = moodEl.value;

    moodEl.textContent = "";
    const neutral = baseMoodOptions.find((opt) => opt.value === "") || { value: "", label: "中性" };
    const neutralOpt = document.createElement("option");
    neutralOpt.value = "";
    neutralOpt.textContent = neutral.label;
    moodEl.appendChild(neutralOpt);

    const added = new Set([""]);
    for (const opt of baseMoodOptions) {
      if (!opt.value || !allowed.has(opt.value) || added.has(opt.value)) continue;
      const el = document.createElement("option");
      el.value = opt.value;
      el.textContent = opt.label;
      moodEl.appendChild(el);
      added.add(opt.value);
    }

    // Append rig-defined presets not listed in the initial static markup.
    for (const name of allowed) {
      if (added.has(name)) continue;
      const el = document.createElement("option");
      el.value = name;
      el.textContent = name;
      moodEl.appendChild(el);
      added.add(name);
    }

    if (prevValue === CUSTOM_MOOD) {
      setCustomMoodOption(true);
      moodEl.value = CUSTOM_MOOD;
    } else if (added.has(prevValue)) {
      moodEl.value = prevValue;
    } else {
      moodEl.value = "";
    }
  }

  function syncFromReply(reply) {
    if (!reply || typeof reply !== "object") return;

    if (windEl && typeof reply.wind === "number" && Number.isFinite(reply.wind)) {
      windEl.value = String(round2(clamp(reply.wind, -1, 1)));
    }

    if (moodEl && reply.mood !== undefined) {
      if (reply.mood === null) {
        setCustomMoodOption(true);
        moodEl.value = CUSTOM_MOOD;
      } else if (typeof reply.mood === "string") {
        setCustomMoodOption(false);
        const hasOption = Array.from(moodEl.options).some((opt) => opt.value === reply.mood);
        if (hasOption) {
          moodEl.value = reply.mood;
        } else {
          setCustomMoodOption(true);
          moodEl.value = CUSTOM_MOOD;
        }
      }
    }

    needsBlinkRelease = isPositiveBlink(reply.blink);
  }

  function buildPoseIntent(transition) {
    const intent = {};
    const mood = moodEl ? moodEl.value : "";
    if (mood && mood !== CUSTOM_MOOD) {
      intent.weights = { [mood]: 1 };
    }

    const wind = readWind();
    if (wind !== 0) {
      intent.wind = wind;
    }

    if (transition > 0) {
      intent.transition = round3(transition);
    }
    return intent;
  }

  function buildAdjustRequest(wind, blink) {
    if (wind === null && blink === null) return null;
    const req = { op: "adjust" };
    if (wind !== null) req.wind = wind;
    if (blink !== null) req.blink = blink;
    return req;
  }

  function stopLoop() {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
  }

  function resetOnLoad() {
    generation += 1;
    playing = false;
    moodDirty = false;
    windDirty = false;
    pendingTransition = 0;
    settleUntil = 0;
    lastTickAt = 0;
    blinkSeq = null;
    needsBlinkRelease = false;
    stopLoop();
    syncUI();
  }

  function hasWork(now) {
    if (playing || moodDirty || windDirty || blinkSeq) return true;
    return !reducedMotion.matches && now < settleUntil;
  }

  function schedule() {
    if (document.hidden || inFlight || !ctx.state) return;
    if (!hasWork(performance.now())) {
      stopLoop();
      return;
    }
    if (!rafId) {
      rafId = requestAnimationFrame(tick);
    }
  }

  function armActivity({ mood = false, wind = false, transition = 0, startBlink = false } = {}) {
    const now = performance.now();
    if (!hasWork(now)) {
      lastTickAt = now;
    }
    if (mood) moodDirty = true;
    if (wind) windDirty = true;
    if (startBlink) {
      needsBlinkRelease = false;
      blinkSeq = {
        steps: reducedMotion.matches ? [1, 0] : [0.55, 1, 0.45, 0],
        index: 0,
      };
      syncUI();
    }
    if (transition > 0 && !reducedMotion.matches) {
      pendingTransition = Math.max(pendingTransition, transition);
    }
    settleUntil = reducedMotion.matches ? 0 : now + SETTLE_MS;
    schedule();
  }

  async function tick() {
    rafId = 0;
    if (document.hidden || inFlight || !ctx.state) return;

    const now = performance.now();
    if (!hasWork(now)) return;

    const blinkActive = Boolean(blinkSeq);
    const blinkStepIndex = blinkActive ? blinkSeq.index : -1;
    const sendPose = moodDirty;
    const hadWindDirty = windDirty;
    const releaseBlink = playing && !blinkActive && needsBlinkRelease;
    // Pose already carries wind; only send wind via adjust when not issuing a pose change.
    const sendWind = windDirty && !sendPose;

    const blinkValue = blinkActive
      ? round2(blinkSeq.steps[blinkStepIndex] ?? 0)
      : releaseBlink
        ? 0
        : null;
    const adjustReq = buildAdjustRequest(sendWind ? readWind() : null, blinkValue);

    const useTransition = sendPose && !reducedMotion.matches && pendingTransition > 0
      ? pendingTransition
      : 0;

    let dt;
    if (useTransition > 0 || (blinkActive && blinkStepIndex === 0)) {
      dt = 0.02;
    } else {
      const elapsed = lastTickAt ? (now - lastTickAt) / 1000 : 0.033;
      const cap = blinkActive ? BLINK_MAX_DT : MAX_DT;
      dt = round3(clamp(elapsed, MIN_DT, cap));
    }

    const intent = sendPose ? buildPoseIntent(useTransition) : null;
    const tickGen = generation;
    let poseSent = false;
    let adjustSent = false;

    if (sendPose) {
      moodDirty = false;
      windDirty = false;
      pendingTransition = 0;
    } else if (sendWind) {
      windDirty = false;
    }

    inFlight = true;
    lastTickAt = now;

    try {
      if (intent) {
        await ctx.send({ op: "pose", intent }, false);
        if (tickGen !== generation) {
          inFlight = false;
          schedule();
          return;
        }
        poseSent = true;
      }
      if (adjustReq) {
        await ctx.send(adjustReq, false);
        if (tickGen !== generation) {
          inFlight = false;
          schedule();
          return;
        }
        adjustSent = true;
        if (releaseBlink) {
          needsBlinkRelease = false;
        }
        if (blinkActive && blinkSeq && blinkSeq.index === blinkStepIndex) {
          blinkSeq.index += 1;
          if (blinkSeq.index >= blinkSeq.steps.length) {
            blinkSeq = null;
            syncUI();
          }
        }
      }
      await ctx.send({ op: "step", dt }, true);

      inFlight = false;
      schedule();
    } catch (err) {
      inFlight = false;
      if (tickGen !== generation) {
        schedule();
        return;
      }
      if (err && err.cancelled) {
        // Queue cancellation from undo/redo: keep playback and latest user intent,
        // and only restore unsent flags so already-succeeded ops are not replayed.
        if (sendPose && !poseSent) {
          moodDirty = true;
          if (hadWindDirty) {
            windDirty = true;
          }
          if (useTransition > 0 && !reducedMotion.matches) {
            pendingTransition = Math.max(pendingTransition, useTransition);
          }
        } else if (sendWind && !adjustSent) {
          windDirty = true;
        }
        schedule();
        return;
      }
      playing = false;
      moodDirty = false;
      windDirty = false;
      pendingTransition = 0;
      settleUntil = 0;
      lastTickAt = 0;
      if (blinkSeq) {
        blinkSeq = null;
      }
      if (isPositiveBlink(ctx.state?.blink)) {
        needsBlinkRelease = true;
      }
      syncUI();
    }
  }

  if (playBtn) {
    playBtn.addEventListener("click", () => {
      playing = !playing;
      if (playing) {
        lastTickAt = performance.now();
        syncUI();
        schedule();
      } else {
        settleUntil = 0;
        lastTickAt = 0;
        syncUI();
        if (!hasWork(performance.now())) {
          stopLoop();
        }
      }
    });
  }

  if (blinkBtn) {
    blinkBtn.addEventListener("click", () => {
      if (!blinkSupported || blinkSeq) return;
      armActivity({ startBlink: true });
    });
  }

  if (moodEl) {
    moodEl.addEventListener("change", () => {
      if (moodEl.value === CUSTOM_MOOD) return;
      setCustomMoodOption(false);
      armActivity({ mood: true, transition: MOOD_TRANSITION_SEC });
    });
  }

  if (windEl) {
    windEl.addEventListener("input", () => {
      armActivity({ wind: true });
    });
  }

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) {
      stopLoop();
    } else if (hasWork(performance.now())) {
      lastTickAt = performance.now();
      schedule();
    }
  });

  window.addEventListener("pagehide", () => {
    stopLoop();
  });

  ctx.onUpdate((reply, op) => {
    if (op === "describe") {
      if (reply && typeof reply === "object") {
        blinkSupported = hasBlinkChannels(reply);
        syncPresets(reply.presets);
        if (!hasSyncedInitial) {
          hasSyncedInitial = true;
          syncFromReply(reply);
        }
      }
      syncUI();
    } else if (op === "load") {
      resetOnLoad();
      hasSyncedInitial = true;
      syncFromReply(reply);
      syncUI();
    }
    if (reply && typeof reply.time === "number") {
      updateClock(reply.time);
    }
  });

  // Initialize UI without issuing any requests so freshly loaded state is untouched.
  if (ctx.meta) {
    blinkSupported = hasBlinkChannels(ctx.meta);
    syncPresets(ctx.meta.presets);
  }
  if (ctx.state) {
    hasSyncedInitial = true;
    syncFromReply(ctx.state);
  }
  updateClock(ctx.state ? ctx.state.time : 0);
  syncUI();
}
