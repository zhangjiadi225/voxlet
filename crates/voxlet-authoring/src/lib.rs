//! Pure Rust authoring operations shared by the CLI, agent tools and optional device compilers.
//! The dependency points from authoring into the simulation and compiler, never into a GPU.
#[path = "repository/calibration.rs"]
pub mod calibration;
pub mod guard;
pub mod identity;
pub mod playback;
pub mod portable;
pub mod preview;
pub mod query;
#[cfg(not(target_arch = "wasm32"))]
pub mod repository;
pub mod scene;
pub mod shape_math;

fn digest(data: &impl serde::Serialize) -> Result<String, String> {
    let bytes = serde_json::to_vec(data).map_err(|e| e.to_string())?;
    Ok(format!("{:016x}", voxlet_format::fnv1a_64(&bytes)))
}
