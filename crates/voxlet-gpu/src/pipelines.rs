//! Declarative `wgpu` BindGroupLayouts and RenderPipelines for all 5 hybrid pixel stages.

use crate::mesher::ChunkVertex;
use crate::morph::{MorphParticle3DGpu, MorphPixelGpu};
use crate::types::{BrickInstanceGpu, CardInstanceGpu};

// wgpu consumes each buffer during pipeline creation. Nothing is decoded per frame.
macro_rules! shader_source {
    ($name:literal) => {{
        #[cfg(target_arch = "wasm32")]
        {
            std::borrow::Cow::Borrowed(include_str!(concat!(env!("OUT_DIR"), "/", $name)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let data = include_bytes!(concat!(env!("OUT_DIR"), "/", $name));
            let bytes = lz4_flex::decompress_size_prepended(data).expect("embedded WGSL");
            std::borrow::Cow::Owned(String::from_utf8(bytes).expect("UTF-8 shader"))
        }
    }};
}

pub(super) fn unified_wgsl() -> std::borrow::Cow<'static, str> {
    shader_source!("unified")
}

pub(super) fn surfel_wgsl() -> std::borrow::Cow<'static, str> {
    shader_source!("surfel")
}

pub(super) fn surfel_morph_wgsl() -> std::borrow::Cow<'static, str> {
    shader_source!("surfel_morph")
}

pub(super) const HAND_DRAWN_WGSL_SOURCE: &str = concat!(
    include_str!("shaders/srgb.wgsl"),
    "\n",
    include_str!("shaders/hand_drawn.wgsl"),
);

pub(super) const VIEW_EFFECTS_WGSL_SOURCE: &str = concat!(
    include_str!("shaders/common.wgsl"),
    "\n",
    include_str!("shaders/view_effects.wgsl"),
);

pub(super) const ACTOR_PREPARE_WGSL_SOURCE: &str = concat!(
    include_str!("shaders/common.wgsl"),
    "\n",
    include_str!("shaders/grid.wgsl"),
    "\n",
    include_str!("shaders/actor_prepare.wgsl"),
);

pub(super) const ACTOR_PARTICLES_WGSL_SOURCE: &str = concat!(
    include_str!("shaders/common.wgsl"),
    "\n",
    include_str!("shaders/actor_particles.wgsl"),
);

pub(super) const PARTICLE_EMITTER_WGSL_SOURCE: &str = concat!(
    include_str!("shaders/common.wgsl"),
    "\n",
    include_str!("shaders/particle_emitter.wgsl"),
);

pub(super) const SURFEL_PRETRANSFORMED_WGSL_SOURCE: &str = concat!(
    include_str!("shaders/common.wgsl"),
    "\n",
    include_str!("shaders/surfel_projection.wgsl"),
    "\n",
    include_str!("shaders/surfel_pretransformed.wgsl"),
);

pub(super) const SURFEL_EWA_RESOLVE_WGSL_SOURCE: &str =
    include_str!("shaders/surfel_ewa_resolve.wgsl");

