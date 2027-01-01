from __future__ import annotations

import unittest

if __package__:
    from .quality.sweep import interaction_controls
else:
    from quality.sweep import interaction_controls


def _field(local: bool, *channels: str) -> dict:
    return {"local": local, "axes": [{"channel": name} for name in channels]}


class QualityInteractionsTest(unittest.TestCase):
    def test_endpoints_dedup_and_order_2_and_3(self) -> None:
        spec = {
            "channels": {
                "a": [-1.0, 1.0],
                "b": [0.0, 1.0],
                "c": [-0.5, 0.0],
                "unused": [-1.0, 1.0],
            },
            "fields": [_field(False, "a", "b"), _field(False, "b", "c")],
        }
        frames = interaction_controls(spec)
        self.assertEqual(len(frames), 7)
        self.assertEqual(len({tuple(f.items()) for f in frames}), 7)
        self.assertEqual(frames[0], {"a": -1.0, "b": 1.0})
        self.assertEqual(frames[-1], {"a": 1.0, "b": 1.0, "c": -0.5})
        self.assertIn({"b": 1.0, "c": -0.5}, frames)
        self.assertTrue(all(len(f) in (2, 3) and 0.0 not in f.values() and "unused" not in f for f in frames))

    def test_cross_layer_dedup_order_and_isolation(self) -> None:
        spec = {
            "channels": {k: [0.0, 1.0] for k in ("a", "b", "x", "y")},
            "fields": [_field(False, "a", "b", "x"), _field(True, "a", "b", "y")],
        }
        frames = interaction_controls(spec)
        self.assertEqual(len(frames), 7)
        self.assertEqual(frames.count({"a": 1.0, "b": 1.0}), 1)
        self.assertTrue(all(not ({"x", "y"} <= f.keys()) for f in frames))
        self.assertTrue(all("y" not in f for f in frames[:4]))
        self.assertTrue(all("y" in f for f in frames[4:]))

    def test_empty_when_no_combinations_possible(self) -> None:
        cases = [
            ({"a": [-1.0, 1.0]}, []),
            ({"a": [-1.0, 1.0], "b": [-1.0, 1.0]}, [_field(False, "a"), _field(True, "b")]),
        ]
        for channels, fields in cases:
            self.assertEqual(interaction_controls({"channels": channels, "fields": fields}), [])

    def test_18_signed_channels_succeeds_with_exact_count(self) -> None:
        names = [f"c{i:02d}" for i in range(18)]
        spec = {
            "channels": {n: [-1.0, 1.0] for n in names},
            "fields": [_field(False, n) for n in names],
        }
        frames = interaction_controls(spec)
        self.assertEqual(len(frames), 7140)
        self.assertEqual(len({tuple(f.items()) for f in frames}), 7140)

    def test_exceeding_100000_limit_raises_value_error(self) -> None:
        names = [f"c{i:02d}" for i in range(44)]
        spec = {
            "channels": {n: [-1.0, 1.0] for n in names},
            "fields": [_field(False, n) for n in names],
        }
        with self.assertRaises(ValueError):
            interaction_controls(spec)

    def test_deterministic_order_independent_of_input_order(self) -> None:
        spec_a = {
            "channels": {"a": [-1.0, 1.0], "b": [0.0, 1.0], "c": [-0.5, 0.5], "d": [0.0, 1.0]},
            "fields": [_field(False, "a", "b", "c"), _field(True, "b", "d")],
        }
        spec_b = {
            "channels": {"d": [0.0, 1.0], "c": [-0.5, 0.5], "b": [0.0, 1.0], "a": [-1.0, 1.0]},
            "fields": [_field(True, "d", "b"), _field(False, "c", "a"), _field(False, "b")],
        }
        first = interaction_controls(spec_a)
        self.assertEqual(first, interaction_controls(spec_b))
        self.assertEqual(first, interaction_controls(spec_a))


if __name__ == "__main__":
    unittest.main()
