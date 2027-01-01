//! Generic drivable particle rig runtime (`.vxrig`).
//!
//! This module defines a standalone, domain-agnostic rig representation decoupled from
//! legacy `.vxc` bundles. Controls and [`ParticleKey`] addressing are designed to share
//! a uniform schema across 2D pixel assets and future 3D surface assets without faking
//! unsupported 3D evaluation.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

mod decode;
mod driver;
pub mod editing;
mod evaluate;
mod grid;
mod identity;
mod ink;
mod sample;
mod springs;
mod weights;

#[cfg(test)]
mod tests;

pub use driver::{Driver, Intent};
pub use identity::{Contribution, Hit, Projection};

/// Map from control channel name to scalar value (dense in runtime state, sparse in requests).
pub type Values = BTreeMap<String, f32>;

/// Stable identity of a single addressable source element within a rig asset.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ParticleKey {
    /// Stable content-derived asset key (for example a SHA-256 hex digest, never a file path).
    pub asset: String,
    /// Element address within the asset.
    pub element: Element,
}

/// Address of an individual source element inside a 2D pixel canvas or a 3D surface patch.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Element {
    /// Native canvas pixel coordinate `(x, y)` with `(0, 0)` at top-left, `+x` right, `+y` down.
    Pixel { x: u32, y: u32 },
    /// Surface point address reserved for 3D particle surfaces.
    Surface { patch: String, point_id: String },
}

/// Deserialized `.vxrig` JSON specification header.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spec {
    pub(super) asset: String,
    pub(super) size: [u32; 2],
    pub(super) local: [u32; 4],
    pub(super) step: u32,
    pub(super) parts: Vec<String>,
    pub(super) channels: BTreeMap<String, [f32; 2]>,
    pub(super) fields: Vec<Field>,
    pub(super) overlays: Vec<Overlay>,
    pub(super) presets: BTreeMap<String, Values>,
    pub(super) visemes: BTreeMap<String, Values>,
    pub(super) springs: Vec<Spring>,
}

/// One control axis of a multi-dimensional displacement field or color overlay table.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Axis {
    pub(super) channel: String,
    pub(super) knots: Vec<f32>,
}

/// Dense inverse-displacement field sampled over a grid rectangle.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Field {
    pub(super) local: bool,
    pub(super) rect: [u32; 4],
    pub(super) axes: Vec<Axis>,
    pub(super) offset: usize,
}

/// Tiled premultiplied-RGBA color overlay covering a sub-rectangle inside the local region.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Overlay {
    pub(super) label: String,
    pub(super) rect: [u32; 4],
    pub(super) axes: Vec<Axis>,
    pub(super) offset: usize,
    pub(super) tiles: usize,
    pub(super) tile_count: usize,
}

/// Second-order spring channel driven by weighted kinematic terms.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Spring {
    pub(super) channel: String,
    pub(super) omega: f32,
    pub(super) zeta: f32,
    pub(super) terms: Vec<Term>,
}

/// Single driving term contributing to a [`Spring`] channel.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Term {
    pub(super) source: String,
    pub(super) order: u8,
    pub(super) absolute: bool,
    pub(super) gain: f32,
}

/// Immutable decoded `.vxrig` asset shared across any number of [`Actor`] instances.
#[derive(Debug)]
pub struct Rig {
    pub(super) spec: Spec,
    pub(super) rgba: Vec<u8>,
    pub(super) owners: Vec<u16>,
    pub(super) payload: Vec<u8>,
}

impl Rig {
    /// Canvas dimensions `[width, height]` in native pixels.
    pub fn size(&self) -> [u32; 2] {
        self.spec.size
    }

    /// Stable content-derived asset identifier.
    pub fn asset(&self) -> &str {
        &self.spec.asset
    }

    /// Declared control channels mapped to their `[min, max]` ranges.
    pub fn channels(&self) -> &BTreeMap<String, [f32; 2]> {
        &self.spec.channels
    }

    /// Immutable source straight-RGBA8 pixel buffer (`width * height * 4` bytes, row-major).
    pub fn source(&self) -> &[u8] {
        &self.rgba
    }

