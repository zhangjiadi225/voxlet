//! Serializable layer definitions and validation rules for live particle rig editing.

use std::collections::BTreeSet;

use super::*;

/// Maximum number of simultaneous live edit layers permitted per frame.
pub const MAX_LAYERS: usize = 64;
/// Minimum local influence radius in native canvas pixels.
pub const MIN_RADIUS: f32 = 12.0;
/// Maximum local influence radius in native canvas pixels.
pub const MAX_RADIUS: f32 = 400.0;
/// Minimum color blend factor.
pub const MIN_MIX: f32 = 0.0;
/// Maximum color blend factor.
pub const MAX_MIX: f32 = 1.0;
/// Minimum per-axis local scale factor.
pub const MIN_SCALE: f32 = 0.75;
/// Maximum per-axis local scale factor.
pub const MAX_SCALE: f32 = 1.25;
/// Minimum local rotation angle in degrees.
pub const MIN_ANGLE_DEG: f32 = -30.0;
/// Maximum local rotation angle in degrees.
pub const MAX_ANGLE_DEG: f32 = 30.0;
/// Minimum motion oscillator frequency in Hz.
pub const MIN_HZ: f32 = 0.05;
/// Maximum motion oscillator frequency in Hz.
pub const MAX_HZ: f32 = 4.0;
/// Minimum motion oscillator phase offset in degrees.
pub const MIN_PHASE_DEG: f32 = -360.0;
/// Maximum motion oscillator phase offset in degrees.
pub const MAX_PHASE_DEG: f32 = 360.0;
/// Maximum combined per-axis displacement as a fraction of the layer radius.
pub const MAX_DISPLACEMENT_RATIO: f32 = 0.35;

fn default_mix() -> f32 {
    1.0
}

/// Non-destructive live edit layer anchored to a single addressable particle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layer {
    /// Stable source particle identity anchoring this layer.
    pub key: ParticleKey,
    /// Influence radius in native pixels within `[12.0, 400.0]` for local brush, shape, and motion.
    pub radius: f32,
    /// Optional color edit component (`None` when disabled).
    #[serde(default)]
    pub color: Option<Color>,
    /// Optional continuous local shape deformation (`None` when disabled).
    #[serde(default)]
    pub shape: Option<Shape>,
    /// Optional periodic or channel-driven local motion (`None` when disabled).
    #[serde(default)]
    pub motion: Option<Motion>,
}

/// Spatial extent of a [`Color`] edit relative to its anchor particle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    /// Edit only the exact addressed source pixel, including while occluded.
    Point,
    /// Radial brush falloff within the layer radius, confined to the same owning part.
    Brush,
    /// Edit all source pixels belonging to the same owning part.
    Part,
}

/// Source-pixel color edit that preserves source alpha.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Color {
    /// Target straight-RGB color `[r, g, b]`.
    pub rgb: [u8; 3],
    /// Spatial scope of the color edit.
    pub scope: Scope,
    /// Blend factor in `[0.0, 1.0]` (defaults to `1.0`).
    #[serde(default = "default_mix")]
    pub mix: f32,
    /// Preserves source shading luminance while shifting color when `true` (defaults to `false`).
    #[serde(default)]
    pub tint: bool,
}

/// Continuous local geometric deformation centered at the layer's projected anchor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shape {
    /// Static translation offset `[dx, dy]` in native pixels (defaults to `[0.0, 0.0]`).
    pub offset: [f32; 2],
    /// Absolute local scale `[sx, sy]` within `[0.75, 1.25]` (defaults to `[1.0, 1.0]`).
    pub scale: [f32; 2],
    /// Local rotation in degrees within `[-30.0, 30.0]` (defaults to `0.0`).
    pub angle: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            offset: [0.0, 0.0],
            scale: [1.0, 1.0],
            angle: 0.0,
        }
    }
}

/// Waveform used by a periodic [`Motion`] oscillator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Wave {
    /// Sinusoidal oscillation along the amplitude vector.
    #[default]
    Sine,
    /// Elliptical orbit driven by sine and cosine quadrature.
    Orbit,
}

