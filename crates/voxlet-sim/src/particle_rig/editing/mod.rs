//! Live particle-identity editing facade and stateful [`Editor`] evaluator.
//!
//! This module coordinates validated color, shape, and motion [`Layer`] edits on top of
//! an [`Actor`] without mutating the underlying [`Rig`] or changing the actor's identity
//! token. Color edits rebuild the actor's authoritative source RGBA buffer only when color
//! inputs change, while shape and motion edits are always composed onto freshly evaluated
//! neutral base displacement fields.

use super::*;

mod color;
mod history;
mod selection;
mod types;
mod warp;

#[cfg(test)]
mod tests;

pub use super::driver::DriverState;
pub use history::*;
pub use selection::*;
pub use types::*;

const MAX_TIME: f64 = 1e9;

/// Stateful live editor owning an [`Actor`], validated edit [`Layer`] stack,
/// deterministic playback timestamp, and reusable warp scratch buffer.
///
/// `Editor` intentionally does not own a [`Driver`] or [`History`]; higher-level
/// session owners manage transitions, undo/redo snapshots, and persistence.
#[derive(Debug)]
pub struct Editor {
    actor: Actor,
    layers: Vec<Layer>,
    time: f64,
    scratch: Vec<[f32; 2]>,
}

impl Editor {
    /// Creates a new editor for `rig` at the neutral rest pose, time `0.0`, with no active layers.
    pub fn new(rig: Arc<Rig>) -> Self {
        Self {
            actor: Actor::new(rig),
            layers: Vec::new(),
            time: 0.0,
            scratch: Vec::new(),
        }
    }

    /// Returns the underlying [`Actor`] reflecting the latest pose, color edits, and warps.
    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// Returns the currently active validated edit layers in application order.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// Returns the current absolute evaluation time in seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Replaces the active edit layer stack after validating all layers against the rig.
    ///
    /// If validation fails, no actor or editor state is mutated. Source pixel colors are
    /// rebuilt only when color-affecting layers change. Shape and motion warps are always
    /// recomposed from the neutral current pose, and removing the last warp restores the
    /// pristine base displacement fields.
    pub fn set_layers(&mut self, layers: Vec<Layer>) -> Result<(), String> {
        types::validate_layers(self.actor.rig(), &layers)?;

        let recolor = !color_layers_equal(&self.layers, &layers);
        let had_warp = has_warp(&self.layers);
        let next_has_warp = has_warp(&layers);

        self.layers = layers;

        if recolor {
            color::rebuild(&mut self.actor, &self.layers);
        }

        if next_has_warp {
            evaluate::evaluate(&mut self.actor);
            warp::compose(&mut self.actor, &self.layers, self.time, &mut self.scratch);
        } else if had_warp {
            evaluate::evaluate(&mut self.actor);
        }

        Ok(())
    }

    /// Applies absolute rig `controls` and absolute playback `time` (in `[0, 1e9]` seconds).
    ///
    /// Invalid times or control values are rejected before mutating any state. When warp
    /// layers are active, pristine base fields are always rebuilt before composing edits
    /// (including when only `time` changes) without duplicating base evaluation when
    /// [`Actor::pose`] already re-evaluated changed controls.
    pub fn evaluate(&mut self, controls: &Values, time: f64) -> Result<(), String> {
        if !time.is_finite() || !(0.0..=MAX_TIME).contains(&time) {
            return Err(format!("time must be finite in [0, {MAX_TIME}]: {time}"));
        }
        let time = if time == 0.0 { 0.0 } else { time };

        // Mirror Actor::pose's change detection so we never evaluate base fields twice.
        let pose_will_change = self.actor.controls.iter().any(|(name, &current)| {
            let raw = controls.get(name).copied().unwrap_or(0.0);
            let next = if raw == 0.0 { 0.0 } else { raw };
            current != next
        });

        self.actor.pose(controls)?;
        self.time = time;

        if has_warp(&self.layers) {
            if !pose_will_change {
                evaluate::evaluate(&mut self.actor);
            }
            warp::compose(&mut self.actor, &self.layers, self.time, &mut self.scratch);
        }

        Ok(())
    }
}

fn has_warp(layers: &[Layer]) -> bool {
    layers
        .iter()
        .any(|layer| layer.shape.is_some() || layer.motion.is_some())
}

fn color_layers_equal(prev: &[Layer], next: &[Layer]) -> bool {
    let mut prev_iter = prev.iter().filter(|layer| layer.color.is_some());
    let mut next_iter = next.iter().filter(|layer| layer.color.is_some());
    loop {
        match (prev_iter.next(), next_iter.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) => {
                let same_color = a.key == b.key && a.color == b.color;
                let brush_radius_changed = matches!(
                    a.color,
                    Some(Color {
                        scope: Scope::Brush,
                        ..
                    })
                ) && a.radius.to_bits() != b.radius.to_bits();
                if !same_color || brush_radius_changed {
                    return false;
                }
            }
            _ => return false,
        }
    }
}
