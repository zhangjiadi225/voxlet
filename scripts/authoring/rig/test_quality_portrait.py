"""Unittest suite for portrait-v1 static rules, recipe opt-in, and expression probes."""

from __future__ import annotations

import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

RIG_DIR = Path(__file__).resolve().parent

if __package__:
    from .layers import load_layers
    from .quality import expression as expression_mod
    from .quality.portrait import check_portrait
    from .recipe import compile_recipe
    from .test_rig import VOXLET_BIN, make_two_layer_fixture, parse_vxrig
else:
    from layers import load_layers
    from quality import expression as expression_mod
    from quality.portrait import check_portrait
    from recipe import compile_recipe
    from test_rig import VOXLET_BIN, make_two_layer_fixture, parse_vxrig

_SIGNED = (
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
_UNIT = ("blink_l", "blink_r", "joy", "blush", "mouth_open", "mouth_round")
_BASE_PRESETS: dict[str, dict[str, float]] = {
    "neutral": {},
    "curious": {"brow_l": 0.4, "brow_r": -0.2, "roll": 0.15, "gaze_x": 0.2},
    "surprise": {"brow_l": 0.8, "brow_r": 0.8, "lid_l": -0.5, "lid_r": -0.5, "pitch": -0.1},
    "worry": {"brow_l": -0.3, "brow_r": -0.3, "brow_tilt": 0.6, "smile": -0.2},
    "joy": {"joy": 0.8, "smile": 0.7, "lid_l": 0.3, "lid_r": 0.3, "blush": 0.3},
    "shy": {"blush": 0.7, "gaze_x": -0.3, "gaze_y": 0.2, "lid_l": 0.2, "lid_r": 0.2, "smile": 0.2},
    "focus": {"brow_l": -0.2, "brow_r": -0.2, "lid_l": 0.25, "lid_r": 0.25, "yaw": 0.1},
    "sad": {"brow_tilt": 0.5, "lid_l": 0.35, "lid_r": 0.35, "smile": -0.4, "pitch": 0.15},
}
_BASE_VISEMES: dict[str, dict[str, float]] = {
    "A": {"mouth_open": 0.85, "mouth_round": 0.15},
    "I": {"mouth_open": 0.30, "smile": 0.55},
    "U": {"mouth_open": 0.25, "mouth_round": 0.85},
    "E": {"mouth_open": 0.50, "smile": 0.25},
    "O": {"mouth_open": 0.65, "mouth_round": 0.80},
    "M": {"mouth_round": 0.10, "smile": -0.20},
    "rest": {},
}


def _spring(channel: str, source: str, order: int = 0, gain: float = 0.5) -> dict[str, Any]:
    return {
        "channel": channel,
        "omega": 8.0,
        "zeta": 0.4,
        "terms": [{"source": source, "order": order, "absolute": False, "gain": gain}],
    }


def _portrait_spec(fixture: dict[str, Any] | None = None) -> dict[str, Any]:
    w, h = (fixture["width"], fixture["height"]) if fixture else (12, 10)
    return {
        "asset": fixture["sha256"] if fixture else "0" * 64,
        "size": [w, h],
        "local": [0, 0, w, h],
        "step": 3,
        "parts": list(fixture["parts"]) if fixture else ["", "body", "fin"],
        "channels": {**{c: [-1.0, 1.0] for c in _SIGNED}, **{c: [0.0, 1.0] for c in _UNIT}},
        "fields": [],
        "overlays": [],
        "springs": [],
        "presets": copy.deepcopy(_BASE_PRESETS),
        "visemes": copy.deepcopy(_BASE_VISEMES),
    }


def _strand_components(channels: dict[str, list[float]], w: int, h: int) -> list[dict[str, Any]]:
    return [
        {
            "type": "strand",
            "channel": ch,
            "box": [0, 0, w, h],
            "pivot": [0.0, 0.0],
            "shift": [0.5, 0.0],
            "knots": 3,
            "steps": 1,
        }
        for ch in channels
    ]


class PortraitQualityTest(unittest.TestCase):
    def _run_rig(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(RIG_DIR), *args],
            capture_output=True,
            text=True,
            check=False,
        )

    def _assert_findings(self, findings: Any) -> list[dict[str, Any]]:
        self.assertIsInstance(findings, list)
        json.dumps(findings, allow_nan=False)
        for item in findings:
            self.assertIsInstance(item, dict)
            self.assertIn(item.get("severity"), ("error", "review"))
            for key in ("code", "message", "hint"):
                self.assertIsInstance(item.get(key), str)
                self.assertTrue(item[key].strip(), f"empty finding field '{key}'")
        return [item for item in findings if item["severity"] == "error"]

    def _build_motion_rig(
        self, tmp: Path, name: str, spec: dict[str, Any], fixture: dict[str, Any]
    ) -> tuple[Path, dict[str, Any]]:
        mdir = tmp / f"motion_{name}"
        mdir.mkdir()
        (mdir / "motion.bin").write_bytes(b"")
        mjson = mdir / "motion.json"
        mjson.write_text(json.dumps({"spec": spec, "payload": "motion.bin"}), encoding="utf-8")
        out = tmp / f"{name}.vxrig"
        res = self._run_rig(
            str(fixture["root"]),
            "--motion",
            str(mjson),
            "--out",
            str(out),
            "--voxlet",
            VOXLET_BIN,
        )
        self.assertEqual(res.returncode, 0, res.stderr or res.stdout)
        _, built_spec, _ = parse_vxrig(out.read_bytes())
        return out, built_spec

    def test_valid_profile_and_extensions(self) -> None:
        self.assertEqual(check_portrait(_portrait_spec()), [])
        ext = _portrait_spec()
        ext["channels"].update({"aux_sway": [-1.0, 1.0], "aux_glow": [0.0, 1.0]})
        ext["springs"].append(_spring("aux_sway", "yaw", order=1, gain=-0.25))
        ext["presets"].update(
            {
                "aux_pose": {"roll": -0.25, "aux_sway": 0.4},
                "closed_eyes": {"blink_l": 1.0, "blink_r": 1.0},
            }
        )
        ext["visemes"]["custom_v"] = {"mouth_open": 0.4, "aux_sway": 0.2}
        self.assertEqual(check_portrait(ext), [])

    def test_static_rejects_profile_violations(self) -> None:
        def drop_gaze_x(s: dict[str, Any]) -> None:
            del s["channels"]["gaze_x"]
            for p in s["presets"].values():
                p.pop("gaze_x", None)

        def add_indirect_blink_spring(s: dict[str, Any]) -> None:
            s["channels"]["aux_spring"] = [-1.0, 1.0]
            s["springs"].extend(
                [_spring("aux_spring", "joy", 0, 0.6), _spring("blink_r", "aux_spring", 0, 0.6)]
            )

        mutators = (
            ("signed_range", lambda s: s["channels"].__setitem__("yaw", [0.0, 1.0])),
            ("unit_range", lambda s: s["channels"].__setitem__("blink_l", [-1.0, 1.0])),
            ("scaled_range", lambda s: s["channels"].__setitem__("mouth_open", [0.0, 2.0])),
            ("missing_channel", drop_gaze_x),
            ("missing_preset", lambda s: s["presets"].pop("focus")),
            ("missing_viseme", lambda s: s["visemes"].pop("U")),
            ("preset_blink_l", lambda s: s["presets"]["joy"].__setitem__("blink_l", 0.5)),
            ("preset_blink_r", lambda s: s["presets"]["shy"].__setitem__("blink_r", 0.4)),
            ("spring_blink_direct", lambda s: s["springs"].append(_spring("blink_l", "joy"))),
            ("spring_blink_wind", lambda s: s["springs"].append(_spring("blink_l", "$wind"))),
            ("spring_blink_indirect", add_indirect_blink_spring),
            ("viseme_eye_pollution", lambda s: s["visemes"]["A"].__setitem__("lid_l", 0.25)),
            ("viseme_eye_zero_pollution", lambda s: s["visemes"]["A"].__setitem__("lid_l", 0.0)),
            ("viseme_brow_zero_pollution", lambda s: s["visemes"]["I"].__setitem__("brow_l", 0.0)),
            ("viseme_blink_pollution", lambda s: s["visemes"]["O"].__setitem__("blink_l", 0.3)),
            ("viseme_non_mouth", lambda s: s["visemes"]["E"].__setitem__("blush", 0.4)),
            (
                "custom_viseme_std_channel",
                lambda s: s["visemes"].__setitem__("custom_v", {"mouth_open": 0.4, "lid_l": 0.2}),
            ),
            ("neutral_nonzero", lambda s: s["presets"].__setitem__("neutral", {"smile": 0.2})),
            ("rest_nonzero", lambda s: s["visemes"].__setitem__("rest", {"mouth_open": 0.2})),
            ("preset_zero_like_neutral", lambda s: s["presets"].__setitem__("sad", {})),
            ("viseme_zero_like_rest", lambda s: s["visemes"].__setitem__("M", {})),
            ("duplicate_preset", lambda s: s["presets"].__setitem__("sad", dict(s["presets"]["worry"]))),
            ("duplicate_viseme", lambda s: s["visemes"].__setitem__("O", dict(s["visemes"]["U"]))),
        )
        for name, mutate in mutators:
            with self.subTest(case=name):
                spec = _portrait_spec()
                mutate(spec)
                self.assertTrue(self._assert_findings(check_portrait(spec)), f"expected error for '{name}'")

    def test_static_f32_precision(self) -> None:
        for lo, hi in ((-1.0, 1.0 + 5e-7), (-1.0 - 5e-7, 1.0)):
            spec = _portrait_spec()
            spec["channels"]["yaw"] = [lo, hi]
            self.assertEqual(
                [f["code"] for f in self._assert_findings(check_portrait(spec))], ["portrait.channel_range"]
            )

        spec = _portrait_spec()
        spec["channels"]["yaw"] = [-1.0 - 1e-9, 1.0 + 1e-9]
        self.assertEqual(check_portrait(spec), [])

        spec = _portrait_spec()
        spec["presets"]["sad"] = {"smile": 1e-7}
        self.assertEqual(check_portrait(spec), [])

        spec = _portrait_spec()
        spec["presets"]["worry"] = {"smile": 0.5}
        spec["presets"]["sad"] = {"smile": 0.5 + 1e-7}
        self.assertEqual(check_portrait(spec), [])

        spec = _portrait_spec()
        spec["presets"]["worry"] = {"smile": 0.5}
        spec["presets"]["sad"] = {"smile": 0.5 + 1e-9}
        self.assertEqual(
            [f["code"] for f in self._assert_findings(check_portrait(spec))], ["portrait.preset_duplicate"]
        )

    def test_recipe_expression_profile_opt_in(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            fixture = make_two_layer_fixture(tmp / "assets")
            w, h = fixture["width"], fixture["height"]

            def write(name: str, obj: dict[str, Any]) -> Path:
                path = tmp / name
                path.write_text(json.dumps(obj), encoding="utf-8")
                return path

            legacy = {
                "version": 1,
                "size": [w, h],
                "sha256": fixture["sha256"],
                "channels": {"ch_custom": [-1.0, 1.0]},
                "presets": {"mood_a": {"ch_custom": 0.5}},
                "visemes": {"v0": {"ch_custom": -0.25}},
                "components": _strand_components({"ch_custom": [-1.0, 1.0]}, w, h),
            }
            _, _, _, _, _, _, legacy_spec, _ = compile_recipe(
                write("legacy.json", legacy),
                fixture["root"],
                load_layers,
                [],
            )
            self.assertNotIn("expression_profile", legacy_spec)
            for label, profile in (
                ("unknown", "portrait-v2"),
                ("empty", ""),
                ("non_str", 123),
                ("mismatch", "portrait-v1"),
            ):
                with self.subTest(reject=label), self.assertRaises(ValueError):
                    compile_recipe(
                        write(f"bad_{label}.json", {**legacy, "expression_profile": profile}),
                        fixture["root"],
                        load_layers,
                        [],
                    )

            p_spec = _portrait_spec(fixture)
            valid = {
                "version": 1,
                "size": [w, h],
                "sha256": fixture["sha256"],
                "expression_profile": "portrait-v1",
                "channels": p_spec["channels"],
                "presets": {**p_spec["presets"], "closed_eyes": {"blink_l": 1.0, "blink_r": 1.0}},
                "visemes": p_spec["visemes"],
                "components": _strand_components(p_spec["channels"], w, h),
            }
            bad_portrait = copy.deepcopy(valid)
            bad_portrait["presets"]["joy"]["blink_l"] = 0.5
            with self.assertRaises(ValueError):
                compile_recipe(
                    write("bad_portrait.json", bad_portrait),
                    fixture["root"],
                    load_layers,
                    [],
                )

            out = tmp / "portrait.vxrig"
            res = self._run_rig(
                str(fixture["root"]),
                "--recipe",
                str(write("valid.json", valid)),
                "--out",
                str(out),
                "--voxlet",
                VOXLET_BIN,
            )
            self.assertEqual(res.returncode, 0, res.stderr or res.stdout)
            _, built_spec, _ = parse_vxrig(out.read_bytes())
            self.assertNotIn("expression_profile", built_spec)
            self.assertEqual(check_portrait(built_spec), [])

    def test_analyze_expression_native_probes(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            fixture = make_two_layer_fixture(tmp / "assets")
            ok_spec = _portrait_spec(fixture)
            ok_spec["channels"]["aux_sway"] = [-1.0, 1.0]
            ok_spec["springs"].append(_spring("aux_sway", "yaw", order=1, gain=-0.25))
            ok_spec["presets"]["closed_eyes"] = {"blink_l": 1.0, "blink_r": 1.0}
            ok_rig, ok_built = self._build_motion_rig(tmp, "ok", ok_spec, fixture)

            with mock.patch.object(expression_mod, "run_native", wraps=expression_mod.run_native) as spy:
                report = expression_mod.analyze_expression(ok_built, VOXLET_BIN, ok_rig)
            json.dumps(report, allow_nan=False)
            self.assertEqual(
                (report["profile"], report["static_checked"], report["dynamic_checked"], report["probes"]),
                ("portrait-v1", True, True, 48),
            )
            self.assertEqual(self._assert_findings(report["findings"]), [])
            spy.assert_called_once()
            reqs = spy.call_args.args[2]
            self.assertEqual(len(reqs), 48)
            self.assertTrue(set(_BASE_PRESETS).issubset({k for r in reqs for k in r.get("weights", {})}))
            self.assertTrue(set(_BASE_VISEMES).issubset({r["viseme"] for r in reqs if "viseme" in r}))

            bad_spec = _portrait_spec(fixture)
            bad_spec["presets"]["joy"]["blink_l"] = 0.5
            bad_rig, bad_built = self._build_motion_rig(tmp, "bad", bad_spec, fixture)
            with mock.patch.object(expression_mod, "run_native") as mocked:
                bad_report = expression_mod.analyze_expression(bad_built, VOXLET_BIN, bad_rig)
            json.dumps(bad_report, allow_nan=False)
            self.assertEqual(
                (
                    bad_report["profile"],
                    bad_report["static_checked"],
                    bad_report["dynamic_checked"],
                    bad_report["probes"],
                ),
                ("portrait-v1", True, False, 0),
            )
            mocked.assert_not_called()
            self.assertTrue(self._assert_findings(bad_report["findings"]))

    def test_analyze_expression_detects_native_mismatch(self) -> None:
        spec = _portrait_spec()
        zeros = {ch: 0.0 for ch in spec["channels"]}
        for label, make_reply in (
            ("missing_key", lambda: {k: v for k, v in zeros.items() if k != "blink_l"}),
            ("wrong_value", lambda: {**zeros, "blink_l": 0.5}),
        ):
            with self.subTest(case=label):
                with mock.patch.object(
                    expression_mod,
                    "run_native",
                    side_effect=lambda _v, _r, reqs: [make_reply() for _ in reqs],
                ):
                    report = expression_mod.analyze_expression(spec, "voxlet", Path("mock.vxrig"))
                self.assertTrue(report["static_checked"] and report["dynamic_checked"])
                self.assertEqual(report["probes"], 48)
                errors = self._assert_findings(report["findings"])
                matched = [
                    e for e in errors if isinstance(e.get("probe"), str) and e.get("channel") == "blink_l"
                ]
                self.assertTrue(matched, f"expected probe/channel error for '{label}'")


if __name__ == "__main__":
    unittest.main()
