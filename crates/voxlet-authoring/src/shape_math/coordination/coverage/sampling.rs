//! Fixed-order endpoint contrasts and a deterministic Latin hypercube. The
//! latter stratifies each master marginal, without enumerating a grid.
use super::{crossings::Crossing, Archive, Controls, Metrics, Request, Scan, Scene};
use glam::DVec3;
use serde::Serialize;
use serde_json::{json, Value};

pub(super) fn strata(controls: &Controls, n: usize) -> Vec<Vec<f32>> {
    let mut points = vec![Vec::with_capacity(controls.axes.len()); n];
    // A fixed small integer mixer makes column permutations portable.
    let mut state = 0x7184_9a63u32;
    for a in &controls.axes {
        let mut bins = (0..n).collect::<Vec<_>>();
        for i in (1..n).rev() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            bins.swap(i, ((u64::from(state) * (i as u64 + 1)) >> 32) as usize);
        }
        for (row, i) in points.iter_mut().zip(bins) {
            let t = (i as f64 + 0.5) / n as f64;
            row.push(interpolate(a.lo, a.hi, t));
        }
    }
    points
}

fn interpolate(a: f32, b: f32, t: f64) -> f32 {
    ((1. - t) * f64::from(a) + t * f64::from(b)) as f32
}

/// A generated stratified point outside a convex master band can still probe
/// its boundary. Contract toward the legal start. Round and recheck every
/// trial. Never alter a named user probe or a direct endpoint contrast.
pub(super) fn approach(controls: &Controls, raw: &[f32]) -> Option<Vec<f32>> {
    if controls.check(raw).is_ok() {
        return None;
    }
    let mut lo = 0.;
    let mut hi = 1.;
    let mut best = controls.start.clone();
    let mut q = best.clone();
    for _ in 0..20 {
        let t = (lo + hi) * 0.5;
        for ((x, &a), &b) in q.iter_mut().zip(&controls.start).zip(raw) {
            *x = interpolate(a, b, t);
        }
        if controls.check(&q).is_ok() {
            best.copy_from_slice(&q);
            lo = t;
        } else {
            hi = t;
        }
    }
    Some(best)
}

#[derive(Clone, Serialize, Default)]
struct Motion {
    measured: usize,
    missing: usize,
    changed: usize,
    max_displacement: Option<f64>,
    landmark: Option<String>,
    time_ms: Option<u32>,
}

impl Motion {
    fn add(&mut self, change: Option<DVec3>, id: &str, t: u32) {
        if let Some(delta) = change {
            self.measured += 1;
            let length = delta.length();
            if length > 0. {
                self.changed += 1;
            }
            if self.max_displacement.is_none_or(|old| length > old) {
                self.max_displacement = Some(length);
                self.landmark = Some(id.into());
                self.time_ms = Some(t);
            }
        } else {
            self.missing += 1;
        }
    }
}

fn difference(a: &Scan, b: &Scan, frame: usize, point: usize) -> Option<DVec3> {
    let first = a.frames.get(frame)?;
    let second = b.frames.get(frame)?;
    if !first.issues.is_empty() || !second.issues.is_empty() {
        return None;
    }
    Some(second.points[point]? - first.points[point]?)
}

pub(super) fn contrasts(
    input: &Request,
    controls: &Controls,
    scene: &mut Scene,
    metrics: &Metrics,
    book: &mut Archive,
    start: &Scan,
) -> Result<(Value, Vec<Crossing>), String> {
    let mut crossings = Vec::new();
    let mut results = Vec::new();
    let n = scene.layout.ids.len();
    for upper in [false, true] {
        let joint = controls
            .axes
            .iter()
            .map(|a| if upper { a.hi } else { a.lo })
            .collect::<Vec<_>>();
        let mut expected = vec![Some(DVec3::ZERO); n * input.times_ms.len()];
        let mut individual = Vec::new();
        let mut branch_changes = false;
        let mut comparable = true;
        for (axis, &v) in joint.iter().enumerate() {
            let mut q = controls.start.clone();
            q[axis] = v;
            let scan = Scan::measure(input, controls, scene, metrics, Some(&q), false)?;
            let id = book.add("one_axis", &q, &scan, controls);
            book.keep(id);
            let mut changes = vec![Motion::default(); scene.bindings.len()];
            let same = consistent(start, &scan);
            if input.search.fit > 0 && same == Some(true) {
                if let Some(item) =
                    Crossing::find(axis, [controls.start[axis], v], start, &scan, metrics)
                {
                    crossings.push(item);
                }
            }
            comparable &= same == Some(true);
            branch_changes |= same == Some(false);
            for (i, &time) in input.times_ms.iter().enumerate() {
                for j in 0..n {
                    let motion = difference(start, &scan, i, j);
                    changes[scene.layout.groups[j]].add(motion, &scene.layout.ids[j], time);
                    let e = &mut expected[i * n + j];
                    *e = e.zip(motion).map(|(a, b)| a + b);
                }
            }
            individual.push(
                json!({"axis":controls.names[axis],"trial":id,"same_branch":same,"groups":changes}),
            );
        }
        let combined = Scan::measure(input, controls, scene, metrics, Some(&joint), false)?;
        let id = book.add("all_axes", &joint, &combined, controls);
        book.keep(id);
        let joint_branch = consistent(start, &combined);
        comparable &= joint_branch == Some(true);
        branch_changes |= joint_branch == Some(false);
        let mut error = vec![Motion::default(); scene.bindings.len()];
        if comparable {
            for (i, &time) in input.times_ms.iter().enumerate() {
                for j in 0..n {
                    let extra = difference(start, &combined, i, j)
                        .zip(expected[i * n + j])
                        .map(|(a, b)| a - b);
                    error[scene.layout.groups[j]].add(extra, &scene.layout.ids[j], time);
                }
            }
        }
        results.push(json!({"endpoint":if upper{"high"}else{"low"},"individual":individual,
            "combined_trial":id,"branch_change":branch_changes,"non_additive_motion":comparable.then_some(error)}));
    }
    let middle = controls
        .axes
        .iter()
        .map(|a| interpolate(a.lo, a.hi, 0.5))
        .collect::<Vec<_>>();
    let scan = Scan::measure(input, controls, scene, metrics, Some(&middle), false)?;
    let id = book.add("midpoint", &middle, &scan, controls);
    book.keep(id);
    Ok((json!({"midpoint":id,"endpoints":results}), crossings))
}

pub(super) fn consistent(a: &Scan, b: &Scan) -> Option<bool> {
    if a.excluded.is_some()
        || b.excluded.is_some()
        || a.frames
            .iter()
            .chain(&b.frames)
            .any(|f| !f.issues.is_empty())
    {
        return None;
    }
    Some(
        a.frames
            .iter()
            .zip(&b.frames)
            .all(|(x, y)| x.branches == y.branches),
    )
}
