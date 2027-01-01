"""Portable unittest suite for the generic .vxrig authoring pipeline."""

from __future__ import annotations

import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image

RIG_DIR = Path(__file__).resolve().parent
EXPORT_SCRIPT = RIG_DIR / "export_motion.py"
VOXLET_BIN = os.environ.get("VOXLET_BIN") or "voxlet"
VXLRIG_MAGIC = b"VXLRIG01"


def write_rgba_png(path: Path, width: int, height: int, rgba: bytes) -> bytes:
    """Write an RGBA8 PNG via Pillow and return its raw file bytes."""
    expected = width * height * 4
    if len(rgba) != expected:
        raise ValueError(f"expected {expected} RGBA bytes, got {len(rgba)}")
    path.parent.mkdir(parents=True, exist_ok=True)
    Image.frombytes("RGBA", (width, height), rgba).save(path, format="PNG")
    return path.read_bytes()


def encode_spec_json(spec: dict) -> bytes:
    """Serialize a .vxrig spec header as compact UTF-8 JSON preserving key order."""
    return json.dumps(
        spec,
        separators=(",", ":"),
        ensure_ascii=False,
    ).encode("utf-8")


def parse_vxrig(data: bytes) -> tuple[bytes, dict, bytes]:
    """Split a .vxrig binary into (raw_json_bytes, parsed_spec, payload_bytes)."""
    if len(data) < 12:
        raise AssertionError(f"vxrig too short: {len(data)} bytes")
    if data[:8] != VXLRIG_MAGIC:
        raise AssertionError(f"unexpected magic: {data[:8]!r}")
    json_len = struct.unpack_from("<I", data, 8)[0]
    payload_start = 12 + json_len
    if payload_start > len(data):
        raise AssertionError(
            f"truncated vxrig JSON header: need {payload_start}, have {len(data)}"
        )
    raw_json = data[12:payload_start]
    spec = json.loads(raw_json.decode("utf-8"))
    return raw_json, spec, data[payload_start:]


def make_two_layer_fixture(
    root: Path,
    *,
    include_optional_fields: bool = True,
    include_extra_metadata: bool = False,
) -> dict:
    """Create a minimal 12x10 two-layer RGBA asset directory with manifest.json."""
    width, height = 12, 10
    canvas = bytearray(width * height * 4)
    owners = [0] * (width * height)

    # Layer 1 ("body"): 4x4 patch at origin (1, 1) with an L-shaped opaque region.
    body_origin = (1, 1)
    body_size = (4, 4)
    body_rgba = bytearray(body_size[0] * body_size[1] * 4)
    body_pixels = {
        (0, 0): (210, 60, 40, 255),
        (1, 0): (220, 70, 50, 255),
        (0, 1): (200, 55, 45, 255),
        (1, 1): (215, 65, 55, 255),
        (0, 2): (190, 50, 40, 200),
        (2, 2): (180, 45, 35, 255),
        (3, 3): (170, 40, 30, 128),
    }
    for (lx, ly), color in body_pixels.items():
        li = (ly * body_size[0] + lx) * 4
        body_rgba[li : li + 4] = bytes(color)
        cx, cy = body_origin[0] + lx, body_origin[1] + ly
        ci = (cy * width + cx) * 4
        canvas[ci : ci + 4] = bytes(color)
        owners[cy * width + cx] = 1

    # Layer 2 ("fin"): 4x5 patch at origin (6, 3), strictly disjoint from layer 1.
    fin_origin = (6, 3)
    fin_size = (4, 5)
    fin_rgba = bytearray(fin_size[0] * fin_size[1] * 4)
    fin_pixels = {
        (1, 0): (40, 140, 220, 255),
        (2, 0): (50, 150, 230, 255),
        (0, 1): (35, 130, 210, 240),
        (1, 1): (45, 145, 225, 255),
        (2, 2): (55, 160, 235, 255),
        (3, 4): (65, 175, 245, 180),
    }
    for (lx, ly), color in fin_pixels.items():
        li = (ly * fin_size[0] + lx) * 4
        fin_rgba[li : li + 4] = bytes(color)
        cx, cy = fin_origin[0] + lx, fin_origin[1] + ly
        ci = (cy * width + cx) * 4
        canvas[ci : ci + 4] = bytes(color)
        owners[cy * width + cx] = 2

    root.mkdir(parents=True, exist_ok=True)
    source_png = write_rgba_png(root / "source.png", width, height, bytes(canvas))
    source_sha256 = hashlib.sha256(source_png).hexdigest()
    write_rgba_png(root / "parts" / "body.png", body_size[0], body_size[1], bytes(body_rgba))
    write_rgba_png(root / "parts" / "fin.png", fin_size[0], fin_size[1], bytes(fin_rgba))

    part_body: dict = {
        "index": 1,
        "id": "body",
        "file": "parts/body.png",
        "origin": list(body_origin),
        "size": list(body_size),
    }
    part_fin: dict = {
        "index": 2,
        "id": "fin",
        "file": "parts/fin.png",
        "origin": list(fin_origin),
        "size": list(fin_size),
    }
    if include_optional_fields:
        part_body["count"] = len(body_pixels)
        part_fin["count"] = len(fin_pixels)
    if include_extra_metadata:
        part_body["category"] = "torso"
        part_fin["category"] = "appendage"

    manifest: dict = {
        "width": width,
        "height": height,
        "parts": [part_body, part_fin],
    }
    if include_optional_fields:
        manifest["sha256"] = source_sha256
    if include_extra_metadata:
        manifest["generator"] = "test_rig"
        manifest["notes"] = {"layered": True}

    (root / "manifest.json").write_text(
        json.dumps(manifest, indent=2) + "\n",
        encoding="utf-8",
    )

    owners_bytes = b"".join(struct.pack("<H", owner) for owner in owners)
    return {
        "root": root,
        "width": width,
        "height": height,
        "sha256": source_sha256,
        "parts": ["", "body", "fin"],
        "rgba": bytes(canvas),
        "owners": owners_bytes,
        "manifest": manifest,
    }


