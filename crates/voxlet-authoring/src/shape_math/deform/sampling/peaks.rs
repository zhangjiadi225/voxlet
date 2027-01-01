//! Keep just the winning probe for each error. Source identifiers are
//! resolved only after adaptive splitting has discarded obsolete spans.
use super::{quality::Error, Knot, Point};
use serde_json::{json, Value};

#[derive(Clone, Copy, Default)]
struct Peak {
    error: f64,
    fraction: f64,
    point: usize,
    segment: usize,
}

#[derive(Clone, Copy, Default)]
pub(in crate::shape_math::deform) struct Peaks([Peak; 3]);

impl Peaks {
    pub(super) fn observe(&mut self, e: Error, fraction: f64) {
        for (best, error) in self.0.iter_mut().zip([e.position, e.normal_deg, e.radius]) {
            if error > best.error {
                best.error = error;
                best.fraction = fraction;
            }
        }
    }

    pub fn at_point(mut self, index: usize) -> Self {
        for peak in &mut self.0 {
            peak.point = index;
        }
        self
    }

    pub fn in_segment(mut self, number: usize) -> Self {
        for peak in &mut self.0 {
            peak.segment = number;
        }
        self
    }

    pub fn include(&mut self, other: Self) {
        for (best, candidate) in self.0.iter_mut().zip(other.0) {
            if candidate.error > best.error {
                *best = candidate;
            }
        }
    }

    pub fn errors(&self) -> Error {
        let [position, normal_deg, radius] = self.0;
        Error {
            position: position.error,
            normal_deg: normal_deg.error,
            radius: radius.error,
        }
    }

    pub fn report(&self, points: &[Point<'_>], knots: &[Knot], bound: bool) -> Value {
        let [position, normal_deg, radius] = self.0.map(|peak| {
            if peak.error == 0. {
                return Value::Null;
            }
            let point = points[peak.point];
            let (a, b) = (knots[peak.segment - 1], knots[peak.segment]);
            let u = peak.fraction;
            let t = if u == 1. { b.t } else { a.t + (b.t - a.t) * u };
            // Preserve the sampled position inside this actual f32 knot
            // interval, even if the binding runs towards a smaller value.
            let parameter =
                bound.then_some((1. - u) * f64::from(a.parameter) + u * f64::from(b.parameter));
            json!({"patch":point.patch, "point":point.id, "segment":peak.segment,
                "t":t, "parameter":parameter.map(|v|v as f32), "requested_parameter":parameter, "error":peak.error})
        });
        json!({"position":position, "normal_deg":normal_deg, "radius":radius})
    }
}
