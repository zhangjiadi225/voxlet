"""Contract tests for the paired 2D/3D figure reconstruction pipeline."""

import copy
import json
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "skills/voxlet-craft/scripts/figure"))
from paired import (
    bundle,
    geometry,
    identity,
    kinematics,
    motion,
    native,
    render,
    segment,
)

PARTS = (
    "hair_l",
    "hair_r",
    "foot_l",
    "foot_r",
    "body",
    "head",
    "eye_l",
    "eye_r",
    "mouth",
    "accent",
    "arm_l",
    "arm_r",
)
VOLUMETRIC_PARTS = (
    "hair_l",
    "hair_r",
    "foot_l",
    "foot_r",
    "body",
    "head",
    "arm_l",
    "arm_r",
)
ACTIONS = {"idle", "work", "think", "happy", "sad"}


def _fixture():
    w, h = 48, 64
    specs = {
        "hair_l": (12, 14, 18, 46, "head", [17.0, 16.0, -2.0]),
        "hair_r": (30, 14, 36, 46, "head", [31.0, 16.0, -2.0]),
        "foot_l": (19, 50, 23, 56, "body", [21.0, 50.0, 0.0]),
        "foot_r": (25, 50, 29, 56, "body", [27.0, 50.0, 0.0]),
        "body": (18, 28, 30, 50, None, [24.0, 38.0, 0.0]),
        "head": (18, 8, 30, 28, "body", [24.0, 28.0, 0.0]),
        "eye_l": (20, 18, 22, 20, "head", [20.5, 18.5, 6.0]),
        "eye_r": (26, 18, 28, 20, "head", [26.5, 18.5, 6.0]),
        "mouth": (23, 23, 25, 25, "head", [24.0, 23.5, 6.0]),
        "accent": (28, 11, 30, 13, "head", [28.5, 11.5, 4.0]),
        "arm_l": (15, 30, 19, 42, "body", [18.0, 31.0, 2.0]),
        "arm_r": (29, 30, 33, 42, "body", [30.0, 31.0, 2.0]),
    }

    raw = {}
    for name in PARTS:
        x0, y0, x1, y1 = specs[name][:4]
        mask = np.zeros((h, w), dtype=bool)
        mask[y0:y1, x0:x1] = True
        raw[name] = mask

    masks = {}
    taken = np.zeros((h, w), dtype=bool)
    for name in reversed(PARTS):
        masks[name] = raw[name] & ~taken
        taken = taken | raw[name]
    masks = {name: masks[name] for name in PARTS}

    image = np.zeros((h, w, 4), dtype=np.uint8)
    layers = {}
    cloud = {}
    for i, name in enumerate(PARTS, start=1):
        color = np.array(
            [(i * 19) % 251, (i * 43) % 251, (i * 71) % 251, 255],
            dtype=np.uint8,
        )
        image[masks[name]] = color

        layer = np.zeros((h, w, 4), dtype=np.uint8)
        layer[raw[name]] = color
        layers[name] = layer

        py, px = np.where(masks[name])
        depth = float(i - 5)
        pivot = specs[name][5]
        front_xyz = np.stack([px, py, np.full_like(px, depth, dtype=np.float32)], axis=1)
        back_xyz = np.array([[pivot[0], pivot[1], depth - 4.0]], dtype=np.float32)
        cloud[name] = {
            "xyz": np.vstack([front_xyz, back_xyz]).astype(np.float32),
            "normal": np.vstack(
                [
                    np.tile([0.0, 0.0, 1.0], (len(px), 1)),
                    [[0.0, 0.0, -1.0]],
                ]
            ).astype(np.float32),
            "rgb": np.vstack([image[py, px, :3], image[py[:1], px[:1], :3]]).astype(np.uint8),
            "uv": np.vstack([np.stack([px, py], axis=1), [[-1, -1]]]).astype(np.int32),
        }

    ys, xs = np.where(image[..., 3] > 0)
    g = {
        "size": [w, h],
        "bounds": [int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())],
        "landmarks": {
            "crown": [24, 8],
            "chin": [24, 27],
            "eye_l": [20, 18],
            "eye_r": [26, 18],
            "mouth": [24, 23],
            "shoulder_l": [18, 30],
            "shoulder_r": [30, 30],
            "wrist_l": [16, 41],
            "wrist_r": [31, 41],
            "waist": [24, 38],
            "hem": [24, 49],
            "foot_l": [21, 53],
            "foot_r": [27, 53],
        },
        "parts": {
            name: {
                "parent": specs[name][4],
                "pivot": specs[name][5],
                "role": name.removesuffix("_l").removesuffix("_r"),
            }
            for name in PARTS
        },
        "params": {
            "head_depth": 20.0,
            "body_depth": 12.0,
            "hair_depth": 10.0,
            "arm_depth": 6.0,
            "foot_depth": 6.0,
            "chin_taper": 0.7,
            "hair_ridge": 1.5,
        },
        "inferred": [],
    }
    return image, g, masks, layers, cloud


