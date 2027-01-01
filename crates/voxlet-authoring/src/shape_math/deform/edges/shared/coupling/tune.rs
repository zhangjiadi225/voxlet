//! At a sampled failure, hold one parameter fixed and look for a nearby
//! representable value of the other one. Never rewrite curves or keyframes.
mod joint;
use super::{Extrema, Motion, Tracks, Witness};
use crate::shape_math::deform::quality;
use glam::DVec3;
use serde_json::{json, Value};

fn edge(path: &Tracks<'_>, motion: &Motion<'_, '_>, pair: [u32; 2], at: [f32; 2]) -> DVec3 {
    let [a, b] = pair.map(|i| i as usize);
    let pa = path.graph.nodes[a].rest;
    let pb = path.graph.nodes[b].rest;
    motion.point(b, pb, at) - motion.point(a, pa, at)
}

fn rest_length(path: &Tracks<'_>, pair: [u32; 2]) -> f64 {
    let [a, b] = pair.map(|i| path.graph.nodes[i as usize].rest);
    a.distance(b)
}

fn within(path: &Tracks<'_>, ratio: f64) -> bool {
    ratio > 1e-9 && ratio >= path.min && ratio <= path.max
}

/// Project the origin onto each edge-vector chord. On each side of the
/// projection length varies monotonically in the linear model. Locate a
/// boundary with the actual f32 predicate and recheck *both* tolerances.
fn candidates(
    knots: &[f32],
    original: f32,
    length: f64,
    path: &Tracks<'_>,
    compressing: bool,
    vector: impl Fn(f32) -> DVec3,
) -> [Option<f32>; 2] {
    let mut choices = [None::<f32>; 2];
    let mut consider = |x: f32| {
        if x == original || !within(path, vector(x).length() / length) {
            return;
        }
        let slot = &mut choices[usize::from(x > original)];
        if slot.is_none_or(|old| if x > original { x < old } else { x > old }) {
            *slot = Some(x);
        }
    };
    let outside = |x: f32| {
        let r = vector(x).length() / length;
        if compressing {
            r <= 1e-9 || r < path.min
        } else {
            r > path.max
        }
    };
    for span in knots.windows(2) {
        let (a, b) = (span[0], span[1]);
        let left = vector(a);
        let step = vector(b) - left;
        let u = if step.length_squared() > 0. {
            (-left.dot(step) / step.length_squared()).clamp(0., 1.)
        } else {
            0.
        };
        let mid = ((1. - u) * f64::from(a) + u * f64::from(b)) as f32;
        for x in [a, mid, b] {
            consider(x);
        }
        for [lo, hi] in [[a, mid], [mid, b]] {
            if let Some(pair) = quality::transition(lo, hi, outside) {
                for x in pair {
                    consider(x);
                }
            }
        }
    }
    choices
}

pub(super) fn suggest(
    sampled: &Extrema,
    path: &mut Tracks<'_>,
    motion: &Motion<'_, '_>,
    knots: &[Vec<f32>; 2],
    defaults: [f32; 2],
) -> Value {
    let (extremum, worst) = if let Some(w) = sampled
        .minimum
        .as_ref()
        .filter(|w| !within(path, w.ratio) && w.ratio <= 1.)
    {
        ("minimum", w)
    } else if let Some(w) = sampled.maximum.as_ref().filter(|w| w.ratio > path.max) {
        ("maximum", w)
    } else {
        return Value::Null;
    };
    // Two sides per span with up to 32 bisections. At most two candidates
    // per direction and axis are checked against all resolved source edges.
    let spans = knots[0]
        .len()
        .saturating_add(knots[1].len())
        .saturating_sub(2);
    let cost = spans
        .saturating_mul(84)
        .saturating_add(path.graph.links.len().saturating_mul(8));
    let Some(remaining) = path.remaining.checked_sub(cost) else {
        return json!({"extremum":extremum,"status":"budget_exhausted","options":[], "joint":null});
    };
    path.remaining = remaining;
    let original = worst.parameters.map(|x| x as f32);
    let mut options = Vec::new();
    let mut one_axis_suffices = false;
    let length = rest_length(path, worst.pair);
    for i in 0..2 {
        let at = |x: f32| {
            let mut values = original;
            values[i] = x;
            values
        };
        let choices = candidates(
            &knots[i],
            original[i],
            length,
            path,
            extremum == "minimum",
            |x| edge(path, motion, worst.pair, at(x)),
        );
        let evaluate = |x: f32| {
            let mut violations = 0usize;
            let mut first = None;
            for &pair in &path.graph.links {
                let r = edge(path, motion, pair, at(x)).length() / rest_length(path, pair);
                if !within(path, r) {
                    violations += 1;
                    first.get_or_insert(pair);
                }
            }
            (violations, first)
        };
        for (side, choice) in choices.into_iter().enumerate() {
            let Some(mut x) = choice else {
                continue;
            };
            let mut check = evaluate(x);
            // The closest change for one edge may collapse a neighbor.
            // A feasible range endpoint in that direction is a bounded
            // alternative. Prefer fewer violated links, then less movement.
            if check.0 > 0 {
                let end = if side == 0 {
                    knots[i][0]
                } else {
                    knots[i][knots[i].len() - 1]
                };
                if x != end
                    && within(
                        path,
                        edge(path, motion, worst.pair, at(end)).length() / length,
                    )
                {
                    let alternative = evaluate(end);
                    if alternative.0 < check.0 {
                        x = end;
                        check = alternative;
                    }
                }
            }
            one_axis_suffices |= check.0 == 0;
            let params = at(x);
            options.push(json!({
                "axis":i, "parameters":params.map(f64::from), "delta":f64::from(x)-worst.parameters[i],
                "ratio":edge(path,motion,worst.pair,params).length() / length,
                "violating_resolved_links":check.0,
                "first_violation":check.1.map(|pair|pair.map(|id|path.graph.nodes[id as usize].address()))
            }));
        }
    }
    let joint = (!one_axis_suffices).then(|| joint::search(worst, path, motion, knots, defaults));
    json!({"extremum":extremum,"status":"sampled","options":options,"joint":joint})
}
