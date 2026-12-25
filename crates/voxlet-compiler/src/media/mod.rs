//! Filesystem boundary for native-resolution media manifests and lossless frame data.
mod layers;
pub mod storage;
pub mod validate;

pub use layers::{composite_linear, AnchorMode};
pub(crate) use layers::{save_sample, write_asset, SampleInput};
pub use validate::{validate_asset_library, validate_media_asset, validate_video_project};
