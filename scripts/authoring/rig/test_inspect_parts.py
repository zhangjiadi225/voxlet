"""CLI regression tests for scripts/authoring/rig/inspect_parts.py."""

from __future__ import annotations

import json
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import numpy as np
from PIL import Image

if __package__:
    from . import inspect_parts, test_rig
else:
    import inspect_parts
    import test_rig

RIG_DIR = Path(__file__).resolve().parent
INSPECT_SCRIPT = RIG_DIR / "inspect_parts.py"


class InspectPartsCliTest(unittest.TestCase):
    """Command-level tests for inspect_parts.py."""

    def _run(self, cmd: list[str]) -> subprocess.CompletedProcess[str]:
        return subprocess.run(cmd, capture_output=True, text=True, check=False)

    def _build_fixture(self, tmp: Path) -> tuple[dict, Path]:
        fixture = test_rig.make_two_layer_fixture(tmp / "assets")
        vxrig = tmp / "model.vxrig"
        res = self._run(
            [
                sys.executable,
                str(RIG_DIR),
                str(fixture["root"]),
                "--out",
                str(vxrig),
                "--voxlet",
                test_rig.VOXLET_BIN,
            ]
        )
        self.assertEqual(res.returncode, 0, f"rig build failed:\n{res.stdout}\n{res.stderr}")
        return fixture, vxrig

    def _run_inspect(self, vxrig: Path, out_dir: Path) -> subprocess.CompletedProcess[str]:
        return self._run(
            [sys.executable, str(INSPECT_SCRIPT), str(vxrig), str(out_dir), "--voxlet", test_rig.VOXLET_BIN]
        )

    def test_inspect_outputs_ownership_png_and_parts_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fixture, vxrig = self._build_fixture(Path(tmp))
            w, h = fixture["width"], fixture["height"]
            owners = np.frombuffer(fixture["owners"], dtype="<u2").reshape((h, w))
            out_dir = Path(tmp) / "inspect_out"
            res = self._run_inspect(vxrig, out_dir)
            self.assertEqual(res.returncode, 0, f"inspect failed:\n{res.stdout}\n{res.stderr}")

            doc = json.loads((out_dir / "parts.json").read_text(encoding="utf-8"))
            self.assertEqual(set(doc), {"asset", "size", "parts"})
            self.assertEqual(
                (doc["asset"], doc["size"], len(doc["parts"])),
                (fixture["sha256"], [w, h], len(fixture["parts"]) - 1),
            )

            with Image.open(out_dir / "ownership.png") as img:
                rgba = np.asarray(img.convert("RGBA"))
            self.assertEqual(rgba.shape, (h, w, 4))
            self.assertTrue(np.all(rgba[owners == 0, 3] == 0))

            for idx, item in enumerate(doc["parts"], start=1):
                self.assertEqual(set(item), {"index", "id", "color", "count", "box"})
                self.assertIs(type(item["index"]), int)
                self.assertIs(type(item["count"]), int)
                ys, xs = np.nonzero(owners == idx)
                expected_rgb = inspect_parts._part_color(idx)
                self.assertEqual(item["index"], idx)
                self.assertEqual(item["id"], fixture["parts"][idx])
                self.assertEqual(item["color"], list(expected_rgb))
                self.assertEqual(item["count"], int(ys.size))
                self.assertEqual(
                    item["box"], [int(xs.min()), int(ys.min()), int(xs.max()) + 1, int(ys.max()) + 1]
                )
                self.assertTrue(np.all(rgba[owners == idx] == (*expected_rgb, 255)))

    def test_part_color_unique_and_non_black(self) -> None:
        colors = [inspect_parts._part_color(i) for i in range(1, 65536)]
        self.assertTrue(
            all(
                type(c) is tuple and len(c) == 3 and all(type(v) is int and 0 <= v <= 255 for v in c)
                for c in colors
            )
        )
        self.assertNotIn((0, 0, 0), colors)
        self.assertEqual(len(set(colors)), 65535)

    def test_refuses_to_overwrite_non_empty_output_dir(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            _, vxrig = self._build_fixture(Path(tmp))
            out_dir = Path(tmp) / "non_empty"
            out_dir.mkdir()
            sentinel = out_dir / "existing.txt"
            sentinel.write_text("keep-me", encoding="utf-8")
            self.assertNotEqual(self._run_inspect(vxrig, out_dir).returncode, 0)
            self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep-me")
            self.assertEqual([p.name for p in out_dir.iterdir()], ["existing.txt"])

    def test_invalid_inputs_fail_without_leaving_output_artifacts(self) -> None:
        for case in ("missing_file", "corrupt_vxrig", "invalid_semantics"):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as tmp:
                tmp_path = Path(tmp)
                bad = tmp_path / f"{case}.vxrig"
                if case == "corrupt_vxrig":
                    bad.write_bytes(b"NOT-A-VALID-VXLRIG")
                elif case == "invalid_semantics":
                    fixture = test_rig.make_two_layer_fixture(tmp_path / "assets")
                    _, spec, motion_bin = test_rig.build_animated_vxrig_bytes(fixture)
                    spec["presets"] = {"broken": {"unknown_channel": 0.5}}
                    raw_json = test_rig.encode_spec_json(spec)
                    bad.write_bytes(
                        test_rig.VXLRIG_MAGIC
                        + struct.pack("<I", len(raw_json))
                        + raw_json
                        + fixture["rgba"]
                        + fixture["owners"]
                        + motion_bin
                    )
                out_dir = tmp_path / "should_not_exist"
                self.assertNotEqual(self._run_inspect(bad, out_dir).returncode, 0)
                self.assertFalse(out_dir.exists())

    def test_write_failure_rollback_cleans_png_when_json_unlink_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            _, vxrig = self._build_fixture(tmp_path)
            out_dir = tmp_path / "rollback_out"
            png_path = out_dir / inspect_parts.OWNERSHIP_PNG_NAME
            json_path = out_dir / inspect_parts.PARTS_JSON_NAME
            orig_unlink = Path.unlink

            def guarded_unlink(path: Path, missing_ok: bool = False) -> None:
                if path == json_path:
                    raise PermissionError("locked")
                orig_unlink(path, missing_ok=missing_ok)

            with mock.patch.object(inspect_parts.json, "dumps", side_effect=OSError("disk full")):
                with mock.patch.object(Path, "unlink", guarded_unlink):
                    with self.assertRaisesRegex(OSError, "^disk full$"):
                        inspect_parts.inspect_parts(vxrig, out_dir, test_rig.VOXLET_BIN)
            self.assertFalse(png_path.exists())
            self.assertTrue(json_path.exists())


if __name__ == "__main__":
    unittest.main()
