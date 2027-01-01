//! Secondary-motion damped spring dynamics for particle rigs.

use std::collections::HashMap;

use super::*;

const MAX_SUB_DT: f64 = 1.0 / 120.0;
// Allow ~2 ULPs of f32 representation error when snapping `dt / MAX_SUB_DT` to
// an integer substep count (e.g. `1.0_f32 / 30.0_f32` rounds slightly above 1/30).
const STEP_SNAP_REL_TOL: f64 = 2.0 * (f32::EPSILON as f64);
const VEL_TAU: f64 = 0.045;
const WIND_SOURCE: &str = "$wind";

#[derive(Clone, Debug)]
enum SignalSource {
    Wind,
    Channel(String),
}

#[derive(Clone, Copy, Debug)]
enum TermSource {
    Signal(usize),
    Spring(usize),
}

#[derive(Clone, Copy, Debug)]
struct CompiledTerm {
    source: TermSource,
    order: u8,
    absolute: bool,
    gain: f64,
}

#[derive(Clone, Debug)]
struct CompiledSpring {
    channel: String,
    omega: f64,
    zeta: f64,
    terms: Vec<CompiledTerm>,
}

/// Serializable snapshot of the minimal persistent dynamical state needed to
/// resume [`Dynamics`] deterministically after recompiling from a [`Spec`].
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DynamicsState {
    initialized: bool,
    x: Vec<u64>,
    v: Vec<u64>,
    prev_sig: Vec<u64>,
    prev_vel: Vec<u64>,
}

/// Stateful second-order coupled spring solver with double-precision internal integration.
#[derive(Clone, Debug, Default)]
pub(super) struct Dynamics {
    initialized: bool,
    signals: Vec<SignalSource>,
    springs: Vec<CompiledSpring>,
    x: Vec<f64>,
    v: Vec<f64>,
    eq: Vec<f64>,
    prev_sig: Vec<f64>,
    prev_vel: Vec<f64>,
    s0: Vec<f64>,
    target_sig: Vec<f64>,
    cur: Vec<f64>,
    d1: Vec<f64>,
    d2: Vec<f64>,
}

impl Dynamics {
    /// Captures a bit-exact snapshot of the persistent dynamical state.
    pub(super) fn snapshot(&self) -> DynamicsState {
        if !self.initialized {
            return DynamicsState {
                initialized: false,
                x: Vec::new(),
                v: Vec::new(),
                prev_sig: Vec::new(),
                prev_vel: Vec::new(),
            };
        }

        DynamicsState {
            initialized: true,
            x: self.x.iter().copied().map(f64::to_bits).collect(),
            v: self.v.iter().copied().map(f64::to_bits).collect(),
            prev_sig: self.prev_sig.iter().copied().map(f64::to_bits).collect(),
            prev_vel: self.prev_vel.iter().copied().map(f64::to_bits).collect(),
        }
    }

    /// Recompiles spring topology from `spec` and restores validated dynamical state.
    pub(super) fn restore(spec: &Spec, state: DynamicsState) -> Result<Self, String> {
        if !state.initialized {
            if !state.x.is_empty()
                || !state.v.is_empty()
                || !state.prev_sig.is_empty()
                || !state.prev_vel.is_empty()
            {
                return Err(
                    "uninitialized dynamics state must have empty x, v, prev_sig, and prev_vel"
                        .to_string(),
                );
            }
            return Ok(Self::default());
        }

        if spec.springs.is_empty() {
            return Err(
                "initialized dynamics state is invalid for a spec without springs".to_string(),
            );
        }

        let mut dynamics = Self::default();
        dynamics.compile(spec);

        let expected_springs = dynamics.springs.len();
        let expected_signals = dynamics.signals.len();

        if state.x.len() != expected_springs {
            return Err(format!(
                "dynamics x length {} does not match spec spring count {expected_springs}",
                state.x.len()
            ));
        }
        if state.v.len() != expected_springs {
            return Err(format!(
                "dynamics v length {} does not match spec spring count {expected_springs}",
                state.v.len()
            ));
        }
        if state.prev_sig.len() != expected_signals {
            return Err(format!(
                "dynamics prev_sig length {} does not match spec signal count {expected_signals}",
                state.prev_sig.len()
            ));
        }
        if state.prev_vel.len() != expected_signals {
            return Err(format!(
                "dynamics prev_vel length {} does not match spec signal count {expected_signals}",
                state.prev_vel.len()
            ));
        }

        dynamics.x = decode_finite_vec("x", &state.x)?;
        dynamics.v = decode_finite_vec("v", &state.v)?;
        dynamics.prev_sig = decode_finite_vec("prev_sig", &state.prev_sig)?;
        dynamics.prev_vel = decode_finite_vec("prev_vel", &state.prev_vel)?;
        dynamics.initialized = true;

        Ok(dynamics)
    }

