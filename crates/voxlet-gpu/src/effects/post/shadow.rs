//! Separable soft shadows of the actual rendered silhouette. Only active
//! shadows allocate blur targets. Larger kernels work on reduced masks.
use super::{bind, draw, group, module, target, uniform, ColorGrade};
use crate::pipelines;
use wgpu::{
    BindingResource, Buffer, CommandEncoder, Device, Queue, RenderPipeline, TextureFormat,
    TextureView,
};

const MASK: TextureFormat = TextureFormat::R16Float;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Kernel {
    tint: [f32; 4],
    size: [u32; 2],
    count: u32,
    last: u32,
    centre: [f32; 4],
    taps: [[f32; 4]; 8],
}

impl Kernel {
    fn new(size: [u32; 2], (sigma, rgb, opacity): (f32, u32, f32), last: bool) -> (Self, usize) {
        let channel = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.;
        let mut k = Self {
            tint: [channel(16), channel(8), channel(0), opacity],
            size,
            count: 0,
            last: u32::from(last),
            centre: [0.; 4],
            taps: [[0.; 4]; 8],
        };
        // Account for the variance of box reduction and linear reconstruction.
        // At most sixteen neighbours on each side cover three standard deviations.
        let level = ((sigma / 5.).log2().ceil() as u32).min(size[0].max(size[1]).ilog2());
        let scale = f64::from(1 << level);
        let sigma = (f64::from(sigma).powi(2) - (scale * scale - 1.) * 0.25).sqrt() / scale;
        let gaussian = |x: f64| (-0.5 * (x / sigma).powi(2)).exp();
        let mut energy = 1.;
        for (i, tap) in k.taps.iter_mut().enumerate() {
            let x = (i * 2 + 1) as f64;
            let a = gaussian(x);
            let b = gaussian(x + 1.);
            if a + b < 1e-8 {
                break;
            }
            tap[0] = (x + b / (a + b)) as f32;
            tap[1] = (a + b) as f32;
            energy += 2. * (a + b);
            k.count += 1;
        }
        // Even on a one-pixel grid a very wide blur loses energy at the edges.
        let normal = (1. / energy.max(sigma * std::f64::consts::TAU.sqrt())) as f32;
        k.centre[0] = normal;
        for tap in &mut k.taps {
            tap[1] *= normal;
        }
        (k, level as usize)
    }
}

struct Layer {
    kernel: Buffer,
    reduced: Vec<TextureView>,
    horizontal: TextureView,
    mask: TextureView,
}

impl Layer {
    fn new(device: &Device, mut size: [u32; 2], level: usize) -> Self {
        let reduced = (0..level)
            .map(|_| {
                size = size.map(|n| (n / 2).max(1));
                target(device, size, MASK)
            })
            .collect();
        Self {
            kernel: uniform(device, size_of::<Kernel>() as u64),
            reduced,
            horizontal: target(device, size, MASK),
            mask: target(device, size, MASK),
        }
    }
}

pub(super) struct Shadows {
    half: RenderPipeline,
    across: RenderPipeline,
    down: RenderPipeline,
    under: RenderPipeline,
    sampler: wgpu::Sampler,
    size: [u32; 2],
    pub color: TextureView,
    layers: Vec<Layer>,
}

impl Shadows {
    pub fn new(device: &Device, size: [u32; 2], format: TextureFormat) -> Self {
        let shader = module(
            device,
            concat!(
                include_str!("../../shaders/srgb.wgsl"),
                include_str!("../../shaders/light/grade.wgsl"),
                include_str!("../../shaders/light/shadow.wgsl")
            ),
        );
        let pipeline =
            |entry, format| pipelines::flat_pipeline(device, &shader, "full", entry, format, None);
        Self {
            half: pipeline("half_size", MASK),
            across: pipeline("across", MASK),
            down: pipeline("down", MASK),
            under: pipeline("under", format),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            size,
            color: target(device, size, format),
            layers: Vec::new(),
        }
    }

    pub fn resize(&mut self, device: &Device, size: [u32; 2], format: TextureFormat) {
        if self.size != size {
            self.color = target(device, size, format);
            self.size = size;
            self.layers.clear();
        }
    }

    // Reuse the first scene texture once grading and lighting have consumed it.
    pub fn encode(
        &mut self,
        device: &Device,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        grade: (&ColorGrade, &Buffer),
        spare: &TextureView,
        output: &TextureView,
    ) {
        let shadows = &grade.0.shadows;
        self.layers.truncate(shadows.len());
        for (i, shadow) in shadows.iter().enumerate() {
            let last = i + 1 == shadows.len();
            let (kernel, level) = Kernel::new(self.size, *shadow, last);
            if self.layers.len() == i {
                self.layers.push(Layer::new(device, self.size, level));
            } else if self.layers[i].reduced.len() != level {
                self.layers[i] = Layer::new(device, self.size, level);
            }
            let layer = &self.layers[i];
            queue.write_buffer(&layer.kernel, 0, bytemuck::bytes_of(&kernel));
            let (src, dst) = if i % 2 == 0 {
                (&self.color, spare)
            } else {
                (spare, &self.color)
            };
            let mut filter = |pipeline: &RenderPipeline, src: &TextureView, dst: &TextureView| {
                let g = group(
                    device,
                    &pipeline.get_bind_group_layout(0),
                    &[
                        bind(0, BindingResource::TextureView(src)),
                        bind(3, BindingResource::Sampler(&self.sampler)),
                        bind(4, layer.kernel.as_entire_binding()),
                    ],
                );
                draw(encoder, pipeline, &g, dst, 3, 1);
            };
            let mut mask = src;
            for next in &layer.reduced {
                filter(&self.half, mask, next);
                mask = next;
            }
            filter(&self.across, mask, &layer.horizontal);
            filter(&self.down, &layer.horizontal, &layer.mask);
            let g = group(
                device,
                &self.under.get_bind_group_layout(0),
                &[
                    bind(0, BindingResource::TextureView(src)),
                    bind(1, grade.1.as_entire_binding()),
                    bind(2, BindingResource::TextureView(&layer.mask)),
                    bind(3, BindingResource::Sampler(&self.sampler)),
                    bind(4, layer.kernel.as_entire_binding()),
                ],
            );
            draw(
                encoder,
                &self.under,
                &g,
                if last { output } else { dst },
                3,
                1,
            );
        }
    }
}
