//! Selected control probes, counterexample search, and fitting share the
//! same evaluator and archive. Neither sampling path proves a continuous bound.
mod archive;
mod bands;
mod basis;
mod crossings;
mod evaluation;
mod intervals;
mod knots;
mod sampling;

use super::{channels::Controls, metrics::Metrics, scene::Scene, solver, Request};
use archive::Archive;
use basis::Basis;
use evaluation::{Scan, Status};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use voxlet_compiler::entity::Document;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Search {
    /// Individual endpoints, simultaneous endpoints and a midpoint.
    #[serde(default)]
    pub axes: bool,
    /// Joint interior samples before local search.
    #[serde(default)]
    pub strata: usize,
    /// Targeted driver knots and their representable neighbors.
    #[serde(default)]
    pub knots: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seek: Option<Seek>,
    /// Total observations for local refinement across all starts.
    #[serde(default)]
    pub fit: usize,
    #[serde(default)]
    pub restarts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seek {
    pub constraint: String,
    pub time_ms: u32,
    pub target: f64,
    pub budget: usize,
}

impl Search {
    fn active(&self) -> bool {
        self.axes || self.knots > 0 || self.strata > 0 || self.seek.is_some() || self.fit > 0
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.strata > 1024
            || self.knots > 1024
            || self.fit > 4096
            || self.restarts > 3
            || (self.restarts != 0 && self.fit <= self.restarts)
        {
            return Err("search supports 1024 knot probes, 1024 strata, 4096 fit evaluations and 3 extra starts within that budget".into());
        }
        if let Some(s) = &self.seek {
            if !(1..=4096).contains(&s.budget) || !s.target.is_finite() || s.target.abs() > 1e100 {
                return Err("seek needs a finite target and 1..4096 evaluations".into());
            }
        }
        Ok(())
    }

    fn target(&self, metrics: &Metrics) -> Result<Option<(usize, f64)>, String> {
        let Some(s) = &self.seek else {
            return Ok(None);
        };
        let i = metrics
            .rows
            .iter()
            .position(|row| row.constraint.id == s.constraint && row.time_ms == s.time_ms)
            .ok_or("seek needs a constraint that is measured at the requested time")?;
        Ok(Some((i, s.target)))
    }
}

/// Reserve the search before invoking any iterative geometry. Include each
/// independent confirmation and the extra geometry solve for drawing proposals.
fn budget(
    input: &Request,
    controls: &Controls,
    scene: &Scene,
    metrics: &Metrics,
) -> Result<u64, String> {
    let s = &input.search;
    let axes = if s.axes { 2 * input.axes.len() + 3 } else { 0 };
    let seek = s.seek.as_ref().map_or(0, |p| p.budget + 2);
    let fit = if s.fit == 0 {
        0
    } else {
        s.fit + s.restarts + 2
    };
    let band_slots = band_budget(input, controls);
    let count = 1
        + band_slots
        + usize::from(input.baseline.is_some())
        + usize::from(!input.poses.is_empty())
        + input.probes.len()
        + if s.active() {
            controls.windows.len()
        } else {
            0
        }
        + axes
        + s.strata
        + s.knots
        + seek
        + fit;
    let control_passes = if controls.windows.is_empty() { 1 } else { 2 };
    let cost = (scene.work.saturating_add(control_passes * controls.work))
        .saturating_mul(input.times_ms.len() as u64)
        .saturating_add(metrics.work);
    // A clipped stratum can use up to 20 extra tests of master-space bands.
    let mut total = (count as u64).saturating_mul(cost);
    if input.baseline.is_some() {
        // Re-evaluate unforced and neutral measurements once both exist.
        total = total.saturating_add(2 * metrics.work);
    }
    if band_slots > 0 {
        total = total.saturating_add(4_000_000);
    }
    if s.active() {
        // A window seed may expand all upstream channels at its proposed
        // center and again at a perturbation that activates a zero factor.
        total = total.saturating_add(
            2 * controls.work * controls.windows.len() as u64 * input.times_ms.len() as u64,
        );
    }
    // The projection loop has a separate sparse algebra budget in addition
    // to the full scene observations. Reserve it only for eligible fits.
    if s.fit >= 6
        && controls.axes.len() >= 2
        && metrics.rows.len() >= 2
        && metrics
            .rows
            .iter()
            .any(|r| r.constraint.range[0] < r.constraint.range[1])
    {
        total = total.saturating_add(intervals::MAX_VISITS as u64);
    }
    if s.knots > 0 {
        total = total.saturating_add(8_000_000 + controls.work * s.knots as u64);
    }
    let equations = controls.equalities().count() as u64;
    if equations > 0 {
        let n = controls.axes.len() as u64;
        let rank = equations.min(n);
        let windows = if s.active() {
            controls.windows.len() as u64
        } else {
            0
        };
        let restore = s.fit.min(controls.axes.len()) as u64;
        total = total.saturating_add(
            4 * n * equations * rank
                + (s.fit + seek + s.strata) as u64 * n * (rank + 1)
                + (2 * windows + restore + s.knots as u64) * 9 * n * rank,
        );
    }
    if !input.limits.is_empty() {
        let entries = input
            .limits
            .values()
            .map(|l| l.coefficients.len())
            .sum::<usize>();
        total = total.saturating_add((21 * s.strata * (entries + input.axes.len())) as u64);
    }
    if input.proposal_ms.is_some() {
        total = total
            .saturating_add(scene.drawing_work)
            .saturating_add(scene.work);
    }
    if total > 256_000_000 {
        return Err(format!(
            "estimated coordination work {total} exceeds 256000000, narrow search or time window"
        ));
    }
    Ok(total)
}

fn band_budget(input: &Request, controls: &Controls) -> usize {
    if input.search.fit > 0 && controls.inequalities().next().is_some() {
        (2 * input.axes.len()).min(32)
    } else {
        0
    }
}

struct Session<'a, 'b, 'p> {
    input: &'a Request,
    controls: &'a Controls<'b>,
    scene: &'a mut Scene<'p>,
    metrics: &'a Metrics<'b>,
    archive: Archive,
    basis: &'a Basis,
}