    /// Advances spring dynamics by `dt` seconds using dense pose controls and wind,
    /// returning additive channel deltas keyed only by configured springs.
    pub(super) fn advance(&mut self, spec: &Spec, pose: &Values, wind: f32, dt: f32) -> Values {
        if spec.springs.is_empty() {
            return Values::new();
        }

        if !self.matches_spec(spec) {
            self.compile(spec);
            self.sample_targets(pose, wind);
            // Seed the first-sample baseline so order-1/2 terms do not inject a
            // synthetic impulse from zero before an actual input change occurs.
            self.prev_sig.copy_from_slice(&self.target_sig);
            self.prev_vel.fill(0.0);
            self.x.fill(0.0);
            self.v.fill(0.0);
            self.initialized = true;
        } else {
            self.sample_targets(pose, wind);
        }

        let dt = f64::from(dt);
        if dt.is_finite() && dt > 0.0 {
            self.integrate(dt);
        }

        self.output()
    }

    fn matches_spec(&self, spec: &Spec) -> bool {
        if !self.initialized || self.springs.len() != spec.springs.len() {
            return false;
        }
        self.springs.iter().zip(&spec.springs).all(|(c, s)| {
            c.channel == s.channel
                && c.omega.to_bits() == f64::from(s.omega).to_bits()
                && c.zeta.to_bits() == f64::from(s.zeta).to_bits()
                && c.terms.len() == s.terms.len()
        })
    }

    fn compile(&mut self, spec: &Spec) {
        let spring_index: HashMap<&str, usize> = spec
            .springs
            .iter()
            .enumerate()
            .map(|(i, s)| (s.channel.as_str(), i))
            .collect();

        let mut signal_index: HashMap<&str, usize> = HashMap::new();
        let mut signals = Vec::new();
        let mut springs = Vec::with_capacity(spec.springs.len());

        for spring in &spec.springs {
            let mut terms = Vec::with_capacity(spring.terms.len());
            for term in &spring.terms {
                let source = if let Some(&idx) = spring_index.get(term.source.as_str()) {
                    TermSource::Spring(idx)
                } else {
                    let idx = *signal_index.entry(term.source.as_str()).or_insert_with(|| {
                        let next = signals.len();
                        if term.source == WIND_SOURCE {
                            signals.push(SignalSource::Wind);
                        } else {
                            signals.push(SignalSource::Channel(term.source.clone()));
                        }
                        next
                    });
                    TermSource::Signal(idx)
                };
                terms.push(CompiledTerm {
                    source,
                    order: term.order,
                    absolute: term.absolute,
                    gain: f64::from(term.gain),
                });
            }
            springs.push(CompiledSpring {
                channel: spring.channel.clone(),
                omega: f64::from(spring.omega),
                zeta: f64::from(spring.zeta),
                terms,
            });
        }

        let n_springs = springs.len();
        let n_signals = signals.len();

        self.signals = signals;
        self.springs = springs;
        self.x = vec![0.0; n_springs];
        self.v = vec![0.0; n_springs];
        self.eq = vec![0.0; n_springs];
        self.prev_sig = vec![0.0; n_signals];
        self.prev_vel = vec![0.0; n_signals];
        self.s0 = vec![0.0; n_signals];
        self.target_sig = vec![0.0; n_signals];
        self.cur = vec![0.0; n_signals];
        self.d1 = vec![0.0; n_signals];
        self.d2 = vec![0.0; n_signals];
    }

