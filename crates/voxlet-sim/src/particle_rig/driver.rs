use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use super::*;

const MAX_STEP_DT: f32 = 60.0;
const MAX_TRANSITION: f32 = 1e6;

/// High-level absolute pose and secondary-motion request for [`Driver::set`].
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Intent {
    pub weights: Values,
    pub viseme: Option<String>,
    pub amount: f32,
    pub controls: Values,
    pub wind: f32,
    pub transition: f32,
}

impl Default for Intent {
    fn default() -> Self {
        Self {
            weights: Values::new(),
            viseme: None,
            amount: 1.0,
            controls: Values::new(),
            wind: 0.0,
            transition: 0.0,
        }
    }
}

/// Stateful pose transition and secondary-motion driver for a [`Rig`].
///
/// Cloning a `Driver` captures a complete deterministic snapshot of its
/// transition state, explicit overrides, wind input, and spring dynamics.
#[derive(Clone)]
pub struct Driver {
    rig: Arc<Rig>,
    wind: f32,
    explicit_keys: BTreeSet<String>,
    pose_start: Values,
    pose_current: Values,
    pose_target: Values,
    transition_duration: f32,
    transition_elapsed: f32,
    dynamics: springs::Dynamics,
    physics_controls: Values,
    controls: Values,
}

impl fmt::Debug for Driver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Driver")
            .field("asset", &self.rig.spec.asset)
            .field("wind", &self.wind)
            .field("explicit_keys", &self.explicit_keys)
            .field("pose_start", &self.pose_start)
            .field("pose_current", &self.pose_current)
            .field("pose_target", &self.pose_target)
            .field("transition_duration", &self.transition_duration)
            .field("transition_elapsed", &self.transition_elapsed)
            .field("physics_controls", &self.physics_controls)
            .field("controls", &self.controls)
            .finish()
    }
}

impl Driver {
    /// Creates a new driver initialized to the neutral zero pose.
    pub fn new(rig: Arc<Rig>) -> Self {
        let zero = zero_controls(&rig.spec);
        Self {
            rig,
            wind: 0.0,
            explicit_keys: BTreeSet::new(),
            pose_start: zero.clone(),
            pose_current: zero.clone(),
            pose_target: zero.clone(),
            transition_duration: 0.0,
            transition_elapsed: 0.0,
            dynamics: springs::Dynamics::default(),
            physics_controls: Values::new(),
            controls: zero,
        }
    }

    /// Returns the current dense final control values.
    pub fn values(&self) -> Values {
        self.controls.clone()
    }

