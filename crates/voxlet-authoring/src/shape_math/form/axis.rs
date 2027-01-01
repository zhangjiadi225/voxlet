//! One axis per independently editable piece. Transverse slices preserve
//! ordering, including when translated off center. No inferred correspondences.
use super::Station;
use glam::{DMat3, DVec2, DVec3};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize)]
pub(super) struct Knot {
    pub id: String,
    pub at: f64,
    pub to: f64,
    pub pinned: bool,
    pub rigid_from_previous: bool,
    pub scale: [f64; 2],
    pub shift: [f64; 2],
    pub slope: f64,
}

pub(super) struct Axis(pub Vec<Knot>);

#[derive(Clone, Copy)]
pub(super) struct Slice {
    pub height: f64,
    pub slope: f64,
    pub scale: DVec2,
    pub shift: DVec2,
    scale_derivative: DVec2,
    shift_derivative: DVec2,
}

impl Slice {
    pub fn map(self, point: DVec3) -> Result<(DVec3, DMat3), String> {
        let across = DVec2::new(point.x, point.z);
        let q = self.scale * across + self.shift;
        let dq = self.scale_derivative * across + self.shift_derivative;
        let j = DMat3::from_cols(
            DVec3::X * self.scale.x,
            DVec3::new(dq.x, self.slope, dq.y),
            DVec3::Z * self.scale.y,
        );
        let mapped = DVec3::new(q.x, self.height, q.y);
        let det = j.determinant();
        if !mapped.is_finite() || !j.is_finite() || !det.is_finite() || det <= 0. {
            return Err("form mapping loses precision at this point".into());
        }
        Ok((mapped, j))
    }
}

impl Axis {
    pub fn new(stations: &[Station]) -> Result<Self, String> {
        if !(2..=1024).contains(&stations.len()) {
            return Err("form needs 2..1024 ordered stations".into());
        }
        let mut ids = BTreeSet::new();
        let mut knots = Vec::with_capacity(stations.len());
        for (i, s) in stations.iter().enumerate() {
            if s.id.trim().is_empty() || !ids.insert(&s.id) {
                return Err("form needs unique nonempty station ids".into());
            }
            let to = s.to.unwrap_or(s.at);
            if !s.at.is_finite()
                || !to.is_finite()
                || (i > 0 && s.at <= stations[i - 1].at)
                || s.scale.iter().any(|v| !v.is_finite() || *v <= 0.)
                || !DVec2::from(s.shift).is_finite()
                || !s.length_scale.is_finite()
                || s.length_scale <= 0.
                || (i == 0 && s.length_scale != 1.)
            {
                return Err(format!("{}: expected finite increasing heights and positive scales on incoming segments", s.id));
            }
            if s.rigid_from_previous
                && (i == 0
                    || s.length_scale != 1.
                    || s.scale != [1.; 2]
                    || stations[i - 1].scale != s.scale
                    || stations[i - 1].shift != s.shift)
            {
                return Err(format!("{}: a rigid band needs two unscaled ends, the same offset and no length weight",s.id));
            }
            knots.push(Knot {
                id: s.id.clone(),
                at: s.at,
                to,
                scale: s.scale,
                shift: s.shift,
                rigid_from_previous: s.rigid_from_previous,
                pinned: i == 0 || i + 1 == stations.len() || s.to.is_some(),
                slope: 1.,
            });
        }
        // Redistribute only between adjacent pins. A weight changes a length
        // relative to the other lengths in the same span, never an endpoint.
        let mut start = 0;
        for end in 1..knots.len() {
            if !knots[end].pinned {
                continue;
            }
            let segments = &stations[start..=end];
            let mut reserved = 0.;
            let mut total = 0.;
            let mut free = 0;
            for pair in segments.windows(2) {
                let span = pair[1].at - pair[0].at;
                if pair[1].rigid_from_previous {
                    reserved += span;
                } else {
                    total += span * pair[1].length_scale;
                    free += 1;
                }
            }
            let length = knots[end].to - knots[start].to;
            if !length.is_finite() || length <= 0. || !total.is_finite() || !reserved.is_finite() {
                return Err("form pins must stay ordered and define a finite span".into());
            }
            if free > 0 && (length <= reserved || total <= 0.) {
                return Err(format!(
                    "{}: no room for free lengths after reserving rigid bands",
                    knots[end].id
                ));
            }
            let weighted = segments[1..].iter().any(|s| s.length_scale != 1.);
            if free <= 1 && weighted {
                return Err(format!(
                    "{}: at least two free lengths are needed to redistribute the span",
                    knots[end].id
                ));
            }
            let unchanged =
                knots[start].to == knots[start].at && knots[end].to == knots[end].at && !weighted;
            let mut cumulative = 0.;
            let mut held = 0.;
            for j in start + 1..end {
                // Preserve exact identity, even on a long chain of measurements.
                if unchanged {
                    continue;
                }
                let span = knots[j].at - knots[j - 1].at;
                if stations[j].rigid_from_previous {
                    held += span;
                    knots[j].to = knots[j - 1].to + span;
                } else {
                    cumulative += span * stations[j].length_scale;
                    knots[j].to =
                        knots[start].to + held + (length - reserved) * (cumulative / total);
                }
            }
            start = end;
        }
        let mut previous: f64 = 0.;
        for i in 1..knots.len() {
            let r = (knots[i].to - knots[i - 1].to) / (knots[i].at - knots[i - 1].at);
            if !r.is_finite() || r <= 0. {
                return Err("form loses a segment at working precision".into());
            }
            if knots[i].rigid_from_previous && (r - 1.).abs() > 1e-10 {
                return Err(format!(
                    "{}: pinned lengths or coordinate precision distort a rigid band",
                    knots[i].id
                ));
            }
            if i > 1 {
                // Minmod on displacement, written as median(previous, 1, r)
                // to keep even very small positive secants representable.
                // A translated span stays rigid and tiny pin edits are continuous.
                knots[i - 1].slope =
                    if knots[i].rigid_from_previous || knots[i - 1].rigid_from_previous {
                        1.
                    } else {
                        1_f64.clamp(previous.min(r), previous.max(r))
                    };
            }
            previous = r;
        }
        Ok(Self(knots))
    }

