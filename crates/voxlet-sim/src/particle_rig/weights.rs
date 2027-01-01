use super::*;

/// Computes positive multilinear interpolation weights and C row-major flat
/// sample indices (last axis fastest) across nonuniform axes, clamping outside
/// each axis's knot range and returning a single entry on exact knot hits.
pub(super) fn corners(axes: &[Axis], values: &Values) -> Vec<(usize, f32)> {
    if axes.is_empty() || axes.iter().any(|axis| axis.knots.is_empty()) {
        return Vec::new();
    }

    let mut acc = Vec::with_capacity(1usize << axes.len().min(4));
    acc.push((0usize, 1.0f32));

    let mut next = Vec::new();
    for axis in axes {
        let stride = axis.knots.len();
        let value = values.get(&axis.channel).copied().unwrap_or(0.0);
        let (count, terms) = axis_weights(&axis.knots, value);

        next.clear();
        next.reserve(acc.len() * count);
        for &(base_idx, base_w) in &acc {
            for &(knot_idx, knot_w) in &terms[..count] {
                let weight = base_w * knot_w;
                if weight > 0.0 {
                    next.push((base_idx * stride + knot_idx, weight));
                }
            }
        }
        std::mem::swap(&mut acc, &mut next);
    }

    acc
}

fn axis_weights(knots: &[f32], value: f32) -> (usize, [(usize, f32); 2]) {
    let last = knots.len() - 1;
    if last == 0 || value <= knots[0] || value.is_nan() {
        return (1, [(0, 1.0), (0, 0.0)]);
    }
    if value >= knots[last] {
        return (1, [(last, 1.0), (0, 0.0)]);
    }

    let hi = knots.partition_point(|&k| k < value);
    if hi == 0 {
        return (1, [(0, 1.0), (0, 0.0)]);
    }
    if hi > last {
        return (1, [(last, 1.0), (0, 0.0)]);
    }
    if knots[hi] == value {
        return (1, [(hi, 1.0), (0, 0.0)]);
    }

    let lo = hi - 1;
    let span = knots[hi] - knots[lo];
    if span <= 0.0 {
        return (1, [(lo, 1.0), (0, 0.0)]);
    }

    let t = (value - knots[lo]) / span;
    if t <= 0.0 {
        return (1, [(lo, 1.0), (0, 0.0)]);
    }
    if t >= 1.0 {
        return (1, [(hi, 1.0), (0, 0.0)]);
    }
    (2, [(lo, 1.0 - t), (hi, t)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(channel: &str, knots: &[f32]) -> Axis {
        Axis {
            channel: channel.to_string(),
            knots: knots.to_vec(),
        }
    }

    fn values(entries: &[(&str, f32)]) -> Values {
        entries.iter().map(|&(k, v)| (k.to_string(), v)).collect()
    }

    #[test]
    fn exact_knot_hit_and_endpoint_clamp() {
        let axes = [axis("x", &[-1.0, -0.25, 0.0, 0.5, 1.0])];

        // Omitted channel defaults to 0.0 and hits knot 2 exactly.
        assert_eq!(corners(&axes, &Values::new()), vec![(2, 1.0)]);
        assert_eq!(corners(&axes, &values(&[("x", -0.25)])), vec![(1, 1.0)]);
        assert_eq!(corners(&axes, &values(&[("x", -1.0)])), vec![(0, 1.0)]);
        assert_eq!(corners(&axes, &values(&[("x", 1.0)])), vec![(4, 1.0)]);

        // Out-of-range values clamp to nearest endpoint with a single entry.
        assert_eq!(corners(&axes, &values(&[("x", -3.0)])), vec![(0, 1.0)]);
        assert_eq!(corners(&axes, &values(&[("x", 2.5)])), vec![(4, 1.0)]);
    }

    #[test]
    fn nonuniform_1d_interpolation() {
        let axes = [axis("x", &[-1.0, 0.0, 0.25, 1.0])];

        let mid = corners(&axes, &values(&[("x", 0.125)]));
        assert_eq!(mid.len(), 2);
        assert_eq!(mid[0].0, 1);
        assert_eq!(mid[1].0, 2);
        assert!((mid[0].1 - 0.5).abs() < 1e-6);
        assert!((mid[1].1 - 0.5).abs() < 1e-6);

        let third = corners(&axes, &values(&[("x", 0.5)]));
        assert_eq!(third.len(), 2);
        assert_eq!(third[0].0, 2);
        assert_eq!(third[1].0, 3);
        assert!((third[0].1 - (2.0 / 3.0)).abs() < 1e-6);
        assert!((third[1].1 - (1.0 / 3.0)).abs() < 1e-6);
    }

    #[test]
    fn multilinear_3d_row_major_last_axis_fastest() {
        let axes = [
            axis("a", &[-1.0, 0.0, 1.0]),
            axis("b", &[-0.5, 0.0, 0.5, 1.0]),
            axis("c", &[0.0, 0.2, 1.0]),
        ];

        // Exact hit on all 3 axes: (2 * 4 + 1) * 3 + 1 = 28.
        let hit = corners(&axes, &values(&[("a", 1.0), ("b", 0.0), ("c", 0.2)]));
        assert_eq!(hit, vec![(28, 1.0)]);

        // Mixed exact and interpolated axes: 2 * 1 * 2 = 4 corners.
        let mixed = corners(&axes, &values(&[("a", -0.5), ("b", 0.5), ("c", 0.6)]));
        let expected = [(7, 0.25), (8, 0.25), (19, 0.25), (20, 0.25)];
        assert_eq!(mixed.len(), expected.len());
        for ((idx, w), (exp_idx, exp_w)) in mixed.iter().zip(expected.iter()) {
            assert_eq!(idx, exp_idx);
            assert!((w - exp_w).abs() < 1e-6);
        }

        // All 3 axes interpolated: 8 positive corners summing to 1.0.
        let all = corners(&axes, &values(&[("a", 0.25), ("b", -0.25), ("c", 0.1)]));
        assert_eq!(all.len(), 8);
        assert!(all.iter().all(|&(_, w)| w > 0.0));
        let sum: f32 = all.iter().map(|&(_, w)| w).sum();
        assert!((sum - 1.0).abs() < 1e-6);
    }
}