    /// Applies an absolute [`Intent`], validating all inputs before mutating state.
    ///
    /// Preset weights are normalized when their sum exceeds `1.0`. Viseme values
    /// override preset channels, and explicit `controls` override both presets,
    /// visemes, and additive spring deltas. Non-zero `transition` blends smoothly
    /// from the current pose without discontinuity when interrupting an active
    /// transition.
    pub fn set(&mut self, intent: Intent) -> Result<Values, String> {
        let spec = &self.rig.spec;

        let amount = check_range("amount", intent.amount, 0.0, 1.0)?;
        let wind = check_range("wind", intent.wind, -1.0, 1.0)?;
        let transition = check_range("transition", intent.transition, 0.0, MAX_TRANSITION)?;

        let mut parsed_weights: Vec<(&str, f64)> = Vec::with_capacity(intent.weights.len());
        let mut weight_total = 0.0_f64;
        for (name, &weight) in &intent.weights {
            if !spec.presets.contains_key(name) {
                return Err(format!("unknown preset: {name}"));
            }
            let w = check_range(&format!("weights[{name}]"), weight, 0.0, 1.0)?;
            weight_total += f64::from(w);
            parsed_weights.push((name.as_str(), f64::from(w)));
        }

        let mut viseme_ctrl: Vec<(String, f32)> = Vec::new();
        if let Some(ref name) = intent.viseme {
            let preset = spec
                .visemes
                .get(name)
                .ok_or_else(|| format!("unknown viseme: {name}"))?;
            for (key, &raw) in preset {
                let &[lo, hi] = spec
                    .channels
                    .get(key)
                    .ok_or_else(|| format!("unknown channel in viseme {name}: {key}"))?;
                if !raw.is_finite() {
                    return Err(format!("non-finite value in viseme {name}[{key}]"));
                }
                let scaled = check_range(&format!("viseme[{name}].{key}"), raw * amount, lo, hi)?;
                viseme_ctrl.push((key.clone(), scaled));
            }
        }

        let mut explicit_ctrl: Vec<(String, f32)> = Vec::with_capacity(intent.controls.len());
        let mut new_explicit = BTreeSet::new();
        for (key, &raw) in &intent.controls {
            let &[lo, hi] = spec
                .channels
                .get(key)
                .ok_or_else(|| format!("unknown channel: {key}"))?;
            let val = check_range(&format!("controls[{key}]"), raw, lo, hi)?;
            explicit_ctrl.push((key.clone(), val));
            new_explicit.insert(key.clone());
        }

        let mut target = zero_controls(spec);

        if !parsed_weights.is_empty() {
            let scale = if weight_total > 1.0 {
                1.0 / weight_total
            } else {
                1.0
            };
            let mut accum: BTreeMap<&str, f64> = BTreeMap::new();
            for (name, weight) in parsed_weights {
                if weight == 0.0 {
                    continue;
                }
                let factor = weight * scale;
                if let Some(preset) = spec.presets.get(name) {
                    for (key, &raw) in preset {
                        if !spec.channels.contains_key(key) {
                            return Err(format!("unknown channel in preset {name}: {key}"));
                        }
                        if !raw.is_finite() {
                            return Err(format!("non-finite value in preset {name}[{key}]"));
                        }
                        *accum.entry(key.as_str()).or_insert(0.0) += f64::from(raw) * factor;
                    }
                }
            }
            for (key, sum) in accum {
                let &[lo, hi] = &spec.channels[key];
                let val = (sum as f32).clamp(lo, hi);
                target.insert(key.to_string(), norm_zero(val));
            }
        }

        for (key, val) in viseme_ctrl {
            target.insert(key, val);
        }
        for (key, val) in explicit_ctrl {
            target.insert(key, val);
        }

        let (new_start, new_current, new_duration, new_elapsed) = if transition == 0.0 {
            (target.clone(), target.clone(), 0.0, 0.0)
        } else {
            (
                self.pose_current.clone(),
                self.pose_current.clone(),
                transition,
                0.0,
            )
        };

        let new_controls =
            merge_controls(spec, &new_current, &self.physics_controls, &new_explicit)?;

        self.wind = wind;
        self.explicit_keys = new_explicit;
        self.pose_start = new_start;
        self.pose_current = new_current;
        self.pose_target = target;
        self.transition_duration = new_duration;
        self.transition_elapsed = new_elapsed;
        self.controls = new_controls;

        Ok(self.controls.clone())
    }

