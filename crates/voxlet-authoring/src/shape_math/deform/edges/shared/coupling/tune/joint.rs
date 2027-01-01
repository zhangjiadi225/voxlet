//! If neither axis alone can meet the requested ratios, try moving both
//! toward an observed feasible setting in the requested rectangle.
use super::{edge, rest_length, within, Motion, Tracks, Witness};
use serde_json::{json, Value};

fn passes(path: &mut Tracks<'_>, motion: &Motion<'_, '_>, at: [f32; 2]) -> Option<bool> {
    path.remaining = path.remaining.checked_sub(path.graph.links.len())?;
    Some(path.graph.links.iter().all(|&pair| {
        let ratio = edge(path, motion, pair, at).length() / rest_length(path, pair);
        within(path, ratio)
    }))
}

fn interpolate(a: f32, b: f32, t: f64) -> f32 {
    ((1. - t) * f64::from(a) + t * f64::from(b)) as f32
}

pub(super) fn search(
    worst: &Witness,
    path: &mut Tracks<'_>,
    motion: &Motion<'_, '_>,
    knots: &[Vec<f32>; 2],
    defaults: [f32; 2],
) -> Value {
    let original = worst.parameters.map(|x| x as f32);
    let lo = [0, 1].map(|i| knots[i][0]);
    let hi = [0, 1].map(|i| knots[i][knots[i].len() - 1]);
    let center = [0, 1].map(|i| interpolate(lo[i], hi[i], 0.5));
    let mut anchors = vec![[0, 1].map(|i| defaults[i].clamp(lo[i], hi[i]))];
    for x in [lo[0], center[0], hi[0]] {
        for y in [lo[1], center[1], hi[1]] {
            if !anchors.contains(&[x, y]) {
                anchors.push([x, y]);
            }
        }
    }
    let mut checked = 0usize;
    let mut exhausted = false;
    let mut best = None;
    let mut cost = f64::INFINITY;
    for anchor in anchors {
        if anchor == original {
            continue;
        }
        let Some(feasible) = passes(path, motion, anchor) else {
            exhausted = true;
            break;
        };
        checked += 1;
        if !feasible {
            continue;
        }

        // Always keep a known feasible input. With multiple disjoint
        // feasible intervals, this need not find the closest one.
        let mut safe = anchor;
        let (mut a, mut b) = (0., 1.);
        for _ in 0..32 {
            let t = (a + b) * 0.5;
            let at = [0, 1].map(|i| interpolate(original[i], anchor[i], t));
            let Some(ok) = passes(path, motion, at) else {
                exhausted = true;
                break;
            };
            if ok {
                b = t;
                safe = at;
            } else {
                a = t;
            }
        }
        let delta = [0, 1].map(|i| f64::from(safe[i]) - worst.parameters[i]);
        let score = (0..2)
            .map(|i| {
                let span = f64::from(hi[i]) - f64::from(lo[i]);
                (delta[i] / span).powi(2)
            })
            .sum::<f64>();
        if score < cost {
            best = Some((safe, delta));
            cost = score;
        }
        if exhausted {
            break;
        }
    }
    let option = best.map(|(at, delta)| {
        json!({
            "parameters": at.map(f64::from), "delta":delta,
            "ratio":edge(path,motion,worst.pair,at).length()/rest_length(path,worst.pair),
            "violating_resolved_links":0
        })
    });
    let status = if exhausted {
        "budget_exhausted"
    } else {
        "sampled"
    };
    json!({"status":status,"anchors_checked":checked,"option":option})
}
