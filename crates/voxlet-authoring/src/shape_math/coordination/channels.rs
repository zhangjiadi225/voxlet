//! Map independent controls into the names used by either posing or drawing.
//! Channels are evaluated in declaration order. Reading an earlier result is
//! explicit and cannot introduce feedback from a later channel or posed group.
mod windows;
use super::{name, one, scene::Binding, solver, Request, Values};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_compiler::entity::Document;
use voxlet_format::RigParamKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub name: String,
    pub range: [f32; 2],
    pub start: f32,
    #[serde(default = "one")]
    pub cost: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signal {
    pub pose: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<Clock>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    Progress,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    #[default]
    Linear,
    Smootherstep,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub name: String,
    #[serde(default)]
    pub bias: f64,
    #[serde(default)]
    pub terms: Vec<Term>,
    /// Optional piecewise response with explicit endpoint holds.
    #[serde(default)]
    pub curve: Vec<[f64; 2]>,
    #[serde(default)]
    pub interpolation: Interpolation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Term {
    pub factors: Vec<String>,
    /// Input name -> [center, radius]. Compact C2 support in normalized space.
    #[serde(default)]
    pub window: BTreeMap<String, [f64; 2]>,
    #[serde(default = "one")]
    pub gain: f64,
    /// Multiplier for each sample of the same master vector.
    #[serde(default)]
    pub envelope: Vec<EnvelopeKey>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvelopeKey {
    pub ms: u32,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
    pub coefficients: BTreeMap<String, f64>,
    pub range: [f64; 2],
    /// Explicit slack in the units of this weighted sum. The default is exact.
    #[serde(default)]
    pub tolerance: f64,
}

struct Band {
    id: String,
    equality: bool,
    terms: Vec<(usize, f64)>,
    range: [f64; 2],
}

struct Polynomial<'a> {
    channel: &'a Channel,
    terms: Vec<BoundTerm>,
}

#[derive(Clone, Copy)]
enum Source {
    Control(usize),
    Signal(usize),
}

impl Source {
    fn read(self, controls: &[f32], signals: &[f32]) -> f64 {
        f64::from(match self {
            Self::Control(i) => controls[i],
            Self::Signal(i) => signals[i],
        })
    }
}

struct BoundTerm {
    factors: Vec<Source>,
    weights: Vec<f64>,
    windows: Vec<(Source, f64, f64)>,
}

impl BoundTerm {
    fn apply(&self, controls: &[f32], signals: &[f32], frame: usize) -> f64 {
        let mut gain = self.weights[frame];
        if !self.windows.is_empty() {
            let mut squared = 0.;
            for &(i, c, r) in &self.windows {
                let d = (i.read(controls, signals) - c) / r;
                squared += d * d;
                if squared >= 1. {
                    return 0.;
                }
            }
            let radius = squared.sqrt();
            let x = 1. - radius;
            gain *= x * x * x * x * (4. * radius + 1.);
        }
        self.factors
            .iter()
            .fold(gain, |v, &i| v * i.read(controls, signals))
    }
}

pub(super) struct Controls<'a> {
    pub names: Vec<String>,
    pub start: Vec<f32>,
    pub axes: Vec<solver::Axis>,
    pub work: u64,
    pub windows: Vec<(usize, usize)>,
    signal_names: Vec<&'a str>,
    signals: Vec<Vec<f32>>,
    polynomials: Vec<Polynomial<'a>>,
    bands: Vec<Band>,
    host_ranges: Vec<(usize, f32, f32)>,
}

/// Retain a small contribution between large terms of opposite sign.
fn sum(terms: impl IntoIterator<Item = f64>) -> f64 {
    let (mut value, mut low) = (0.0_f64, 0.);
    for term in terms {
        let next = value + term;
        low += if value.abs() >= term.abs() {
            (value - next) + term
        } else {
            (term - next) + value
        };
        value = next;
    }
    value + low
}

fn coefficient(x: f64) -> bool {
    x.is_finite() && x.abs() <= 1e30
}

pub(super) fn envelope(keys: &[EnvelopeKey], time: u32) -> f64 {
    let i = keys.partition_point(|k| k.ms < time);
    match (keys.get(i.wrapping_sub(1)), keys.get(i)) {
        (None, None) => 1.,
        (Some(k), None) | (None, Some(k)) => k.value,
        (Some(a), Some(b)) => {
            let t = (time - a.ms) as f64 / (b.ms - a.ms) as f64;
            a.value * (1. - t) + b.value * t
        }
    }
}

