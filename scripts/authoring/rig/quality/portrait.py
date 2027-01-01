"""Static contract diagnostics for the portrait-v1 public expression profile."""

from __future__ import annotations

import struct
from typing import Any

PROFILE = "portrait-v1"

_BIPOLAR = (
    "yaw",
    "pitch",
    "roll",
    "breath",
    "gaze_x",
    "gaze_y",
    "brow_l",
    "brow_r",
    "brow_tilt",
    "lid_l",
    "lid_r",
    "smile",
)
_UNIPOLAR = ("blink_l", "blink_r", "joy", "blush", "mouth_open", "mouth_round")
CHANNELS: dict[str, list[float]] = {
    **{k: [-1.0, 1.0] for k in _BIPOLAR},
    **{k: [0.0, 1.0] for k in _UNIPOLAR},
}
PRESETS: tuple[str, ...] = ("neutral", "curious", "surprise", "worry", "joy", "shy", "focus", "sad")
VISEMES: tuple[str, ...] = ("A", "I", "U", "E", "O", "M", "rest")

_BLINK: tuple[str, ...] = ("blink_l", "blink_r")
_MOUTH = frozenset(("mouth_open", "mouth_round", "smile"))


def _f32(value: Any) -> float:
    v = struct.unpack("<f", struct.pack("<f", float(value)))[0]
    return 0.0 if v == 0.0 else v


def _err(code: str, message: str, hint: str, **extra: Any) -> dict[str, Any]:
    return {"severity": "error", "code": code, "message": message, "hint": hint, **extra}


def _vec(values: dict[str, Any]) -> tuple[tuple[str, float], ...]:
    return tuple(sorted((k, fv) for k, v in values.items() if (fv := _f32(v)) != 0.0))


def _check_standard_group(
    kind: str,
    names: tuple[str, ...],
    zero_name: str,
    table: dict[str, dict[str, Any]],
    findings: list[dict[str, Any]],
) -> None:
    label = kind.capitalize()
    seen: dict[tuple[tuple[str, float], ...], str] = {}
    for name in names:
        if name not in table:
            findings.append(
                _err(
                    f"portrait.missing_{kind}",
                    f"Missing required {PROFILE} {kind} '{name}'.",
                    f"Define {kind} '{name}' in {kind}s.",
                    **{kind: name},
                )
            )
            continue
        values = table[name]
        if name == zero_name:
            if any(_f32(v) != 0.0 for v in values.values()):
                findings.append(
                    _err(
                        f"portrait.{zero_name}_nonzero",
                        f"{label} '{zero_name}' must be all-zero.",
                        f"Set all channels in '{zero_name}' to 0 or leave it empty.",
                        **{kind: name},
                    )
                )
            continue
        vec = _vec(values)
        if not vec:
            findings.append(
                _err(
                    f"portrait.{kind}_zero",
                    f"Standard {kind} '{name}' must not be all-zero.",
                    f"Assign distinct non-zero channels to {kind} '{name}'.",
                    **{kind: name},
                )
            )
        elif vec in seen:
            other = seen[vec]
            findings.append(
                _err(
                    f"portrait.{kind}_duplicate",
                    f"{label} '{name}' is equivalent to '{other}'.",
                    f"Differentiate {kind} '{name}' from '{other}'.",
                    **{kind: name},
                )
            )
        else:
            seen[vec] = name


def check_portrait(spec: dict[str, Any]) -> list[dict[str, Any]]:
    """Validate portrait-v1 public channels, presets, visemes, and springs."""
    findings: list[dict[str, Any]] = []

    channels: dict[str, Any] = spec.get("channels", {})
    for name, (exp_lo, exp_hi) in CHANNELS.items():
        if name not in channels:
            findings.append(
                _err(
                    "portrait.missing_channel",
                    f"Missing required {PROFILE} channel '{name}'.",
                    f"Add channel '{name}' with range [{exp_lo:g}, {exp_hi:g}].",
                    channel=name,
                )
            )
            continue
        lo, hi = _f32(channels[name][0]), _f32(channels[name][1])
        if lo != exp_lo or hi != exp_hi:
            findings.append(
                _err(
                    "portrait.channel_range",
                    f"Channel '{name}' range [{lo:.9g}, {hi:.9g}] must be exactly [{exp_lo:g}, {exp_hi:g}].",
                    f"Set channel '{name}' range to [{exp_lo:g}, {exp_hi:g}].",
                    channel=name,
                )
            )

    presets: dict[str, dict[str, Any]] = spec.get("presets", {})
    _check_standard_group("preset", PRESETS, "neutral", presets, findings)
    for name in PRESETS:
        if name not in presets:
            continue
        for ch in _BLINK:
            if _f32(presets[name].get(ch, 0.0)) != 0.0:
                findings.append(
                    _err(
                        "portrait.preset_blink",
                        f"Standard preset '{name}' sets '{ch}' non-zero.",
                        f"Remove '{ch}' from '{name}'; use 'joy'/'lid_*' for squinting or a custom preset for blinks.",
                        preset=name,
                        channel=ch,
                    )
                )

    for idx, spring in enumerate(spec.get("springs", ())):
        ch = spring.get("channel")
        if ch in _BLINK:
            findings.append(
                _err(
                    "portrait.spring_blink",
                    f"Spring #{idx} targets blink channel '{ch}'.",
                    f"Retarget spring #{idx} away from '{ch}'; drive blink explicitly.",
                    spring=idx,
                    channel=ch,
                )
            )

    visemes: dict[str, dict[str, Any]] = spec.get("visemes", {})
    _check_standard_group("viseme", VISEMES, "rest", visemes, findings)
    for name in sorted(visemes):
        is_std = name in VISEMES
        for ch in sorted(visemes[name]):
            if ch in _MOUTH or (not is_std and ch not in CHANNELS):
                continue
            if is_std:
                findings.append(
                    _err(
                        "portrait.viseme_channel",
                        f"Viseme '{name}' uses disallowed channel '{ch}'.",
                        f"Remove '{ch}' from '{name}'; standard visemes only use mouth_open, mouth_round, smile.",
                        viseme=name,
                        channel=ch,
                    )
                )
            else:
                findings.append(
                    _err(
                        "portrait.viseme_channel",
                        f"Custom viseme '{name}' uses disallowed standard channel '{ch}'.",
                        f"Remove '{ch}' from '{name}'; custom visemes only use mouth_open, mouth_round, smile, or custom extension channels.",
                        viseme=name,
                        channel=ch,
                    )
                )

    return findings
