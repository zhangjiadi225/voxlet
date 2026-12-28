//! On-demand counters. No queue waits, readback, or per-frame asset walks.
use crate::{RenderStats, VoxletGpuRenderer};

impl VoxletGpuRenderer {
    /// Last submitted draw for this upload. Includes offscreen observations.
    pub fn last_render_stats(&self) -> Option<RenderStats> {
        self.last_render
    }

    /// Logical size of the main scene allocations. Excludes the swapchain,
    /// driver overhead, temporary uploads, effect passes and retained transitions.
    pub fn estimated_scene_bytes(&self) -> u64 {
        let state = &self.surfel_state;
        let surfaces: u64 = state
            .assets
            .iter()
            .map(|s| {
                s.points_buf.size()
                    + s.skin_buf.size()
                    + s.morph_data_buf.as_ref().map_or(0, wgpu::Buffer::size)
            })
            .sum();
        let chunks: u64 = self
            .chunk_meshes
            .iter()
            .map(|m| m.vertex_buf.size() + m.index_buf.size())
            .sum();
        let targets = self.targets.as_ref().map_or(0, |t| {
            // Five RGBA8 and one depth32, plus three RGBA16F and one RGBA8 for EWA.
            u64::from(t.width) * u64::from(t.height) * if t.ewa.is_some() { 52 } else { 24 }
        });
        surfaces
            + chunks
            + targets
            + self.voxel_pool_sbuf.size()
            + self.brick_inst_buf.size()
            + self.card_inst_buf.size()
            + self.shatter_cache.bytes
            + self.morph_cache.bytes
            + state.skin_mats_buf.size()
            + state.morph_weights_buf.size()
            + state
                .pretransformed_buf
                .as_ref()
                .map_or(0, wgpu::Buffer::size)
    }
}