fn remap(channel: &Channel, x: f64) -> f64 {
    let curve = &channel.curve;
    let i = curve.partition_point(|p| p[0] < x);
    match (curve.get(i.wrapping_sub(1)), curve.get(i)) {
        (None, None) => x,
        (Some(p), None) | (None, Some(p)) => p[1],
        (Some([a, u]), Some([b, v])) => {
            let t = ((x - a) / (b - a)).clamp(0., 1.);
            // Evaluate the short half of the symmetric quintic at either end.
            // Exact endpoints and monotone segments also matter to knot probes.
            let z = match channel.interpolation {
                Interpolation::Linear => t,
                Interpolation::Smootherstep => {
                    let f = |a: f64| a * a * a * (10. + a * (6. * a - 15.));
                    if t <= 0.5 {
                        f(t)
                    } else {
                        1. - f(1. - t)
                    }
                }
            };
            u * (1. - z) + v * z
        }
    }
}

impl<'a> Controls<'a> {
    pub fn new(input: &'a Request) -> Result<Self, String> {
        if !(1..=128).contains(&input.axes.len())
            || input.channels.len() > 256
            || input.signals.len() > 256
            || input.limits.len() > 256
        {
            return Err(
                "expected 1..128 independent axes and at most 256 channels, clip signals and limits each".into(),
            );
        }
        let mut names = Vec::new();
        let mut axes = Vec::new();
        let mut start = Vec::new();
        let mut indices = BTreeMap::new();
        for axis in &input.axes {
            name(&axis.name)?;
            let [lo, hi] = axis.range;
            if !lo.is_finite()
                || !hi.is_finite()
                || lo >= hi
                || !(lo..=hi).contains(&axis.start)
                || !(1e-6..=1e6).contains(&axis.cost)
            {
                return Err(format!(
                    "{} needs an increasing finite range, start inside, and cost in 1e-6..1e6",
                    axis.name
                ));
            }
            if indices.insert(axis.name.as_str(), axes.len()).is_some() {
                return Err(format!("duplicate master {}", axis.name));
            }
            axes.push(solver::Axis {
                lo,
                hi,
                cost: axis.cost,
            });
            names.push(axis.name.clone());
            start.push(axis.start);
        }
        let index = |id: &String| {
            indices
                .get(id.as_str())
                .copied()
                .ok_or_else(|| format!("unknown master control {id}"))
        };
        let mut signal_names = Vec::new();
        let mut signals = BTreeMap::new();
        for (id, signal) in &input.signals {
            name(id)?;
            match (&signal.param, signal.clock) {
                (Some(param), None) => name(param)?,
                (None, Some(Clock::Progress)) => (),
                _ => return Err(format!("signal {id} needs either param or clock")),
            }
            if indices.contains_key(id.as_str()) || !input.poses.contains_key(&signal.pose) {
                return Err(format!("duplicate signal or unknown source pose for {id}"));
            }
            signals.insert(id.as_str(), signals.len());
            signal_names.push(id.as_str());
        }
        let mut upstream = indices.clone();
        let mut work = (axes.len() + signals.len()) as u64;
        let mut polynomials = Vec::new();
        let mut entries = 0;
        for channel in &input.channels {
            name(&channel.name)?;
            if names.contains(&channel.name) || signals.contains_key(channel.name.as_str()) {
                return Err(format!("duplicate channel {}", channel.name));
            }
            let source = |key: &String| {
                upstream
                    .get(key.as_str())
                    .copied()
                    .map(Source::Control)
                    .or_else(|| signals.get(key.as_str()).copied().map(Source::Signal))
                    .ok_or_else(|| {
                        format!(
                            "{} must use masters, frozen signals or earlier channels, got {key}",
                            channel.name
                        )
                    })
            };
            let curve = &channel.curve;
            if !coefficient(channel.bias)
                || (curve.is_empty() && channel.interpolation != Interpolation::Linear)
                || curve.len() == 1
                || curve.len() > 256
                || !curve.iter().flatten().all(|&v| coefficient(v))
                || !curve.windows(2).all(|p| p[0][0] < p[1][0])
            {
                return Err(format!(
                    "{} needs finite coefficients and ordered response knots",
                    channel.name
                ));
            }
            let mut terms = Vec::new();
            for term in &channel.terms {
                entries += 1 + term.envelope.len() + term.window.len();
                if entries > 16384
                    || term.factors.len() > 6
                    || !coefficient(term.gain)
                    || term.gain == 0.
                    || !term.envelope.iter().all(|k| coefficient(k.value))
                    || !term.envelope.windows(2).all(|pair| pair[0].ms < pair[1].ms)
                {
                    return Err(format!(
                        "invalid or excessive terms, gain or envelope for {}",
                        channel.name
                    ));
                }
                let factors = term
                    .factors
                    .iter()
                    .map(source)
                    .collect::<Result<Vec<_>, _>>()?;
                let weights = input
                    .times_ms
                    .iter()
                    .map(|&t| term.gain * envelope(&term.envelope, t))
                    .collect();
                let mut windows = Vec::new();
                for (key, &[center, radius]) in &term.window {
                    if !coefficient(center) || !(1e-30..=1e30).contains(&radius) {
                        return Err(format!("invalid pose window for {key}"));
                    }
                    windows.push((source(key)?, center, radius));
                }
                work += 2 + factors.len() as u64 + 4 * windows.len() as u64;
                terms.push(BoundTerm {
                    factors,
                    weights,
                    windows,
                });
            }
            work += if channel.interpolation == Interpolation::Linear {
                10
            } else {
                18
            };
            upstream.insert(channel.name.as_str(), names.len());
            names.push(channel.name.clone());
            polynomials.push(Polynomial { channel, terms });
        }
        let mut bands = Vec::new();
        for (id, limit) in &input.limits {
            name(id)?;
            let [lo, hi] = limit.range;
            if !coefficient(lo)
                || !coefficient(hi)
                || lo > hi
                || !(0.0..=1e30).contains(&limit.tolerance)
                || limit.coefficients.is_empty()
            {
                return Err(format!("invalid control limit {id}"));
            }
            let mut terms = Vec::new();
            for (key, &factor) in &limit.coefficients {
                if !coefficient(factor) || factor == 0. {
                    return Err(format!("invalid coefficient in limit {id}"));
                }
                terms.push((index(key)?, factor));
            }
            work += terms.len() as u64;
            bands.push(Band {
                id: id.clone(),
                terms,
                equality: lo == hi,
                range: [lo - limit.tolerance, hi + limit.tolerance],
            });
        }
        let windows = polynomials
            .iter()
            .enumerate()
            .flat_map(|(i, p)| {
                p.terms
                    .iter()
                    .enumerate()
                    .filter_map(move |(j, t)| (!t.windows.is_empty()).then_some((i, j)))
            })
            .collect::<Vec<_>>();
        if windows.len() > 256 {
            return Err("at most 256 local control windows".into());
        }
        let data = Self {
            windows,
            names,
            start,
            axes,
            work,
            polynomials,
            bands,
            host_ranges: Vec::new(),
            signal_names,
            signals: Vec::new(),
        };
        data.check(&data.start)?;
        Ok(data)
    }

