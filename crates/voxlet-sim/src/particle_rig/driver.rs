use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use super::*;

const MAX_STEP_DT: f32 = 60.0;
const MAX_TRANSITION: f32 = 1e6;
const MOOD_EPS: f32 = 1e-5;
const BLINK_CHANNELS: [&str; 2] = ["blink_l", "blink_r"];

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

/// Serializable deterministic snapshot of a [`Driver`] instance.
///
/// Captures transition progress, explicit channel overrides, wind input, cached
/// spring deltas, merged controls, and underlying spring dynamics state.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct DriverState {
    asset: String,
    wind: f32,
    #[serde(default)]
    blink: f32,
    explicit_keys: BTreeSet<String>,
    pose_start: Values,
    pose_current: Values,
    pose_target: Values,
    transition_duration: f32,
    transition_elapsed: f32,
    dynamics: springs::DynamicsState,
    physics_controls: Values,
    controls: Values,
}

/// Stateful pose transition and secondary-motion driver for a [`Rig`].
///
/// Cloning a `Driver` captures a complete deterministic snapshot of its
/// transition state, explicit overrides, wind input, and spring dynamics.
#[derive(Clone)]
pub struct Driver {
    rig: Arc<Rig>,
    wind: f32,
    blink: f32,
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
            .field("blink", &self.blink)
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

impl Rig {
    /// Returns the declared preset names in deterministic sorted order.
    pub fn preset_names(&self) -> Vec<String> {
        self.spec.presets.keys().cloned().collect()
    }
}

impl Driver {
    /// Creates a new driver initialized to the neutral zero pose.
    pub fn new(rig: Arc<Rig>) -> Self {
        let zero = zero_controls(&rig.spec);
        Self {
            rig,
            wind: 0.0,
            blink: 0.0,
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

    /// Returns the current dense final control values, including any active
    /// temporary blink override.
    pub fn values(&self) -> Values {
        self.output_values()
    }

    /// Returns the current wind input in `[-1.0, 1.0]`.
    pub fn wind(&self) -> f32 {
        self.wind
    }

    /// Updates the wind input in `[-1.0, 1.0]` without resetting active pose
    /// transitions or spring dynamics.
    pub fn set_wind(&mut self, wind: f32) -> Result<(), String> {
        self.wind = check_range("wind", wind, -1.0, 1.0)?;
        Ok(())
    }

    /// Returns the current temporary blink override amount in `[0.0, 1.0]`.
    pub fn blink(&self) -> f32 {
        self.blink
    }

    /// Sets the temporary non-destructive blink override in `[0.0, 1.0]`.
    ///
    /// When positive, overrides `blink_l` and `blink_r` (when declared by the
    /// rig) in returned control values without mutating `pose_target` or the
    /// underlying merged controls. Setting `0.0` releases the override.
    pub fn set_blink(&mut self, blink: f32) -> Result<(), String> {
        self.blink = check_range("blink", blink, 0.0, 1.0)?;
        Ok(())
    }

    /// Returns the active mood preset name inferred from `pose_target`.
    ///
    /// Returns `Some("")` when `pose_target` is all zeros, `Some(name)` when
    /// `pose_target` matches a declared preset, and `None` for blended or
    /// custom target poses.
    pub fn mood(&self) -> Option<&str> {
        let spec = &self.rig.spec;
        if self.pose_target.values().all(|&v| v.abs() <= MOOD_EPS) {
            return Some("");
        }
        for (name, preset) in &spec.presets {
            if !preset.keys().all(|key| spec.channels.contains_key(key)) {
                continue;
            }
            let matches = spec.channels.iter().all(|(key, &[lo, hi])| {
                let actual = self.pose_target.get(key).copied().unwrap_or(0.0);
                let Some(&raw) = preset.get(key) else {
                    return actual.abs() <= MOOD_EPS;
                };
                if !raw.is_finite() {
                    return false;
                }
                let expected = raw.clamp(lo, hi);
                (actual - expected).abs() <= MOOD_EPS
            });
            if matches {
                return Some(name.as_str());
            }
        }
        None
    }

    fn output_values(&self) -> Values {
        let mut out = self.controls.clone();
        if self.blink > 0.0 {
            for key in BLINK_CHANNELS {
                if let Some(&[lo, hi]) = self.rig.spec.channels.get(key) {
                    out.insert(key.to_string(), norm_zero(self.blink.clamp(lo, hi)));
                }
            }
        }
        out
    }

    /// Captures a complete, serializable snapshot of the driver's runtime state.
    pub fn snapshot(&self) -> DriverState {
        DriverState {
            asset: self.rig.spec.asset.clone(),
            wind: self.wind,
            blink: self.blink,
            explicit_keys: self.explicit_keys.clone(),
            pose_start: self.pose_start.clone(),
            pose_current: self.pose_current.clone(),
            pose_target: self.pose_target.clone(),
            transition_duration: self.transition_duration,
            transition_elapsed: self.transition_elapsed,
            dynamics: self.dynamics.snapshot(),
            physics_controls: self.physics_controls.clone(),
            controls: self.controls.clone(),
        }
    }

    /// Restores a [`Driver`] from a previously captured [`DriverState`],
    /// validating all fields and invariants against `rig`.
    pub fn restore(rig: Arc<Rig>, state: DriverState) -> Result<Self, String> {
        let spec = &rig.spec;

        if state.asset != spec.asset {
            return Err(format!(
                "driver state asset '{}' does not match rig asset '{}'",
                state.asset, spec.asset
            ));
        }

        let wind = check_range("wind", state.wind, -1.0, 1.0)?;
        let blink = check_range("blink", state.blink, 0.0, 1.0)?;
        let transition_duration = check_range(
            "transition_duration",
            state.transition_duration,
            0.0,
            MAX_TRANSITION,
        )?;
        let transition_elapsed = check_range(
            "transition_elapsed",
            state.transition_elapsed,
            0.0,
            MAX_TRANSITION,
        )?;
        if transition_duration == 0.0 {
            if transition_elapsed != 0.0 {
                return Err(format!(
                    "transition_elapsed must be 0 when transition_duration is 0: {transition_elapsed}"
                ));
            }
        } else if transition_elapsed >= transition_duration {
            return Err(format!(
                "transition_elapsed {transition_elapsed} must be less than transition_duration {transition_duration}"
            ));
        }

        validate_explicit_keys(spec, &state.explicit_keys)?;
        let pose_start = validate_dense_values("pose_start", spec, &state.pose_start)?;
        let pose_current = validate_dense_values("pose_current", spec, &state.pose_current)?;
        let pose_target = validate_dense_values("pose_target", spec, &state.pose_target)?;
        let physics_controls = validate_physics_controls(spec, &state.physics_controls)?;
        let controls = validate_dense_values("controls", spec, &state.controls)?;

        let expected_controls =
            merge_controls(spec, &pose_current, &physics_controls, &state.explicit_keys)?;
        for (key, &expected) in &expected_controls {
            let actual = controls
                .get(key)
                .copied()
                .ok_or_else(|| format!("missing channel in controls: {key}"))?;
            if actual.to_bits() != expected.to_bits() {
                return Err(format!(
                    "controls[{key}] ({actual}) does not match merged pose and physics ({expected})"
                ));
            }
        }

        let dynamics = springs::Dynamics::restore(spec, state.dynamics)?;

        Ok(Self {
            rig,
            wind,
            blink,
            explicit_keys: state.explicit_keys,
            pose_start,
            pose_current,
            pose_target,
            transition_duration,
            transition_elapsed,
            dynamics,
            physics_controls,
            controls,
        })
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
        self.blink = 0.0;
        self.explicit_keys = new_explicit;
        self.pose_start = new_start;
        self.pose_current = new_current;
        self.pose_target = target;
        self.transition_duration = new_duration;
        self.transition_elapsed = new_elapsed;
        self.controls = new_controls;

        Ok(self.output_values())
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

        Ok(self.output_values())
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

fn validate_explicit_keys(spec: &Spec, explicit_keys: &BTreeSet<String>) -> Result<(), String> {
    for key in explicit_keys {
        if !spec.channels.contains_key(key) {
            return Err(format!("unknown explicit channel: {key}"));
        }
    }
    Ok(())
}

fn validate_dense_values(label: &str, spec: &Spec, values: &Values) -> Result<Values, String> {
    let mut validated = Values::new();
    for (key, &raw) in values {
        let &[lo, hi] = spec
            .channels
            .get(key)
            .ok_or_else(|| format!("unknown channel in {label}: {key}"))?;
        let val = check_range(&format!("{label}[{key}]"), raw, lo, hi)?;
        validated.insert(key.clone(), val);
    }
    if validated.len() != spec.channels.len() {
        for key in spec.channels.keys() {
            if !validated.contains_key(key) {
                return Err(format!("missing channel in {label}: {key}"));
            }
        }
    }
    Ok(validated)
}

fn validate_physics_controls(spec: &Spec, values: &Values) -> Result<Values, String> {
    if values.is_empty() {
        return Ok(Values::new());
    }
    let spring_channels: BTreeSet<&str> = spec
        .springs
        .iter()
        .map(|spring| spring.channel.as_str())
        .collect();
    let mut validated = Values::new();
    for (key, &raw) in values {
        if !spring_channels.contains(key.as_str()) {
            return Err(format!("unknown spring channel in physics_controls: {key}"));
        }
        // Spring outputs are passed through `tanh` as `f32`, so their actual range
        // is `[-1.0, 1.0]` regardless of the target channel's `[lo, hi]` bounds.
        let val = check_range(&format!("physics_controls[{key}]"), raw, -1.0, 1.0)?;
        validated.insert(key.clone(), val);
    }
    if validated.len() != spring_channels.len() {
        for &key in &spring_channels {
            if !validated.contains_key(key) {
                return Err(format!("missing spring channel in physics_controls: {key}"));
            }
        }
    }
    Ok(validated)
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

    #[test]
    fn snapshot_and_restore_roundtrip_exact() {
        let rig = test_rig();

        // Fresh unstepped driver snapshot (empty physics_controls, uninitialized dynamics).
        let fresh = Driver::new(Arc::clone(&rig));
        let fresh_json = serde_json::to_string(&fresh.snapshot()).expect("serialize fresh");
        let fresh_state: DriverState =
            serde_json::from_str(&fresh_json).expect("deserialize fresh");
        let mut restored_fresh = Driver::restore(Arc::clone(&rig), fresh_state).expect("restore");
        assert_eq!(restored_fresh.values(), fresh.values());
        let mut fresh_copy = fresh;
        assert_eq!(
            restored_fresh.step(0.05).expect("step restored"),
            fresh_copy.step(0.05).expect("step original")
        );

        // Active transition, explicit override, wind, and stepped spring dynamics.
        let mut driver = Driver::new(Arc::clone(&rig));
        let mut weights = Values::new();
        weights.insert("p1".to_string(), 0.75);
        let mut explicit = Values::new();
        explicit.insert("a".to_string(), -0.35);
        driver
            .set(Intent {
                weights,
                viseme: Some("v1".to_string()),
                amount: 0.5,
                controls: explicit,
                wind: 0.85,
                transition: 0.6,
            })
            .expect("start active intent");
        driver.step(0.2).expect("advance mid-transition");

        let json = serde_json::to_string(&driver.snapshot()).expect("serialize active");
        let decoded: DriverState = serde_json::from_str(&json).expect("deserialize active");
        let mut restored = Driver::restore(Arc::clone(&rig), decoded).expect("restore active");
        assert_eq!(restored.values(), driver.values());

        for dt in [0.1, 0.25, 0.15, 0.05] {
            let expected = driver.step(dt).expect("step original");
            let actual = restored.step(dt).expect("step restored");
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn restore_allows_negative_physics_delta_on_non_negative_channel() {
        let spec = serde_json::json!({
            "asset": "1111111111111111111111111111111111111111111111111111111111111111",
            "size": [2, 2],
            "local": [0, 0, 2, 2],
            "step": 1,
            "parts": [""],
            "channels": {
                "b": [0.0, 1.0]
            },
            "fields": [],
            "overlays": [],
            "presets": {},
            "visemes": {},
            "springs": [
                {
                    "channel": "b",
                    "omega": 8.0,
                    "zeta": 0.4,
                    "terms": [
                        {"source": "$wind", "order": 0, "absolute": false, "gain": 1.0}
                    ]
                }
            ]
        });
        let spec_bytes = serde_json::to_vec(&spec).expect("serialize spec");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"VXLRIG01");
        bytes.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&spec_bytes);
        bytes.extend_from_slice(&[0u8; 2 * 2 * 4]);
        bytes.extend_from_slice(&[0u8; 2 * 2 * 2]);
        let rig = Arc::new(Rig::decode(&bytes).expect("decode rig"));

        let mut driver = Driver::new(Arc::clone(&rig));
        driver
            .set(Intent {
                wind: -1.0,
                ..Intent::default()
            })
            .expect("negative wind");
        driver.step(0.1).expect("step");

        let snap = driver.snapshot();
        assert!(snap.physics_controls["b"] < 0.0);
        let json = serde_json::to_string(&snap).expect("serialize");
        let decoded: DriverState = serde_json::from_str(&json).expect("deserialize");
        let mut restored = Driver::restore(Arc::clone(&rig), decoded).expect("restore");
        assert_eq!(
            restored.step(0.1).expect("step restored"),
            driver.step(0.1).expect("step original")
        );
    }

    #[test]
    fn restore_rejects_inconsistent_or_invalid_state() {
        let rig = test_rig();
        let mut driver = Driver::new(Arc::clone(&rig));
        let mut controls = Values::new();
        controls.insert("a".to_string(), 0.4);
        driver
            .set(Intent {
                controls,
                wind: 0.7,
                transition: 0.5,
                ..Intent::default()
            })
            .expect("set");
        driver.step(0.1).expect("step");

        let base_val = serde_json::to_value(driver.snapshot()).expect("to_value");

        // Unknown field rejected by serde(deny_unknown_fields).
        let mut unknown_field = base_val.clone();
        unknown_field["bogus"] = serde_json::json!(1);
        assert!(serde_json::from_value::<DriverState>(unknown_field).is_err());

        // Mismatched asset.
        let mut bad_asset = base_val.clone();
        bad_asset["asset"] = serde_json::json!("deadbeef");
        let state: DriverState = serde_json::from_value(bad_asset).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Missing dense channel.
        let mut missing_dense = base_val.clone();
        missing_dense["pose_current"]
            .as_object_mut()
            .expect("object")
            .remove("b");
        let state: DriverState = serde_json::from_value(missing_dense).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Unknown dense channel.
        let mut extra_dense = base_val.clone();
        extra_dense["pose_target"]["ghost"] = serde_json::json!(0.0);
        let state: DriverState = serde_json::from_value(extra_dense).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Out-of-range dense value.
        let mut oob_dense = base_val.clone();
        oob_dense["pose_start"]["b"] = serde_json::json!(-0.1);
        let state: DriverState = serde_json::from_value(oob_dense).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Unknown explicit key.
        let mut bad_explicit = base_val.clone();
        bad_explicit["explicit_keys"] = serde_json::json!(["a", "ghost"]);
        let state: DriverState = serde_json::from_value(bad_explicit).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Non-spring channel in physics_controls.
        let mut bad_phys_key = base_val.clone();
        bad_phys_key["physics_controls"]["a"] = serde_json::json!(0.1);
        let state: DriverState = serde_json::from_value(bad_phys_key).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Out-of-range physics_controls delta.
        let mut bad_phys_val = base_val.clone();
        bad_phys_val["physics_controls"]["s"] = serde_json::json!(1.2);
        let state: DriverState = serde_json::from_value(bad_phys_val).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Merged controls mismatch.
        let mut bad_merged = base_val.clone();
        bad_merged["controls"]["a"] = serde_json::json!(0.99);
        let state: DriverState = serde_json::from_value(bad_merged).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Invalid transition elapsed >= duration.
        let mut bad_elapsed = base_val.clone();
        bad_elapsed["transition_elapsed"] = serde_json::json!(0.5);
        let state: DriverState = serde_json::from_value(bad_elapsed).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        // Invalid transition elapsed > 0 when duration == 0.
        let mut bad_zero_dur = base_val;
        bad_zero_dur["transition_duration"] = serde_json::json!(0.0);
        bad_zero_dur["transition_elapsed"] = serde_json::json!(0.1);
        let state: DriverState = serde_json::from_value(bad_zero_dur).expect("parse");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());
    }

    fn rig_with_blink() -> Arc<Rig> {
        let spec = serde_json::json!({
            "asset": "2222222222222222222222222222222222222222222222222222222222222222",
            "size": [2, 2],
            "local": [0, 0, 2, 2],
            "step": 1,
            "parts": [""],
            "channels": {
                "a": [-1.0, 1.0],
                "b": [0.0, 1.0],
                "blink_l": [0.0, 1.0],
                "blink_r": [0.0, 1.0],
                "s": [-1.0, 1.0]
            },
            "fields": [],
            "overlays": [],
            "presets": {
                "p1": {"a": 0.8, "b": 0.4},
                "p2": {"a": -0.4, "b": 1.0},
                "wink": {"a": 0.2, "blink_l": 0.7}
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
        let spec_bytes = serde_json::to_vec(&spec).expect("serialize blink spec");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"VXLRIG01");
        bytes.extend_from_slice(&(spec_bytes.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&spec_bytes);
        bytes.extend_from_slice(&[0u8; 2 * 2 * 4]);
        bytes.extend_from_slice(&[0u8; 2 * 2 * 2]);
        Arc::new(Rig::decode(&bytes).expect("decode blink rig"))
    }

    #[test]
    fn preset_names_returns_sorted_declared_names() {
        assert_eq!(
            test_rig().preset_names(),
            vec!["p1".to_string(), "p2".to_string()]
        );
        assert_eq!(
            rig_with_blink().preset_names(),
            vec!["p1".to_string(), "p2".to_string(), "wink".to_string()]
        );
    }

    #[test]
    fn set_wind_preserves_transition_and_validates_range() {
        let mut driver = Driver::new(test_rig());
        assert_eq!(driver.wind(), 0.0);

        let mut controls = Values::new();
        controls.insert("a".to_string(), 1.0);
        driver
            .set(Intent {
                controls,
                transition: 1.0,
                ..Intent::default()
            })
            .expect("start transition");

        let step1 = driver.step(0.25).expect("quarter step");
        driver.set_wind(0.8).expect("set wind");
        assert_eq!(driver.wind(), 0.8);
        assert_eq!(driver.values(), step1);

        assert!(driver.set_wind(1.1).is_err());
        assert!(driver.set_wind(-1.1).is_err());
        assert!(driver.set_wind(f32::NAN).is_err());
        assert_eq!(driver.wind(), 0.8);

        let step2 = driver.step(0.25).expect("halfway step");
        assert!((step2["a"] - 0.5).abs() < 1e-6);
        assert!(step2["s"].abs() > 0.0);
    }

    #[test]
    fn blink_override_is_temporary_and_cleared_by_set() {
        let rig = rig_with_blink();
        let mut driver = Driver::new(Arc::clone(&rig));
        let mut weights = Values::new();
        weights.insert("p1".to_string(), 1.0);
        driver
            .set(Intent {
                weights,
                wind: 0.4,
                transition: 1.0,
                ..Intent::default()
            })
            .expect("set p1");
        let mid = driver.step(0.5).expect("mid transition");

        driver.set_blink(0.9).expect("set blink");
        assert_eq!(driver.blink(), 0.9);
        assert_eq!(driver.mood(), Some("p1"));

        let overlaid = driver.values();
        assert_eq!(overlaid["blink_l"], 0.9);
        assert_eq!(overlaid["blink_r"], 0.9);
        assert_eq!(overlaid["a"], mid["a"]);
        assert_eq!(overlaid["b"], mid["b"]);
        assert_eq!(overlaid["s"], mid["s"]);

        let stepped = driver.step(0.25).expect("step while blinking");
        assert_eq!(stepped["blink_l"], 0.9);
        assert_eq!(stepped["blink_r"], 0.9);
        assert_eq!(driver.mood(), Some("p1"));

        // Snapshot keeps underlying un-overlaid controls consistent with physics.
        let snap = driver.snapshot();
        assert_eq!(snap.blink, 0.9);
        assert_eq!(snap.controls["blink_l"], 0.0);
        assert_eq!(snap.controls["blink_r"], 0.0);
        let json = serde_json::to_string(&snap).expect("serialize with blink");
        let decoded: DriverState = serde_json::from_str(&json).expect("deserialize with blink");
        let restored = Driver::restore(Arc::clone(&rig), decoded).expect("restore with blink");
        assert_eq!(restored.blink(), 0.9);
        assert_eq!(restored.values(), driver.values());
        assert_eq!(restored.mood(), Some("p1"));

        // Invalid blink values are rejected without mutating state.
        assert!(driver.set_blink(-0.1).is_err());
        assert!(driver.set_blink(1.1).is_err());
        assert!(driver.set_blink(f32::NAN).is_err());
        assert_eq!(driver.blink(), 0.9);

        // Zero releases the temporary override.
        driver.set_blink(0.0).expect("release blink");
        assert_eq!(driver.blink(), 0.0);
        assert_eq!(driver.values()["blink_l"], 0.0);
        assert_eq!(driver.values()["blink_r"], 0.0);

        // Failed absolute set preserves active blink; successful set clears it.
        driver.set_blink(0.8).expect("re-enable blink");
        assert!(driver
            .set(Intent {
                wind: 2.0,
                ..Intent::default()
            })
            .is_err());
        assert_eq!(driver.blink(), 0.8);

        let mut wink_weights = Values::new();
        wink_weights.insert("wink".to_string(), 1.0);
        let after_set = driver
            .set(Intent {
                weights: wink_weights,
                ..Intent::default()
            })
            .expect("set wink");
        assert_eq!(driver.blink(), 0.0);
        assert!((after_set["blink_l"] - 0.7).abs() < 1e-6);
        assert_eq!(after_set["blink_r"], 0.0);
        assert_eq!(driver.mood(), Some("wink"));

        // Rigs without blink_l/blink_r accept set_blink without injecting unknown channels.
        let mut plain = Driver::new(test_rig());
        plain.set_blink(0.6).expect("blink on rig without channels");
        assert_eq!(plain.blink(), 0.6);
        let plain_vals = plain.values();
        assert!(!plain_vals.contains_key("blink_l"));
        assert!(!plain_vals.contains_key("blink_r"));
    }

    #[test]
    fn mood_matches_neutral_preset_and_blended_targets() {
        let mut driver = Driver::new(rig_with_blink());
        assert_eq!(driver.mood(), Some(""));

        let mut p1 = Values::new();
        p1.insert("p1".to_string(), 1.0);
        driver
            .set(Intent {
                weights: p1,
                transition: 1.0,
                ..Intent::default()
            })
            .expect("set p1");
        assert_eq!(driver.mood(), Some("p1"));

        driver.set_wind(0.5).expect("wind");
        driver.set_blink(0.75).expect("blink");
        driver.step(0.1).expect("step");
        assert_eq!(driver.mood(), Some("p1"));

        let mut blended = Values::new();
        blended.insert("p1".to_string(), 0.5);
        blended.insert("p2".to_string(), 0.5);
        driver
            .set(Intent {
                weights: blended,
                ..Intent::default()
            })
            .expect("set blended");
        assert_eq!(driver.mood(), None);

        let mut partial = Values::new();
        partial.insert("p1".to_string(), 0.5);
        driver
            .set(Intent {
                weights: partial,
                ..Intent::default()
            })
            .expect("set partial");
        assert_eq!(driver.mood(), None);

        let mut with_viseme = Values::new();
        with_viseme.insert("p1".to_string(), 1.0);
        driver
            .set(Intent {
                weights: with_viseme,
                viseme: Some("v1".to_string()),
                ..Intent::default()
            })
            .expect("set preset with viseme");
        assert_eq!(driver.mood(), None);

        driver.set(Intent::default()).expect("reset neutral");
        assert_eq!(driver.mood(), Some(""));
    }

    #[test]
    fn restore_defaults_missing_blink_and_validates_range() {
        let rig = rig_with_blink();
        let mut driver = Driver::new(Arc::clone(&rig));
        driver
            .set(Intent {
                wind: 0.3,
                ..Intent::default()
            })
            .expect("set");
        driver.step(0.1).expect("step");

        let mut legacy = serde_json::to_value(driver.snapshot()).expect("to_value");
        legacy.as_object_mut().expect("object").remove("blink");
        let legacy_state: DriverState =
            serde_json::from_value(legacy).expect("deserialize legacy state");
        let restored = Driver::restore(Arc::clone(&rig), legacy_state).expect("restore legacy");
        assert_eq!(restored.blink(), 0.0);
        assert_eq!(restored.values(), driver.values());

        let mut bad_high = serde_json::to_value(driver.snapshot()).expect("to_value");
        bad_high["blink"] = serde_json::json!(1.2);
        let state: DriverState = serde_json::from_value(bad_high).expect("parse high blink");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());

        let mut bad_low = serde_json::to_value(driver.snapshot()).expect("to_value");
        bad_low["blink"] = serde_json::json!(-0.1);
        let state: DriverState = serde_json::from_value(bad_low).expect("parse low blink");
        assert!(Driver::restore(Arc::clone(&rig), state).is_err());
    }
}