    pub fn slice(&self, h: f64) -> Result<Slice, String> {
        let at = self.0.partition_point(|s| s.at < h);
        if at == 0 || at == self.0.len() || self.0[at].at == h {
            let s = &self.0[at.min(self.0.len() - 1)];
            let height = if h == s.at { s.to } else { h + (s.to - s.at) };
            if !height.is_finite() {
                return Err("form height exceeds working precision".into());
            }
            return Ok(Slice {
                height,
                slope: s.slope,
                scale: s.scale.into(),
                shift: s.shift.into(),
                scale_derivative: DVec2::ZERO,
                shift_derivative: DVec2::ZERO,
            });
        }
        let (a, b) = (&self.0[at - 1], &self.0[at]);
        let length = b.at - a.at;
        let t = (h - a.at) / length;
        let u = 1. - t;
        let r = (b.to - a.to) / length;
        // Monotone rational quadratic (Gregory–Delbourgo). Evaluate the
        // denominator as a positive sum, even for a strongly compressed span.
        let (height, slope) =
            if b.rigid_from_previous || (r == 1. && a.slope == 1. && b.slope == 1.) {
                (h + (a.to - a.at), 1.)
            } else {
                let den = r * (t * t + u * u) + (a.slope + b.slope) * t * u;
                let fraction = t * (r * t + a.slope * u) / den;
                (
                    a.to + (b.to - a.to) * fraction,
                    (r / den).powi(2) * (b.slope * t * t + 2. * r * t * u + a.slope * u * u),
                )
            };
        let blend = t * t * (3. - 2. * t);
        let derivative = 6. * t * u / length;
        let pair = |p: [f64; 2], q: [f64; 2]| {
            let (p, q) = (DVec2::from(p), DVec2::from(q));
            (
                if p == q { p } else { p.lerp(q, blend) },
                (q - p) * derivative,
            )
        };
        let (scale, scale_derivative) = pair(a.scale, b.scale);
        let (shift, shift_derivative) = pair(a.shift, b.shift);
        if !height.is_finite()
            || !slope.is_finite()
            || slope <= 0.
            || !scale.is_finite()
            || scale.min_element() <= 0.
            || !shift.is_finite()
            || !scale_derivative.is_finite()
            || !shift_derivative.is_finite()
        {
            return Err("form interpolation loses precision".into());
        }
        Ok(Slice {
            height,
            slope,
            scale,
            shift,
            scale_derivative,
            shift_derivative,
        })
    }
}
