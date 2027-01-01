//! GPU compute renderer for driven 2D particle rig actors.
//!
//! Renders an [`Actor`] directly from its evaluated displacement grids, overlay
//! ink buffer, and authoritative RGBA pixels in a single compute pass (`deform.wgsl`).
//!
//! # Queue submission rule
//!
//! [`RigRenderer::draw`] stages per-frame buffer updates via [`wgpu::Queue::write_buffer`].
//! Callers must invoke [`RigRenderer::draw`] at most once per `queue.submit` for a given
//! renderer instance so earlier compute passes read their matching actor state.

use std::mem::{size_of, size_of_val};
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use voxlet_sim::particle_rig::Actor;
use wgpu::util::DeviceExt;

const WORKGROUP_SIZE: u32 = 8;
const SHADER_SOURCE: &str = include_str!("deform.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RigUniform {
    // [width, height, step, global_grid_nx]
    canvas_grid: [u32; 4],
    // [local.x, local.y, local.w, local.h]
    local_rect: [u32; 4],
}

/// Single-pass GPU compute renderer bound to one [`Actor`] instance.
///
/// The static pixel buffer is initialized at construction time and re-uploaded only
/// when [`Actor::revision`] changes. Displacement grids and ink overlays are streamed
/// into pre-allocated storage buffers without per-frame reallocations.
pub struct RigRenderer {
    actor_token: Arc<()>,
    rgba_revision: u64,
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    rgba_buf: wgpu::Buffer,
    outer_buf: wgpu::Buffer,
    inner_buf: wgpu::Buffer,
    ink_buf: wgpu::Buffer,
    output_texture: wgpu::Texture,
    dispatch_x: u32,
    dispatch_y: u32,
}

