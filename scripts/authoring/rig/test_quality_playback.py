"""Unit tests for scripts/authoring/rig/quality/playback.py."""

from __future__ import annotations

import json
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

if __package__:
    from .quality import playback
else:
    from quality import playback

_RIG = Path("dummy.vxrig")


def _fake_run(
    reply: bytes | Exception,
    sent: list[list[dict]] | None = None,
    cmds: list[list[str]] | None = None,
):
    def _runner(cmd, *, input=None, stdout=None, **kwargs):
        if cmds is not None:
            cmds.append(list(cmd))
        if sent is not None and input:
            sent.append([json.loads(line) for line in input.decode("utf-8").splitlines() if line.strip()])
        if isinstance(reply, Exception):
            raise reply
        if hasattr(stdout, "write"):
            stdout.write(reply)
            return subprocess.CompletedProcess(cmd, 0, stdout=b"", stderr=b"")
        return subprocess.CompletedProcess(cmd, 0, stdout=reply, stderr=b"")

    return _runner


def _ok_lines(count: int) -> bytes:
    return "".join(f'{{"ok":true,"controls":{{"i":{i}}}}}\n' for i in range(count)).encode("utf-8")


class PlaybackUnitTest(unittest.TestCase):
    """Focused unit tests for native playback protocol and clip validation."""

    def test_native_error_replies_timeout_and_no_frame_in_run_native(self) -> None:
        two_reqs = [{"op": "reset"}, {"op": "step", "dt": 0.016}]
        cases = (
            ("missing_reply", two_reqs, _ok_lines(1)),
            ("native_error", [{"op": "reset"}], b'{"ok":false,"error":"bad"}\n'),
            ("timeout", [{"op": "reset"}], subprocess.TimeoutExpired(["voxlet"], 120)),
            ("bool_value", [{"op": "reset"}], b'{"ok":true,"controls":{"a":true}}\n'),
            ("nan_value", [{"op": "reset"}], b'{"ok":true,"controls":{"a":NaN}}\n'),
            ("huge_int", [{"op": "reset"}], f'{{"ok":true,"controls":{{"a":{10**400}}}}}\n'.encode("utf-8")),
        )
        for name, reqs, reply in cases:
            with self.subTest(case=name), patch.object(playback.subprocess, "run", _fake_run(reply)):
                with self.assertRaises(ValueError):
                    playback.run_native("voxlet", _RIG, reqs)

        with patch.object(playback.subprocess, "run") as mocked:
            for req in ({"op": "pose", "frame": "a.png"}, {"op": "pose", "draw": True}):
                with self.assertRaises(ValueError):
                    playback.run_native("voxlet", _RIG, [req])
            mocked.assert_not_called()

    def test_pose_reset_only_samples_all_poses(self) -> None:
        rows = [{"op": "pose", "weights": {"a": 1.0}}, {"op": "reset"}, {"op": "pose", "weights": {"a": 0.2}}]
        sent: list[list[dict]] = []
        with tempfile.TemporaryDirectory() as tmp:
            clip = Path(tmp) / "poses.jsonl"
            clip.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            with patch.object(playback.subprocess, "run", _fake_run(_ok_lines(3), sent)):
                out = playback.load_clip(clip, "voxlet", _RIG)
        self.assertEqual(out, [{"i": 0.0}, {"i": 2.0}])
        self.assertEqual(len(sent[0]), 3)

    def test_direct_step_mixed_flags_and_strips_frame(self) -> None:
        rows = [
            {"op": "pose", "weights": {"a": 1.0}, "frame": "f0.png", "draw": False},
            {"op": "pose", "weights": {"a": 0.5}, "frame": None, "draw": False},
            {"op": "pose", "weights": {"a": 0.2}, "draw": True},
            {"op": "step", "dt": 0.016, "draw": False},
            {"op": "direct", "controls": {"x": 0.5}, "draw": False},
        ]
        sent: list[list[dict]] = []
        with tempfile.TemporaryDirectory() as tmp:
            clip = Path(tmp) / "mix.jsonl"
            clip.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            with patch.object(playback.subprocess, "run", _fake_run(_ok_lines(5), sent)):
                out = playback.load_clip(clip, "voxlet", _RIG)
        self.assertEqual(out, [{"i": 0.0}, {"i": 2.0}, {"i": 3.0}, {"i": 4.0}])
        self.assertTrue(all("frame" not in req and "draw" not in req for req in sent[0]))

    def test_rejects_paint_bad_flags_bad_text_utf8_and_large_file(self) -> None:
        bad_bytes = {
            "paint_op": b'{"op":"paint","frame":"x.png"}\n',
            "bad_draw": b'{"op":"pose","draw":"yes"}\n',
            "bad_frame_type": b'{"op":"pose","frame":123}\n',
            "invalid_text": b"not-json\n",
            "invalid_utf8": b"\xff\xfe\n",
        }
        with tempfile.TemporaryDirectory() as tmp, patch.object(playback.subprocess, "run") as mocked:
            for name, raw in bad_bytes.items():
                with self.subTest(case=name):
                    clip = Path(tmp) / f"{name}.jsonl"
                    clip.write_bytes(raw)
                    with self.assertRaises(ValueError):
                        playback.load_clip(clip, "voxlet", _RIG)
            big = Path(tmp) / "big.jsonl"
            with big.open("wb") as fh:
                fh.truncate(16 * 1024 * 1024 + 1)
            with self.assertRaises(ValueError):
                playback.load_clip(big, "voxlet", _RIG)
            mocked.assert_not_called()

    def test_clip_request_limit_stops_on_first_excess_line(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, patch.object(playback, "_MAX_REQUESTS", 2):
            over = Path(tmp) / "over.jsonl"
            over.write_bytes(
                b'{"op":"pose","weights":{"a":1.0}}\r\n'
                b"   \r\n"
                b'{"op":"step","dt":0.016}\r\n'
                b"\r\n"
                b'{"op":"step","dt":0.016}\r\n'
                b"{not-json\r\n"
            )
            with patch.object(playback.subprocess, "run") as mocked:
                with self.assertRaisesRegex(ValueError, r"(?s)(?=.*:5\b)(?=.*\b2\b)"):
                    playback.load_clip(over, "voxlet", _RIG)
            mocked.assert_not_called()

            exact = Path(tmp) / "exact.jsonl"
            exact.write_bytes(b'{"op":"pose","weights":{"a":1.0}}\r\n \t \r\n{"op":"step","dt":0.016}\r\n')
            with patch.object(playback.subprocess, "run", _fake_run(_ok_lines(2))):
                out = playback.load_clip(exact, "voxlet", _RIG)
            self.assertEqual(out, [{"i": 1.0}])

    def test_reset_marked_and_plain_mixed_strips_flags_and_dash_path(self) -> None:
        rows = [
            {"op": "pose", "weights": {"a": 1.0}},
            {"op": "reset"},
            {"op": "reset", "frame": "r0.png", "draw": False},
            {"op": "reset", "frame": None, "draw": False},
            {"op": "reset", "draw": True},
            {"op": "pose", "weights": {"a": 0.4}, "draw": True},
        ]
        sent, cmds, dash_rig = [], [], Path("-abc.vxrig")
        with tempfile.TemporaryDirectory() as tmp:
            clip = Path(tmp) / "reset_mix.jsonl"
            clip.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
            with patch.object(playback.subprocess, "run", _fake_run(_ok_lines(6), sent, cmds)):
                out = playback.load_clip(clip, "voxlet", dash_rig)
        self.assertEqual(out, [{"i": 2.0}, {"i": 4.0}, {"i": 5.0}])
        self.assertEqual(len(sent[0]), 6)
        self.assertTrue(all("frame" not in req and "draw" not in req for req in sent[0]))
        self.assertEqual(cmds[0][-1], str(dash_rig.absolute()))


if __name__ == "__main__":
    unittest.main()
