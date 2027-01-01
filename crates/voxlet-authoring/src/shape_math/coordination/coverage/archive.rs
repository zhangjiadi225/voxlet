//! Compact witnesses keep the exact f32 vector. The request describes the
//! sequence, while this archive records only cases that affected a conclusion.
use super::{Controls, Metrics, Scan, Status};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, Serialize)]
struct Witness {
    trial: usize,
    value: f64,
    residual: Option<f64>,
}

#[derive(Default, Serialize)]
struct Extent {
    min: Option<Witness>,
    max: Option<Witness>,
    worst: Option<Witness>,
    unknown: usize,
    violated: usize,
}

#[derive(Default)]
struct Support {
    seed: Option<usize>,
    first_active: Option<usize>,
    nonzero_vectors: usize,
    complete_vectors: usize,
    times: u32,
}

#[derive(Default, Serialize)]
struct Counts {
    excluded: usize,
    unknown: usize,
    violated: usize,
    satisfied: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
struct Score {
    worst: f64,
    squared: f64,
    motion: f64,
}

#[derive(Serialize)]
pub(super) struct Trial {
    id: usize,
    origin: String,
    pub values: Vec<f32>,
    pub status: Status,
    worst: Option<f64>,
    pub motion_cost: Option<f64>,
    violations: usize,
    unknown: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    issue: Option<String>,
    geometry_warnings: usize,
    #[serde(skip)]
    score: Option<Score>,
}

pub(super) struct Archive {
    extents: Vec<Extent>,
    counts: Counts,
    pub trials: Vec<Trial>,
    retained: BTreeSet<usize>,
    pub probes: BTreeMap<String, usize>,
    pub best: Option<usize>,
    warning_trials: usize,
    unique: BTreeMap<Vec<u32>, usize>,
    complete_vectors: usize,
    windows: Vec<Support>,
    pub closest: Option<(usize, f64)>,
    pub target: Option<(usize, f64)>,
}

impl Archive {
    pub fn new(rows: usize, window_count: usize, target: Option<(usize, f64)>) -> Self {
        Self {
            extents: (0..rows).map(|_| Extent::default()).collect(),
            counts: Counts::default(),
            trials: Vec::new(),
            retained: BTreeSet::new(),
            unique: BTreeMap::new(),
            complete_vectors: 0,
            windows: (0..window_count).map(|_| Support::default()).collect(),
            probes: BTreeMap::new(),
            best: None,
            warning_trials: 0,
            closest: None,
            target,
        }
    }

    fn key(q: &[f32]) -> Vec<u32> {
        q.iter()
            .map(|&v| if v == 0. { 0 } else { v.to_bits() })
            .collect()
    }

    pub fn previous(&self, q: &[f32]) -> Option<usize> {
        self.unique.get(&Self::key(q)).copied()
    }

    pub fn window_seed(&mut self, index: usize, id: usize) {
        self.windows[index].seed = Some(id);
        self.keep(id);
    }

    pub fn add(&mut self, origin: &str, q: &[f32], scan: &Scan, controls: &Controls) -> usize {
        let id = self.trials.len();
        let status = scan.status();
        if let std::collections::btree_map::Entry::Vacant(v) = self.unique.entry(Self::key(q)) {
            v.insert(id);
            let complete = matches!(status, Status::Satisfied | Status::Violated);
            self.complete_vectors += usize::from(complete);
            if status != Status::Excluded {
                for (&key, support) in controls.windows.iter().zip(&mut self.windows) {
                    let hit = controls.active_frames(key, &scan.channels);
                    if hit != 0 {
                        support.times |= hit;
                        support.nonzero_vectors += 1;
                        support.complete_vectors += usize::from(complete);
                        if support.first_active.is_none() {
                            support.first_active = Some(id);
                            self.retained.insert(id);
                        }
                    }
                }
            }
        }
        let count = match status {
            Status::Excluded => &mut self.counts.excluded,
            Status::Unknown => &mut self.counts.unknown,
            Status::Violated => &mut self.counts.violated,
            Status::Satisfied => &mut self.counts.satisfied,
        };
        *count += 1;
        if *count == 1 {
            self.retained.insert(id);
        }
        let mut worst = None;
        let mut squared = 0.;
        let mut violations = 0;
        let mut unknown = 0;
        for (m, r) in self.extents.iter_mut().zip(&scan.readings) {
            if let Some(value) = r.value {
                let w = Witness {
                    trial: id,
                    value,
                    residual: r.residual,
                };
                if m.min.is_none_or(|p| value < p.value) {
                    m.min = Some(w);
                }
                if m.max.is_none_or(|p| value > p.value) {
                    m.max = Some(w);
                }
                if let Some(d) = r.residual {
                    squared += d * d;
                    worst = Some(worst.map_or(d.abs(), |x: f64| x.max(d.abs())));
                    if d != 0. {
                        violations += 1;
                        m.violated += 1;
                        if m.worst
                            .and_then(|p| p.residual)
                            .is_none_or(|v| d.abs() > v.abs())
                        {
                            m.worst = Some(w);
                        }
                    }
                }
            }
            if r.residual.is_none() {
                m.unknown += 1;
                unknown += 1;
            }
        }
        let score = if matches!(status, Status::Violated | Status::Satisfied) {
            let motion = controls
                .axes
                .iter()
                .zip(&controls.start)
                .zip(q)
                .map(|((axis, &x), &y)| {
                    let delta =
                        (f64::from(x) - f64::from(y)) / (f64::from(axis.hi) - f64::from(axis.lo));
                    axis.cost * delta * delta
                })
                .sum();
            let score = Score {
                worst: worst.unwrap_or(0.),
                squared,
                motion,
            };
            if self
                .best
                .and_then(|j| self.trials[j].score)
                .is_none_or(|s| score < s)
            {
                self.best = Some(id);
            }
            Some(score)
        } else {
            None
        };
        if let Some(target) = self.target {
            if let Some(e) = scan.evaluation(Some(target)) {
                let gap = e.residuals[0].abs();
                if self.closest.is_none_or(|(_, d)| gap < d) {
                    self.closest = Some((id, gap));
                }
            }
        }
        let issue = scan
            .excluded
            .clone()
            .or_else(|| scan.frames.iter().find_map(|f| f.issues.first().cloned()))
            .or_else(|| {
                scan.readings
                    .iter()
                    .find_map(|r| r.unknown)
                    .map(String::from)
            });
        let geometry_warnings = scan.frames.iter().map(|f| f.warnings.len()).sum::<usize>();
        if geometry_warnings > 0 {
            self.warning_trials += 1;
            if self.warning_trials == 1 {
                self.retained.insert(id);
            }
        }
        self.trials.push(Trial {
            geometry_warnings,
            id,
            origin: origin.to_owned(),
            values: q.to_vec(),
            status,
            worst,
            violations,
            unknown,
            issue,
            motion_cost: score.map(|s| s.motion),
            score,
        });
        id
    }