def _local_mat(pivot, vec, flat=False):
    tx, ty, td, roll, pitch, yaw, sx, sy, sd = [float(v) for v in vec]
    if flat:
        td, pitch, yaw, sd = 0.0, 0.0, 0.0, 1.0
    rz, rx, ry = np.deg2rad([roll, pitch, yaw])
    rot_z = np.array(
        [[np.cos(rz), -np.sin(rz), 0.0], [np.sin(rz), np.cos(rz), 0.0], [0.0, 0.0, 1.0]]
    )
    rot_x = np.array(
        [[1.0, 0.0, 0.0], [0.0, np.cos(rx), -np.sin(rx)], [0.0, np.sin(rx), np.cos(rx)]]
    )
    rot_y = np.array(
        [[np.cos(ry), 0.0, np.sin(ry)], [0.0, 1.0, 0.0], [-np.sin(ry), 0.0, np.cos(ry)]]
    )
    lin = rot_z @ rot_x @ rot_y @ np.diag([sx, sy, sd])
    piv = np.asarray(pivot, dtype=np.float64)
    trans = np.array([tx, ty, td], dtype=np.float64)
    mat = np.eye(4, dtype=np.float64)
    mat[:3, :3] = lin
    mat[:3, 3] = piv + trans - lin @ piv
    return mat


def _deep_equal(a, b):
    if isinstance(a, np.ndarray) and isinstance(b, np.ndarray):
        return a.dtype == b.dtype and np.array_equal(a, b)
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(_deep_equal(a[k], b[k]) for k in a)
    if isinstance(a, (list, tuple)) and isinstance(b, (list, tuple)):
        return len(a) == len(b) and all(_deep_equal(x, y) for x, y in zip(a, b))
    return a == b


