"""CLI regression tests for scripts/authoring/rig/inspect_quality.py."""

from __future__ import annotations

import json
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from PIL import Image

if __package__:
    from . import inspect_quality, test_rig
    from .quality import playback
else:
    import inspect_quality
    import test_rig
    from quality import playback

RIG_DIR = Path(__file__).resolve().parent
QUALITY_SCRIPT = RIG_DIR / "inspect_quality.py"


class InspectQualityCliTest(unittest.TestCase):
    """Command-level tests for inspect_quality.py."""

    def _make_rig(self, tmp: Path) -> tuple[dict, Path, bytes]:
        fixture = test_rig.make_two_layer_fixture(tmp / "assets")
        raw, _, _ = test_rig.build_animated_vxrig_bytes(fixture)
        vxrig = tmp / "model.vxrig"
        vxrig.write_bytes(raw)
        return fixture, vxrig, raw

    def _run_cli(
        self, vxrig: Path, out_dir: Path, *extra: str, cwd: Path | None = None
    ) -> subprocess.CompletedProcess[str]:
        cmd = [
            sys.executable,
            str(QUALITY_SCRIPT),
            str(vxrig),
            str(out_dir),
            "--voxlet",
            test_rig.VOXLET_BIN,
            *extra,
        ]
        return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=False)

    def _write_jsonl(self, path: Path, rows: list[dict]) -> Path:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
        return path

    def test_success_outputs_json_png_mixed_jsonl_and_no_side_effects(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            fixture, vxrig, orig_bytes = self._make_rig(tmp_path)
            w, h = fixture["width"], fixture["height"]
            clip_a = self._write_jsonl(
                tmp_path / "a" / "clip.jsonl",
                [
                    {"op": "pose", "weights": {"happy": 1.0}, "frame": "f0.png"},
                    {"op": "step", "dt": 0.016, "frame": None, "draw": None},
                    {"op": "direct", "controls": {"ch_outer": 0.25}},
                ],
            )
            clip_b = self._write_jsonl(
                tmp_path / "b" / "clip.jsonl",
                [
                    {"op": "pose", "weights": {"happy": 1.0}, "frame": None, "draw": None},
                    {"op": "reset"},
                    {"op": "pose", "weights": {"happy": 0.5}, "draw": True},
                ],
            )
            out_dir = tmp_path / "out"
            res = self._run_cli(
                vxrig,
                out_dir,
                "--play",
                str(clip_a),
                "--play",
                str(clip_b),
                "--sweep",
                "--interactions",
                cwd=tmp_path,
            )
            self.assertEqual(res.returncode, 0, f"inspect_quality failed:\n{res.stdout}\n{res.stderr}")
            self.assertEqual(
                sorted(p.name for p in out_dir.iterdir()),
                [inspect_quality.DIAGNOSTICS_PNG_NAME, inspect_quality.QUALITY_JSON_NAME],
            )
            self.assertFalse((tmp_path / "f0.png").exists())
            self.assertEqual(vxrig.read_bytes(), orig_bytes)

            doc = json.loads((out_dir / inspect_quality.QUALITY_JSON_NAME).read_text(encoding="utf-8"))
            self.assertEqual(doc["schema"], inspect_quality.SCHEMA_VERSION)
            self.assertEqual((doc["asset"], doc["size"]), (fixture["sha256"], [w, h]))
            self.assertTrue(doc["ok"])
            self.assertEqual(doc["summary"]["errors"], 0)
            self.assertFalse(doc["expression"]["checked"])
            self.assertTrue(doc["deformation"]["checked"])
            self.assertEqual(doc["deformation"]["interaction_frames"], 0)
            self.assertNotIn("reason", doc["deformation"])
            self.assertIsInstance(doc["findings"], list)
            clip_items = doc["deformation"]["clips"]
            names = [item["name"] for item in clip_items]
            self.assertEqual((len(names), len(set(names))), (3, 3))
            self.assertIn("$sweep", names)
            self.assertNotIn("$interactions", names)
            non_sweep = sorted(item["frames"] for item in clip_items if item["name"] != "$sweep")
            self.assertEqual(non_sweep, [1, 3])
            with Image.open(out_dir / inspect_quality.DIAGNOSTICS_PNG_NAME) as img:
                self.assertEqual(img.size, (w, h))

            _, multi_spec, payload = test_rig.parse_vxrig(orig_bytes)
            multi_spec["fields"].append(
                {
                    "local": False,
                    "rect": [0, 0, 2, 2],
                    "axes": [{"channel": "ch_spring", "knots": [-1.0, 0.0, 1.0]}],
                    "offset": len(payload),
                }
            )
            multi_raw_json = test_rig.encode_spec_json(multi_spec)
            multi_vxrig = tmp_path / "multi.vxrig"
            multi_vxrig.write_bytes(
                test_rig.VXLRIG_MAGIC
                + struct.pack("<I", len(multi_raw_json))
                + multi_raw_json
                + payload
                + (b"\x00" * (3 * 2 * 2 * 4))
            )
            out_multi = tmp_path / "out_interactions"
            res_multi = self._run_cli(multi_vxrig, out_multi, "--interactions", cwd=tmp_path)
            self.assertEqual(
                res_multi.returncode,
                0,
                f"inspect_quality --interactions failed:\n{res_multi.stdout}\n{res_multi.stderr}",
            )
            doc_multi = json.loads(
                (out_multi / inspect_quality.QUALITY_JSON_NAME).read_text(encoding="utf-8")
            )
            self.assertTrue(doc_multi["ok"])
            self.assertTrue(doc_multi["deformation"]["checked"])
            self.assertEqual(doc_multi["deformation"]["interaction_frames"], 4)
            multi_clips = doc_multi["deformation"]["clips"]
            self.assertEqual([item["name"] for item in multi_clips], ["$interactions"])
            self.assertEqual(multi_clips[0]["frames"], 4)

    def test_interactions_only_without_eligible_combinations_reports_reason(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            _, vxrig, _ = self._make_rig(tmp_path)
            rep_default, _, _ = inspect_quality.inspect_quality(vxrig, tmp_path / "def", test_rig.VOXLET_BIN)
            rep_inter, _, _ = inspect_quality.inspect_quality(
                vxrig, tmp_path / "inter", test_rig.VOXLET_BIN, interactions=True
            )
            self.assertEqual(rep_default["deformation"], {"checked": False, "reason": "not checked"})
            self.assertEqual(
                rep_inter["deformation"],
                {"checked": False, "reason": "no eligible channel combinations", "interaction_frames": 0},
            )

    def test_error_findings_return_exit_code_1_with_report(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            _, vxrig, _ = self._make_rig(tmp_path)
            out_dir = tmp_path / "out_err"
            res = self._run_cli(vxrig, out_dir, "--profile", "portrait-v1")
            self.assertEqual(res.returncode, 1, f"expected rc=1:\n{res.stdout}\n{res.stderr}")
            doc = json.loads((out_dir / inspect_quality.QUALITY_JSON_NAME).read_text(encoding="utf-8"))
            self.assertFalse(doc["ok"])
            self.assertGreater(doc["summary"]["errors"], 0)
            self.assertTrue(doc["expression"]["checked"])
            self.assertEqual(doc["expression"]["probes"], 0)
            self.assertTrue((out_dir / inspect_quality.DIAGNOSTICS_PNG_NAME).is_file())

    def test_refuses_non_empty_dest_dir(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            _, vxrig, _ = self._make_rig(tmp_path)
            out_dir = tmp_path / "non_empty"
            out_dir.mkdir()
            sentinel = out_dir / "keep.txt"
            sentinel.write_text("keep", encoding="utf-8")
            res = self._run_cli(vxrig, out_dir)
            self.assertEqual(res.returncode, 2)
            self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")
            self.assertEqual([p.name for p in out_dir.iterdir()], ["keep.txt"])

    def test_load_clip_rejects_invalid_clips(self) -> None:
        cases = {
            "empty_clip": "",
            "no_samples_clip": '{"op":"reset"}\n',
            "dup_key_clip": '{"op":"direct","op":"direct"}\n',
            "nan_clip": '{"op":"step","dt":NaN}\n',
            "inf_clip": '{"op":"step","dt":Infinity}\n',
            "unsafe_frame": '{"op":"pose","weights":{"happy":1.0},"frame":"../escape.png"}\n',
            "unknown_op_frame": '{"op":"render","frame":"evil.png"}\n',
        }
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            _, vxrig, _ = self._make_rig(tmp_path)
            for case, body in cases.items():
                with self.subTest(case=case):
                    clip = tmp_path / f"{case}.jsonl"
                    clip.write_text(body, encoding="utf-8")
                    with self.assertRaises(ValueError):
                        playback.load_clip(clip, test_rig.VOXLET_BIN, vxrig)
                    self.assertFalse((tmp_path / "escape.png").exists())
                    self.assertFalse((tmp_path / "evil.png").exists())

    def test_rejects_invalid_cli_inputs(self) -> None:
        lm_cases = {
            "dup_key_landmarks": '{"version":1,"version":1}',
            "nan_landmarks": '{"version":NaN}',
            "null_landmarks": "null",
        }
        cases = ("missing_vxrig", "corrupt_vxrig", *lm_cases, "unknown_op_clip")
        for case in cases:
            with self.subTest(case=case), tempfile.TemporaryDirectory() as tmp:
                tmp_path = Path(tmp)
                _, vxrig, _ = self._make_rig(tmp_path)
                extra: list[str] = []
                target = vxrig
                if case == "missing_vxrig":
                    target = tmp_path / "missing.vxrig"
                elif case == "corrupt_vxrig":
                    target = tmp_path / "corrupt.vxrig"
                    target.write_bytes(b"NOT-A-VALID-VXLRIG")
                elif case in lm_cases:
                    lm = tmp_path / "landmarks.json"
                    lm.write_text(lm_cases[case], encoding="utf-8")
                    extra = ["--landmarks", str(lm)]
                else:
                    clip = tmp_path / "bad.jsonl"
                    clip.write_text('{"op":"render","frame":"evil.png"}\n', encoding="utf-8")
                    extra = ["--play", str(clip)]
                out_dir = tmp_path / "should_not_exist"
                res = self._run_cli(target, out_dir, *extra, cwd=tmp_path)
                self.assertEqual(res.returncode, 2, f"case={case}:\n{res.stdout}\n{res.stderr}")
                self.assertFalse(out_dir.exists())
                self.assertFalse((tmp_path / "evil.png").exists())

    def test_writes_png_before_json_and_preserves_existing_json_on_race(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            _, vxrig, _ = self._make_rig(tmp_path)
            out_dir = tmp_path / "race_out"
            png_path = out_dir / inspect_quality.DIAGNOSTICS_PNG_NAME
            json_path = out_dir / inspect_quality.QUALITY_JSON_NAME
            orig_save = Image.Image.save

            def save_and_race(img: Image.Image, *args, **kwargs) -> None:
                self.assertFalse(json_path.exists())
                orig_save(img, *args, **kwargs)
                json_path.write_text("existing", encoding="utf-8")

            with mock.patch.object(Image.Image, "save", save_and_race):
                with self.assertRaises(FileExistsError):
                    inspect_quality.inspect_quality(vxrig, out_dir, test_rig.VOXLET_BIN)
            self.assertFalse(png_path.exists())
            self.assertEqual(json_path.read_text(encoding="utf-8"), "existing")


if __name__ == "__main__":
    unittest.main()
