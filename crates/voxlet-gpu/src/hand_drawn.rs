//! Opt-in proof of a decoded drawing, without the world camera, depth, art
//! ticks or post-processing. Keep the upload alive across sizes and mattes.
use crate::{pipelines, readback::readback_texture_rgba8, GpuError};
use wgpu::util::DeviceExt;
use wgpu::{TextureFormat, TextureUsages};

const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

/// Single-image RGBA8 proof. Output is straight sRGB, ready for PNG encoding.
pub struct HandDrawnProof {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    input: wgpu::TextureView,
    pub adapter_info: wgpu::AdapterInfo,
}

fn check_size(device: &wgpu::Device, [w, h]: [u32; 2]) -> Result<(), GpuError> {
    let max = device.limits().max_texture_dimension_2d;
    if w == 0 || h == 0 || w > max || h > max {
        return Err(GpuError::Inspection(
            "invalid drawing dimensions for device",
        ));
    }
    Ok(())
}

impl HandDrawnProof {
    pub fn new_headless(size: [u32; 2], rgba: &[u8]) -> Result<Self, GpuError> {
        let (device, queue, adapter_info) = pollster::block_on(crate::headless::headless_device())?;
        check_size(&device, size)?;
        if rgba.len() != size[0] as usize * size[1] as usize * 4 {
            return Err(GpuError::Inspection("drawing requires a full RGBA8 canvas"));
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hand-drawn-proof"),
            source: wgpu::ShaderSource::Wgsl(pipelines::HAND_DRAWN_WGSL_SOURCE.into()),
        });
        let pipeline = pipelines::flat_pipeline(&device, &module, "full", "proof", FORMAT, None);
        let tex = pipelines::texture(
            &device,
            size,
            "drawing",
            FORMAT,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        );
        queue.write_texture(
            tex.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size[0] * 4),
                rows_per_image: None,
            },
            tex.size(),
        );
        Ok(Self {
            device,
            queue,
            adapter_info,
            pipeline,
            input: tex.create_view(&Default::default()),
        })
    }

    /// Fit the source to the output rectangle, then translate in output pixels.
    pub fn render(
        &self,
        size: [u32; 2],
        offset: [f32; 2],
        background: [u8; 4],
    ) -> Result<Vec<u8>, GpuError> {
        check_size(&self.device, size)?;
        if !offset.iter().all(|v| v.is_finite()) {
            return Err(GpuError::Inspection("non-finite drawing offset"));
        }
        let [r, g, b, a] = background.map(|c| c as f32 / 255.);
        let params = [
            size[0] as f32,
            size[1] as f32,
            offset[0],
            offset[1],
            r,
            g,
            b,
            a,
        ];
        let uniform = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("drawing-params"),
                contents: bytemuck::cast_slice(&params),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("drawing-inputs"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.input),
                },
            ],
        });
        let out = pipelines::texture(
            &self.device,
            size,
            "drawing-output",
            FORMAT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        );
        let view = out.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("drawing-proof"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit([encoder.finish()]);
        readback_texture_rgba8(&self.device, &self.queue, &out, size[0], size[1])
    }
}