    /// Part name table indexed by per-pixel owner IDs (`parts[0]` is reserved empty background).
    pub fn parts(&self) -> &[String] {
        &self.spec.parts
    }

    /// Secondary local deformation region `[x0, y0, width, height]` in native canvas pixels.
    pub fn local(&self) -> [u32; 4] {
        self.spec.local
    }

    /// Grid sample stride in pixels shared by the global and local displacement grids.
    pub fn step(&self) -> u32 {
        self.spec.step
    }
}

/// Independent runtime instance of a [`Rig`] holding evaluated deformation grids,
/// composed local ink overlays, and per-actor source pixel edits.
#[derive(Debug)]
pub struct Actor {
    pub(super) rig: Arc<Rig>,
    pub(super) token: Arc<()>,
    pub(super) rgba: Vec<u8>,
    pub(super) controls: Values,
    pub(super) outer: Vec<[f32; 2]>,
    pub(super) inner: Vec<[f32; 2]>,
    pub(super) ink: Vec<[f32; 4]>,
    pub(super) labels: Vec<u16>,
    pub(super) revision: u64,
}

impl Actor {
    /// Creates a new actor at the rest pose (all declared channels zeroed) and evaluates
    /// its initial displacement grids and local overlay buffers.
    pub fn new(rig: Arc<Rig>) -> Self {
        let rgba = rig.rgba.clone();
        let controls: Values = rig
            .spec
            .channels
            .keys()
            .map(|name| (name.clone(), 0.0))
            .collect();

        let outer_dims = grid_size(rig.spec.size, rig.spec.step);
        let outer_len = (outer_dims[0] as usize).saturating_mul(outer_dims[1] as usize);

        let local_size = [rig.spec.local[2], rig.spec.local[3]];
        let inner_dims = grid_size(local_size, rig.spec.step);
        let inner_len = (inner_dims[0] as usize).saturating_mul(inner_dims[1] as usize);
        let local_pixels = (local_size[0] as usize).saturating_mul(local_size[1] as usize);

        let mut actor = Self {
            rig,
            token: Arc::new(()),
            rgba,
            controls,
            outer: vec![[0.0, 0.0]; outer_len],
            inner: vec![[0.0, 0.0]; inner_len],
            ink: vec![[0.0, 0.0, 0.0, 0.0]; local_pixels],
            labels: vec![0; local_pixels],
            revision: 0,
        };
        evaluate::evaluate(&mut actor);
        actor
    }

    /// Underlying immutable [`Rig`] asset.
    pub fn rig(&self) -> &Rig {
        &self.rig
    }

    /// Unique immutable identity token for this actor instance (used by GPU renderers to
    /// verify instance binding without relying on raw pointer addresses).
    pub fn token(&self) -> &Arc<()> {
        &self.token
    }

    /// Current dense control values evaluated on this actor.
    pub fn controls(&self) -> &Values {
        &self.controls
    }

    /// Authoritative per-actor straight-RGBA8 pixel buffer incorporating any paint edits.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Evaluated global inverse-displacement grid (`[dx, dy]` in pixels).
    pub fn outer(&self) -> &[[f32; 2]] {
        &self.outer
    }

    /// Evaluated local inverse-displacement grid (`[dx, dy]` in pixels).
    pub fn inner(&self) -> &[[f32; 2]] {
        &self.inner
    }

    /// Composed local overlay buffer (`local.w * local.h`, premultiplied RGB in `0..=255`
    /// and coverage alpha in `0..=1`).
    pub fn ink(&self) -> &[[f32; 4]] {
        &self.ink
    }

    /// Monotonic counter incremented when the actor's authoritative `rgba` buffer is edited.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

/// Computes the sample grid dimensions covering `size` pixels at stride `step`.
pub(super) fn grid_size(size: [u32; 2], step: u32) -> [u32; 2] {
    if step == 0 || size[0] == 0 || size[1] == 0 {
        return [0, 0];
    }
    [
        (size[0] - 1).div_ceil(step) + 1,
        (size[1] - 1).div_ceil(step) + 1,
    ]
}
