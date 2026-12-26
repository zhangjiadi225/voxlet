//! Hollow 3D Surface Particle Shell (`SurfelAsset`) offline compilation pipeline.

mod grid;
mod sample;

pub(crate) use sample::pack_oriented;
pub use sample::{bake_animated_glb_to_surfel, bake_mesh_to_surfel};
