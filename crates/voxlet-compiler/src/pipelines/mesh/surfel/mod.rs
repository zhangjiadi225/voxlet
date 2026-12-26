//! Hollow 3D Surface Particle Shell (`SurfelAsset`) offline compilation pipeline.

mod grid;
pub(crate) use grid::FlatSpatialGrid;
mod sample;

pub(crate) use sample::{pack_oriented, OrientedSkin};
pub use sample::{bake_animated_glb_to_surfel, bake_mesh_to_surfel};
