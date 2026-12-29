//! Offscreen rendering, synchronous frame reads and the native video readback queue.

#[cfg(not(target_arch = "wasm32"))]
use crate::readback;
use crate::{
    readback::readback_texture_rgba8, review::DrawPass, GpuError, RenderStats, VoxletGpuRenderer,
};
use voxlet_format::VoxletWorldBundle;
use voxlet_sim::SimFrameSnapshot;

pub(super) async fn headless_device(
) -> Result<(wgpu::Device, wgpu::Queue, wgpu::AdapterInfo), GpuError> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::PRIMARY,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            ..Default::default()
        })
        .await
        .map_err(|error| match error {
            wgpu::RequestAdapterError::NotFound { .. } => GpuError::NoAdapter,
            other => GpuError::RequestDevice(other.to_string()),
        })?;
    let info = adapter.get_info();

    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("voxlet-gpu-device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            ..Default::default()
        })
        .await
        .map_err(|e| GpuError::RequestDevice(e.to_string()))?;

    Ok((device, queue, info))
}

impl VoxletGpuRenderer {
    pub fn new_headless(pixel_upscale: u32) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_headless_async(pixel_upscale))
    }

    pub async fn new_headless_async(pixel_upscale: u32) -> Result<Self, GpuError> {
        let (device, queue, info) = headless_device().await?;
        let mut renderer = Self::with_device(
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            pixel_upscale,
        );
        renderer.adapter_info = Some(info);
        Ok(renderer)
    }

    /// Advances GPU state (including persistent compute particles) without a CPU texture readback.
    pub fn advance_headless_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> RenderStats {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-headless-step"),
            size: wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        self.render_to_view(bundle, snapshot, &view, 32, 32)
    }

    pub fn render_rgba8_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        self.read_frame(bundle, snapshot, width, height, DrawPass::OrderedReadback)
    }

    pub(super) fn read_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        width: u32,
        height: u32,
        pass: DrawPass<'_>,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        #[cfg(not(target_arch = "wasm32"))]
        let start = std::time::Instant::now();
        let out_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-headless-out-tex"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let stats = self.draw_view(bundle, snapshot, &out_view, width, height, pass);
        let rgba = readback_texture_rgba8(&self.device, &self.queue, &out_tex, width, height)?;
        #[cfg(not(target_arch = "wasm32"))]
        let stats = {
            let timed = RenderStats {
                render_readback_ms: Some(start.elapsed().as_secs_f64() * 1000.0),
                ..stats
            };
            self.last_render = Some(timed);
            timed
        };
        Ok((rgba, stats))
    }
}

/// 3-slot pipelined headless RGBA8 readback pool reusing [`readback::AsyncReadbackRing`] so video
/// export overlaps GPU rendering with CPU encoding (GIF / ffmpeg) without per-frame texture stalls.
#[cfg(not(target_arch = "wasm32"))]
pub struct HeadlessFramePipeliner {
    width: u32,
    height: u32,
    textures: Vec<(wgpu::Texture, wgpu::TextureView)>,
    next_slot: usize,
    ring: readback::AsyncReadbackRing<RenderStats>,
}

#[cfg(not(target_arch = "wasm32"))]
impl HeadlessFramePipeliner {
    pub fn new(renderer: &VoxletGpuRenderer, width: u32, height: u32) -> Self {
        let w = width.max(16);
        let h = height.max(16);
        let slot_count = readback::MAX_FRAMES_IN_FLIGHT;
        let textures = (0..slot_count)
            .map(|i| {
                let tex = renderer.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(&format!("voxlet-pipelined-out-{i}")),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: renderer.surface_format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                (tex, view)
            })
            .collect();
        Self {
            width: w,
            height: h,
            textures,
            next_slot: 0,
            ring: readback::AsyncReadbackRing::new(slot_count),
        }
    }

    pub fn is_full(&self) -> bool {
        self.ring.is_full()
    }

    pub fn in_flight(&self) -> usize {
        self.ring.in_flight()
    }

    /// Advance a non-output timeline boundary at the export resolution. Smaller
    /// scratch views would overwrite the main camera's LOD and shatter history.
    /// The previous occupant's texture-to-buffer copy is already queued, so the
    /// same GPU queue may reuse this target even when all readbacks are pending.
    pub fn advance_frame(
        &mut self,
        renderer: &mut VoxletGpuRenderer,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> RenderStats {
        let (_, view) = &self.textures[self.next_slot];
        renderer.draw_view(
            bundle,
            snapshot,
            view,
            self.width,
            self.height,
            DrawPass::Video,
        )
    }

    pub fn submit_frame(
        &mut self,
        renderer: &mut VoxletGpuRenderer,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> Result<(), GpuError> {
        let stats = self.advance_frame(renderer, bundle, snapshot);
        let slot = self.next_slot;
        self.next_slot = (self.next_slot + 1) % self.textures.len();
        let (tex, _) = &self.textures[slot];
        let copy_enc = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-pipelined-copy"),
            });
        self.ring
            .submit(&renderer.device, &renderer.queue, copy_enc, tex, stats)?;
        Ok(())
    }

    pub fn recv_oldest(
        &mut self,
        renderer: &VoxletGpuRenderer,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        self.ring.recv_oldest(&renderer.device)
    }
}
