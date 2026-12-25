#[cfg(not(target_arch = "wasm32"))]
pub mod c_abi;

#[cfg(target_os = "android")]
pub mod android_jni;

#[cfg(target_arch = "wasm32")]
pub mod wasm;