pub(crate) struct VoxletPipelines {
    pub scene_bgl: wgpu::BindGroupLayout,
    pub card_effect_bgl: wgpu::BindGroupLayout,
    pub gbuf_read_bgl: wgpu::BindGroupLayout,
    pub ewa_resolve_bgl: wgpu::BindGroupLayout,
    pub blit_bgl: wgpu::BindGroupLayout,
    pub surfel_cam_bgl: wgpu::BindGroupLayout,
    pub surfel_draw_bgl: wgpu::BindGroupLayout,
    pub surfel_compute_bgl: wgpu::BindGroupLayout,
    pub surfel_pre_bgl: wgpu::BindGroupLayout,
    pub surfel_morph_bgl: wgpu::BindGroupLayout,
    pub chunk_pipeline: wgpu::RenderPipeline,
    pub brick_pipeline: wgpu::RenderPipeline,
    pub card_pipeline: wgpu::RenderPipeline,
    pub shatter_pipeline: wgpu::RenderPipeline,
    pub morph_pipeline: wgpu::RenderPipeline,
    pub particle_morph_pipeline: wgpu::RenderPipeline,
    pub surfel_quad_pipeline: wgpu::RenderPipeline,
    pub surfel_point_pipeline: wgpu::RenderPipeline,
    pub surfel_ewa_depth_pipeline: wgpu::RenderPipeline,
    pub surfel_ewa_accum_pipeline: wgpu::RenderPipeline,
    pub surfel_compute_pipeline: wgpu::ComputePipeline,
    pub surfel_pre_pipeline: wgpu::RenderPipeline,
    pub surfel_pre_ewa_depth_pipeline: wgpu::RenderPipeline,
    pub surfel_pre_ewa_accum_pipeline: wgpu::RenderPipeline,
    pub surfel_ewa_resolve_pipeline: wgpu::RenderPipeline,
    pub surfel_morph_pipeline: wgpu::RenderPipeline,
    pub composite_pipeline: wgpu::RenderPipeline,
    pub blit_pipeline: wgpu::RenderPipeline,
}

pub(super) fn flat_pipeline(
    device: &wgpu::Device,
    module: &wgpu::ShaderModule,
    vertex: &str,
    fragment: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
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
        multiview_mask: None,
        cache: None,
    })
}

pub(super) fn texture(
    device: &wgpu::Device,
    [width, height]: [u32; 2],
    label: &str,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn gbuffer_targets() -> [Option<wgpu::ColorTargetState>; 3] {
    std::array::from_fn(|_| {
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })
    })
}

fn gbuffer_depth() -> Option<wgpu::DepthStencilState> {
    Some(wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Depth32Float,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    })
}

/// Delay both shader compilation and allocation until the first emitter or burst.
pub(super) fn create_emitter_pipelines(
    device: &wgpu::Device,
) -> (
    wgpu::ComputePipeline,
    wgpu::ComputePipeline,
    wgpu::RenderPipeline,
) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxlet-persistent-particles"),
        source: wgpu::ShaderSource::Wgsl(PARTICLE_EMITTER_WGSL_SOURCE.into()),
    });
    let compute = |entry| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: None,
            module: &shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            cache: None,
        })
    };
    let render = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-particle-draw"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_persistent_particles"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_persistent_particles"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    (
        compute("cs_particle_index"),
        compute("cs_particle_step_emit"),
        render,
    )
}

