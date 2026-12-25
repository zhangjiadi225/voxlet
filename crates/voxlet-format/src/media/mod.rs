//! Versioned JSON manifests for native-resolution media, independent of the world codec.
pub mod asset;
pub mod frame;
pub mod layer;
pub mod particle;
pub mod project;

pub use asset::*;
pub use frame::*;
pub use layer::*;
pub use particle::*;
pub use project::*;

pub const MEDIA_SCHEMA_VERSION: u32 = 1;
