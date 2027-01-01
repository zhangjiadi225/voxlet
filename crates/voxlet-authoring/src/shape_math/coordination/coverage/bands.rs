//! At a pointed corner every single-axis move can be illegal. A line from
//! that corner toward a sample outside the cone collapses back onto the
//! starting point. Generate additional seeds by changing the direction.
use super::{Basis, Controls, Session};
use serde::Serialize;
use serde_json::{json, Value};

const PLAN_WORK: usize = 4_000_000;

#[derive(Default, Serialize)]
struct Report {
    budget: usize,
    work_used: usize,
    planning_limited: bool,
    attempts: usize,
    rejected: usize,
    duplicates: usize,
    trials: Vec<usize>,
}

impl Report {
    fn charge(&mut self, cost: usize) -> bool {
        if cost > PLAN_WORK - self.work_used {
            self.planning_limited = true;
            return false;
        }
        self.work_used += cost;
        true
    }
}

/// Sparse inequalities in normalized free-axis displacements from the
/// approved start. A pivoted master can introduce a new coupled box limit.
struct Domain {
    spans: Vec<f64>,
    bounds: Vec<[f64; 2]>,
    columns: Vec<Vec<(usize, f64)>>,
    rows: Vec<[f64; 2]>,
    active: Vec<bool>,
    pass_cost: usize,
}

impl Domain {
    fn new(controls: &Controls, basis: &Basis, report: &mut Report) -> Option<Self> {
        let n = controls.axes.len();
        let spans = controls
            .axes
            .iter()
            .map(|a| f64::from(a.hi) - f64::from(a.lo))
            .collect::<Vec<_>>();
        // Express the displacement of every master in the free coordinates.
        let mut motion = vec![Vec::new(); n];
        for &j in basis.order() {
            motion[j].push((j, spans[j]));
        }
        for (i, terms) in &basis.responses {
            motion[*i] = terms
                .iter()
                .map(|&(j, w)| (j, w * spans[j]))
                .filter(|&(_, dx)| dx != 0.)
                .collect();
        }
        let entries = motion.iter().map(Vec::len).sum::<usize>();
        if !report.charge(n + entries) {
            return None;
        }
        let mut domain = Self {
            spans,
            bounds: vec![[0., 0.]; n],
            columns: vec![Vec::new(); n],
            rows: Vec::new(),
            active: vec![false; n],
            // Includes restoring dependent controls and checking original bands.
            pass_cost: 4 * n
                + entries
                + controls
                    .equalities()
                    .map(|terms| terms.len())
                    .sum::<usize>(),
        };
        for &j in basis.order() {
            let a = controls.axes[j];
            domain.bounds[j] = [a.lo, a.hi]
                .map(|x| (f64::from(x) - f64::from(controls.start[j])) / domain.spans[j]);
        }
        for (terms, range) in controls.inequalities() {
            let visits = terms.iter().map(|&(i, _)| motion[i].len()).sum::<usize>();
            if !report.charge(2 * n + terms.len() + visits) {
                return None;
            }
            domain.pass_cost += terms.len();
            let mut row = vec![0.; n];
            let mut base = 0.;
            for &(i, weight) in terms {
                base += weight * f64::from(controls.start[i]);
                for &(j, dx) in &motion[i] {
                    row[j] += weight * dx;
                }
            }
            let terms = row
                .into_iter()
                .enumerate()
                .filter(|&(_, c)| c != 0.)
                .collect::<Vec<_>>();
            domain.add(&terms, range.map(|x| x - base));
        }
        for (i, _) in &basis.responses {
            let a = controls.axes[*i];
            domain.add(
                &motion[*i],
                [a.lo, a.hi].map(|x| f64::from(x) - f64::from(controls.start[*i])),
            );
        }
        Some(domain)
    }

