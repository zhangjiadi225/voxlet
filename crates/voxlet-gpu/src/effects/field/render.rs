use super::{Cloud, Sample};
use crate::effects::{blended_pipeline, Batch};
use std::sync::Arc;
use wgpu::{util::DeviceExt, BindGroup, BindGroupLayout, Device, Queue, RenderPipeline};

pub(in crate::effects) struct Fields {
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    parameters: Batch,
    data: Vec<[[f32; 4]; 16]>,
    points: Vec<(Cloud, BindGroup)>,
    empty: BindGroup,
    draws: Vec<(u32, Option<usize>)>,
}

fn bind(device: &Device, layout: &BindGroupLayout, points: &[[[f32; 4]; 2]]) -> BindGroup {
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("voxlet-field-surface"),
        contents: bytemuck::cast_slice(points),
        usage: wgpu::BufferUsages::STORAGE,
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("voxlet-field-binding"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
}

impl Fields {
    pub(in crate::effects) fn new(device: &Device, scene: &BindGroupLayout) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxlet-field-models"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline = blended_pipeline(
            device,
            scene,
            concat!(
                include_str!("../../shaders/common.wgsl"),
                "\n",
                include_str!("../../shaders/field.wgsl")
            ),
            "voxlet-field",
            Some(&layout),
            wgpu::BlendState::ALPHA_BLENDING,
            &wgpu::vertex_attr_array![
                0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,
                8=>Float32x4,9=>Float32x4,10=>Float32x4,11=>Float32x4,12=>Float32x4,13=>Float32x4,14=>Float32x4,15=>Float32x4,
            ],
        );
        let empty = bind(device, &layout, &[[[0.; 4]; 2]]);
        Self {
            layout,
            pipeline,
            empty,
            parameters: Batch::default(),
            data: Vec::new(),
            points: Vec::new(),
            draws: Vec::new(),
        }
    }

    pub(in crate::effects) fn submit(&mut self, device: &Device, queue: &Queue, fields: &[Sample]) {
        self.draws.clear();
        self.points.retain(|(c, _)| Arc::strong_count(c) > 1);
        self.data.clear();
        for f in fields {
            self.data.push(f.data);
            let slot = f.cloud.as_ref().map(|cloud| {
                self.points
                    .iter()
                    .position(|(p, _)| Arc::ptr_eq(p, cloud))
                    .unwrap_or_else(|| {
                        self.points
                            .push((cloud.clone(), bind(device, &self.layout, cloud)));
                        self.points.len() - 1
                    })
            });
            self.draws.push((6 * f.count, slot));
        }
        self.parameters
            .write(device, queue, bytemuck::cast_slice(&self.data));
    }
    pub(in crate::effects) fn visible(&self) -> bool {
        !self.draws.is_empty()
    }
    pub(in crate::effects) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, scene: &BindGroup) {
        if self.draws.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, scene, &[]);
        pass.set_vertex_buffer(0, self.parameters.buffer.as_ref().unwrap().slice(..));
        for (i, &(vertices, slot)) in self.draws.iter().enumerate() {
            let group = slot.map(|s| &self.points[s].1).unwrap_or(&self.empty);
            pass.set_bind_group(1, group, &[]);
            pass.draw(0..vertices, i as u32..i as u32 + 1);
        }
    }
}