    fn sample_targets(&mut self, pose: &Values, wind: f32) {
        for (slot, src) in self.target_sig.iter_mut().zip(&self.signals) {
            *slot = match src {
                SignalSource::Wind => f64::from(wind),
                SignalSource::Channel(name) => f64::from(pose.get(name).copied().unwrap_or(0.0)),
            };
        }
    }

    fn integrate(&mut self, dt: f64) {
        // Keep internal integration in f64 to avoid finite-difference cancellation
        // and long-horizon drift across small substeps while matching f64 references.
        let steps = step_count(dt);
        let h = dt / (steps as f64);
        let alpha = h / (VEL_TAU + h);
        self.s0.copy_from_slice(&self.prev_sig);

        for step_i in 1..=steps {
            let frac = (step_i as f64) / (steps as f64);
            for j in 0..self.signals.len() {
                let cur = if step_i == steps {
                    self.target_sig[j]
                } else {
                    self.s0[j] + (self.target_sig[j] - self.s0[j]) * frac
                };
                let raw_v = (cur - self.prev_sig[j]) / h;
                let nv = self.prev_vel[j] + alpha * (raw_v - self.prev_vel[j]);
                self.d2[j] = (nv - self.prev_vel[j]) / h;
                self.d1[j] = nv;
                self.prev_vel[j] = nv;
                self.prev_sig[j] = cur;
                self.cur[j] = cur;
            }

            // Evaluate equilibrium targets from start-of-substep spring state.
            for (eq_slot, spring) in self.eq.iter_mut().zip(&self.springs) {
                let mut target = 0.0_f64;
                for term in &spring.terms {
                    let raw = match term.source {
                        TermSource::Signal(idx) => match term.order {
                            0 => self.cur[idx],
                            1 => self.d1[idx],
                            2 => self.d2[idx],
                            _ => 0.0,
                        },
                        TermSource::Spring(idx) => match term.order {
                            0 => self.x[idx],
                            1 => self.v[idx],
                            _ => 0.0,
                        },
                    };
                    let val = if term.absolute { raw.abs() } else { raw };
                    target += term.gain * val;
                }
                *eq_slot = target;
            }

            // Semi-implicit Euler per spring when discretely stable; fall back to
            // unconditionally stable implicit Euler when a^2 + 4*zeta*a >= 4.
            for (((spring, &eq), x), v) in self
                .springs
                .iter()
                .zip(&self.eq)
                .zip(&mut self.x)
                .zip(&mut self.v)
            {
                let a = spring.omega * h;
                if a * a + 4.0 * spring.zeta * a < 4.0 {
                    let acc = (spring.omega * spring.omega) * (eq - *x)
                        - (2.0 * spring.zeta * spring.omega) * *v;
                    *v += acc * h;
                    *x += *v * h;
                } else {
                    let denom = 1.0 + 2.0 * spring.zeta * a + a * a;
                    let nv = (*v + spring.omega * a * (eq - *x)) / denom;
                    *v = nv;
                    *x += nv * h;
                }
            }
        }
    }

    fn output(&self) -> Values {
        let mut out = Values::new();
        for (spring, &x) in self.springs.iter().zip(&self.x) {
            out.insert(spring.channel.clone(), clean_zero(x.tanh() as f32));
        }
        out
    }
}