impl Session<'_, '_, '_> {
    fn observe(&mut self, q: Option<&[f32]>, detail: bool) -> Result<Scan, String> {
        Scan::measure(
            self.input,
            self.controls,
            self.scene,
            self.metrics,
            q,
            detail,
        )
    }

    fn try_vector(&mut self, origin: &str, q: &[f32]) -> Result<usize, String> {
        let scan = self.observe(Some(q), false)?;
        Ok(self.archive.add(origin, q, &scan, self.controls))
    }

    fn optimize(
        &mut self,
        seed: usize,
        count: usize,
        seek: bool,
    ) -> Result<(usize, Value), String> {
        self.archive.keep(seed);
        let start = self.archive.trials[seed].values.clone();
        let target = if seek { self.archive.target } else { None };
        let initial = self
            .observe(Some(&start), false)?
            .evaluation(target)
            .ok_or("repeated coordination seed no longer measurable")?;
        let origin = if seek { "seek" } else { "fit" };
        let controls = self.controls;
        let first = self.archive.trials.len();
        let basis = self.basis;
        let axes = basis.axes(&controls.axes);
        let variables = basis.order();
        if variables.is_empty() {
            let error = initial.residuals.iter().map(|v| v.abs()).fold(0., f64::max);
            let report = solver::Report {
                initial_worst: error,
                final_worst: error,
                stop: "no_free_axes",
                ..Default::default()
            };
            return Ok((
                0,
                json!({"seed":seed,"winner":seed,"variables":variables,"report":report}),
            ));
        }
        let local = basis.reduce(&start);
        let fit = solver::solve(&axes, &local, initial, count, |free| {
            let Some(q) = basis.lift(&start, free) else {
                return Ok(None);
            };
            let scan = self.observe(Some(&q), false)?;
            self.archive.add(origin, &q, &scan, controls);
            Ok(scan.evaluation(target))
        })?;
        let values = basis
            .lift(&start, &fit.values)
            .ok_or("nonfinite fit result")?;
        let winner = if start == values {
            seed
        } else {
            self.archive.trials[first..]
                .iter()
                .position(|t| t.values == values)
                .map(|i| first + i)
                .ok_or("solver winner has no measured witness")?
        };
        self.archive.keep(winner);
        Ok((
            fit.report.observations,
            json!({"seed":seed,"winner":winner,"variables":variables,"report":fit.report}),
        ))
    }

    /// A feasible corner may change the pose much more than necessary. Try
    /// shorter moves and restoring individual controls. Each trial is a full
    /// observation. Missing data never tightens the known feasible endpoint.
    fn trim(&mut self, budget: usize) -> Result<(usize, usize), String> {
        let Some(best) = self.archive.best else {
            return Ok((0, 0));
        };
        if budget == 0 || best == 0 || self.archive.trials[best].status != Status::Satisfied {
            return Ok((0, 0));
        }
        let mut used = 0;
        let mut lo = self.controls.start.clone();
        let mut hi = self.archive.trials[best].values.clone();
        // Bisection often needs every mantissa bit and cannot remove an
        // irrelevant axis. Leave room to try independent restorations.
        let changed = hi.iter().zip(&lo).filter(|(a, b)| a != b).count();
        let reserved = if changed > 1 {
            (budget / 3).min(changed)
        } else {
            0
        };
        for _ in 0..(budget - reserved).min(24) {
            let mut q = lo
                .iter()
                .zip(&hi)
                .map(|(&a, &b)| ((f64::from(a) + f64::from(b)) * 0.5) as f32)
                .collect::<Vec<_>>();
            if !self.basis.restore(&self.controls.start, &mut q) || q == lo || q == hi {
                break;
            }
            let idx = self.try_vector("retreat", &q)?;
            used += 1;
            if self.archive.trials[idx].status == Status::Satisfied {
                // Restoring rounded equalities may move a dependent axis in
                // the opposite direction. Only tighten with a real improvement.
                if self.archive.best != Some(idx) {
                    break;
                }
                hi = q;
            } else {
                lo = q;
            }
        }
        let radial = used;
        let mut priority = self
            .controls
            .axes
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let step = (f64::from(hi[i]) - f64::from(self.controls.start[i]))
                    / (f64::from(a.hi) - f64::from(a.lo));
                (i, a.cost * step * step)
            })
            .filter(|&(_, cost)| cost > 0.)
            .collect::<Vec<_>>();
        priority.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (i, _) in priority {
            if used == budget {
                break;
            }
            let mut q = hi.clone();
            let mut fixed = vec![false; q.len()];
            q[i] = self.controls.start[i];
            fixed[i] = true;
            let Some(q) = self.basis.aim(self.controls, &q, &fixed) else {
                continue;
            };
            if q == hi || self.archive.previous(&q).is_some() {
                continue;
            }
            let idx = self.try_vector("restore_axis", &q)?;
            used += 1;
            if self.archive.best == Some(idx) {
                hi = q;
            }
        }
        Ok((used, used - radial))
    }

    fn refine(
        &mut self,
        start: &Scan,
        crossings: Vec<crossings::Crossing>,
    ) -> Result<(Value, Value), String> {
        let search = self.input.search.clone();
        let mut seek = Value::Null;
        if let Some(want) = &search.seek {
            if let Some((seed, _)) = self.archive.closest {
                let (_, round) = self.optimize(seed, want.budget, true)?;
                let (trial, error) = self.archive.closest.ok_or("lost seek sample")?;
                let values = self.archive.trials[trial].values.clone();
                let scan = self.observe(Some(&values), true)?;
                seek = json!({"trial":trial,"absolute_error":error,"round":round,
                    "observation":scan.detail(self.input,self.controls,self.metrics)});
            } else {
                seek = json!({"stop":"no_measurable_seed"});
            }
        }
        if search.fit == 0 {
            return Ok((seek, Value::Null));
        }
        let prior_attempts = self.archive.trials.len();
        let quota = (search.fit / 8)
            .min(self.controls.axes.len() + 1)
            .min(32)
            .min(search.fit.saturating_sub(1 + search.restarts));
        let attempts = crossings::try_repairs(self, start, crossings, quota)?;
        let allowance = search.fit - attempts.len();
        let intervals = intervals::refine(
            self,
            (3 * allowance / 4).min(allowance.saturating_sub(1 + search.restarts)),
        )?;
        let residual_budget = allowance - intervals.observations;
        let seeds = self.archive.seeds(self.controls, 1 + search.restarts);
        let reserve = if self
            .archive
            .best
            .is_some_and(|i| self.archive.trials[i].status == Status::Satisfied)
        {
            (residual_budget / 3)
                .min(24)
                .min(residual_budget.saturating_sub(seeds.len()))
        } else {
            0
        };
        let mut remaining = residual_budget - reserve;
        let mut rounds = Vec::new();
        for (i, &seed) in seeds.iter().enumerate() {
            let share = remaining / (seeds.len() - i);
            let (used, round) = self.optimize(seed, share, false)?;
            remaining -= used;
            rounds.push(round);
        }
        remaining += reserve;
        let (trimmed, restored) = self.trim(remaining)?;
        remaining -= trimmed;
        Ok((
            seek,
            json!({"budget":search.fit,"prior_attempts":prior_attempts,"crossing_trials":attempts,"intervals":intervals,"unused":remaining,"rounds":rounds,"retreat_trials":trimmed,
            "axis_restore_trials":restored,"no_complete_seed":seeds.is_empty()}),
        ))
    }
}