    fn add(&mut self, terms: &[(usize, f64)], [lo, hi]: [f64; 2]) {
        // The original start already passed Controls::check. Projected
        // arithmetic may shift a tight boundary by a roundoff error.
        let range = [lo.min(0.), hi.max(0.)];
        if let &[(i, w)] = terms {
            let [a, b] = range.map(|x| x / w);
            let bounds = &mut self.bounds[i];
            bounds[0] = bounds[0].max(a.min(b));
            bounds[1] = bounds[1].min(a.max(b));
            self.active[i] = true;
        } else if !terms.is_empty() {
            for &(i, w) in terms {
                self.columns[i].push((self.rows.len(), w));
                self.active[i] = true;
            }
            self.rows.push(range);
            self.pass_cost += 1 + 4 * terms.len();
        }
    }

    /// With the other coordinates held fixed, each inequality gives an
    /// interval for x_i. Move into their intersection, or halfway between
    /// conflicting endpoints to allow a later coordinate to compensate.
    fn candidate(
        &self,
        controls: &Controls,
        basis: &Basis,
        pinned: Option<usize>,
        side: usize,
        report: &mut Report,
    ) -> Option<Vec<f32>> {
        let mut x = vec![0.; self.spans.len()];
        let mut sums = vec![0.; self.rows.len()];
        for &i in basis.order() {
            if self.active[i] && pinned.is_none_or(|j| j == i) {
                x[i] = 0.5 * self.bounds[i][side];
                for &(k, w) in &self.columns[i] {
                    sums[k] += w * x[i];
                }
            }
        }
        for _ in 0..8 {
            if !report.charge(self.pass_cost) {
                return None;
            }
            let mut changed = false;
            for &i in basis.order() {
                if Some(i) == pinned {
                    continue;
                }
                let [min, max] = self.bounds[i];
                let (mut lo, mut hi) = (min, max);
                for &(k, w) in &self.columns[i] {
                    let [a, b] = self.rows[k].map(|v| x[i] + (v - sums[k]) / w);
                    lo = lo.max(a.min(b));
                    hi = hi.min(a.max(b));
                }
                if !(lo..=hi).contains(&x[i]) {
                    let next = 0.5 * (lo.clamp(min, max) + hi.clamp(min, max));
                    let step = next - x[i];
                    for &(k, w) in &self.columns[i] {
                        sums[k] += step * w;
                    }
                    changed |= step != 0.;
                    x[i] = next;
                }
            }
            // Every seed, including the final f32 rounding and the original
            // equalities, is subject to exactly the same checks as a probe.
            let mut q = controls.start.clone();
            for &j in basis.order() {
                q[j] = (f64::from(q[j]) + self.spans[j] * x[j]) as f32;
            }
            if basis.restore(&controls.start, &mut q) && controls.check(&q).is_ok() {
                return Some(q);
            }
            if !changed {
                break;
            }
        }
        None
    }
}

pub(super) fn probe(run: &mut Session<'_, '_, '_>, budget: usize) -> Result<Value, String> {
    let mut report = Report {
        budget,
        ..Report::default()
    };
    let (controls, basis) = (run.controls, run.basis);
    if let Some(domain) = Domain::new(controls, basis, &mut report) {
        // Try whole vectors before pinning individual free coordinates. A
        // high-dimensional rig can contain several disconnected cones.
        let pins = std::iter::once(None).chain(
            basis
                .order()
                .iter()
                .copied()
                .filter(|&i| domain.active[i])
                .map(Some),
        );
        'pins: for pin in pins {
            for side in [1, 0] {
                if report.trials.len() == budget || report.planning_limited {
                    break 'pins;
                }
                if pin.is_some_and(|j| domain.bounds[j][side] == 0.) {
                    continue;
                }
                report.attempts += 1;
                let Some(q) = domain.candidate(controls, basis, pin, side, &mut report) else {
                    report.rejected += 1;
                    continue;
                };
                if run.archive.previous(&q).is_some() {
                    report.duplicates += 1;
                    continue;
                }
                let id = run.try_vector("band", &q)?;
                run.archive.keep(id);
                report.trials.push(id);
            }
        }
    }
    Ok(json!(report))
}

