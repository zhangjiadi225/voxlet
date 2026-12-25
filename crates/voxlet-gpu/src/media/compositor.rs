use super::{textures::texture, MediaBackdrop};
use bytemuck::{Pod, Zeroable};
use voxlet_format::media::{BlendMode, ColorSpaceTag};
use voxlet_sim::media::{MediaFramePlan, VisibleLayerPlan};
use wgpu::util::DeviceExt;
use wgpu::{Device, RenderPipeline, TextureFormat, TextureUsages, TextureView};

pub(super) const HDR: TextureFormat = TextureFormat::Rgba16Float;
const OUTPUT: TextureFormat = TextureFormat::Rgba8Unorm;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub(super) struct Params {
    pub canvas: [f32; 4],
    pub rect: [f32; 4],
    pub affine: [f32; 4],
    pub placement: [f32; 4],
    pub flags: [u32; 4],
    pub backdrop: [f32; 4],
    pub field: [f32; 4],
    pub splat: [f32; 4],
    pub random: [u32; 4],
}

impl Params {
    pub fn background(plan: &MediaFramePlan, backdrop: MediaBackdrop) -> Self {
        let [width, height] = plan.canvas;
        Self {
            canvas: [
                width as f32,
                height as f32,
                u8::from(plan.color_space == ColorSpaceTag::Bt709) as f32,
                u8::from(matches!(backdrop, MediaBackdrop::Checkerboard)) as f32,
            ],
            backdrop: match backdrop {
                MediaBackdrop::Solid(rgba) => rgba.map(|v| v as f32 / 255.0),
                _ => [0.; 4],
            },
            rect: [0., 0., width as f32, height as f32],
            affine: [1., 0., 0., 1.],
            placement: [0., 0., 1., 0.],
            ..Default::default()
        }
    }

    pub fn set_layer(&mut self, layer: &VisibleLayerPlan, mix: f32) {
        let r = layer.sample.rect;
        let [xx, xy, yx, yy, tx, ty] = layer.transform_2d;
        self.rect = [r.x as f32, r.y as f32, r.width as f32, r.height as f32];
        self.affine = [xx, xy, yx, yy];
        self.placement = [tx, ty, layer.opacity, mix];
        self.flags[0] = match layer.blend {
            BlendMode::Over => 0,
            BlendMode::Add => 1,
            BlendMode::Screen => 2,
        };
        self.flags[1] = u32::from(layer.sample.emission.is_some());
    }

    pub fn pixel_aligned([xx, xy, yx, yy, tx, ty]: [f32; 6]) -> bool {
        (xx - 1.).abs() < 1e-5
            && xy.abs() < 1e-5
            && yx.abs() < 1e-5
            && (yy - 1.).abs() < 1e-5
            && (tx - tx.round()).abs() < 1e-4
            && (ty - ty.round()).abs() < 1e-4
    }
}

pub(super) struct Targets {
    pub hdr_a: TextureView,
    pub hdr_b: TextureView,
    pub scratch: Option<TextureView>,
    pub output: wgpu::Texture,
}

impl Targets {
    pub fn new(device: &Device, size: [u32; 2]) -> Self {
        Self {
            hdr_a: Self::hdr(device, size),
            hdr_b: Self::hdr(device, size),
            scratch: None,
            output: texture(
                device,
                size,
                "media-output",
                OUTPUT,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            ),
        }
    }

    pub fn hdr(device: &Device, size: [u32; 2]) -> TextureView {
        texture(
            device,
            size,
            "media-hdr",
            HDR,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&Default::default())
    }
}

pub(super) fn pipeline(
    device: &Device,
    module: &wgpu::ShaderModule,
    vertex: &str,
    fragment: &str,
    format: TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fragment),
        layout: None,
        vertex: wgpu::VertexState {
            module,
            entry_point: Some(vertex),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
        cache: None,
    })
}

pub(super) struct Compositor {
    pub background: RenderPipeline,
    pub layer: RenderPipeline,
    pub particles: RenderPipeline,
    pub resolve: RenderPipeline,
    pub output: RenderPipeline,
    pub sampler: wgpu::Sampler,
}

impl Compositor {
    pub fn new(device: &Device, module: &wgpu::ShaderModule) -> Self {
        let full = |name| pipeline(device, module, "full", name, HDR, None);
        Self {
            background: full("background"),
            layer: full("layer"),
            particles: full("particles"),
            resolve: full("resolve"),
            output: pipeline(device, module, "full", "output_rgba", OUTPUT, None),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("media-linear"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
        }
    }
}

/// Each draw binds an immutable copy. Later layers never overwrite an earlier
/// pass's transform or color-space settings before the command buffer submits.
pub(super) struct Frame<'a> {
    pub device: &'a Device,
    pub encoder: wgpu::CommandEncoder,
    pub params: Params,
    pub compositor: &'a Compositor,
}

impl Frame<'_> {
    pub fn draw(
        &mut self,
        pipeline: &RenderPipeline,
        target: &TextureView,
        textures: &[(u32, &TextureView)],
        filtered: bool,
        vertices: u32,
    ) {
        let uniform = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("media-params"),
                contents: bytemuck::bytes_of(&self.params),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform.as_entire_binding(),
        }];
        entries.extend(
            textures
                .iter()
                .map(|&(binding, view)| wgpu::BindGroupEntry {
                    binding,
                    resource: wgpu::BindingResource::TextureView(view),
                }),
        );
        if filtered {
            entries.push(wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&self.compositor.sampler),
            });
        }
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("media-bindings"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("media-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..vertices, 0..1);
    }

    pub fn layer(
        &mut self,
        color: &TextureView,
        emission: &TextureView,
        from: &TextureView,
        to: &TextureView,
    ) {
        self.draw(
            &self.compositor.layer,
            to,
            &[(1, color), (2, from), (3, emission)],
            true,
            3,
        );
    }

    pub fn pair(
        &mut self,
        pipeline: &RenderPipeline,
        a: &TextureView,
        b: &TextureView,
        to: &TextureView,
    ) {
        self.draw(pipeline, to, &[(1, a), (2, b)], false, 3);
    }
}