def build_animated_vxrig_bytes(fixture: dict) -> tuple[bytes, dict, bytes]:
    """Assemble a valid animated .vxrig with field, overlay, preset, viseme, and spring."""
    width = fixture["width"]
    height = fixture["height"]
    base_payload = fixture["rgba"] + fixture["owners"]
    base_end = len(base_payload)

    motion_bytes = bytearray()

    # Outer field: 3 knots (-1, 0, 1) over a 2x2 grid slice (4 bytes per cell).
    field_offset = base_end + len(motion_bytes)
    for dx, dy in ((-256, 0), (0, 0), (256, 0)):
        for _ in range(2 * 2):
            motion_bytes.extend(struct.pack("<hh", dx, dy))

    # Overlay covering local [2, 1, 8, 8]: 1x1 tile, 2 knots -> tile indices [0, 1].
    overlay_table_offset = base_end + len(motion_bytes)
    motion_bytes.extend(struct.pack("<II", 0, 1))

    overlay_tiles_offset = base_end + len(motion_bytes)
    # Tile 0 must be all zeros; tile 1 is a solid premultiplied 8x8 RGBA tile.
    motion_bytes.extend(b"\x00" * (8 * 8 * 4))
    motion_bytes.extend(bytes([200, 80, 40, 255]) * 64)

    # Deliberately non-sorted top-level and nested keys to protect legacy header order.
    spec = {
        "asset": fixture["sha256"],
        "size": [width, height],
        "local": [2, 1, 8, 8],
        "step": 3,
        "parts": list(fixture["parts"]),
        "channels": {
            "ch_spring": [-1.0, 1.0],
            "ch_cover": [0.0, 1.0],
            "ch_outer": [-1.0, 1.0],
        },
        "fields": [
            {
                "local": False,
                "rect": [0, 0, 2, 2],
                "axes": [{"channel": "ch_outer", "knots": [-1.0, 0.0, 1.0]}],
                "offset": field_offset,
            }
        ],
        "overlays": [
            {
                "label": "ov_a",
                "rect": [2, 1, 8, 8],
                "axes": [{"channel": "ch_cover", "knots": [0.0, 1.0]}],
                "offset": overlay_table_offset,
                "tiles": overlay_tiles_offset,
                "tile_count": 2,
            }
        ],
        "presets": {"happy": {"ch_outer": 0.5}},
        "visemes": {"aa": {"ch_outer": -0.25}},
        "springs": [
            {
                "channel": "ch_spring",
                "omega": 10.0,
                "zeta": 0.45,
                "terms": [
                    {
                        "source": "$wind",
                        "order": 0,
                        "absolute": False,
                        "gain": 1.0,
                    }
                ],
            }
        ],
    }

    raw_json = encode_spec_json(spec)
    vxrig_bytes = (
        VXLRIG_MAGIC
        + struct.pack("<I", len(raw_json))
        + raw_json
        + base_payload
        + bytes(motion_bytes)
    )
    return vxrig_bytes, spec, bytes(motion_bytes)