#[cfg(test)]
mod tests {
    use super::super::super::{example, geometry, Request};
    use serde_json::{json, Value};

    fn wedge() -> Value {
        let mut q = example();
        // No individual axis or ordinary diagonal can leave the origin.
        q["limits"] = json!({
            "gear":{"coefficients":{"fold":2,"reach":-1},"range":[0,0]},
            "lower":{"coefficients":{"lift":1,"fold":-0.04},"range":[0,1]},
            "upper":{"coefficients":{"lift":1,"fold":-0.10},"range":[-1,0]}
        });
        q["probes"] = json!({"solo":{"lift":0.5}});
        q["search"] = json!({"axes":true,"fit":1});
        q["constraints"][0]["range"] = json!([0.3069, 0.3071]);
        q
    }

    fn run(input: Value) -> Value {
        geometry(&serde_json::from_value::<Request>(input).unwrap()).unwrap()
    }

    #[test]
    fn an_inequality_on_a_pivoted_axis_can_open_a_narrow_cone() {
        let out = run(wedge());
        assert_eq!(out["free_axes"], json!([0, 2]));
        let selection = &out["selected"];
        assert_eq!(selection["satisfies_measured"], true);
        assert!(out["bands"]["trials"]
            .as_array()
            .unwrap()
            .contains(&selection["trial"]));
        assert_eq!(selection["controls"]["reach"], 0.5);
        assert_eq!(selection["controls"]["fold"], 0.25);
        assert!((selection["controls"]["lift"].as_f64().unwrap() - 0.0175).abs() < 1e-6);
        let coverage = &out["coverage"];
        let solo = coverage["witnesses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["id"] == coverage["probes"]["solo"])
            .unwrap();
        assert_eq!(solo["values"], json!([0.5, 0., 0.]));
        assert_eq!(solo["status"], "excluded");
    }

    #[test]
    fn a_translated_cone_can_open_in_the_negative_direction() {
        let mut q = wedge();
        q["axes"][1]["start"] = json!(0.5);
        q["axes"][2]["start"] = json!(1.);
        q["limits"]["lower"] = json!({"coefficients":{"lift":1,"fold":0.04},"range":[0.02,1]});
        q["limits"]["upper"] = json!({"coefficients":{"lift":1,"fold":0.10},"range":[-1,0.05]});
        let out = run(q);
        assert_eq!(out["selected"]["satisfies_measured"], true);
        assert_eq!(out["selected"]["controls"]["fold"], 0.25);
    }

    #[test]
    fn disconnected_pairs_can_move_at_the_same_time() {
        let mut q = wedge();
        q["axes"].as_array_mut().unwrap().push(json!({
            "name":"sweep","range":[0,1],"start":0
        }));
        q["sheets"][0]["pieces"][1]["controls"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "vertices":[0],"factors":["sweep"],"translate":[-0.4,0]
            }));
        q["limits"].as_object_mut().unwrap().remove("gear");
        q["limits"]["second_lo"] = json!({"coefficients":{"reach":1,"sweep":-0.04},"range":[0,1]});
        q["limits"]["second_hi"] = json!({"coefficients":{"reach":1,"sweep":-0.10},"range":[-1,0]});
        q["constraints"][0]["range"] = json!([0.4279, 0.4281]);
        let out = run(q);
        assert_eq!(out["selected"]["satisfies_measured"], true);
        assert_eq!(out["selected"]["controls"]["sweep"], 0.5);
        assert_eq!(out["selected"]["controls"]["fold"], 0.5);
    }

    #[test]
    fn contradictory_slopes_allow_only_the_original_corner() {
        let mut q = wedge();
        q["limits"]["lower"]["coefficients"]["fold"] = json!(-0.2);
        let out = run(q);
        assert_eq!(out["bands"]["trials"], json!([]));
        assert_eq!(out["coverage"]["unique_complete_vectors"], 1);
        assert_eq!(out["selected"]["satisfies_measured"], false);
    }
}
