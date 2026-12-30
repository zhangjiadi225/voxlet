//! Optional, output-resolution processing. Only grade users allocate an extra
//! composition target. Only a sampled light field needs HDR textures or compute.
mod controls;
mod field;
mod packing;
mod shadow;

use crate::pipelines;
pub use controls::*;
use field::Field;
use wgpu::{BindingResource, Device, TextureFormat, TextureView};

const GRADE: &str = concat!(
    include_str!("../../shaders/srgb.wgsl"),
    include_str!("../../shaders/light/grade.wgsl")
);

pub(crate) struct Processor {
    format: TextureFormat,
    size: [u32; 2],
    pub scene: TextureView,
    grade: wgpu::Buffer,
    plain: Option<wgpu::RenderPipeline>,
    field: Option<Field>,
    shadows: Option<shadow::Shadows>,
}

impl Processor {
    pub(crate) fn prepare<'a>(
        slot: &'a mut Option<Box<Self>>,
        device: &Device,
        format: TextureFormat,
        size: [u32; 2],
        state: &PostState,
    ) -> Option<&'a mut Self> {
        if !state.active() {
            *slot = None;
            return None;
        }
        let processor = slot.get_or_insert_with(|| {
            Box::new(Self {
                format,
                size,
                scene: target(device, size, format),
                grade: uniform(device, size_of::<packing::Grade>() as u64),
                plain: None,
                field: None,
                shadows: None,
            })
        });
        if size != processor.size {
            processor.scene = target(device, size, format);
            processor.size = size;
        }
        Some(processor)
    }

    pub(crate) fn encode(
        &mut self,
        device: &Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        output: &TextureView,
        state: &PostState,
        premultiplied: bool,
    ) {
        let g = &state.grade;
        if g.shadows.is_empty() {
            self.shadows = None;
        } else {
            self.shadows
                .get_or_insert_with(|| shadow::Shadows::new(device, self.size, self.format))
                .resize(device, self.size, self.format);
        }
        let graded = self.shadows.as_ref().map_or(output, |s| &s.color);
        let params = packing::Grade {
            adjustments: [g.contrast, g.saturation, g.brightness, g.sepia],
            flags: [
                u32::from(premultiplied),
                u32::from(self.format.has_srgb_suffix()),
                g.shadows.len() as u32,
                0,
            ],
            feather: g.feather,
            frame_feather: g.frame_feather,
            crop: g.crop,
        };
        queue.write_buffer(&self.grade, 0, bytemuck::bytes_of(&params));
        let scene = bind(0, BindingResource::TextureView(&self.scene));
        let grade = bind(1, self.grade.as_entire_binding());
        if let (Some(field), Some(sample)) = (&state.field, &state.sample) {
            let renderer = self
                .field
                .get_or_insert_with(|| Field::new(device, self.format));
            renderer.encode(device, queue, encoder, self.size, field, sample);
            let group = renderer.output_group(device, scene, grade);
            draw(encoder, &renderer.expose, &group, graded, 3, 1);
        } else {
            self.field = None;
            let pipeline = self.plain.get_or_insert_with(|| {
                pipelines::flat_pipeline(
                    device,
                    &module(device, GRADE),
                    "full",
                    "color_grade",
                    self.format,
                    None,
                )
            });
            let group = group(device, &pipeline.get_bind_group_layout(0), &[scene, grade]);
            draw(encoder, pipeline, &group, graded, 3, 1);
        }
        if let Some(shadows) = self.shadows.as_mut() {
            shadows.encode(
                device,
                queue,
                encoder,
                (g, &self.grade),
                &self.scene,
                output,
            );
        }
    }
}

fn target(device: &Device, size: [u32; 2], format: TextureFormat) -> TextureView {
    pipelines::texture(
        device,
        size,
        "post-processing target",
        format,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default())
}

fn module(device: &Device, source: &'static str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("post processing"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

fn uniform(device: &Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("post parameters"),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn bind(binding: u32, resource: BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

fn group(
    device: &Device,
    layout: &wgpu::BindGroupLayout,
    entries: &[wgpu::BindGroupEntry<'_>],
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("post processing"),
        layout,
        entries,
    })
}

fn draw(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    view: &TextureView,
    vertices: u32,
    instances: u32,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("post processing"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..vertices, 0..instances);
}

#[cfg(test)]
mod tests;