#[inline]
fn step_count(dt: f64) -> usize {
    let raw = dt / MAX_SUB_DT;
    let nearest = raw.round();
    let tol = nearest.max(1.0) * STEP_SNAP_REL_TOL;
    let steps = if (raw - nearest).abs() <= tol {
        nearest
    } else {
        raw.ceil()
    };
    steps.max(1.0) as usize
}

#[inline]
fn clean_zero(val: f32) -> f32 {
    if val == 0.0 {
        0.0
    } else {
        val
    }
}

fn decode_finite_vec(label: &str, bits: &[u64]) -> Result<Vec<f64>, String> {
    let mut out = Vec::with_capacity(bits.len());
    for (idx, &raw) in bits.iter().enumerate() {
        let val = f64::from_bits(raw);
        if !val.is_finite() {
            return Err(format!("dynamics {label}[{idx}] must be finite"));
        }
        out.push(val);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn test_spec(springs: Vec<Spring>) -> Spec {
        let mut channels = BTreeMap::new();
        channels.insert("in0".to_string(), [-1.0, 1.0]);
        for s in &springs {
            channels.insert(s.channel.clone(), [-1.0, 1.0]);
        }
        Spec {
            asset: "test".to_string(),
            size: [4, 4],
            local: [0, 0, 4, 4],
            step: 1,
            parts: vec![String::new()],
            channels,
            fields: Vec::new(),
            overlays: Vec::new(),
            presets: BTreeMap::new(),
            visemes: BTreeMap::new(),
            springs,
        }
    }

    #[test]
    fn steady_input_converges_without_drift() {
        let spec = test_spec(vec![Spring {
            channel: "s0".to_string(),
            omega: 9.0,
            zeta: 0.4,
            terms: vec![Term {
                source: "$wind".to_string(),
                order: 0,
                absolute: false,
                gain: 1.0,
            }],
        }]);
        let mut dyn_state = Dynamics::default();
        let pose = Values::new();

        for _ in 0..400 {
            let _ = dyn_state.advance(&spec, &pose, 0.5, 1.0 / 60.0);
        }
        let settled = dyn_state.advance(&spec, &pose, 0.5, 1.0 / 60.0);
        let expected = 0.5_f64.tanh() as f32;
        assert!((settled["s0"] - expected).abs() < 1e-5);

        let repeated = dyn_state.advance(&spec, &pose, 0.5, 1.0 / 60.0);
        assert!((repeated["s0"] - settled["s0"]).abs() < 1e-6);
    }

    #[test]
    fn coupled_springs_and_zero_dt_preserve_continuity() {
        let spec = test_spec(vec![
            Spring {
                channel: "s0".to_string(),
                omega: 8.0,
                zeta: 0.35,
                terms: vec![
                    Term {
                        source: "in0".to_string(),
                        order: 1,
                        absolute: false,
                        gain: -0.25,
                    },
                    Term {
                        source: "in0".to_string(),
                        order: 2,
                        absolute: false,
                        gain: -0.02,
                    },
                ],
            },
            Spring {
                channel: "s1".to_string(),
                omega: 10.0,
                zeta: 0.35,
                terms: vec![
                    Term {
                        source: "s0".to_string(),
                        order: 0,
                        absolute: true,
                        gain: 0.5,
                    },
                    Term {
                        source: "s0".to_string(),
                        order: 1,
                        absolute: true,
                        gain: 0.05,
                    },
                ],
            },
        ]);

        let mut dyn_state = Dynamics::default();
        let mut pose = Values::new();
        pose.insert("in0".to_string(), 0.0);

        let init = dyn_state.advance(&spec, &pose, 0.0, 0.0);
        assert_eq!(init["s0"], 0.0);
        assert_eq!(init["s1"], 0.0);

        // Switch pose at dt=0 should not wipe state or cause discontinuity.
        pose.insert("in0".to_string(), 0.6);
        let at_switch = dyn_state.advance(&spec, &pose, 0.0, 0.0);
        assert_eq!(at_switch["s0"], 0.0);

        // Stepping forward should excite s0 via filtered velocity/acceleration and couple into s1.
        let after = dyn_state.advance(&spec, &pose, 0.0, 1.0 / 30.0);
        assert!(after["s0"] < 0.0);
        assert!(after["s1"] > 0.0);
    }

    #[test]
    fn step_count_snaps_f32_exact_boundaries_and_ceils_above() {
        // Common frame rates represented as f32 promoted to f64.
        assert_eq!(step_count(f64::from(1.0_f32 / 240.0_f32)), 1);
        assert_eq!(step_count(f64::from(1.0_f32 / 120.0_f32)), 1);
        assert_eq!(step_count(f64::from(1.0_f32 / 60.0_f32)), 2);
        assert_eq!(step_count(f64::from(1.0_f32 / 30.0_f32)), 4);
        assert_eq!(step_count(f64::from(1.0_f32 / 24.0_f32)), 5);
        assert_eq!(step_count(f64::from(1.0_f32 / 15.0_f32)), 8);

        // Exact f64 boundaries.
        assert_eq!(step_count(1.0 / 120.0), 1);
        assert_eq!(step_count(1.0 / 60.0), 2);
        assert_eq!(step_count(1.0 / 30.0), 4);

        // Slightly above exact boundaries should still ceil to the next substep.
        assert_eq!(step_count(f64::from(1.0_f32 / 120.0_f32) + 1e-5), 2);
        assert_eq!(step_count(f64::from(1.0_f32 / 60.0_f32) + 1e-5), 3);
        assert_eq!(step_count(f64::from(1.0_f32 / 30.0_f32) + 1e-5), 5);
    }

    #[test]
    fn first_nonzero_sample_sets_baseline_without_impulse() {
        let spec = test_spec(vec![
            Spring {
                channel: "s_vel".to_string(),
                omega: 8.0,
                zeta: 0.35,
                terms: vec![Term {
                    source: "in0".to_string(),
                    order: 1,
                    absolute: false,
                    gain: 0.5,
                }],
            },
            Spring {
                channel: "s_acc".to_string(),
                omega: 8.0,
                zeta: 0.35,
                terms: vec![Term {
                    source: "in0".to_string(),
                    order: 2,
                    absolute: false,
                    gain: 0.05,
                }],
            },
        ]);

        let mut dyn_state = Dynamics::default();
        let mut pose = Values::new();
        pose.insert("in0".to_string(), 0.75);

        // First non-zero sample seeds prev_sig with zero velocity, so order-1/2
        // springs must not receive a synthetic impulse from 0.
        let first = dyn_state.advance(&spec, &pose, 0.0, 1.0 / 30.0);
        assert_eq!(first["s_vel"], 0.0);
        assert_eq!(first["s_acc"], 0.0);

        let steady = dyn_state.advance(&spec, &pose, 0.0, 1.0 / 30.0);
        assert_eq!(steady["s_vel"], 0.0);
        assert_eq!(steady["s_acc"], 0.0);

        // A subsequent input change must excite both order-1 and order-2 springs.
        pose.insert("in0".to_string(), 1.0);
        let changed = dyn_state.advance(&spec, &pose, 0.0, 1.0 / 30.0);
        assert!(changed["s_vel"] > 0.0);
        assert!(changed["s_acc"] > 0.0);
    }

    fn coupled_test_spec() -> Spec {
        test_spec(vec![
            Spring {
                channel: "s0".to_string(),
                omega: 8.5,
                zeta: 0.35,
                terms: vec![
                    Term {
                        source: "$wind".to_string(),
                        order: 0,
                        absolute: false,
                        gain: 0.75,
                    },
                    Term {
                        source: "in0".to_string(),
                        order: 1,
                        absolute: false,
                        gain: -0.25,
                    },
                    Term {
                        source: "in0".to_string(),
                        order: 2,
                        absolute: false,
                        gain: -0.02,
                    },
                ],
            },
            Spring {
                channel: "s1".to_string(),
                omega: 10.0,
                zeta: 0.3,
                terms: vec![
                    Term {
                        source: "s0".to_string(),
                        order: 0,
                        absolute: true,
                        gain: 0.5,
                    },
                    Term {
                        source: "s0".to_string(),
                        order: 1,
                        absolute: true,
                        gain: 0.05,
                    },
                ],
            },
        ])
    }

    fn assert_values_bit_equal(lhs: &Values, rhs: &Values) {
        assert_eq!(lhs.len(), rhs.len());
        for (key, &lval) in lhs {
            let rval = rhs.get(key).copied().expect("missing channel in rhs");
            assert_eq!(
                lval.to_bits(),
                rval.to_bits(),
                "channel {key} mismatch: {lval} vs {rval}"
            );
        }
    }

    #[test]
    fn snapshot_restore_matches_next_advances_bit_for_bit() {
        let spec = coupled_test_spec();
        let mut live = Dynamics::default();
        let mut pose = Values::new();
        pose.insert("in0".to_string(), 0.0);

        let _ = live.advance(&spec, &pose, 0.2, 1.0 / 60.0);
        pose.insert("in0".to_string(), 0.55);
        let _ = live.advance(&spec, &pose, -0.35, 1.0 / 30.0);
        pose.insert("in0".to_string(), -0.25);
        let _ = live.advance(&spec, &pose, 0.8, 1.0 / 60.0);

        let snapshot = live.snapshot();
        let encoded = serde_json::to_string(&snapshot).expect("serialize dynamics snapshot");
        let decoded: DynamicsState =
            serde_json::from_str(&encoded).expect("deserialize dynamics snapshot");
        assert_eq!(decoded, snapshot);

        let mut restored = Dynamics::restore(&spec, decoded).expect("restore dynamics");

        // Verify dt=0 readback and multiple subsequent dynamic steps match bit-for-bit.
        let zero_dt_live = live.advance(&spec, &pose, 0.8, 0.0);
        let zero_dt_restored = restored.advance(&spec, &pose, 0.8, 0.0);
        assert_values_bit_equal(&zero_dt_live, &zero_dt_restored);

        let steps = [
            (0.4_f32, -0.6_f32, 1.0_f32 / 60.0),
            (-0.7_f32, 0.9_f32, 1.0_f32 / 30.0),
            (0.1_f32, 0.0_f32, 1.0_f32 / 24.0),
        ];
        for (in0, wind, dt) in steps {
            pose.insert("in0".to_string(), in0);
            let out_live = live.advance(&spec, &pose, wind, dt);
            let out_restored = restored.advance(&spec, &pose, wind, dt);
            assert_values_bit_equal(&out_live, &out_restored);
        }
    }

    #[test]
    fn snapshot_restore_uninitialized_preserves_first_step() {
        let spec = coupled_test_spec();
        let mut live = Dynamics::default();
        let snapshot = live.snapshot();
        let encoded = serde_json::to_string(&snapshot).expect("serialize uninitialized");
        let decoded: DynamicsState =
            serde_json::from_str(&encoded).expect("deserialize uninitialized");

        let mut restored = Dynamics::restore(&spec, decoded).expect("restore uninitialized");

        let mut pose = Values::new();
        pose.insert("in0".to_string(), 0.75);
        let out_live = live.advance(&spec, &pose, 0.5, 1.0 / 60.0);
        let out_restored = restored.advance(&spec, &pose, 0.5, 1.0 / 60.0);
        assert_values_bit_equal(&out_live, &out_restored);

        // Also allow restoring an uninitialized snapshot against a springless spec.
        let empty_spec = test_spec(Vec::new());
        let empty_restored = Dynamics::restore(&empty_spec, snapshot).expect("restore empty spec");
        assert!(!empty_restored.initialized);
    }

    #[test]
    fn restore_rejects_malformed_and_invalid_states() {
        let spec = coupled_test_spec();
        let empty_spec = test_spec(Vec::new());

        // Unknown JSON field must be rejected.
        assert!(serde_json::from_str::<DynamicsState>(
            r#"{"initialized":false,"x":[],"v":[],"prev_sig":[],"prev_vel":[],"extra":1}"#
        )
        .is_err());

        // Uninitialized state with non-empty arrays must be rejected.
        let bad_uninit = DynamicsState {
            initialized: false,
            x: vec![0.0_f64.to_bits()],
            v: Vec::new(),
            prev_sig: Vec::new(),
            prev_vel: Vec::new(),
        };
        assert!(Dynamics::restore(&spec, bad_uninit).is_err());

        // Initialized state for a spec with no springs must be rejected.
        let init_for_empty = DynamicsState {
            initialized: true,
            x: Vec::new(),
            v: Vec::new(),
            prev_sig: Vec::new(),
            prev_vel: Vec::new(),
        };
        assert!(Dynamics::restore(&empty_spec, init_for_empty).is_err());

        // Build a valid initialized snapshot and perturb length / finiteness.
        let mut live = Dynamics::default();
        let pose = Values::new();
        let _ = live.advance(&spec, &pose, 0.3, 1.0 / 60.0);
        let valid = live.snapshot();

        let mut short_x = valid.clone();
        short_x.x.pop();
        assert!(Dynamics::restore(&spec, short_x).is_err());

        let mut long_v = valid.clone();
        long_v.v.push(0.0_f64.to_bits());
        assert!(Dynamics::restore(&spec, long_v).is_err());

        let mut short_prev_sig = valid.clone();
        short_prev_sig.prev_sig.pop();
        assert!(Dynamics::restore(&spec, short_prev_sig).is_err());

        let mut long_prev_vel = valid.clone();
        long_prev_vel.prev_vel.push(0.0_f64.to_bits());
        assert!(Dynamics::restore(&spec, long_prev_vel).is_err());

        for non_finite in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let bits = non_finite.to_bits();

            let mut bad_x = valid.clone();
            bad_x.x[0] = bits;
            assert!(Dynamics::restore(&spec, bad_x).is_err());

            let mut bad_v = valid.clone();
            bad_v.v[0] = bits;
            assert!(Dynamics::restore(&spec, bad_v).is_err());

            let mut bad_sig = valid.clone();
            bad_sig.prev_sig[0] = bits;
            assert!(Dynamics::restore(&spec, bad_sig).is_err());

            let mut bad_vel = valid.clone();
            bad_vel.prev_vel[0] = bits;
            assert!(Dynamics::restore(&spec, bad_vel).is_err());
        }
    }

    #[test]
    fn high_frequency_undamped_spring_stays_bounded() {
        let spec = test_spec(vec![Spring {
            channel: "s0".to_string(),
            omega: 300.0,
            zeta: 0.0,
            terms: vec![Term {
                source: "$wind".to_string(),
                order: 0,
                absolute: false,
                gain: 1.0,
            }],
        }]);
        let mut dyn_state = Dynamics::default();
        let pose = Values::new();

        for _ in 0..240 {
            let out = dyn_state.advance(&spec, &pose, 1.0, 1.0 / 120.0);
            let val = out["s0"];
            assert!(val.is_finite(), "spring output became non-finite: {val}");
            assert!(val.abs() <= 1.0, "spring output exceeded tanh bound: {val}");
        }
        assert!(
            dyn_state.x[0].is_finite() && dyn_state.x[0].abs() <= 2.0,
            "spring position diverged: {}",
            dyn_state.x[0]
        );
        assert!(
            dyn_state.v[0].is_finite(),
            "spring velocity diverged: {}",
            dyn_state.v[0]
        );
    }
}