impl RigRenderer {
    /// Creates a GPU renderer locked to `actor` and initializes its static pixel buffer.
    ///
    /// Validates canvas dimensions, dispatch size, and buffer sizes against `device.limits()`
    /// before allocating GPU resources.
    pub fn new(device: &wgpu::Device, actor: &Actor) -> Result<Self, String> {
        let rig = actor.rig();
        let [width, height] = rig.size();
        let step = rig.step();
        if width == 0 || height == 0 || step == 0 {
            return Err(format!(
                "rig canvas ({width}x{height}) and step ({step}) must be non-zero"
            ));
        }

        let limits = device.limits();
        if width > limits.max_texture_dimension_2d || height > limits.max_texture_dimension_2d {
            return Err(format!(
                "rig texture {width}x{height} exceeds device max_texture_dimension_2d ({})",
                limits.max_texture_dimension_2d
            ));
        }
        if limits.max_storage_buffers_per_shader_stage < 4 {
            return Err(format!(
                "device max_storage_buffers_per_shader_stage ({}) is below required 4",
                limits.max_storage_buffers_per_shader_stage
            ));
        }
        if limits.max_storage_textures_per_shader_stage < 1 {
            return Err(format!(
                "device max_storage_textures_per_shader_stage ({}) is below required 1",
                limits.max_storage_textures_per_shader_stage
            ));
        }
        if limits.max_compute_workgroup_size_x < WORKGROUP_SIZE
            || limits.max_compute_workgroup_size_y < WORKGROUP_SIZE
            || limits.max_compute_invocations_per_workgroup < WORKGROUP_SIZE * WORKGROUP_SIZE
        {
            return Err(format!(
                "device compute workgroup limits ({}x{}, {} invocations) cannot run {}x{} shader",
                limits.max_compute_workgroup_size_x,
                limits.max_compute_workgroup_size_y,
                limits.max_compute_invocations_per_workgroup,
                WORKGROUP_SIZE,
                WORKGROUP_SIZE
            ));
        }

        let dispatch_x = width.div_ceil(WORKGROUP_SIZE);
        let dispatch_y = height.div_ceil(WORKGROUP_SIZE);
        if dispatch_x > limits.max_compute_workgroups_per_dimension
            || dispatch_y > limits.max_compute_workgroups_per_dimension
        {
            return Err(format!(
                "compute dispatch {dispatch_x}x{dispatch_y} exceeds device max_compute_workgroups_per_dimension ({})",
                limits.max_compute_workgroups_per_dimension
            ));
        }

        let uniform_bytes = size_of::<RigUniform>() as u64;
        let uniform_limit = limits
            .max_buffer_size
            .min(limits.max_uniform_buffer_binding_size);
        if uniform_bytes > uniform_limit {
            return Err(format!(
                "rig uniform buffer ({uniform_bytes} bytes) exceeds device limit ({uniform_limit} bytes)"
            ));
        }

        let storage_limit = limits
            .max_buffer_size
            .min(limits.max_storage_buffer_binding_size);
        let make_storage = |label: &str,
                            size: u64,
                            init: Option<&[u8]>|
         -> Result<wgpu::Buffer, String> {
            if size > storage_limit {
                return Err(format!(
                    "{label} ({size} bytes) exceeds device limit ({storage_limit} bytes)"
                ));
            }
            let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
            Ok(match init {
                Some(contents) => device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage,
                }),
                None => device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage,
                    mapped_at_creation: false,
                }),
            })
        };

        let rgba = actor.rgba();
        let rgba_buf = make_storage("voxlet-particle-rig-rgba", rgba.len() as u64, Some(rgba))?;
        // Storage bindings must be non-empty even when the local region is empty.
        let outer_buf = make_storage(
            "voxlet-particle-rig-outer",
            (size_of_val(actor.outer()) as u64).max(size_of::<[f32; 2]>() as u64),
            None,
        )?;
        let inner_buf = make_storage(
            "voxlet-particle-rig-inner",
            (size_of_val(actor.inner()) as u64).max(size_of::<[f32; 2]>() as u64),
            None,
        )?;
        let ink_buf = make_storage(
            "voxlet-particle-rig-ink",
            (size_of_val(actor.ink()) as u64).max(size_of::<[f32; 4]>() as u64),
            None,
        )?;

        let uniform = RigUniform {
            canvas_grid: [width, height, step, (width - 1).div_ceil(step) + 1],
            local_rect: rig.local(),
        };
        let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-particle-rig-uniform"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let output_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-particle-rig-output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let output_view = output_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxlet-particle-rig-deform-wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_SOURCE.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("voxlet-particle-rig-deform-pipeline"),
            layout: None,
            module: &shader,
            entry_point: Some("deform"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-particle-rig-bg"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: rgba_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: outer_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: inner_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: ink_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&output_view),
                },
            ],
        });

        Ok(Self {
            actor_token: Arc::clone(actor.token()),
            rgba_revision: actor.revision(),
            pipeline,
            bind_group,
            rgba_buf,
            outer_buf,
            inner_buf,
            ink_buf,
            output_texture,
            dispatch_x,
            dispatch_y,
        })
    }

    /// Uploads the actor's evaluated state and encodes the single-pass deform dispatch.
    ///
    /// Returns an error if `actor` is not the same instance bound during [`Self::new`].
    /// Static RGBA pixels are re-uploaded only when [`Actor::revision`] advances.
    pub fn draw(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        actor: &Actor,
    ) -> Result<(), String> {
        if !Arc::ptr_eq(&self.actor_token, actor.token()) {
            return Err("RigRenderer is bound to a different Actor instance".to_string());
        }

        let revision = actor.revision();
        if revision != self.rgba_revision {
            queue.write_buffer(&self.rgba_buf, 0, actor.rgba());
            self.rgba_revision = revision;
        }
        let outer = actor.outer();
        if !outer.is_empty() {
            queue.write_buffer(&self.outer_buf, 0, bytemuck::cast_slice(outer));
        }
        let inner = actor.inner();
        if !inner.is_empty() {
            queue.write_buffer(&self.inner_buf, 0, bytemuck::cast_slice(inner));
        }
        let ink = actor.ink();
        if !ink.is_empty() {
            queue.write_buffer(&self.ink_buf, 0, bytemuck::cast_slice(ink));
        }

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("voxlet-particle-rig-deform-pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.dispatch_workgroups(self.dispatch_x, self.dispatch_y, 1);

        Ok(())
    }

    /// Returns the `Rgba8Unorm` output texture (`STORAGE_BINDING | TEXTURE_BINDING | COPY_SRC`).
    pub fn texture(&self) -> &wgpu::Texture {
        &self.output_texture
    }
}