    pub fn keep(&mut self, id: usize) {
        self.retained.insert(id);
    }

    /// Additional starts should be separated in control space. A fixed spread
    /// avoids spending every restart around the same attractive endpoint.
    pub fn seeds(&self, controls: &Controls, n: usize) -> Vec<usize> {
        let mut candidates = self
            .trials
            .iter()
            .filter(|t| t.score.is_some())
            .collect::<Vec<_>>();
        candidates.sort_by(|a, b| {
            a.score
                .partial_cmp(&b.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut seeds: Vec<usize> = Vec::new();
        // A far but valid sample would end a fit immediately. If the artist's
        // current controls are observable, seek a local repair from them first.
        if candidates
            .first()
            .is_some_and(|t| t.status == Status::Satisfied)
            && self.trials[0].score.is_some()
        {
            seeds.push(0);
        }
        for t in candidates {
            if seeds.len() == n {
                break;
            }
            let distinct = seeds.iter().all(|&i| {
                controls
                    .axes
                    .iter()
                    .zip(&self.trials[i].values)
                    .zip(&t.values)
                    .any(|((a, &x), &y)| {
                        (f64::from(x) - f64::from(y)).abs()
                            >= 0.125 * (f64::from(a.hi) - f64::from(a.lo))
                    })
            });
            if distinct {
                seeds.push(t.id);
            }
        }
        seeds
    }

    pub fn finish(mut self, metrics: &Metrics, controls: &Controls, times: &[u32]) -> Value {
        let windows=self.windows.iter().zip(&controls.windows).map(|(support,&key)|{
            let (channel,term)=controls.window_name(key);
            let nonzero_ms=times.iter().enumerate().filter_map(|(i,&t)|
                ((support.times & (1<<i))!=0).then_some(t)).collect::<Vec<_>>();
            json!({"channel":channel,"term":term,"center_probe":support.seed,
                "nonzero_vectors":support.nonzero_vectors,"complete_nonzero_vectors":support.complete_vectors,
                "first_nonzero":support.first_active,"nonzero_ms":nonzero_ms})
        }).collect::<Vec<_>>();
        let ranges = metrics
            .rows
            .iter()
            .zip(&self.extents)
            .map(|(row, data)| {
                for w in [data.min, data.max, data.worst].into_iter().flatten() {
                    self.retained.insert(w.trial);
                }
                json!({"id":row.constraint.id,"time_ms":row.time_ms,"samples":data})
            })
            .collect::<Vec<_>>();
        self.retained.extend(self.probes.values().copied());
        self.retained.extend(self.best);
        self.retained.extend(self.closest.map(|(i, _)| i));
        let witnesses = self
            .retained
            .iter()
            .map(|&index| &self.trials[index])
            .collect::<Vec<_>>();
        json!({"attempts":self.trials.len(),"unique_control_vectors":self.unique.len(),
            "unique_complete_vectors":self.complete_vectors,"windows":windows,"geometry_warning_trials":self.warning_trials,"counts":self.counts,"probes":self.probes,
            "best_complete_trial":self.best,"witnesses":witnesses,"ranges":ranges})
    }
}
