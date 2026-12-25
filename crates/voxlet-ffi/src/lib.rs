//! NSH-inspired Cross-Platform Host Embedding FFI (`voxlet-ffi`).
//!
//! Directory layout:
//! - [`runtime`] — Platform-agnostic engine runtime, bundle loading, telemetry & particle analyzer.
//! - [`targets`] — Target-specific bindings: `c_abi` (iOS/macOS/C++), `android_jni` (`voxlet.aar`), `wasm` (`@voxlet/web`).

pub mod runtime;
pub mod targets;

pub use runtime::{EmbeddedSurfaceState, VoxletEngineRuntime};

#[cfg(not(target_arch = "wasm32"))]
pub use targets::c_abi::*;

#[cfg(target_os = "android")]
pub use targets::android_jni::*;

#[cfg(target_arch = "wasm32")]
pub use targets::wasm::WasmVoxletEngine;
