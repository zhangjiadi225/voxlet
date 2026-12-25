//! Declarative `wgpu` BindGroupLayouts and RenderPipelines for all 5 hybrid pixel stages.

use crate::mesher::ChunkVertex;
use crate::morph::{MorphParticle3DGpu, MorphPixelGpu};
use crate::types::{BrickInstanceGpu, CardInstanceGpu};

const UNIFIED_WGSL_SOURCE: &str = concat!(
    include_str!("shaders/common.wgsl"),
    "\n",
    include_str!("shaders/chunk.wgsl"),
    "\n",
    include_str!("shaders/brick_dda.wgsl"),
    "\n",
    include_str!("shaders/card.wgsl"),
    "\n",
    include_str!("shaders/composite.wgsl"),
);

pub(crate) struct VoxletPipelines {
    pub scene_bgl: wgpu::BindGroupLayout,
    pub gbuf_read_bgl: wgpu::BindGroupLayout,
    pub blit_bgl: wgpu::BindGroupLayout,
    pub chunk_pipeline: wgpu::RenderPipeline,
    pub brick_pipeline: wgpu::RenderPipeline,
    pub card_pipeline: wgpu::RenderPipeline,
    pub shatter_pipeline: wgpu::RenderPipeline,
    pub morph_pipeline: wgpu::RenderPipeline,
    pub particle_morph_pipeline: wgpu::RenderPipeline,
    pub composite_pipeline: wgpu::RenderPipeline,
    pub blit_pipeline: wgpu::RenderPipeline,
}

pub(crate) fn create_voxlet_pipelines(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
) -> VoxletPipelines {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("voxlet-modular-wgsl"),
        source: wgpu::ShaderSource::Wgsl(UNIFIED_WGSL_SOURCE.into()),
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
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            storage_ro(1, wgpu::ShaderStages::VERTEX_FRAGMENT),
            storage_ro(2, wgpu::ShaderStages::VERTEX_FRAGMENT),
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

    let gbuf_targets = [
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba8Unorm,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        }),
    ];

    let depth_state = Some(wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Depth32Float,
        depth_write_enabled: true,
        depth_compare: wgpu::CompareFunction::LessEqual,
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    });

    let geom_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-geom-pll"),
        bind_group_layouts: &[&scene_bgl],
        push_constant_ranges: &[],
    });

    let chunk_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-chunk-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_chunk"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<ChunkVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3, 1 => Float32x3, 2 => Float32, 3 => Uint32, 4 => Uint32
                ],
            }],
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
        multiview: None,
        cache: None,
    });

    let brick_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-brick-dda-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_brick"),
            buffers: &[
                wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                },
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<BrickInstanceGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
                        5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4,
                        9 => Uint32x4, 10 => Float32x4, 11 => Float32x4, 12 => Uint32x2
                    ],
                },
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
        multiview: None,
        cache: None,
    });

    let card_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-card-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_card"),
            buffers: &[
                wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2],
                },
                wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<CardInstanceGpu>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        1 => Float32x4, 2 => Float32x4, 3 => Uint32x4, 4 => Float32x4, 5 => Uint32x4
                    ],
                },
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
        multiview: None,
        cache: None,
    });

    let shatter_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-card-shatter-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_card_shatter"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<CardInstanceGpu>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    1 => Float32x4, 2 => Float32x4, 3 => Uint32x4, 4 => Float32x4, 5 => Uint32x4
                ],
            }],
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
        multiview: None,
        cache: None,
    });

    let morph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-card-morph-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_card_morph"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<MorphPixelGpu>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x2, 1 => Float32x2, 2 => Uint32x2, 3 => Uint32x2
                ],
            }],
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
        multiview: None,
        cache: None,
    });

    let particle_morph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("voxlet-particle-morph-pipeline"),
        layout: Some(&geom_pll),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_particle_morph"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<MorphParticle3DGpu>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x4, 1 => Float32x4, 2 => Uint32x2, 3 => Uint32x2
                ],
            }],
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
        multiview: None,
        cache: None,
    });

    let composite_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-composite-pll"),
        bind_group_layouts: &[&scene_bgl, &gbuf_read_bgl],
        push_constant_ranges: &[],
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
        multiview: None,
        cache: None,
    });

    let blit_pll = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("voxlet-blit-pll"),
        bind_group_layouts: &[&blit_bgl],
        push_constant_ranges: &[],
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
        multiview: None,
        cache: None,
    });

    VoxletPipelines {
        scene_bgl,
        gbuf_read_bgl,
        blit_bgl,
        chunk_pipeline,
        brick_pipeline,
        card_pipeline,
        shatter_pipeline,
        morph_pipeline,
        particle_morph_pipeline,
        composite_pipeline,
        blit_pipeline,
    }
}