    pub fn bind(&mut self, bindings: &[Binding], doc: Option<&Document>) -> Result<(), String> {
        let mut used = BTreeSet::new();
        let mut driven = BTreeSet::new();
        for binding in bindings {
            for joint in &binding.joint_controls {
                let id = joint.control.as_str();
                let i = self
                    .names
                    .iter()
                    .position(|name| name == id)
                    .ok_or_else(|| format!("unknown joint control {id}"))?;
                if joint.fixed_initial && i >= self.axes.len() {
                    return Err(format!(
                        "{id}: a release needs one constant master for its initial angle"
                    ));
                }
                let limit = joint.max_deg;
                if self
                    .axes
                    .get(i)
                    .is_some_and(|a| a.lo < -limit || a.hi > limit)
                {
                    return Err(format!(
                        "{id}: master exceeds joint travel ±{limit} degrees"
                    ));
                }
                self.host_ranges.push((i, -limit, limit));
                used.insert(id);
            }
            for id in &binding.channels {
                used.insert(id.as_str());
                if binding.pose {
                    driven.insert(id.as_str());
                }
            }
        }
        // Propagate real consumers back through the expression graph. A
        // disconnected subgraph never makes its masters look useful.
        for (i, p) in self.polynomials.iter().enumerate().rev() {
            if !used.contains(self.names[i + self.axes.len()].as_str()) {
                return Err(format!("unused channel {}", p.channel.name));
            }
            for term in &p.terms {
                if term.weights.iter().any(|&w| w != 0.) {
                    for &j in term
                        .factors
                        .iter()
                        .chain(term.windows.iter().map(|(j, _, _)| j))
                    {
                        used.insert(match j {
                            Source::Control(k) => self.names[k].as_str(),
                            Source::Signal(k) => self.signal_names[k],
                        });
                    }
                }
            }
        }
        for &id in &self.signal_names {
            if !used.contains(id) {
                return Err(format!("unused clip signal {id}"));
            }
        }
        for (i, id) in self.names.iter().enumerate() {
            if !used.contains(id.as_str()) {
                return Err(format!("no active control term or consumer for {id}"));
            }
            if driven.contains(id.as_str()) {
                let param = doc
                    .and_then(|d| d.params.get(id))
                    .ok_or_else(|| format!("missing entity parameter {id}"))?;
                if param.kind != RigParamKind::Scalar || !param.allow_host {
                    return Err(format!("{id} is not a host-controllable scalar"));
                }
                if let Some(axis) = self.axes.get(i) {
                    if axis.lo < param.min || axis.hi > param.max {
                        return Err(format!("requested {id} range exceeds declared host bounds"));
                    }
                }
                self.host_ranges.push((i, param.min, param.max));
            }
        }
        Ok(())
    }

