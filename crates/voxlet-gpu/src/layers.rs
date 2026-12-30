//! Ordered, unlit 2D drawings. Reuse the card pool. Only matrices and drawing
//! selections change per frame, even if multiple actors share a rig.
use crate::{gbuffer::PixelGbufferTargets, pipelines, CardPoolMeta, DrawPass, SimFrameSnapshot};
use glam::Vec2;
use wgpu::util::DeviceExt;
use wgpu::{TextureFormat, TextureUsages};

mod coverage;
mod picking;
pub(crate) use coverage::{Control, Projection};
pub use picking::{LiveLayerHit, LiveParticleHit};

const LINEAR: TextureFormat = TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Quad {
    // Tile-to-clip transform. Top-left origin, positive Y down.
    x: [f32; 4],
    y: [f32; 4],
    // Pool offset, width, height, then sampling bit and one-based control index.
    tile: [u32; 4],
}

pub(super) struct Batch {
    quads: Vec<Quad>,
    controls: Vec<Control>,
    sources: Vec<Source>,
    frame_id: u64,
    size: [u32; 2],
    output: [u32; 2],
    premultiply: bool,
}

// Retain the identity of each submitted quad, without cloning the view,
// its matrices or the source pixels. The shader needs only the quad itself.
struct Source {
    actor: usize,
    bone: usize,
    card: usize,
    frame: u16,
}

impl Batch {
    pub fn prepare(
        frame: &SimFrameSnapshot,
        hidden: &[bool],
        cards: &[CardPoolMeta],
        output: [u32; 2],
        pass: &DrawPass<'_>,
        limit: u32,
        previous: Option<Self>,
    ) -> Self {
        let aspect = output[0] as f32 / output[1] as f32;
        let mut projection = Projection::new(frame.camera, aspect, &frame.layer_instances, hidden);
        let (mut quads, mut controls, mut sources) = previous
            .map(|batch| (batch.quads, batch.controls, batch.sources))
            .unwrap_or_default();
        quads.clear();
        controls.clear();
        sources.clear();
        quads.reserve(frame.layer_instances.len());
        let playback = matches!(pass, DrawPass::Playback);
        if playback {
            sources.reserve(frame.layer_instances.len());
        }
        let mut height = output[1] as f32;
        for (i, draw) in frame.layer_instances.iter().enumerate() {
            if hidden.get(i) == Some(&true) {
                continue;
            }
            if matches!(pass, DrawPass::Reference{actor, part:None,..} if actor.layers.contains(&i))
            {
                continue;
            }
            let Some((mut quad, control)) = projection.project(draw, cards) else {
                continue;
            };
            if quad.tile[3] != 0 || control.is_some_and(|c| c.linear_mask()) {
                height = height.max(frame.camera.ortho_height_voxels * draw.pixels_per_voxel);
            }
            if let Some(control) = control {
                controls.push(control);
                quad.tile[3] |= (controls.len() as u32) << 1;
            }
            quads.push(quad);
            if playback {
                sources.push(Source {
                    actor: draw.actor_index,
                    bone: draw.bone_index,
                    card: draw.card_index,
                    frame: draw.frame,
                });
            }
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
            controls,
            sources,
            frame_id: frame.frame_id,
            size,
            output,
            premultiply: playback,
        }
    }

    pub fn len(&self) -> usize {
        self.quads.len()
    }
}

pub(super) struct Compositor {
    module: wgpu::ShaderModule,
    paint: wgpu::RenderPipeline,
    controlled: Option<wgpu::RenderPipeline>,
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
                    include_str!("shaders/grid.wgsl"),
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
            module,
            controlled: None,
            canvas: None,
            srgb: format.has_srgb_suffix(),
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
        fn binding(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry { binding, resource }
        }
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
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..vertices, 0..instances);
        };
        let instances = batch.len() as u32;
        let quads = binding(0, buffer.as_entire_binding());
        let tiles = binding(1, pool.as_entire_binding());
        if batch.controls.is_empty() {
            draw(&self.paint, canvas, 6, instances, &[quads, tiles]);
        } else {
            let pipeline = self.controlled.get_or_insert_with(|| {
                pipelines::flat_pipeline(
                    device,
                    &self.module,
                    "quad",
                    "paint_controlled",
                    LINEAR,
                    Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                )
            });
            let controls = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("layer-controls"),
                contents: bytemuck::cast_slice(&batch.controls),
                usage: wgpu::BufferUsages::STORAGE,
            });
            draw(
                pipeline,
                canvas,
                6,
                instances,
                &[quads, tiles, binding(6, controls.as_entire_binding())],
            );
        }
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
