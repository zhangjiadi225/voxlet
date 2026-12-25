//! Pure Rust authoring operations shared by the CLI, agent tools and optional device compilers.
//! The dependency points from authoring into the simulation and compiler, never into a GPU.
pub mod guard;
pub mod playback;
pub mod query;
#[cfg(not(target_arch = "wasm32"))]
pub mod repository;
pub mod scene;
