//! Probe small pose-space supports directly. A centered, simultaneous setting
//! can be missed by every one-dimensional cut and by a large Latin hypercube.
use super::{Controls, Source};

impl Controls<'_> {
    pub(crate) fn window_name(&self, (i, j): (usize, usize)) -> (&str, usize) {
        (self.polynomials[i].channel.name.as_str(), j)
    }

    /// Count a term before the channel response curve. An active expression
    /// does not prove its target affects the selected material point.
    pub(crate) fn active_frames(&self, (i, j): (usize, usize), values: &[Vec<f32>]) -> u32 {
        let term = &self.polynomials[i].terms[j];
        let mut bits = 0;
        for (frame, v) in values.iter().enumerate() {
            let signals = self.signals.get(frame).map_or(&[][..], Vec::as_slice);
            if term.apply(v, signals, frame) != 0. {
                bits |= 1 << frame;
            }
        }
        bits
    }

    pub(crate) fn window_seed(
        &self,
        key: (usize, usize),
        align: impl Fn(&[f32], &[bool]) -> Option<Vec<f32>>,
    ) -> Option<Vec<f32>> {
        let term = &self.polynomials[key.0].terms[key.1];
        let mut q = self.start.clone();
        let mut fixed = vec![false; q.len()];
        for &(i, center, _) in &term.windows {
            let Source::Control(i) = i else {
                continue;
            };
            if let Some(axis) = self.axes.get(i) {
                q[i] = (center as f32).clamp(axis.lo, axis.hi);
                fixed[i] = true;
            }
        }
        // A window on an intermediate amount need not be invertible. Test
        // actual preceding channel outputs instead of treating them as axes.
        let active = |q: &[f32]| {
            (0..term.weights.len()).any(|frame| {
                let signals = self.signals.get(frame).map_or(&[][..], Vec::as_slice);
                self.expand(q, frame)
                    .is_ok_and(|v| term.apply(&v, signals, frame) != 0.)
            })
        };
        let aligned = align(&q, &fixed)?;
        if active(&aligned) {
            return Some(aligned);
        }
        // A product may vanish exactly at the center. Perturb just the zero
        // factors by at most one quarter of their corresponding support radius.
        for &i in &term.factors {
            let Source::Control(i) = i else {
                continue;
            };
            let Some(axis) = self.axes.get(i) else {
                continue;
            };
            if q[i] != 0. {
                continue;
            }
            fixed[i] = true;
            let direction = if axis.hi >= -axis.lo {
                axis.hi
            } else {
                axis.lo
            };
            q[i] = if let Some(&(_, _, radius)) = term
                .windows
                .iter()
                .find(|t| matches!(t.0, Source::Control(j) if i == j))
            {
                direction.signum() * direction.abs().min((radius * 0.25) as f32)
            } else {
                direction
            };
        }
        let aligned = align(&q, &fixed)?;
        active(&aligned).then_some(aligned)
    }
}