/// Local motion component driven either by a periodic waveform or a named live rig channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    /// Peak displacement amplitude `[ax, ay]` in native pixels.
    pub amplitude: [f32; 2],
    /// Oscillator frequency in Hz within `[0.05, 4.0]`.
    pub hz: f32,
    /// Oscillator phase offset in degrees within `[-360.0, 360.0]` (defaults to `0.0`).
    #[serde(default)]
    pub phase: f32,
    /// Oscillator waveform (defaults to [`Wave::Sine`]).
    #[serde(default)]
    pub kind: Wave,
    /// Optional declared rig channel name; when `Some`, replaces the oscillator with that channel's live value.
    #[serde(default)]
    pub channel: Option<String>,
}

impl Layer {
    /// Validates this layer's key, component ranges, channel reference, and displacement budget against `rig`.
    pub fn validate(&self, rig: &Rig) -> Result<(), String> {
        self.validate_with_key(rig).map(|_| ())
    }

    fn validate_with_key(&self, rig: &Rig) -> Result<[u32; 2], String> {
        let xy = super::check_key(rig, &self.key)?;

        if self.color.is_none() && self.shape.is_none() && self.motion.is_none() {
            return Err("layer must specify at least one of color, shape, or motion".into());
        }

        check_range("radius", self.radius, MIN_RADIUS, MAX_RADIUS)?;

        if let Some(color) = &self.color {
            check_range("color.mix", color.mix, MIN_MIX, MAX_MIX)?;
        }

        if let Some(shape) = &self.shape {
            check_finite("shape.offset[0]", shape.offset[0])?;
            check_finite("shape.offset[1]", shape.offset[1])?;
            check_range("shape.scale[0]", shape.scale[0], MIN_SCALE, MAX_SCALE)?;
            check_range("shape.scale[1]", shape.scale[1], MIN_SCALE, MAX_SCALE)?;
            check_range("shape.angle", shape.angle, MIN_ANGLE_DEG, MAX_ANGLE_DEG)?;
        }

        if let Some(motion) = &self.motion {
            check_finite("motion.amplitude[0]", motion.amplitude[0])?;
            check_finite("motion.amplitude[1]", motion.amplitude[1])?;
            check_range("motion.hz", motion.hz, MIN_HZ, MAX_HZ)?;
            check_range("motion.phase", motion.phase, MIN_PHASE_DEG, MAX_PHASE_DEG)?;
            if let Some(channel) = &motion.channel {
                if !rig.channels().contains_key(channel) {
                    return Err(format!("unknown motion channel '{channel}'"));
                }
            }
        }

        if self.shape.is_some() || self.motion.is_some() {
            let offset = self.shape.as_ref().map_or([0.0, 0.0], |s| s.offset);
            let amplitude = self.motion.as_ref().map_or([0.0, 0.0], |m| m.amplitude);
            let max_disp = self.radius * MAX_DISPLACEMENT_RATIO;
            for (axis, axis_name) in ["x", "y"].into_iter().enumerate() {
                let total = offset[axis].abs() + amplitude[axis].abs();
                if !total.is_finite() || total > max_disp {
                    return Err(format!(
                        "combined {axis_name} displacement {total} exceeds radius*0.35 limit {max_disp}"
                    ));
                }
            }
        }

        Ok(xy)
    }
}

/// Validates a full layer stack against `rig`, checking the live layer budget and key uniqueness.
pub fn validate_layers(rig: &Rig, layers: &[Layer]) -> Result<(), String> {
    if layers.len() > MAX_LAYERS {
        return Err(format!(
            "layer count {} exceeds maximum of {MAX_LAYERS}",
            layers.len()
        ));
    }

    let mut seen = BTreeSet::new();
    for (idx, layer) in layers.iter().enumerate() {
        let xy = layer
            .validate_with_key(rig)
            .map_err(|err| format!("layer[{idx}]: {err}"))?;
        if !seen.insert(xy) {
            return Err(format!(
                "layer[{idx}]: duplicate layer for pixel ({}, {})",
                xy[0], xy[1]
            ));
        }
    }

    Ok(())
}

fn check_finite(name: &str, value: f32) -> Result<(), String> {
    if !value.is_finite() {
        return Err(format!("{name} must be finite, got {value}"));
    }
    Ok(())
}

fn check_range(name: &str, value: f32, min: f32, max: f32) -> Result<(), String> {
    check_finite(name, value)?;
    if !(min..=max).contains(&value) {
        return Err(format!("{name} {value} out of range [{min}, {max}]"));
    }
    Ok(())
}
