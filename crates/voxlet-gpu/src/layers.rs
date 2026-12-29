//! Ordered, unlit 2D drawings. Reuse the card pool. Only matrices and drawing
//! selections change per frame, even if multiple actors share a rig.
use crate::{gbuffer::PixelGbufferTargets, pipelines, CardPoolMeta, DrawPass, SimFrameSnapshot};
use glam::Vec2;
use wgpu::util::DeviceExt;
use wgpu::{TextureFormat, TextureUsages};

const LINEAR: TextureFormat = TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad {
    // Tile-to-clip transform. Top-left origin, positive Y down.
    x: [f32; 4],
    y: [f32; 4],
    tile: [u32; 4],
}

pub(super) struct Batch {
    quads: Vec<Quad>,
    size: [u32; 2],
    output: [u32; 2],
    premultiply: bool,
}

impl Batch {
    pub fn prepare(
        frame: &SimFrameSnapshot,
        hidden: &[bool],
        cards: &[CardPoolMeta],
        output: [u32; 2],
        pass: &DrawPass<'_>,
        limit: u32,
    ) -> Self {
        let aspect = output[0] as f32 / output[1] as f32;
        let (target, right, up, _, _, _) = frame.camera.ortho_basis(aspect);
        // A small drawing can author a camera below the 3D world's 16-unit
        // navigation minimum. Its exact height still maps to the viewport.
        let half_h = frame.camera.ortho_height_voxels * 0.5;
        let half_w = half_h * aspect;
        let mut quads = Vec::with_capacity(frame.layer_instances.len());
        let mut height = output[1] as f32;
        for (i, draw) in frame.layer_instances.iter().enumerate() {
            if hidden.get(i) == Some(&true) {
                continue;
            }
            if matches!(pass, DrawPass::Reference{actor, part:None,..} if actor.layers.contains(&i))
            {
                continue;
            }
            let Some(card) = cards.get(draw.card_index) else {
                continue;
            };
            let Some(&offset) = card.frame_offsets.first() else {
                continue;
            };
            let mat = draw.tile_to_world;
            let row = |axis: glam::Vec3| {
                [
                    mat.x_axis.truncate().dot(axis),
                    mat.y_axis.truncate().dot(axis),
                    (mat.w_axis.truncate() - target).dot(axis),
                    0.,
                ]
            };
            let x = row(right / half_w);
            let y = row(up / half_h);
            let linear = draw.sampling == voxlet_format::LayerSampling::Linear;
            if linear {
                height = height.max(half_h * 2. * draw.pixels_per_voxel);
            }
            quads.push(Quad {
                x,
                y,
                tile: [offset, card.width, card.height, u32::from(linear)],
            });
        }
        // Compose at source density before reduction. Otherwise adjacent cuts
        // would each lose coverage where they meet inside a desktop pixel.
        let extent = Vec2::new(aspect, 1.);
        let density = height.min(limit as f32 / extent.max_element());
        let size = (extent * density)
            .round()
            .max(Vec2::ONE)
            .as_uvec2()
            .to_array();
        Self {
            quads,
            size,
            output,
            premultiply: matches!(pass, DrawPass::Playback),
        }
    }

    pub fn len(&self) -> usize {
        self.quads.len()
    }
}

pub(super) struct Compositor {
    paint: wgpu::RenderPipeline,
    resolve: wgpu::RenderPipeline,
    canvas: Option<([u32; 2], wgpu::TextureView)>,
    srgb: bool,
}

impl Compositor {
    pub fn new(device: &wgpu::Device, format: TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("live-layers"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/srgb.wgsl"),
                    "\n",
                    include_str!("shaders/layers.wgsl")
                )
                .into(),
            ),
        });
        Self {
            paint: pipelines::flat_pipeline(
                device,
                &module,
                "quad",
                "paint",
                LINEAR,
                Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            resolve: pipelines::flat_pipeline(device, &module, "full", "resolve", format, None),
            canvas: None,
            srgb: format.is_srgb(),
        }
    }

    pub fn encode(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pool: &wgpu::Buffer,
        targets: &PixelGbufferTargets,
        output: &wgpu::TextureView,
        batch: &Batch,
    ) {
        if self.canvas.as_ref().map(|c| c.0) != Some(batch.size) {
            let tex = pipelines::texture(
                device,
                batch.size,
                "layer-canvas",
                LINEAR,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            );
            self.canvas = Some((batch.size, tex.create_view(&Default::default())));
        }
        let (_, canvas) = self.canvas.as_ref().unwrap();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("layer-quads"),
            contents: bytemuck::cast_slice(&batch.quads),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let params = [
            batch.output[0],
            batch.output[1],
            u32::from(batch.premultiply),
            u32::from(self.srgb),
        ];
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("layer-output"),
            contents: bytemuck::cast_slice(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let binding = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let texture = wgpu::BindingResource::TextureView;
        let mut draw = |pipeline: &wgpu::RenderPipeline,
                        view,
                        vertices,
                        instances,
                        entries: &[wgpu::BindGroupEntry<'_>]| {
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("layers"),
                layout: &pipeline.get_bind_group_layout(0),
                entries,
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("layers"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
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
            pass.draw(0..vertices, 0..instances);
        };
        draw(
            &self.paint,
            canvas,
            6,
            batch.len() as u32,
            &[
                binding(0, buffer.as_entire_binding()),
                binding(1, pool.as_entire_binding()),
            ],
        );
        draw(
            &self.resolve,
            output,
            3,
            1,
            &[
                binding(2, texture(canvas)),
                binding(3, texture(&targets.composite_view)),
                binding(4, texture(&targets.overlay_view)),
                binding(5, uniform.as_entire_binding()),
            ],
        );
    }
}
