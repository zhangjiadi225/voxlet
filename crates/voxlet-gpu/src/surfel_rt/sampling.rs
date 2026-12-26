use voxlet_format::SurfelLodLevel;

/// Retain every point up to the last complete tier. Distribute the remaining
/// lanes over the entire next refinement, never a spatially sorted slice.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sampling {
    pub count: u32,
    pub radius: f32,
    pub interval: Option<[u32; 2]>,
}

impl Sampling {
    pub fn new(levels: &[SurfelLodLevel], total: u32, budget: u32) -> Self {
        let count = total.min(budget);
        let whole = |radius: f32| Self {
            count,
            radius: radius.max(1.),
            interval: None,
        };
        if count == 0 {
            return whole(1.);
        }
        let i = levels.partition_point(|tier| tier.count < count);
        let high = levels.get(i).copied().unwrap_or(SurfelLodLevel {
            count: total,
            radius_multiplier: 1.,
        });
        if high.count == count {
            return whole(high.radius_multiplier);
        }
        let (base, radius) = if let Some(low) = levels[..i].last() {
            // Interpolate projected disc area between the two calibrated tiers.
            let fraction = (count - low.count) as f32 / (high.count - low.count) as f32;
            let a = low.radius_multiplier.max(1.).powi(2);
            let b = high.radius_multiplier.max(1.).powi(2);
            (low.count, (a + (b - a) * fraction).sqrt())
        } else {
            let gain = (high.count as f32 / count as f32).sqrt();
            let calibrated = high.radius_multiplier.max(1.);
            (0, (calibrated * gain).min(6_f32.max(calibrated)))
        };
        Self {
            count,
            radius,
            interval: Some([base, high.count]),
        }
    }

    /// Match eval_surfel_core. Adding a nondecreasing skip count keeps IDs
    /// distinct even when the tier sizes differ by a single point.
    pub fn point(self, lane: u32) -> u32 {
        let Some([base, end]) = self.interval else {
            return lane;
        };
        if lane < base {
            return lane;
        }
        let skipped = end - self.count;
        let skip = ((lane - base) as f32 + 0.5) * skipped as f32 / (self.count - base) as f32;
        lane + ((skip + 0.5) as u32).min(skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cap_keeps_the_complete_lower_tier_and_distinct_ids_across_the_next() {
        let levels = [
            SurfelLodLevel {
                count: 64,
                radius_multiplier: 2.,
            },
            SurfelLodLevel {
                count: 256,
                radius_multiplier: 1.,
            },
        ];
        for cap in 0..=257 {
            let plan = Sampling::new(&levels, 256, cap);
            assert_eq!(plan.count, cap.min(256));
            let ids: Vec<_> = (0..plan.count).map(|i| plan.point(i)).collect();
            assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(ids.iter().all(|&i| i < 256));
            if cap >= 64 {
                assert!(ids[..64].iter().copied().eq(0..64));
                assert!((1.0..=2.0).contains(&plan.radius));
            }
            if cap > 64 && cap < 256 {
                assert_eq!(plan.interval, Some([64, 256]));
                let step = 192u32.div_ceil(cap - 64);
                assert!(ids[64] < 64 + step && ids.last().unwrap() >= &(256 - step));
            }
        }
        assert_eq!(Sampling::new(&levels, 256, 16).radius, 4.);
        assert_eq!(Sampling::new(&[], 96, 4096).count, 96);
        let plan = Sampling::new(&[], 1_000_000, 999_999);
        assert_eq!(plan.point(plan.count - 1), 999_999);
        assert!((1..plan.count).all(|i| plan.point(i) > plan.point(i - 1)));
    }
}
