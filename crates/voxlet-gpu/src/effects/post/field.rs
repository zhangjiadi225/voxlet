use super::{bind, draw, group, module, packing, uniform, LightField, LightSample};
use crate::pipelines;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use wgpu::{BindGroup, BindingResource, Device, RenderPipeline, TextureFormat, TextureView};

const HDR: TextureFormat = TextureFormat::Rgba16Float;

pub(super) struct Field {
    emit: wgpu::ComputePipeline,
    splat: RenderPipeline,
    reduce: RenderPipeline,
    pub expose: RenderPipeline,
    sampler: wgpu::Sampler,
    frame: wgpu::Buffer,
    sources: Option<(Arc<LightField>, wgpu::Buffer)>,
    points: Option<wgpu::Buffer>,
    pyramid: Option<Pyramid>,
}

struct Pyramid {
    size: [u32; 2],
    levels: Vec<TextureView>,
    downsample: Vec<BindGroup>,
    full: TextureView,
}

impl Field {
    pub fn new(device: &Device, format: TextureFormat) -> Self {
        let emit = module(
            device,
            concat!(
                include_str!("../../shaders/light/common.wgsl"),
                include_str!("../../shaders/light/emit.wgsl")
            ),
        );
        let splat = module(device, include_str!("../../shaders/light/splat.wgsl"));
        let reduce = module(device, include_str!("../../shaders/light/reduce.wgsl"));
        let expose = module(
            device,
            concat!(
                include_str!("../../shaders/srgb.wgsl"),
                include_str!("../../shaders/light/grade.wgsl"),
                include_str!("../../shaders/light/common.wgsl"),
                include_str!("../../shaders/light/expose.wgsl")
            ),
        );
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let blend = wgpu::BlendState {
            color: add,
            alpha: add,
        };
        Self {
            emit: device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("light-field sources"),
                layout: None,
                module: &emit,
                entry_point: Some("emit"),
                compilation_options: Default::default(),
                cache: None,
            }),
            splat: pipelines::flat_pipeline(device, &splat, "splat", "spread", HDR, Some(blend)),
            reduce: pipelines::flat_pipeline(device, &reduce, "full", "reduce", HDR, None),
            expose: pipelines::flat_pipeline(device, &expose, "full", "expose", format, None),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            frame: uniform(device, size_of::<packing::Frame>() as u64),
            sources: None,
            points: None,
            pyramid: None,
        }
    }

    fn pyramid(&self, device: &Device, size: [u32; 2], count: u32) -> Pyramid {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("light-field diffusion"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let levels: Vec<_> = (0..count)
            .map(|level| {
                tex.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let layout = self.reduce.get_bind_group_layout(0);
        let downsample = levels[..levels.len() - 1]
            .iter()
            .map(|view| {
                group(
                    device,
                    &layout,
                    &[
                        bind(0, BindingResource::TextureView(view)),
                        bind(1, BindingResource::Sampler(&self.sampler)),
                    ],
                )
            })
            .collect();
        Pyramid {
            size,
            levels,
            downsample,
            full: tex.create_view(&Default::default()),
        }
    }

    pub fn encode(
        &mut self,
        device: &Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        size: [u32; 2],
        field: &Arc<LightField>,
        sample: &LightSample,
    ) {
        let frame = packing::Frame::new(field, sample, size);
        queue.write_buffer(&self.frame, 0, bytemuck::bytes_of(&frame));

        let lod = field
            .diffusion
            .iter()
            .map(|d| d[0].ceil() as u32)
            .max()
            .unwrap_or(0)
            .min(size[0].max(size[1]).ilog2());
        if self
            .pyramid
            .as_ref()
            .is_none_or(|p| p.size != size || p.levels.len() != 1 + lod as usize)
        {
            self.pyramid = Some(self.pyramid(device, size, 1 + lod));
        }
        let pyramid = self.pyramid.as_ref().unwrap();
        if self
            .sources
            .as_ref()
            .is_none_or(|(source, _)| !Arc::ptr_eq(field, source))
        {
            self.sources = Some((
                field.clone(),
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("light-field sources"),
                    contents: bytemuck::cast_slice(&packing::sources(field)),
                    usage: wgpu::BufferUsages::STORAGE,
                }),
            ));
        }
        // Two vec4s per point, shared by all layers. Grow only at a new peak.
        let size = u64::from(frame.point_count.max(1)) * 32;
        if self.points.as_ref().is_none_or(|b| b.size() < size) {
            self.points = Some(
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("light-field points"),
                    size: size
                        .next_power_of_two()
                        .min(device.limits().max_storage_buffer_binding_size)
                        .min(device.limits().max_buffer_size),
                    usage: wgpu::BufferUsages::STORAGE,
                    mapped_at_creation: false,
                }),
            );
        }
        let points = self.points.as_ref().unwrap();
        if frame.point_count != 0 {
            let emit = group(
                device,
                &self.emit.get_bind_group_layout(0),
                &[
                    bind(0, self.sources.as_ref().unwrap().1.as_entire_binding()),
                    bind(1, points.as_entire_binding()),
                    bind(2, self.frame.as_entire_binding()),
                ],
            );
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("light-field points"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.emit);
            pass.set_bind_group(0, &emit, &[]);
            pass.dispatch_workgroups(frame.point_count.div_ceil(128), 1, 1);
        }
        let splat = group(
            device,
            &self.splat.get_bind_group_layout(0),
            &[bind(0, points.as_entire_binding())],
        );
        draw(
            encoder,
            &self.splat,
            &splat,
            &pyramid.levels[0],
            6,
            frame.point_count,
        );
        for (group, target) in pyramid.downsample.iter().zip(&pyramid.levels[1..]) {
            draw(encoder, &self.reduce, group, target, 3, 1);
        }
    }

    pub fn output_group(
        &self,
        device: &Device,
        scene: wgpu::BindGroupEntry<'_>,
        grade: wgpu::BindGroupEntry<'_>,
    ) -> BindGroup {
        group(
            device,
            &self.expose.get_bind_group_layout(0),
            &[
                scene,
                grade,
                bind(2, self.frame.as_entire_binding()),
                bind(
                    3,
                    BindingResource::TextureView(&self.pyramid.as_ref().unwrap().full),
                ),
                bind(4, BindingResource::Sampler(&self.sampler)),
            ],
        )
    }
}