class PairedContractTest(unittest.TestCase):
    def setUp(self):
        self.image, self.g, self.masks, self.layers, self.cloud = _fixture()

    def test_kinematics_rest_and_parent_composition(self):
        rest = kinematics.rest(self.g)
        self.assertEqual(set(rest), set(PARTS))
        for flat in (False, True):
            mats = kinematics.matrices(self.g, rest, flat=flat)
            for name in PARTS:
                self.assertEqual(mats[name].dtype, np.float64)
                np.testing.assert_allclose(mats[name], np.eye(4), atol=1e-9)

        pose = copy.deepcopy(rest)
        pose.update(
            {
                "body": [2.0, -1.5, 3.0, 12.0, -8.0, 15.0, 1.1, 0.95, 1.05],
                "head": [-1.0, 2.0, -1.5, -18.0, 10.0, -12.0, 0.9, 1.05, 0.95],
                "eye_l": [0.5, -0.5, 1.0, 5.0, -4.0, 6.0, 1.0, 0.8, 1.0],
                "hair_l": [-0.5, 1.0, -0.5, 9.0, 3.0, -5.0, 1.0, 1.0, 1.0],
            }
        )
        for flat in (False, True):
            mats = kinematics.matrices(self.g, pose, flat=flat)
            m_body = _local_mat(self.g["parts"]["body"]["pivot"], pose["body"], flat)
            m_head = m_body @ _local_mat(self.g["parts"]["head"]["pivot"], pose["head"], flat)
            expected = {
                "body": m_body,
                "head": m_head,
                "eye_l": m_head
                @ _local_mat(self.g["parts"]["eye_l"]["pivot"], pose["eye_l"], flat),
                "hair_l": m_head
                @ _local_mat(self.g["parts"]["hair_l"]["pivot"], pose["hair_l"], flat),
            }
            for name, exp in expected.items():
                np.testing.assert_allclose(mats[name], exp, atol=1e-9)

    def test_kinematics_sample_negative_and_loop_boundary(self):
        p0 = kinematics.rest(self.g)
        p1 = copy.deepcopy(p0)
        p1["head"] = [4.0, -2.0, 2.0, 20.0, -10.0, 10.0, 1.2, 0.8, 1.0]
        clip = {"beats_ms": [0, 400, 1000], "poses": [p0, p1, copy.deepcopy(p0)]}

        mid = kinematics.sample(clip, 200)["head"]
        np.testing.assert_allclose(
            mid,
            0.5 * (np.array(p0["head"]) + np.array(p1["head"])),
            atol=1e-9,
        )
        for ms, ref in ((0, 0), (1000, 0), (-1000, 0), (1200, 200), (-300, 700)):
            got = kinematics.sample(clip, ms)
            exp = kinematics.sample(clip, ref)
            for name in PARTS:
                np.testing.assert_allclose(got[name], exp[name], atol=1e-9)

    def test_motion_clips_looped_and_finite(self):
        clips = motion.clips(self.g)
        self.assertEqual(set(clips), ACTIONS)
        for clip in clips.values():
            beats = clip["beats_ms"]
            poses = clip["poses"]
            self.assertGreaterEqual(len(beats), 2)
            self.assertEqual(len(beats), len(poses))
            self.assertEqual(beats[0], 0)
            self.assertTrue(all(a < b for a, b in zip(beats, beats[1:])))
            for pose in poses:
                self.assertEqual(set(pose), set(PARTS))
                for vec in pose.values():
                    self.assertEqual(len(vec), 9)
                    self.assertTrue(np.all(np.isfinite(vec)))
            for name in PARTS:
                np.testing.assert_allclose(poses[0][name], poses[-1][name], atol=1e-6)

    def test_composite_after_underpaint_preserves_owned_rgba(self):
        rest = kinematics.rest(self.g)
        out = render.flat(self.layers, self.g, rest)
        self.assertEqual(out.shape, self.image.shape)
        self.assertEqual(out.dtype, np.uint8)
        np.testing.assert_array_equal(out, self.image)

        solid = render.solid(self.cloud, self.g, rest, yaw=0, pitch=0, scale=1)
        self.assertEqual(solid.shape, self.image.shape)
        self.assertEqual(solid.dtype, np.uint8)
        self.assertEqual(int(solid[0, 0, 3]), 0)
        self.assertTrue(np.any(solid[..., 3] > 0))

    def test_identity_tables_stable_one_to_one_and_invalid_fail(self):
        t1 = identity.identity_tables(self.g, self.masks, self.cloud, "fig_test", "rev_1")
        t2 = identity.identity_tables(self.g, self.masks, self.cloud, "fig_test", "rev_1")
        self.assertTrue(t1)
        self.assertTrue(_deep_equal(t1, t2))

        entries = list(t1.values()) if isinstance(t1, dict) else list(t1)
        self.assertEqual(len(entries), len(PARTS))
        for entry in entries:
            if (
                isinstance(entry, dict)
                and isinstance(entry.get("links"), dict)
                and "groups" in entry["links"]
            ):
                groups = entry["links"]["groups"]
                self.assertEqual(len({grp["id"] for grp in groups}), len(groups))
                self.assertEqual(
                    sum(len(grp["cells"]) for grp in groups),
                    int(self.masks[entry["part"]].sum()),
                )

        bad_clouds = [copy.deepcopy(self.cloud) for _ in range(5)]
        bad_clouds[0]["head"]["uv"][0] = [-1, 10]
        bad_clouds[1]["head"]["uv"][0] = [self.g["size"][0] + 2, 0]
        bad_clouds[2]["head"]["uv"][0] = [0, 0]
        bad_clouds[3]["head"]["uv"][1] = bad_clouds[3]["head"]["uv"][0]
        for key in ("xyz", "normal", "rgb", "uv"):
            bad_clouds[4]["head"][key] = bad_clouds[4]["head"][key][1:]
        for bad in bad_clouds:
            with self.assertRaises((ValueError, AssertionError)):
                identity.identity_tables(self.g, self.masks, bad, "fig_test", "rev_1")

    def test_geometry_solve_and_native_entity(self):
        solved = geometry.solve(self.image, self.g, self.masks, self.layers)
        self.assertEqual(list(solved.keys()), list(PARTS))

        seen_pixels = set()
        for part in PARTS:
            entry = solved[part]
            xyz = entry["xyz"]
            normal = entry["normal"]
            rgb = entry["rgb"]
            uv = entry["uv"]

            n_pts = xyz.shape[0]
            self.assertEqual(xyz.dtype, np.float32)
            self.assertEqual(normal.dtype, np.float32)
            self.assertEqual(rgb.dtype, np.uint8)
            self.assertEqual(uv.dtype, np.int32)
            self.assertEqual(normal.shape, (n_pts, 3))
            self.assertEqual(rgb.shape, (n_pts, 3))
            self.assertEqual(uv.shape, (n_pts, 2))
            self.assertTrue(np.all(np.isfinite(xyz)))
            self.assertTrue(np.all(np.isfinite(normal)))
            np.testing.assert_allclose(np.linalg.norm(normal, axis=1), 1.0, atol=1e-4)

            observed = (uv[:, 0] >= 0) & (uv[:, 1] >= 0)
            inferred = (uv[:, 0] == -1) & (uv[:, 1] == -1)
            self.assertTrue(np.all(observed | inferred))

            obs_uv = uv[observed]
            obs_rgb = rgb[observed]
            part_pixels = {(int(u), int(v)) for u, v in obs_uv}
            ys, xs = np.where(self.masks[part])
            expected_pixels = {(int(x), int(y)) for x, y in zip(xs, ys)}
            self.assertEqual(len(obs_uv), len(expected_pixels))
            self.assertEqual(part_pixels, expected_pixels)
            self.assertTrue(seen_pixels.isdisjoint(part_pixels))
            seen_pixels.update(part_pixels)
            np.testing.assert_array_equal(obs_rgb, self.image[obs_uv[:, 1], obs_uv[:, 0], :3])

            if part in VOLUMETRIC_PARTS:
                self.assertTrue(np.any(inferred), f"{part} missing inferred support points")
                back_support = inferred & (normal[:, 2] < 0.0)
                self.assertTrue(np.any(back_support), f"{part} missing back-facing support")
                np.testing.assert_allclose(
                    np.linalg.norm(normal[back_support], axis=1),
                    1.0,
                    atol=1e-4,
                )

        self.assertEqual(len(seen_pixels), int((self.image[..., 3] > 0).sum()))

        clips = motion.clips(self.g)
        entity = native.build_entity(self.g, self.layers, solved, clips, "fig_test", "MIT")
        self.assertEqual(entity["schema_version"], 5)
        self.assertEqual(entity["entity_id"], "fig_test")
        self.assertEqual(entity["license"], "MIT")
        self.assertEqual(set(entity["parts"]), set(PARTS))

        reps = entity["representations"]
        self.assertEqual(set(reps), {"front", "solid"})

        front = reps["front"]
        self.assertEqual(front["kind"], "pixels")
        live = front["live"]
        self.assertEqual(set(live["tiles"]), set(PARTS))
        self.assertEqual([layer["part"] for layer in live["layers"]], list(PARTS))
        for part in PARTS:
            tile = live["tiles"][part]
            self.assertIsInstance(tile["png"], str)
            self.assertTrue(tile["png"])
            self.assertEqual(len(tile["origin"]), 2)

        solid = reps["solid"]
        self.assertEqual(solid["kind"], "surface")
        self.assertEqual(set(solid["nodes"]), set(PARTS))
        for part in PARTS:
            patches = solid["nodes"][part]["patches"]
            self.assertIn("ink", patches)
            self.assertEqual(
                len(patches["ink"]["shape"]["points"]),
                int(self.masks[part].sum()),
            )
            if part in VOLUMETRIC_PARTS:
                self.assertIn("support", patches)
                self.assertGreater(len(patches["support"]["shape"]["points"]), 0)

        actions = entity["actions"]
        self.assertEqual(set(actions), ACTIONS)
        for action_name, clip in clips.items():
            action = actions[action_name]
            beats = clip["beats_ms"]
            self.assertEqual(action["beats_ms"], beats)
            self.assertTrue(action["looped"])

            rep_tracks = action["representation_tracks"]
            self.assertEqual(set(rep_tracks), {"front", "solid"})
            has_front_rot = False
            has_solid_rot = False
            has_solid_3d_rot = False

            for rep_name in ("front", "solid"):
                tracks = rep_tracks[rep_name]
                self.assertTrue(tracks)
                for track in tracks.values():
                    self.assertEqual(track["kind"], "trs")
                    keys = track["keys"]
                    key_ms = [k["ms"] for k in keys]
                    self.assertEqual(key_ms[0], beats[0])
                    self.assertEqual(key_ms[-1], beats[-1])
                    self.assertTrue(all(a < b for a, b in zip(key_ms, key_ms[1:])))
                    self.assertTrue(set(beats).issubset(key_ms))
                    for key in keys:
                        trans = np.asarray(key["translation"], dtype=np.float64)
                        quat = np.asarray(key["rotation_quat"], dtype=np.float64)
                        scale = np.asarray(key["scale"], dtype=np.float64)
                        self.assertEqual(trans.shape, (3,))
                        self.assertEqual(quat.shape, (4,))
                        self.assertEqual(scale.shape, (3,))
                        self.assertTrue(np.all(np.isfinite(trans)))
                        self.assertTrue(np.all(np.isfinite(quat)))
                        self.assertTrue(np.all(np.isfinite(scale)))
                        self.assertTrue(np.all(scale > 0.0))
                        np.testing.assert_allclose(np.linalg.norm(quat), 1.0, atol=1e-5)
                        if rep_name == "front":
                            self.assertEqual(quat[0], 0.0)
                            self.assertEqual(quat[1], 0.0)
                            if abs(quat[2]) > 1e-3:
                                has_front_rot = True
                        else:
                            if np.linalg.norm(quat[:3]) > 1e-3:
                                has_solid_rot = True
                            if max(abs(quat[0]), abs(quat[1])) > 1e-3:
                                has_solid_3d_rot = True

            self.assertTrue(has_front_rot, f"{action_name} front tracks lack nontrivial rotation")
            self.assertTrue(has_solid_rot, f"{action_name} solid tracks lack nontrivial rotation")
            self.assertTrue(has_solid_3d_rot, f"{action_name} solid tracks lack 3D rotation")

    def test_bundle_save_load_roundtrip(self):
        clips = motion.clips(self.g)
        with tempfile.TemporaryDirectory() as tmp:
            out_dir = Path(tmp) / "bundle"
            written = bundle.save(
                out_dir,
                self.image,
                self.g,
                self.masks,
                self.layers,
                self.cloud,
                clips,
            )
            for fname in (
                "front.png",
                "model.json",
                "clips.json",
                "masks.npz",
                "layers.npz",
                "particles.npz",
            ):
                self.assertIn(fname, written)
                self.assertTrue((out_dir / fname).is_file())

            for npz_name in ("masks.npz", "layers.npz", "particles.npz"):
                with np.load(out_dir / npz_name, allow_pickle=False) as archive:
                    self.assertTrue(archive.files)
                    for key in archive.files:
                        self.assertNotEqual(archive[key].dtype, object)

            img2, g2, masks2, layers2, cloud2, clips2 = bundle.load(out_dir)
            np.testing.assert_array_equal(img2, self.image)
            self.assertTrue(_deep_equal(g2, self.g))
            self.assertTrue(_deep_equal(clips2, clips))
            self.assertEqual(list(masks2.keys()), list(PARTS))
            self.assertEqual(list(layers2.keys()), list(PARTS))
            self.assertEqual(list(cloud2.keys()), list(PARTS))
            for part in PARTS:
                np.testing.assert_array_equal(masks2[part], self.masks[part])
                np.testing.assert_array_equal(layers2[part], self.layers[part])
                self.assertEqual(cloud2[part]["uv"].dtype, np.int32)
                self.assertEqual(cloud2[part]["rgb"].dtype, np.uint8)
                np.testing.assert_array_equal(cloud2[part]["uv"], self.cloud[part]["uv"])
                np.testing.assert_array_equal(cloud2[part]["rgb"], self.cloud[part]["rgb"])
                np.testing.assert_allclose(cloud2[part]["xyz"], self.cloud[part]["xyz"], atol=1e-6)
                np.testing.assert_allclose(
                    cloud2[part]["normal"],
                    self.cloud[part]["normal"],
                    atol=1e-6,
                )

            guide = {
                "landmarks": {"crown": [24, 8], "chin": [24, 27]},
                "params": {"head_depth": 20.0},
            }
            raw_guide_bytes = json.dumps(guide, separators=(",", ":")).encode("utf-8")
            guided_dir = Path(tmp) / "bundle_with_guide"
            guided_written = bundle.save(
                guided_dir,
                self.image,
                self.g,
                self.masks,
                self.layers,
                self.cloud,
                clips,
                guide=guide,
                raw_guide_bytes=raw_guide_bytes,
            )
            self.assertIn("guide.json", guided_written)
            self.assertEqual((guided_dir / "guide.json").read_bytes(), raw_guide_bytes)

    def test_segment_apply_guides_replaces_with_tiny_polygons(self):
        opaque = self.image[..., 3] > 0
        part_to_id = {name: idx for idx, name in enumerate(segment.PARTS_ORDER)}
        owner = np.full(opaque.shape, -1, dtype=np.int32)
        for name in segment.PARTS_ORDER:
            owner[self.masks[name]] = part_to_id[name]

        guides = {
            "accent": [[21.0, 12.0], [23.0, 12.0], [23.0, 13.0], [21.0, 13.0]],
            "arm_l": [[16.0, 32.0], [18.0, 32.0], [18.0, 34.0], [16.0, 34.0]],
        }
        updated = segment._apply_guides(owner, opaque, guides)

        self.assertTrue(np.all(updated[opaque] >= 0))
        self.assertTrue(np.all(updated[~opaque] == -1))

        accent_id = part_to_id["accent"]
        head_id = part_to_id["head"]
        arm_l_id = part_to_id["arm_l"]
        arm_fallbacks = {part_to_id["body"], part_to_id["hair_l"]}

        new_accent = updated == accent_id
        expected_accent = np.zeros_like(opaque)
        expected_accent[12:13, 21:23] = True
        np.testing.assert_array_equal(new_accent, expected_accent)
        self.assertTrue(np.all(updated[self.masks["accent"]] == head_id))

        new_arm_l = updated == arm_l_id
        expected_arm_l = np.zeros_like(opaque)
        expected_arm_l[32:34, 16:18] = True
        np.testing.assert_array_equal(new_arm_l, expected_arm_l)
        reassigned_arm = self.masks["arm_l"] & ~expected_arm_l
        self.assertTrue(np.any(reassigned_arm))
        self.assertTrue(set(np.unique(updated[reassigned_arm]).tolist()).issubset(arm_fallbacks))

        with self.assertRaises(ValueError):
            segment._apply_guides(owner, opaque, {"unknown_part": guides["accent"]})


if __name__ == "__main__":
    unittest.main()
