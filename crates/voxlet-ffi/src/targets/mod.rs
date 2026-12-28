#[cfg(all(feature = "player", not(target_arch = "wasm32")))]
pub mod c_abi;

#[cfg(all(feature = "player", target_os = "android"))]
pub mod android_jni;

#[cfg(target_arch = "wasm32")]
pub mod wasm;