pub(crate) fn create_voxlet_pipelines(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
) -> VoxletPipelines {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxlet-modular-wgsl"),
        source: wgpu::ShaderSource::Wgsl(unified_wgsl()),
    });
    let surfel_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxlet-surfel-wgsl"),
        source: wgpu::ShaderSource::Wgsl(surfel_wgsl()),
    });
    let surfel_pre_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxlet-surfel-pretransformed-wgsl"),
        source: wgpu::ShaderSource::Wgsl(SURFEL_PRETRANSFORMED_WGSL_SOURCE.into()),
    });
    let surfel_morph_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxlet-surfel-morph-wgsl"),
        source: wgpu::ShaderSource::Wgsl(surfel_morph_wgsl()),
    });
    let surfel_ewa_resolve_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxlet-surfel-ewa-resolve-wgsl"),
        source: wgpu::ShaderSource::Wgsl(SURFEL_EWA_RESOLVE_WGSL_SOURCE.into()),
    });

    let storage_ro = |binding: u32, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };

    let scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-scene-bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            storage_ro(
                1,
                wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ),
            storage_ro(
                2,
                wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ),
            storage_ro(3, wgpu::ShaderStages::FRAGMENT),
        ],
    });

    let gbuf_tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    let gbuf_read_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-gbuf-read-bgl"),
        entries: &[
            gbuf_tex_entry(0),
            gbuf_tex_entry(1),
            gbuf_tex_entry(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });

    let ewa_resolve_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-ewa-resolve-bgl"),
        entries: &[
            gbuf_tex_entry(0),
            gbuf_tex_entry(1),
            gbuf_tex_entry(2),
            gbuf_tex_entry(3),
        ],
    });

    let blit_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-blit-bgl"),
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
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    });

    let gbuf_targets = gbuffer_targets();
    let depth_state = gbuffer_depth();

    let geom_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-geom-pll"),
        bind_group_layouts: &[Some(&scene_bgl)],
        immediate_size: 0,
    });

    let chunk_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-chunk-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_chunk"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<ChunkVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3, 1 => Float32x3, 2 => Float32, 3 => Uint32, 4 => Uint32
                ],
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_chunk"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: Some(wgpu::Face::Back),
            front_face: wgpu::FrontFace::Ccw,
            ..Default::default()
        },
        depth_stencil: depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let brick_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-brick-dda-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_brick"),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<BrickInstanceGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
                        5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4,
                        9 => Uint32x4, 10 => Float32x4, 11 => Float32x4, 12 => Uint32x2
                    ],
                }),
            ],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_brick"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: Some(wgpu::Face::Back),
            front_face: wgpu::FrontFace::Ccw,
            ..Default::default()
        },
        depth_stencil: depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let card_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-card-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_card"),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2],
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<CardInstanceGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        1 => Float32x4, 2 => Float32x4, 3 => Uint32x4, 4 => Float32x4,
                        5 => Uint32x4, 6 => Float32x4, 7 => Float32x4
                    ],
                }),
            ],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_card"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    // Bindings 0..3 in group 1 are already used by the unified module's composite pass.
    let card_effect_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-card-effect-bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 4,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let card_effect_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-card-effect-pll"),
        bind_group_layouts: &[Some(&scene_bgl), Some(&card_effect_bgl)],
        immediate_size: 0,
    });

    let shatter_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-card-shatter-pipeline"),
        layout: Some(&card_effect_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_card_shatter"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: 4,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Uint32],
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_card_shatter"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let morph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-card-morph-pipeline"),
        layout: Some(&card_effect_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_card_morph"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<MorphPixelGpu>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x2, 1 => Float32x2, 2 => Uint32x2, 3 => Uint32x2
                ],
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_card_shatter"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let particle_morph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-particle-morph-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_particle_morph"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<MorphParticle3DGpu>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x4, 1 => Float32x4, 2 => Uint32x2, 3 => Uint32x2
                ],
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_card_shatter"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: depth_state,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let composite_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-composite-pll"),
        bind_group_layouts: &[Some(&scene_bgl), Some(&gbuf_read_bgl)],
        immediate_size: 0,
    });
    let composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-composite-pipeline"),
        layout: Some(&composite_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_composite"),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let blit_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-blit-pll"),
        bind_group_layouts: &[Some(&blit_bgl)],
        immediate_size: 0,
    });
    let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-blit-pipeline"),
        layout: Some(&blit_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_fullscreen"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_blit"),
            targets: &[Some(wgpu::ColorTargetState {
                format: surface_format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    // Dedicated zero-storage-buffer Group 0 for Surfel shaders so Vertex/Compute stages stay well
    // below WebGPU's 8-storage-buffer-per-stage limit.
    let surfel_cam_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-surfel-cam-bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });

    let uniform_entry = |binding: u32, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };

    let surfel_draw_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-surfel-draw-bgl"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::VERTEX),
            storage_ro(1, wgpu::ShaderStages::VERTEX),
            storage_ro(2, wgpu::ShaderStages::VERTEX),
            storage_ro(4, wgpu::ShaderStages::VERTEX),
            storage_ro(7, wgpu::ShaderStages::VERTEX),
            storage_ro(8, wgpu::ShaderStages::VERTEX),
        ],
    });

    let surfel_compute_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-surfel-compute-bgl"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::COMPUTE),
            storage_ro(1, wgpu::ShaderStages::COMPUTE),
            storage_ro(2, wgpu::ShaderStages::COMPUTE),
            storage_ro(4, wgpu::ShaderStages::COMPUTE),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            storage_ro(7, wgpu::ShaderStages::COMPUTE),
            storage_ro(8, wgpu::ShaderStages::COMPUTE),
        ],
    });

    let surfel_pre_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-surfel-pre-bgl"),
        entries: &[storage_ro(0, wgpu::ShaderStages::VERTEX)],
    });

    let surfel_morph_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("voxlet-surfel-morph-bgl"),
        entries: &[
            uniform_entry(0, wgpu::ShaderStages::VERTEX),
            storage_ro(1, wgpu::ShaderStages::VERTEX),
            storage_ro(2, wgpu::ShaderStages::VERTEX),
            storage_ro(3, wgpu::ShaderStages::VERTEX),
            storage_ro(4, wgpu::ShaderStages::VERTEX),
            storage_ro(5, wgpu::ShaderStages::VERTEX),
            storage_ro(6, wgpu::ShaderStages::VERTEX),
            storage_ro(7, wgpu::ShaderStages::VERTEX),
            storage_ro(8, wgpu::ShaderStages::VERTEX),
        ],
    });

    let surfel_depth_state = gbuffer_depth();
    let surfel_depth_readonly_state = Some(wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Depth32Float,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::LessEqual),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    });
    let ewa_depth_targets = [Some(wgpu::ColorTargetState {
        format: wgpu::TextureFormat::Rgba8Unorm,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    let ewa_additive_blend = Some(wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    });
    let ewa_accum_targets = [
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba16Float,
            blend: ewa_additive_blend,
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba16Float,
            blend: ewa_additive_blend,
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba16Float,
            blend: ewa_additive_blend,
            write_mask: wgpu::ColorWrites::ALL,
        }),
    ];

    let surfel_draw_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-surfel-draw-pll"),
        bind_group_layouts: &[Some(&surfel_cam_bgl), Some(&surfel_draw_bgl)],
        immediate_size: 0,
    });

    let surfel_quad_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-surfel-quad-pipeline"),
        layout: Some(&surfel_draw_pll),
        vertex: wgpu::VertexState {
            module: &surfel_shader,
            entry_point: Some("vs_surfel"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &surfel_shader,
            entry_point: Some("fs_surfel"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: surfel_depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let surfel_point_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-surfel-point-pipeline"),
        layout: Some(&surfel_draw_pll),
        vertex: wgpu::VertexState {
            module: &surfel_shader,
            entry_point: Some("vs_surfel_point"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &surfel_shader,
            entry_point: Some("fs_surfel"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::PointList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: surfel_depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let surfel_ewa_depth_pipeline =
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxlet-surfel-ewa-depth-pipeline"),
            layout: Some(&surfel_draw_pll),
            vertex: wgpu::VertexState {
                module: &surfel_shader,
                entry_point: Some("vs_surfel_ewa_depth"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &surfel_shader,
                entry_point: Some("fs_surfel_ewa_depth"),
                targets: &ewa_depth_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: surfel_depth_state.clone(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

    let surfel_ewa_accum_pipeline =
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxlet-surfel-ewa-accum-pipeline"),
            layout: Some(&surfel_draw_pll),
            vertex: wgpu::VertexState {
                module: &surfel_shader,
                entry_point: Some("vs_surfel_ewa_accum"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &surfel_shader,
                entry_point: Some("fs_surfel_ewa_accum"),
                targets: &ewa_accum_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: surfel_depth_readonly_state.clone(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

    let surfel_compute_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-surfel-compute-pll"),
        bind_group_layouts: &[Some(&surfel_cam_bgl), Some(&surfel_compute_bgl)],
        immediate_size: 0,
    });
    let surfel_compute_pipeline =
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("voxlet-surfel-compute-pipeline"),
            layout: Some(&surfel_compute_pll),
            module: &surfel_shader,
            entry_point: Some("cs_surfel_pretransform"),
            compilation_options: Default::default(),
            cache: None,
        });

    let surfel_pre_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-surfel-pre-pll"),
        bind_group_layouts: &[Some(&surfel_cam_bgl), Some(&surfel_pre_bgl)],
        immediate_size: 0,
    });
    let surfel_pre_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-surfel-pre-pipeline"),
        layout: Some(&surfel_pre_pll),
        vertex: wgpu::VertexState {
            module: &surfel_pre_shader,
            entry_point: Some("vs_surfel_pretransformed"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &surfel_pre_shader,
            entry_point: Some("fs_surfel_pretransformed"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: surfel_depth_state.clone(),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    let surfel_pre_ewa_depth_pipeline =
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxlet-surfel-pre-ewa-depth-pipeline"),
            layout: Some(&surfel_pre_pll),
            vertex: wgpu::VertexState {
                module: &surfel_pre_shader,
                entry_point: Some("vs_surfel_pre_ewa_depth"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &surfel_pre_shader,
                entry_point: Some("fs_surfel_pre_ewa_depth"),
                targets: &ewa_depth_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: surfel_depth_state.clone(),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

    let surfel_pre_ewa_accum_pipeline =
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxlet-surfel-pre-ewa-accum-pipeline"),
            layout: Some(&surfel_pre_pll),
            vertex: wgpu::VertexState {
                module: &surfel_pre_shader,
                entry_point: Some("vs_surfel_pre_ewa_accum"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &surfel_pre_shader,
                entry_point: Some("fs_surfel_pre_ewa_accum"),
                targets: &ewa_accum_targets,
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: surfel_depth_readonly_state,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

    let surfel_ewa_resolve_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-surfel-ewa-resolve-pll"),
        bind_group_layouts: &[Some(&ewa_resolve_bgl)],
        immediate_size: 0,
    });
    let surfel_ewa_resolve_pipeline =
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("voxlet-surfel-ewa-resolve-pipeline"),
            layout: Some(&surfel_ewa_resolve_pll),
            vertex: wgpu::VertexState {
                module: &surfel_ewa_resolve_shader,
                entry_point: Some("vs_ewa_fullscreen"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &surfel_ewa_resolve_shader,
                entry_point: Some("fs_ewa_resolve"),
                targets: &gbuf_targets,
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });

    let surfel_morph_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-surfel-morph-pll"),
        bind_group_layouts: &[Some(&surfel_cam_bgl), Some(&surfel_morph_bgl)],
        immediate_size: 0,
    });
    let surfel_morph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-surfel-morph-pipeline"),
        layout: Some(&surfel_morph_pll),
        vertex: wgpu::VertexState {
            module: &surfel_morph_shader,
            entry_point: Some("vs_surfel_morph"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &surfel_morph_shader,
            entry_point: Some("fs_surfel_morph"),
            targets: &gbuf_targets,
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: surfel_depth_state,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });

    VoxletPipelines {
        scene_bgl,
        card_effect_bgl,
        gbuf_read_bgl,
        ewa_resolve_bgl,
        blit_bgl,
        surfel_cam_bgl,
        surfel_draw_bgl,
        surfel_compute_bgl,
        surfel_pre_bgl,
        surfel_morph_bgl,
        chunk_pipeline,
        brick_pipeline,
        card_pipeline,
        shatter_pipeline,
        morph_pipeline,
        particle_morph_pipeline,
        surfel_quad_pipeline,
        surfel_point_pipeline,
        surfel_ewa_depth_pipeline,
        surfel_ewa_accum_pipeline,
        surfel_compute_pipeline,
        surfel_pre_pipeline,
        surfel_pre_ewa_depth_pipeline,
        surfel_pre_ewa_accum_pipeline,
        surfel_ewa_resolve_pipeline,
        surfel_morph_pipeline,
        composite_pipeline,
        blit_pipeline,
    }
}
