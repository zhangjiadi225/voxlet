//! Deterministic, IO-free native media playback plans.
mod timeline;

#[cfg(test)]
mod tests;

pub use crate::packet::MediaPacket;
pub use timeline::{MediaFramePlan, MediaSessionSim, ParticleFieldPlan, VisibleLayerPlan};
