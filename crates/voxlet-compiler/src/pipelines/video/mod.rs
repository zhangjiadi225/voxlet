//! Native-resolution project workflows. The sprite video path retains its own cadence and palette.
pub mod adapter;
mod extract;
mod ingest;
mod publish;
mod shots;

#[cfg(test)]
mod tests;

pub use adapter::{
    AdapterFrame, AdapterRequest, AdapterResult, BuiltinBoxGrabAdapter, BuiltinLumaMatteAdapter,
    VideoAdapter, VideoAdapterSpec, ADAPTER_PROTOCOL,
};
pub use extract::{extract_video_layers, ExtractOptions};
pub use ingest::{ingest_frames_as_video_project, ingest_video_project, IngestOptions};
pub use publish::{
    promote_assets_to_library, rebuild_asset_catalog, search_asset_library, AssetQuery,
    PromoteOptions, ReviewedSlice,
};
pub use shots::{
    detect_shots_from_frames, render_review_contact_sheet, ReviewCell, ReviewSheet, ShotOrRange,
};