    /// Advances smoothstep transitions and spring dynamics by `dt` seconds.
    ///
    /// Returns dense final controls without mutating state if `dt` is invalid.
    pub fn step(&mut self, dt: f32) -> Result<Values, String> {
        if !dt.is_finite() || dt <= 0.0 || dt > MAX_STEP_DT {
            return Err(format!("dt must be finite in (0, {MAX_STEP_DT}]: {dt}"));
        }

        let spec = &self.rig.spec;

        let (new_start, new_current, new_duration, new_elapsed) = if self.transition_duration > 0.0
            && self.transition_elapsed < self.transition_duration
        {
            let elapsed = (self.transition_elapsed + dt).min(self.transition_duration);
            if elapsed >= self.transition_duration {
                (self.pose_target.clone(), self.pose_target.clone(), 0.0, 0.0)
            } else {
                let u = (elapsed / self.transition_duration).clamp(0.0, 1.0);
                let s = u * u * (3.0 - 2.0 * u);
                let mut current = Values::new();
                for (key, &[lo, hi]) in &spec.channels {
                    let start = self.pose_start.get(key).copied().unwrap_or(0.0);
                    let target = self.pose_target.get(key).copied().unwrap_or(0.0);
                    let val = (start + (target - start) * s).clamp(lo, hi);
                    current.insert(key.clone(), norm_zero(val));
                }
                (
                    self.pose_start.clone(),
                    current,
                    self.transition_duration,
                    elapsed,
                )
            }
        } else if self.pose_current != self.pose_target {
            let alpha = 1.0 - (-dt / 0.15).exp();
            let mut current = Values::new();
            for (key, &[lo, hi]) in &spec.channels {
                let cur = self.pose_current.get(key).copied().unwrap_or(0.0);
                let target = self.pose_target.get(key).copied().unwrap_or(0.0);
                let val = (cur + (target - cur) * alpha).clamp(lo, hi);
                current.insert(key.clone(), norm_zero(val));
            }
            (self.pose_start.clone(), current, 0.0, 0.0)
        } else {
            (self.pose_start.clone(), self.pose_current.clone(), 0.0, 0.0)
        };

        let mut next_dynamics = self.dynamics.clone();
        let phys_deltas = next_dynamics.advance(spec, &new_current, self.wind, dt);
        let new_controls = merge_controls(spec, &new_current, &phys_deltas, &self.explicit_keys)?;

        self.pose_start = new_start;
        self.pose_current = new_current;
        self.transition_duration = new_duration;
        self.transition_elapsed = new_elapsed;
        self.dynamics = next_dynamics;
        self.physics_controls = phys_deltas;
        self.controls = new_controls;

        Ok(self.controls.clone())
    }
}

fn norm_zero(v: f32) -> f32 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

fn check_range(label: &str, value: f32, lo: f32, hi: f32) -> Result<f32, String> {
    if !value.is_finite() {
        return Err(format!("{label} must be finite"));
    }
    if !(lo..=hi).contains(&value) {
        return Err(format!("{label} out of range [{lo}, {hi}]: {value}"));
    }
    Ok(norm_zero(value))
}

fn zero_controls(spec: &Spec) -> Values {
    spec.channels.keys().map(|k| (k.clone(), 0.0)).collect()
}