    pub fn capture(&mut self, frames: &[super::scene::Frame]) -> Result<(), String> {
        self.signals = frames
            .iter()
            .map(|f| {
                self.signal_names
                    .iter()
                    .map(|&id| {
                        f.signals
                            .get(id)
                            .copied()
                            .ok_or_else(|| format!("missing captured signal {id}"))
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(())
    }

    pub(super) fn equalities(&self) -> impl Iterator<Item = &[(usize, f64)]> {
        self.bands
            .iter()
            .filter(|band| band.equality)
            .map(|band| band.terms.as_slice())
    }

    pub(super) fn inequalities(&self) -> impl Iterator<Item = (&[(usize, f64)], [f64; 2])> {
        self.bands
            .iter()
            .filter(|band| !band.equality)
            .map(|band| (band.terms.as_slice(), band.range))
    }

    pub fn check(&self, q: &[f32]) -> Result<(), String> {
        if q.len() != self.axes.len()
            || !q
                .iter()
                .zip(&self.axes)
                .all(|(&v, a)| (a.lo..=a.hi).contains(&v))
        {
            return Err("independent control outside its range".into());
        }
        for band in &self.bands {
            let x = sum(band.terms.iter().map(|&(i, w)| w * f64::from(q[i])));
            if !(band.range[0]..=band.range[1]).contains(&x) {
                return Err(format!(
                    "outside control limit {}: {x:.17} not in {:?}",
                    band.id, band.range
                ));
            }
        }
        Ok(())
    }

    pub fn probe(&self, patch: &Values) -> Result<Vec<f32>, String> {
        if patch.is_empty() {
            return Err("an explicit probe must set at least one master".into());
        }
        let mut q = self.start.clone();
        for (key, &v) in patch {
            let Some(i) = self.names[..q.len()].iter().position(|n| n == key) else {
                return Err(format!("probe expects a master control, got {key}"));
            };
            q[i] = v;
        }
        if !q.iter().all(|x| x.is_finite()) {
            return Err("non-finite control in probe".into());
        }
        // Preserve a named out-of-domain scenario as an excluded witness.
        Ok(q)
    }

    pub(super) fn frozen(&self, frame: usize) -> &[f32] {
        self.signals.get(frame).map_or(&[], Vec::as_slice)
    }

    fn evaluate(&self, p: &Polynomial<'_>, values: &[f32], frame: usize) -> Option<(f64, f32)> {
        let signals = if self.signal_names.is_empty() {
            &[][..]
        } else {
            self.signals.get(frame)?.as_slice()
        };
        let x = sum(std::iter::once(p.channel.bias).chain(
            p.terms
                .iter()
                .map(|term| term.apply(values, signals, frame)),
        ));
        let y = remap(p.channel, x) as f32;
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }

    /// Probe a single intermediate amount. The host ranges of the completed
    /// vector are checked only when that vector is actually observed.
    pub(super) fn prefix(&self, q: &[f32], frame: usize, stop: usize) -> Option<(f64, f32)> {
        if q.len() != self.axes.len() || stop < q.len() || stop >= self.names.len() {
            return None;
        }
        let mut v = q.to_vec();
        for p in &self.polynomials {
            let xy = self.evaluate(p, &v, frame)?;
            if v.len() == stop {
                return Some(xy);
            }
            v.push(xy.1);
        }
        None
    }

    pub fn expand(&self, q: &[f32], frame: usize) -> Result<Vec<f32>, String> {
        let mut v = q.to_vec();
        for p in &self.polynomials {
            let (_, y) = self
                .evaluate(p, &v, frame)
                .ok_or_else(|| format!("invalid channel {}", p.channel.name))?;
            v.push(y);
        }
        for &(i, lo, hi) in &self.host_ranges {
            if !(lo..=hi).contains(&v[i]) {
                return Err(format!(
                    "{} outside declared parameter or joint bounds [{lo},{hi}]",
                    self.names[i]
                ));
            }
        }
        Ok(v)
    }

    pub fn named(&self, q: &[f32]) -> Values {
        self.names.iter().cloned().zip(q.iter().copied()).collect()
    }
}