pub(super) fn run(
    input: &Request,
    revision: Option<&str>,
    doc: Option<&Document>,
    controls: &mut Controls,
    scene: &mut Scene,
    metrics: &Metrics,
) -> Result<Value, String> {
    let reserved = budget(input, controls, scene, metrics)?;
    let archive = Archive::new(
        metrics.rows.len(),
        controls.windows.len(),
        input.search.target(metrics)?,
    );
    let mut clip_scan = if input.poses.is_empty() {
        None
    } else {
        let reference = Scan::measure(input, controls, scene, metrics, None, true)?;
        controls.capture(&reference.frames)?;
        scene.capture(&input.times_ms, &reference.frames);
        Some(reference)
    };
    // An explicitly drawn baseline is independent of the search start. It
    // is never a fit seed, and clip_only is still free of synthetic artwork.
    let baseline = if let Some(vector) = &input.baseline {
        if vector.len() != input.axes.len() {
            return Err("baseline must specify every master control".into());
        }
        let q = controls
            .probe(vector)
            .map_err(|e| format!("baseline: {e}"))?;
        let mut reference = Scan::measure(input, controls, scene, metrics, Some(&q), true)?;
        if let Some(reason) = &reference.excluded {
            return Err(format!("excluded baseline: {reason}"));
        }
        scene.baseline = reference.frames.iter().map(|f| f.geometry()).collect();
        reference.readings = metrics.evaluate(&reference.frames, &scene.clip, &scene.baseline);
        if let Some(raw) = &mut clip_scan {
            raw.readings = metrics.evaluate(&raw.frames, &scene.clip, &scene.baseline);
        }
        Some(reference.detail(input, controls, metrics))
    } else {
        None
    };
    let unforced = clip_scan.map(|s| s.detail(input, controls, metrics));
    let controls = &*controls;
    let basis = Basis::new(controls);
    let mut run = Session {
        basis: &basis,
        input,
        controls,
        scene,
        metrics,
        archive,
    };
    let start = run.observe(Some(&controls.start), true)?;
    let initial = run.archive.add("start", &controls.start, &start, controls);
    run.archive.keep(initial);
    for (id, patch) in &input.probes {
        let q = controls
            .probe(patch)
            .map_err(|e| format!("probe {id}: {e}"))?;
        let idx = run.try_vector("probe", &q)?;
        run.archive.probes.insert(id.clone(), idx);
    }
    if input.search.active() {
        for (i, &key) in controls.windows.iter().enumerate() {
            if let Some(q) = controls.window_seed(key, |q, fixed| basis.aim(controls, q, fixed)) {
                let trial = if let Some(id) = run.archive.previous(&q) {
                    id
                } else {
                    run.try_vector("window", &q)?
                };
                run.archive.window_seed(i, trial);
            }
        }
    }
    let knot_report = if input.search.knots > 0 {
        knots::probe(&mut run, input.search.knots)?
    } else {
        Value::Null
    };
    let (contrasts, crossings) = if input.search.axes {
        sampling::contrasts(
            input,
            controls,
            run.scene,
            metrics,
            &mut run.archive,
            &start,
        )?
    } else {
        (Value::Null, Vec::new())
    };
    let band_slots = band_budget(input, controls);
    let bands = if band_slots > 0 {
        bands::probe(&mut run, band_slots)?
    } else {
        Value::Null
    };
    let mut clipped = 0;
    for mut sample in sampling::strata(controls, input.search.strata) {
        if !basis.restore(&controls.start, &mut sample) {
            sample.clone_from(&controls.start);
            clipped += 1;
            run.try_vector("contracted", &sample)?;
            continue;
        }
        let alt = sampling::approach(controls, &sample);
        let origin = if alt.is_some() {
            clipped += 1;
            "contracted"
        } else {
            "stratum"
        };
        run.try_vector(origin, alt.as_deref().unwrap_or(&sample))?;
    }
    let (seek, fit) = run.refine(&start, crossings)?;

    // Searching for failures must never change a suggested input implicitly.
    // Only an explicit fit opts into choosing another control vector.
    let selected = if input.search.fit == 0 {
        Some(initial)
    } else {
        run.archive.best
    };
    let mut selection = Value::Null;
    let mut proposal = Value::Null;
    if let Some(idx) = selected {
        let q = run.archive.trials[idx].values.clone();
        let confirmation = if idx == initial {
            None
        } else {
            Some(run.observe(Some(&q), true)?)
        };
        let scan = confirmation.as_ref().unwrap_or(&start);
        let pass = scan.status() == Status::Satisfied;
        let detail = confirmation
            .as_ref()
            .map(|s| s.detail(input, controls, metrics));
        selection = json!({"trial":idx,"controls":controls.named(&q),"satisfies_measured":pass,
            "same_as_start":idx==initial,"observation":detail});
        if let Some(t) = input.proposal_ms {
            if pass {
                let i = input
                    .times_ms
                    .binary_search(&t)
                    .map_err(|_| "unknown proposal time")?;
                let values = controls.expand(&q, i)?;
                proposal = match run.scene.propose(input, i, &values, doc, &scan.frames[i]) {
                    Ok(sheets) => json!({"time_ms":t,"trial":idx,"sheets":sheets}),
                    Err(error) => json!({"time_ms":t,"trial":idx,"blocked":error}),
                };
            }
        }
    }
    if input.proposal_ms.is_some() && proposal.is_null() {
        proposal = json!({"blocked":"no_selected_vector_satisfies_all_measurements"});
    }
    Ok(json!({
        "revision":revision,
        "scope":"sampled_controls_and_independent_clip_seeks",
        "continuous_guarantee":false,
        "axis_order":&controls.names[..controls.axes.len()],
        "free_axes":basis.order(),
        "bindings":run.scene.bindings,
        "estimated_work":reserved,
        "clip_only":unforced,
        "baseline":baseline,
        "bands":bands,
        "start":start.detail(input,controls,metrics),
        "contrasts":contrasts,
        "knots":knot_report,
        "contracted_strata":clipped,
        "seek":seek,"fit":fit,"selected":selection,
        "proposal":proposal,
        "coverage":run.archive.finish(metrics,controls,&input.times_ms)
    }))
}