fn merge_controls(
    spec: &Spec,
    pose: &Values,
    deltas: &Values,
    explicit_keys: &BTreeSet<String>,
) -> Result<Values, String> {
    let mut merged = pose.clone();
    for (key, &delta) in deltas {
        let &[lo, hi] = spec
            .channels
            .get(key)
            .ok_or_else(|| format!("unknown spring channel: {key}"))?;
        if !delta.is_finite() {
            return Err(format!("non-finite spring delta for channel: {key}"));
        }
        if !explicit_keys.contains(key) {
            let base = merged.get(key).copied().unwrap_or(0.0);
            let next = base + delta;
            if !next.is_finite() {
                return Err(format!("non-finite merged control for channel: {key}"));
            }
            merged.insert(key.clone(), norm_zero(next.clamp(lo, hi)));
        }
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rig() -> Arc<Rig> {
        let spec = serde_json::json!({
            "asset": "0000000000000000000000000000000000000000000000000000000000000000",
            "size": [2, 2],
            "local": [0, 0, 2, 2],
            "step": 1,
            "parts": [""],
            "channels": {
                "a": [-1.0, 1.0],
                "b": [0.0, 1.0],
                "s": [-1.0, 1.0]
            },
            "fields": [],
            "overlays": [],
            "presets": {
                "p1": {"a": 0.8, "b": 0.4},
                "p2": {"a": -0.4, "b": 1.0}
            },
            "visemes": {
                "v1": {"b": 0.6}
            },
            "springs": [
                {
                    "channel": "s",
                    "omega": 8.0,
                    "zeta": 0.4,
                    "terms": [
                        {"source": "$wind", "order": 0, "absolute": false, "gain": 0.8}
                    ]
                }
            ]
        });
        let spec_bytes = serde_json::to_vec(&spec).expect("serialize test spec");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"VXLRIG01");
        bytes.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&spec_bytes);
        bytes.extend_from_slice(&[0u8; 2 * 2 * 4]);
        bytes.extend_from_slice(&[0u8; 2 * 2 * 2]);
        Arc::new(Rig::decode(&bytes).expect("decode test rig"))
    }

    #[test]
    fn intent_default_and_serde_roundtrip() {
        let intent: Intent = serde_json::from_str("{}").expect("empty intent");
        assert_eq!(intent.amount, 1.0);
        assert_eq!(intent.wind, 0.0);
        assert_eq!(intent.transition, 0.0);
        assert!(intent.viseme.is_none());
        assert!(intent.weights.is_empty());
        assert!(intent.controls.is_empty());
        assert!(serde_json::from_str::<Intent>(r#"{"bogus":1}"#).is_err());
    }

    #[test]
    fn preset_normalization_viseme_and_explicit_override() {
        let mut driver = Driver::new(test_rig());
        let mut weights = Values::new();
        weights.insert("p1".to_string(), 0.8);
        weights.insert("p2".to_string(), 0.8);
        let mut controls = Values::new();
        controls.insert("a".to_string(), 0.25);

        let out = driver
            .set(Intent {
                weights,
                viseme: Some("v1".to_string()),
                amount: 0.5,
                controls,
                wind: 0.0,
                transition: 0.0,
            })
            .expect("valid intent");

        assert!((out["a"] - 0.25).abs() < 1e-6);
        assert!((out["b"] - 0.30).abs() < 1e-6);
        assert_eq!(out["s"], 0.0);
    }

    #[test]
    fn smoothstep_transition_and_continuous_interruption() {
        let mut driver = Driver::new(test_rig());
        let mut c1 = Values::new();
        c1.insert("a".to_string(), 1.0);
        let out0 = driver
            .set(Intent {
                controls: c1,
                transition: 1.0,
                ..Intent::default()
            })
            .expect("start transition");
        assert_eq!(out0["a"], 0.0);

        let out1 = driver.step(0.5).expect("halfway");
        assert!((out1["a"] - 0.5).abs() < 1e-6);

        let mut c2 = Values::new();
        c2.insert("a".to_string(), 0.0);
        let out_interrupt = driver
            .set(Intent {
                controls: c2,
                transition: 1.0,
                ..Intent::default()
            })
            .expect("interrupt transition");
        assert!((out_interrupt["a"] - 0.5).abs() < 1e-6);

        let out2 = driver.step(0.5).expect("halfway back");
        assert!((out2["a"] - 0.25).abs() < 1e-6);

        let out3 = driver.step(0.5).expect("finish");
        assert_eq!(out3["a"], 0.0);
    }

    #[test]
    fn invalid_set_and_dt_preserve_state() {
        let mut driver = Driver::new(test_rig());
        let mut c = Values::new();
        c.insert("a".to_string(), 0.5);
        driver
            .set(Intent {
                controls: c,
                wind: 0.5,
                ..Intent::default()
            })
            .expect("baseline");
        let before = driver.values();

        assert!(driver
            .set(Intent {
                transition: -0.1,
                ..Intent::default()
            })
            .is_err());
        assert!(driver
            .set(Intent {
                wind: f32::NAN,
                ..Intent::default()
            })
            .is_err());
        assert!(driver
            .set(Intent {
                amount: 1.5,
                ..Intent::default()
            })
            .is_err());
        assert!(driver.step(0.0).is_err());
        assert!(driver.step(-0.1).is_err());
        assert!(driver.step(f32::INFINITY).is_err());

        assert_eq!(driver.values(), before);
    }

    #[test]
    fn clone_snapshot_and_spring_override() {
        let mut driver = Driver::new(test_rig());
        driver
            .set(Intent {
                wind: 1.0,
                ..Intent::default()
            })
            .expect("wind");
        let snapshot = driver.clone();

        let stepped = driver.step(0.1).expect("step");
        assert!(stepped["s"].abs() > 0.0);

        let mut replayed = snapshot;
        assert_eq!(replayed.step(0.1).expect("replay"), stepped);

        let mut explicit = Values::new();
        explicit.insert("s".to_string(), -0.2);
        let overridden = driver
            .set(Intent {
                controls: explicit,
                wind: 1.0,
                ..Intent::default()
            })
            .expect("override spring");
        assert!((overridden["s"] - (-0.2)).abs() < 1e-6);
    }
}
