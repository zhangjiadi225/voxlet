//! NSH-inspired Cross-Platform Host Embedding FFI (`voxlet-ffi`).
//!
//! Directory layout:
//! - [`runtime`] — Platform-agnostic engine runtime, bundle loading, telemetry & particle analyzer.
//! - [`targets`] — Target-specific bindings: `c_abi` (iOS/macOS/C++), `android_jni` (`voxlet.aar`), `wasm` (`@voxlet/web`).

#[cfg(feature = "player")]
pub mod runtime;
pub mod targets;

#[cfg(feature = "player")]
pub use runtime::{EmbeddedSurfaceState, VoxletEngineRuntime};

#[cfg(all(feature = "player", not(target_arch = "wasm32")))]
pub use targets::c_abi::*;

#[cfg(all(feature = "player", target_os = "android"))]
pub use targets::android_jni::*;

#[cfg(all(feature = "player", target_arch = "wasm32"))]
pub use targets::wasm::WasmVoxletEngine;
