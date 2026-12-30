//! Reusable premultiplied-alpha 2D quad composition pass for native/WebGPU targets.
//!
//! Draws an ordered list of instanced quads in a single render pass, caching per-texture
//! bind groups and blend-mode pipelines while coalescing consecutive runs with identical
//! texture ID and blend mode.

use std::collections::HashMap;
use voxlet_format::VoxletLimits;

/// Number of `f32` values packed per quad instance (8 `vec4<f32>` attributes, 128 bytes).
pub const STRIDE: usize = 32;

const MAX_TEXTURE_ID: u32 = 1 << 24;
const DEFAULT_MAX_TEXTURES: usize = 1024;
const DEFAULT_MAX_TEXTURE_BYTES: u64 = 512 * 1024 * 1024;
const MIN_INSTANCE_BUFFER_BYTES: u64 = 4096;

const QUAD_ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
    0 => Float32x4,
    1 => Float32x4,
    2 => Float32x4,
    3 => Float32x4,
    4 => Float32x4,
    5 => Float32x4,
    6 => Float32x4,
    7 => Float32x4,
];

struct TextureSlot {
    texture: wgpu::Texture,
    width: u32,
    height: u32,
    bind_group: wgpu::BindGroup,
}

impl TextureSlot {
    fn byte_size(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height) * 4
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DrawBatch {
    texture_id: u32,
    blend: u8,
    start: u32,
    end: u32,
}

/// High-performance single-pass premultiplied-alpha quad compositor.
pub struct Compositor {
    format: wgpu::TextureFormat,
    shader: wgpu::ShaderModule,
    texture_bgl: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    linear_sampler: wgpu::Sampler,
    nearest_sampler: wgpu::Sampler,
    white_bind_group: wgpu::BindGroup,
    pipelines: [Option<wgpu::RenderPipeline>; 4],
    textures: HashMap<u32, TextureSlot>,
    texture_bytes: u64,
    max_textures: usize,
    max_texture_bytes: u64,
    instance_buf: Option<wgpu::Buffer>,
    batches: Vec<DrawBatch>,
}

impl Compositor {
    /// Creates a new compositor targeting `format` with premultiplied-alpha blending.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxlet-composition-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("compose.wgsl").into()),
        });

        let texture_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxlet-composition-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("voxlet-composition-pll"),
            bind_group_layouts: &[Some(&texture_bgl)],
            immediate_size: 0,
        });

        let linear_sampler = create_sampler(
            device,
            "voxlet-composition-linear",
            wgpu::FilterMode::Linear,
        );
        let nearest_sampler = create_sampler(
            device,
            "voxlet-composition-nearest",
            wgpu::FilterMode::Nearest,
        );

        let dummy = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-composition-white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let dummy_view = dummy.create_view(&wgpu::TextureViewDescriptor::default());
        let white_bind_group = create_bind_group(
            device,
            &texture_bgl,
            &dummy_view,
            &linear_sampler,
            &nearest_sampler,
            "voxlet-composition-white-bg",
        );

        Self {
            format,
            shader,
            texture_bgl,
            pipeline_layout,
            linear_sampler,
            nearest_sampler,
            white_bind_group,
            pipelines: [None, None, None, None],
            textures: HashMap::new(),
            texture_bytes: 0,
            max_textures: DEFAULT_MAX_TEXTURES,
            max_texture_bytes: DEFAULT_MAX_TEXTURE_BYTES,
            instance_buf: None,
            batches: Vec::new(),
        }
    }

    /// Gets or resizes a managed `Rgba8Unorm` texture suitable for sampling and external copies.
    pub fn texture(
        &mut self,
        device: &wgpu::Device,
        id: u32,
        width: u32,
        height: u32,
    ) -> Result<&wgpu::Texture, String> {
        if id == 0 || id > MAX_TEXTURE_ID {
            return Err(format!(
                "invalid composition texture id {id} (expected 1..={MAX_TEXTURE_ID})"
            ));
        }
        let max_dim = device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max_dim || height > max_dim {
            return Err(format!(
                "invalid composition texture size {width}x{height} (device max {max_dim})"
            ));
        }

        let reuse = self
            .textures
            .get(&id)
            .is_some_and(|slot| slot.width == width && slot.height == height);
        if !reuse {
            let new_bytes = u64::from(width)
                .checked_mul(u64::from(height))
                .and_then(|pixels| pixels.checked_mul(4))
                .ok_or_else(|| "composition texture byte size overflow".to_owned())?;
            let old_bytes = self.textures.get(&id).map(TextureSlot::byte_size);
            if old_bytes.is_none() && self.textures.len() >= self.max_textures {
                return Err(format!(
                    "composition texture count limit exceeded ({})",
                    self.max_textures
                ));
            }
            let next_bytes = self
                .texture_bytes
                .saturating_sub(old_bytes.unwrap_or(0))
                .checked_add(new_bytes)
                .ok_or_else(|| "composition texture memory budget overflow".to_owned())?;
            if next_bytes > self.max_texture_bytes {
                return Err(format!(
                    "composition texture memory limit exceeded ({next_bytes} > {} bytes)",
                    self.max_texture_bytes
                ));
            }

            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("voxlet-composition-tex"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = create_bind_group(
                device,
                &self.texture_bgl,
                &view,
                &self.linear_sampler,
                &self.nearest_sampler,
                "voxlet-composition-tex-bg",
            );
            self.textures.insert(
                id,
                TextureSlot {
                    texture,
                    width,
                    height,
                    bind_group,
                },
            );
            self.texture_bytes = next_bytes;
        }

        Ok(&self.textures[&id].texture)
    }

    /// Removes a managed texture and frees its cached bind group.
    pub fn remove(&mut self, id: u32) {
        if let Some(slot) = self.textures.remove(&id) {
            self.texture_bytes = self.texture_bytes.saturating_sub(slot.byte_size());
        }
    }

    /// Clears `target` to transparent and renders packed quads in order in one render pass.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        data: &[f32],
    ) -> Result<(), String> {
        let max_quads = instance_budget(device);
        let quad_count = validate_and_batch(
            data,
            max_quads,
            |id| self.textures.contains_key(&id),
            &mut self.batches,
        )?;

        let byte_len = std::mem::size_of_val(data) as u64;
        if quad_count > 0 {
            if self
                .instance_buf
                .as_ref()
                .is_none_or(|buf| buf.size() < byte_len)
            {
                let capacity = byte_len
                    .max(MIN_INSTANCE_BUFFER_BYTES)
                    .next_power_of_two()
                    .min(device.limits().max_buffer_size);
                self.instance_buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("voxlet-composition-instances"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            let buf = self
                .instance_buf
                .as_ref()
                .expect("allocated instance buffer");
            queue.write_buffer(buf, 0, bytemuck::cast_slice(data));

            for batch in &self.batches {
                let idx = batch.blend as usize;
                if self.pipelines[idx].is_none() {
                    self.pipelines[idx] = Some(create_pipeline(
                        device,
                        &self.pipeline_layout,
                        &self.shader,
                        self.format,
                        batch.blend,
                    ));
                }
            }
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("voxlet-composition-encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-composition-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if quad_count > 0 {
                let buf = self
                    .instance_buf
                    .as_ref()
                    .expect("allocated instance buffer");
                pass.set_vertex_buffer(0, buf.slice(..byte_len));

                let mut active_blend: Option<u8> = None;
                let mut active_texture: Option<u32> = None;
                for batch in &self.batches {
                    if active_blend != Some(batch.blend) {
                        let pipeline = self.pipelines[batch.blend as usize]
                            .as_ref()
                            .expect("prepared blend pipeline");
                        pass.set_pipeline(pipeline);
                        active_blend = Some(batch.blend);
                    }
                    if active_texture != Some(batch.texture_id) {
                        let bg = if batch.texture_id == 0 {
                            &self.white_bind_group
                        } else {
                            &self.textures[&batch.texture_id].bind_group
                        };
                        pass.set_bind_group(0, bg, &[]);
                        active_texture = Some(batch.texture_id);
                    }
                    pass.draw(0..6, batch.start..batch.end);
                }
            }
        }

        queue.submit([encoder.finish()]);
        Ok(())
    }
}

fn instance_budget(device: &wgpu::Device) -> usize {
    let stride_bytes = (STRIDE * std::mem::size_of::<f32>()) as u64;
    VoxletLimits::default()
        .max_instances_per_frame
        .min((device.limits().max_buffer_size / stride_bytes) as usize)
}

fn exact_u32(value: f32, max: u32) -> Option<u32> {
    if value.is_finite() && value >= 0.0 && value <= max as f32 && value.fract() == 0.0 {
        Some(value as u32)
    } else {
        None
    }
}

fn validate_and_batch(
    data: &[f32],
    max_quads: usize,
    has_texture: impl Fn(u32) -> bool,
    batches: &mut Vec<DrawBatch>,
) -> Result<usize, String> {
    batches.clear();
    let (quads, remainder) = data.as_chunks::<STRIDE>();
    if !remainder.is_empty() {
        return Err(format!(
            "composition data length {} is not a multiple of {STRIDE}",
            data.len()
        ));
    }
    if quads.len() > max_quads {
        return Err(format!(
            "composition quad count {} exceeds limit {max_quads}",
            quads.len()
        ));
    }

    for (index, q) in quads.iter().enumerate() {
        if !q.iter().all(|v| v.is_finite()) {
            return Err(format!("quad {index} contains non-finite float"));
        }
        if !q[8..12].iter().all(|v| (0.0..=1.0).contains(v))
            || !(0.0..=1.0).contains(&q[18])
            || !q[20..28].iter().all(|v| (0.0..=1.0).contains(v))
        {
            return Err(format!(
                "quad {index} color or gradient stop out of 0..=1 range"
            ));
        }

        let texture_id = exact_u32(q[12], MAX_TEXTURE_ID)
            .ok_or_else(|| format!("quad {index} has invalid texture id {}", q[12]))?;
        if texture_id != 0 && !has_texture(texture_id) {
            return Err(format!(
                "quad {index} references unknown texture id {texture_id}"
            ));
        }

        let blend = exact_u32(q[13], 3)
            .ok_or_else(|| format!("quad {index} has invalid blend mode {}", q[13]))?
            as u8;

        let angle = q[14];
        let aspect = q[15];
        if aspect < 0.0 || (angle != 0.0 && aspect <= 0.0) {
            return Err(format!(
                "quad {index} has invalid aspect ratio {aspect} for angle {angle}"
            ));
        }

        if exact_u32(q[16], 1).is_none() {
            return Err(format!("quad {index} has invalid sampling mode {}", q[16]));
        }
        if exact_u32(q[17], 3).is_none() {
            return Err(format!("quad {index} has invalid gradient mode {}", q[17]));
        }
        if exact_u32(q[28], 4).is_none() {
            return Err(format!("quad {index} has invalid mask mode {}", q[28]));
        }
        if q[30] < 0.0 {
            return Err(format!(
                "quad {index} has negative mask fade duration {}",
                q[30]
            ));
        }

        let instance = index as u32;
        match batches.last_mut() {
            Some(last) if last.texture_id == texture_id && last.blend == blend => {
                last.end = instance + 1;
            }
            _ => batches.push(DrawBatch {
                texture_id,
                blend,
                start: instance,
                end: instance + 1,
            }),
        }
    }

    Ok(quads.len())
}

fn create_sampler(device: &wgpu::Device, label: &str, filter: wgpu::FilterMode) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    })
}

fn create_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    linear_sampler: &wgpu::Sampler,
    nearest_sampler: &wgpu::Sampler,
    label: &str,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(linear_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(nearest_sampler),
            },
        ],
    })
}

fn blend_state(blend: u8) -> wgpu::BlendState {
    match blend {
        0 => wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        1 => {
            let component = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            };
            wgpu::BlendState {
                color: component,
                alpha: component,
            }
        }
        2 => {
            let component = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::SrcAlpha,
                operation: wgpu::BlendOperation::Add,
            };
            wgpu::BlendState {
                color: component,
                alpha: component,
            }
        }
        3 => {
            let component = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            };
            wgpu::BlendState {
                color: component,
                alpha: component,
            }
        }
        _ => unreachable!("validated blend mode"),
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    blend: u8,
) -> wgpu::RenderPipeline {
    let label = match blend {
        0 => "voxlet-composition-over",
        1 => "voxlet-composition-dst-over",
        2 => "voxlet-composition-dst-in",
        3 => "voxlet-composition-dst-out",
        _ => unreachable!("validated blend mode"),
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: (STRIDE * std::mem::size_of::<f32>()) as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &QUAD_ATTRIBUTES,
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(blend_state(blend)),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests;