class RigAuthoringPipelineTest(unittest.TestCase):
    """End-to-end tests invoking the production rig builder, motion exporter, and voxlet check."""

    def _run(self, cmd: list[str]) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            cmd,
            capture_output=True,
            text=True,
            check=False,
        )

    def _run_build(
        self,
        assets_dir: Path,
        out_path: Path,
        *,
        motion: Path | None = None,
    ) -> subprocess.CompletedProcess[str]:
        cmd = [
            sys.executable,
            str(RIG_DIR),
            str(assets_dir),
            "--out",
            str(out_path),
            "--voxlet",
            VOXLET_BIN,
        ]
        if motion is not None:
            cmd.extend(["--motion", str(motion)])
        return self._run(cmd)

    def _run_export(self, input_vxrig: Path, dest_dir: Path) -> subprocess.CompletedProcess[str]:
        return self._run(
            [
                sys.executable,
                str(EXPORT_SCRIPT),
                str(input_vxrig),
                str(dest_dir),
                "--voxlet",
                VOXLET_BIN,
            ]
        )

    def _assert_voxlet_check_ok(self, vxrig_path: Path) -> None:
        res = self._run([VOXLET_BIN, "check", str(vxrig_path)])
        self.assertEqual(
            res.returncode,
            0,
            f"voxlet check failed for {vxrig_path}:\nstdout={res.stdout}\nstderr={res.stderr}",
        )

    def _assert_ok(self, res: subprocess.CompletedProcess[str], label: str) -> None:
        self.assertEqual(
            res.returncode,
            0,
            f"{label} failed (rc={res.returncode}):\nstdout={res.stdout}\nstderr={res.stderr}",
        )

    def test_static_build_reproducible_and_tolerates_optional_and_extra_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            fixture = make_two_layer_fixture(
                tmp_path / "assets_full",
                include_optional_fields=True,
                include_extra_metadata=True,
            )
            out1 = tmp_path / "out1.vxrig"
            out2 = tmp_path / "out2.vxrig"

            self._assert_ok(self._run_build(fixture["root"], out1), "first static build")
            self._assert_ok(self._run_build(fixture["root"], out2), "second static build")
            self._assert_voxlet_check_ok(out1)

            bytes1 = out1.read_bytes()
            bytes2 = out2.read_bytes()
            self.assertEqual(bytes1, bytes2, "repeated static builds must be byte-identical")

            raw_json, spec, payload = parse_vxrig(bytes1)
            self.assertEqual(raw_json, encode_spec_json(spec))
            self.assertEqual(spec["asset"], fixture["sha256"])
            self.assertEqual(spec["size"], [fixture["width"], fixture["height"]])
            self.assertEqual(spec["local"], [0, 0, fixture["width"], fixture["height"]])
            self.assertEqual(spec["step"], 3)
            self.assertEqual(spec["parts"], ["", "body", "fin"])
            self.assertEqual(spec["channels"], {})
            self.assertEqual(spec["fields"], [])
            self.assertEqual(spec["overlays"], [])
            self.assertEqual(spec["presets"], {})
            self.assertEqual(spec["visemes"], {})
            self.assertEqual(spec["springs"], [])
            self.assertEqual(payload, fixture["rgba"] + fixture["owners"])

            # Omitting optional sha256 and count fields must yield the exact same output.
            minimal_fixture = make_two_layer_fixture(
                tmp_path / "assets_minimal",
                include_optional_fields=False,
                include_extra_metadata=False,
            )
            out3 = tmp_path / "out3.vxrig"
            self._assert_ok(
                self._run_build(minimal_fixture["root"], out3),
                "minimal manifest build",
            )
            self.assertEqual(out3.read_bytes(), bytes1)

    def test_replaces_existing_output_atomically_on_success(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            fixture = make_two_layer_fixture(tmp_path / "assets")
            out_dir = tmp_path / "out"
            out_dir.mkdir()
            out_path = out_dir / "rig.vxrig"
            sentinel = b"STALE-PREEXISTING-CONTENT"
            out_path.write_bytes(sentinel)

            self._assert_ok(self._run_build(fixture["root"], out_path), "overwrite build")
            self._assert_voxlet_check_ok(out_path)
            self.assertNotEqual(out_path.read_bytes(), sentinel)
            self.assertEqual(
                [p.name for p in out_dir.iterdir()],
                ["rig.vxrig"],
                "no temporary files should remain after atomic replacement",
            )

    def test_export_motion_and_rebuild_roundtrip_byte_identical(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            fixture = make_two_layer_fixture(tmp_path / "assets")
            orig_bytes, orig_spec, expected_motion_bin = build_animated_vxrig_bytes(fixture)
            orig_raw, _, _ = parse_vxrig(orig_bytes)
            sorted_raw = json.dumps(
                orig_spec,
                sort_keys=True,
                separators=(",", ":"),
                ensure_ascii=False,
            ).encode("utf-8")
            self.assertNotEqual(
                orig_raw,
                sorted_raw,
                "fixture must exercise non-sorted legacy header key order",
            )
            orig_path = tmp_path / "orig.vxrig"
            orig_path.write_bytes(orig_bytes)
            self._assert_voxlet_check_ok(orig_path)

            export_dir = tmp_path / "exported_motion"
            self._assert_ok(self._run_export(orig_path, export_dir), "export_motion.py")

            motion_json_path = export_dir / "motion.json"
            motion_bin_path = export_dir / "motion.bin"
            self.assertTrue(motion_json_path.is_file(), "motion.json must be exported")
            self.assertTrue(motion_bin_path.is_file(), "motion.bin must be exported")

            motion_doc = json.loads(motion_json_path.read_text(encoding="utf-8"))
            self.assertEqual(motion_doc["spec"], orig_spec)
            self.assertEqual(motion_doc["payload"], "motion.bin")
            self.assertEqual(
                motion_bin_path.read_bytes(),
                expected_motion_bin,
                "motion.bin must contain only motion bytes without base RGBA or owners",
            )

            rebuilt_path = tmp_path / "rebuilt.vxrig"
            self._assert_ok(
                self._run_build(fixture["root"], rebuilt_path, motion=motion_json_path),
                "rebuild with exported motion",
            )
            self._assert_voxlet_check_ok(rebuilt_path)
            self.assertEqual(
                rebuilt_path.read_bytes(),
                orig_bytes,
                "rebuilt .vxrig from same layers + exported motion must be byte-identical",
            )

    def test_rejects_invalid_layers_and_protects_existing_output(self) -> None:
        sentinel = b"KEEP-EXISTING-RIG-BYTES-INTACT"

        cases = [
            "path_traversal",
            "absolute_path",
            "overlapping_layers",
            "out_of_bounds_rect",
            "layer_size_mismatch",
            "alpha_or_rgb_mismatch",
            "orphan_source_pixel",
            "empty_layer",
            "non_contiguous_index",
            "duplicate_part_id",
            "manifest_sha256_mismatch",
        ]

        for case in cases:
            with self.subTest(case=case), tempfile.TemporaryDirectory() as tmp:
                tmp_path = Path(tmp)
                assets = tmp_path / "assets"
                fixture = make_two_layer_fixture(assets)
                manifest_path = assets / "manifest.json"
                manifest = json.loads(manifest_path.read_text(encoding="utf-8"))

                if case == "path_traversal":
                    escaped = tmp_path / "escape.png"
                    escaped.write_bytes((assets / "parts" / "body.png").read_bytes())
                    manifest["parts"][0]["file"] = "../escape.png"
                elif case == "absolute_path":
                    outside = tmp_path / "outside.png"
                    outside.write_bytes((assets / "parts" / "body.png").read_bytes())
                    manifest["parts"][0]["file"] = str(outside)
                elif case == "overlapping_layers":
                    # Place fin on top of body's (1, 1) opaque pixel.
                    manifest["parts"][1]["origin"] = [1, 1]
                    manifest["parts"][1]["size"] = [4, 4]
                    (assets / "parts" / "fin.png").write_bytes(
                        (assets / "parts" / "body.png").read_bytes()
                    )
                    manifest["parts"][1]["count"] = manifest["parts"][0]["count"]
                elif case == "out_of_bounds_rect":
                    # Canvas is 12x10; origin [10, 8] + size [4, 5] exceeds bounds.
                    manifest["parts"][1]["origin"] = [10, 8]
                elif case == "layer_size_mismatch":
                    # PNG is 4x4, but manifest claims 3x4.
                    manifest["parts"][0]["size"] = [3, 4]
                elif case == "alpha_or_rgb_mismatch":
                    # Alter a non-transparent pixel in body.png without updating source.png.
                    w, h = 4, 4
                    bad_body = bytearray(w * h * 4)
                    bad_body[0:4] = bytes([1, 2, 3, 255])
                    write_rgba_png(assets / "parts" / "body.png", w, h, bytes(bad_body))
                    manifest["parts"][0]["count"] = 1
                elif case == "orphan_source_pixel":
                    # Add an opaque pixel in source.png outside all part rectangles.
                    modified = bytearray(fixture["rgba"])
                    idx = (0 * fixture["width"] + 0) * 4
                    modified[idx : idx + 4] = bytes([255, 255, 255, 255])
                    new_src = write_rgba_png(
                        assets / "source.png",
                        fixture["width"],
                        fixture["height"],
                        bytes(modified),
                    )
                    manifest["sha256"] = hashlib.sha256(new_src).hexdigest()
                elif case == "empty_layer":
                    # Add a third layer whose PNG is completely transparent.
                    write_rgba_png(assets / "parts" / "empty.png", 2, 2, b"\x00" * (2 * 2 * 4))
                    manifest["parts"].append(
                        {
                            "index": 3,
                            "id": "empty",
                            "file": "parts/empty.png",
                            "origin": [0, 0],
                            "size": [2, 2],
                            "count": 0,
                        }
                    )
                elif case == "non_contiguous_index":
                    manifest["parts"][1]["index"] = 3
                elif case == "duplicate_part_id":
                    manifest["parts"][1]["id"] = "body"
                elif case == "manifest_sha256_mismatch":
                    manifest["sha256"] = "0" * 64
                else:
                    self.fail(f"unhandled test case: {case}")

                manifest_path.write_text(
                    json.dumps(manifest, indent=2) + "\n",
                    encoding="utf-8",
                )

                out_path = tmp_path / "existing.vxrig"
                out_path.write_bytes(sentinel)

                res = self._run_build(assets, out_path)
                self.assertNotEqual(
                    res.returncode,
                    0,
                    f"case '{case}' should fail, but succeeded:\nstdout={res.stdout}\nstderr={res.stderr}",
                )
                self.assertEqual(
                    out_path.read_bytes(),
                    sentinel,
                    f"case '{case}' must not modify pre-existing output file",
                )

    def test_rejects_mismatched_or_invalid_motion_and_protects_existing_output(self) -> None:
        sentinel = b"PROTECTED-PREVIOUS-VXLRIG"

        cases = [
            "asset_mismatch",
            "size_mismatch",
            "parts_mismatch",
            "unsafe_payload_traversal",
            "unsafe_payload_absolute",
            "truncated_motion_payload",
            "invalid_voxlet_check_semantics",
        ]

        for case in cases:
            with self.subTest(case=case), tempfile.TemporaryDirectory() as tmp:
                tmp_path = Path(tmp)
                fixture = make_two_layer_fixture(tmp_path / "assets")
                _, orig_spec, orig_motion_bin = build_animated_vxrig_bytes(fixture)

                motion_dir = tmp_path / "motion"
                motion_dir.mkdir()
                spec = json.loads(json.dumps(orig_spec))
                payload_rel = "motion.bin"
                motion_bin = orig_motion_bin

                if case == "asset_mismatch":
                    spec["asset"] = "f" * 64
                elif case == "size_mismatch":
                    spec["size"] = [fixture["width"] + 1, fixture["height"]]
                elif case == "parts_mismatch":
                    spec["parts"] = ["", "body", "other_part"]
                elif case == "unsafe_payload_traversal":
                    escaped_bin = tmp_path / "escaped.bin"
                    escaped_bin.write_bytes(motion_bin)
                    payload_rel = "../escaped.bin"
                elif case == "unsafe_payload_absolute":
                    outside_bin = tmp_path / "outside.bin"
                    outside_bin.write_bytes(motion_bin)
                    payload_rel = str(outside_bin)
                elif case == "truncated_motion_payload":
                    # Keeps asset/size/parts valid so voxlet check must reject the truncated binary.
                    motion_bin = motion_bin[:-16]
                elif case == "invalid_voxlet_check_semantics":
                    # Keeps asset/size/parts and byte lengths intact, but preset references unknown channel.
                    spec["presets"] = {"broken": {"nonexistent_channel": 0.5}}
                else:
                    self.fail(f"unhandled motion case: {case}")

                (motion_dir / "motion.bin").write_bytes(motion_bin)
                motion_json_path = motion_dir / "motion.json"
                motion_json_path.write_text(
                    json.dumps({"spec": spec, "payload": payload_rel}, indent=2) + "\n",
                    encoding="utf-8",
                )

                out_path = tmp_path / "existing.vxrig"
                out_path.write_bytes(sentinel)

                res = self._run_build(fixture["root"], out_path, motion=motion_json_path)
                self.assertNotEqual(
                    res.returncode,
                    0,
                    f"motion case '{case}' should fail, but succeeded:\nstdout={res.stdout}\nstderr={res.stderr}",
                )
                self.assertEqual(
                    out_path.read_bytes(),
                    sentinel,
                    f"motion case '{case}' must not modify pre-existing output file",
                )


if __name__ == "__main__":
    unittest.main()
