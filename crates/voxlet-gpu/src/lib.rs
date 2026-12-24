//! Cross-platform `wgpu` hybrid pixel/voxel renderer for Voxlet.
//!
//! Runs the identical WGSL pipeline across:
//! - iOS / macOS (`Metal` / `CAMetalLayer` & headless QA)
//! - Android / Linux (`Vulkan` / `GLES` / `TextureView` `ANativeWindow`)
//! - Windows (`DX12` / `Vulkan`)
//! - Web (`WebGPU` / `WebGL2` via `wasm32-unknown-unknown`)

pub mod mesher;

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use thiserror::Error;
use voxlet_format::{CardFacing, VoxletWorldBundle, CHUNK_SIDE};
use voxlet_sim::{CameraState, SimFrameSnapshot};
use wgpu::util::DeviceExt;

use crate::mesher::{greedy_mesh_chunk, ChunkVertex};

#[derive(Debug, Error)]
pub enum GpuError {
    #[error("no compatible wgpu adapter found")]
    NoAdapter,
    #[error("failed to request wgpu device: {0}")]
    RequestDevice(String),
    #[error("GPU buffer map error: {0}")]
    BufferMap(String),
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CameraUniformGpu {
    view_proj: [[f32; 4]; 4],
    cam_origin: [f32; 4],
    cam_right: [f32; 4],
    cam_up: [f32; 4],
    cam_forward: [f32; 4],
    viewport_time: [f32; 4],
    wind_params: [f32; 4],
    silk_day: [f32; 4],
    silk_night: [f32; 4],
    water_bounds: [f32; 4],
    water_params: [f32; 4],
    water_deep: [f32; 4],
    water_shallow: [f32; 4],
    water_foam: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuMaterialSlot {
    day_rgba: [f32; 4],
    night_rgba: [f32; 4],
    params: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct GpuPointLight {
    pos_radius: [f32; 4],
    color_intensity: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BrickInstanceGpu {
    w_col0: [f32; 4],
    w_col1: [f32; 4],
    w_col2: [f32; 4],
    w_col3: [f32; 4],
    inv_col0: [f32; 4],
    inv_col1: [f32; 4],
    inv_col2: [f32; 4],
    inv_col3: [f32; 4],
    dims_offset: [u32; 4],
    pivot_outline: [f32; 4],
    deform_params: [f32; 4],
    remap_packed: [u32; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CardInstanceGpu {
    anchor_yaw: [f32; 4],
    size_pivot: [f32; 4],
    tex_meta: [u32; 4],
    wind_pitch: [f32; 4],
}

struct CardPoolMeta {
    width: u32,
    height: u32,
    pivot_uv: [f32; 2],
    facing_code: u32,
    frame_offsets: Vec<u32>,
}
struct GpuChunkMesh {
    aabb_min: Vec3,
    aabb_max: Vec3,
    vertex_buf: wgpu::Buffer,
    index_buf: wgpu::Buffer,
    index_count: u32,
}

struct PixelGbufferTargets {
    width: u32,
    height: u32,
    albedo_view: wgpu::TextureView,
    normal_ao_view: wgpu::TextureView,
    id_mat_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    _composite_tex: wgpu::Texture,
    composite_view: wgpu::TextureView,
    gbuf_read_bind_group: wgpu::BindGroup,
    blit_bind_group: wgpu::BindGroup,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderStats {
    pub visible_chunks: usize,
    pub total_chunks: usize,
    pub brick_instances: usize,
    pub card_instances: usize,
    pub virtual_width: u32,
    pub virtual_height: u32,
}

pub struct VoxletGpuRenderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    surface_format: wgpu::TextureFormat,
    pixel_upscale: u32,

    scene_bgl: wgpu::BindGroupLayout,
    gbuf_read_bgl: wgpu::BindGroupLayout,
    blit_bgl: wgpu::BindGroupLayout,

    chunk_pipeline: wgpu::RenderPipeline,
    brick_pipeline: wgpu::RenderPipeline,
    card_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,

    cube_vbuf: wgpu::Buffer,
    cube_ibuf: wgpu::Buffer,
    quad_vbuf: wgpu::Buffer,
    quad_ibuf: wgpu::Buffer,
    nearest_sampler: wgpu::Sampler,

    cam_ubuf: wgpu::Buffer,
    palette_sbuf: wgpu::Buffer,
    voxel_pool_sbuf: wgpu::Buffer,
    lights_sbuf: wgpu::Buffer,
    scene_bg: wgpu::BindGroup,

    brick_inst_buf: wgpu::Buffer,
    brick_inst_cap: usize,
    card_inst_buf: wgpu::Buffer,
    card_inst_cap: usize,

    chunk_meshes: Vec<GpuChunkMesh>,
    /// `brick_frame_offsets[brick_idx][frame_idx]` = byte offset inside `voxel_pool`
    brick_frame_offsets: Vec<Vec<u32>>,
    /// `card_frame_offsets[card_idx]` = dimensions, pivot, facing, and byte offsets inside `voxel_pool`
    card_frame_offsets: Vec<CardPoolMeta>,
    light_count: u32,

    targets: Option<PixelGbufferTargets>,
}

fn rgba8_to_f32_srgb_approx(c: [u8; 4]) -> [f32; 4] {
    [
        c[0] as f32 / 255.0,
        c[1] as f32 / 255.0,
        c[2] as f32 / 255.0,
        c[3] as f32 / 255.0,
    ]
}

fn pack_u8_slice_to_u32_words(bytes: &[u8]) -> Vec<u32> {
    if bytes.is_empty() {
        return vec![0u32];
    }
    let word_len = bytes.len().div_ceil(4);
    let mut words = vec![0u32; word_len];
    for (i, &b) in bytes.iter().enumerate() {
        words[i >> 2] |= (b as u32) << ((i & 3) * 8);
    }
    words
}

impl VoxletGpuRenderer {
    /// Creates a headless GPU renderer (used by `voxlet render-qa`, `voxlet bench`, and unit tests).
    pub fn new_headless(pixel_upscale: u32) -> Result<Self, GpuError> {
        pollster::block_on(Self::new_headless_async(pixel_upscale))
    }

    pub async fn new_headless_async(pixel_upscale: u32) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .ok_or(GpuError::NoAdapter)?;

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("voxlet-gpu-device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .map_err(|e| GpuError::RequestDevice(e.to_string()))?;

        Ok(Self::with_device(
            device,
            queue,
            wgpu::TextureFormat::Rgba8Unorm,
            pixel_upscale,
        ))
    }

    pub fn with_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        pixel_upscale: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("voxlet-unified-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders.wgsl").into()),
        });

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
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let gbuf_read_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("voxlet-gbuf-read-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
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

        // 1. Chunk Greedy Mesh Pipeline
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
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32,
                        3 => Uint32,
                        4 => Uint32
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

        // 2. Instanced OBB 3D-DDA Raymarching Pipeline
        // Render back-faces (or unculled box faces) so rays still evaluate even if near plane clips front face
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
                            1 => Float32x4,
                            2 => Float32x4,
                            3 => Float32x4,
                            4 => Float32x4,
                            5 => Float32x4,
                            6 => Float32x4,
                            7 => Float32x4,
                            8 => Float32x4,
                            9 => Uint32x4,
                            10 => Float32x4,
                            11 => Float32x4,
                            12 => Uint32x2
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

        // 3. Instanced 2.5D Pixel Card Pipeline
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
                            1 => Float32x4,
                            2 => Float32x4,
                            3 => Uint32x4,
                            4 => Float32x4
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
            depth_stencil: depth_state,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        // 4. Composite Water + Cel-Lighting + 1px Outline Pipeline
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

        // 5. Crisp Nearest-Neighbor Upscale Blit Pipeline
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

        let unit_cube_verts: [[f32; 3]; 8] = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
            [0.0, 1.0, 1.0],
        ];
        let unit_cube_indices: [u16; 36] = [
            0, 2, 1, 0, 3, 2, // -Z
            4, 5, 6, 4, 6, 7, // +Z
            0, 1, 5, 0, 5, 4, // -Y
            2, 3, 7, 2, 7, 6, // +Y
            0, 4, 7, 0, 7, 3, // -X
            1, 2, 6, 1, 6, 5, // +X
        ];
        let cube_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-cube-vbuf"),
            contents: bytemuck::cast_slice(&unit_cube_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let cube_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-cube-ibuf"),
            contents: bytemuck::cast_slice(&unit_cube_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let quad_verts: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let quad_indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
        let quad_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-quad-vbuf"),
            contents: bytemuck::cast_slice(&quad_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("unit-quad-ibuf"),
            contents: bytemuck::cast_slice(&quad_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let nearest_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("voxlet-nearest-sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let cam_ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-cam-ubuf"),
            contents: bytemuck::bytes_of(&CameraUniformGpu::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let palette_sbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-palette-sbuf"),
            contents: bytemuck::cast_slice(&vec![GpuMaterialSlot::zeroed(); 256]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let voxel_pool_sbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-empty-pool"),
            contents: bytemuck::cast_slice(&[0u32; 4]),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let lights_sbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-lights-sbuf"),
            contents: bytemuck::cast_slice(&vec![GpuPointLight::zeroed(); 64]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let scene_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-scene-bg"),
            layout: &scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: cam_ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: palette_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: voxel_pool_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: lights_sbuf.as_entire_binding(),
                },
            ],
        });

        let brick_inst_cap = 2048usize;
        let brick_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-brick-inst-buf"),
            size: (brick_inst_cap * std::mem::size_of::<BrickInstanceGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let card_inst_cap = 1024usize;
        let card_inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-card-inst-buf"),
            size: (card_inst_cap * std::mem::size_of::<CardInstanceGpu>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            device,
            queue,
            surface_format,
            pixel_upscale: pixel_upscale.max(1),
            scene_bgl,
            gbuf_read_bgl,
            blit_bgl,
            chunk_pipeline,
            brick_pipeline,
            card_pipeline,
            composite_pipeline,
            blit_pipeline,
            cube_vbuf,
            cube_ibuf,
            quad_vbuf,
            quad_ibuf,
            nearest_sampler,
            cam_ubuf,
            palette_sbuf,
            voxel_pool_sbuf,
            lights_sbuf,
            scene_bg,
            brick_inst_buf,
            brick_inst_cap,
            card_inst_buf,
            card_inst_cap,
            chunk_meshes: Vec::new(),
            brick_frame_offsets: Vec::new(),
            card_frame_offsets: Vec::new(),
            light_count: 0,
            targets: None,
        }
    }

    pub fn set_pixel_upscale(&mut self, upscale: u32) {
        let next = upscale.max(1);
        if next != self.pixel_upscale {
            self.pixel_upscale = next;
            self.targets = None;
        }
    }

    /// Uploads a `VoxletWorldBundle` onto the GPU:
    /// 1. Converts 256-slot material palette & lantern point lights.
    /// 2. Packs all dynamic `VoxelBrickAsset` frames + `PixelCardAsset` frames into one flat `u32` GPU storage pool.
    /// 3. Greedy-meshes all `32³` sparse world chunks with cross-chunk Voxel Corner AO.
    pub fn upload_bundle(&mut self, bundle: &VoxletWorldBundle) {
        // 1. Upload 256-slot palette
        let mut gpu_pal = vec![GpuMaterialSlot::zeroed(); 256];
        for (i, slot) in bundle.palette.slots.iter().take(256).enumerate() {
            gpu_pal[i] = GpuMaterialSlot {
                day_rgba: rgba8_to_f32_srgb_approx(slot.albedo_rgba),
                night_rgba: rgba8_to_f32_srgb_approx(slot.night_rgba),
                params: [
                    slot.emissive as f32 / 255.0,
                    slot.roughness as f32 / 255.0,
                    slot.wind_weight as f32 / 255.0,
                    slot.kind as u8 as f32,
                ],
            };
        }
        self.queue
            .write_buffer(&self.palette_sbuf, 0, bytemuck::cast_slice(&gpu_pal));

        // 2. Upload up to 64 lantern point lights
        let mut gpu_lights = vec![GpuPointLight::zeroed(); 64];
        let l_cnt = bundle.environment.lights.len().min(64);
        for (i, l) in bundle.environment.lights.iter().take(64).enumerate() {
            gpu_lights[i] = GpuPointLight {
                pos_radius: [l.position[0], l.position[1], l.position[2], l.radius.max(1.0)],
                color_intensity: [l.color_rgb[0], l.color_rgb[1], l.color_rgb[2], l.intensity],
            };
        }
        self.light_count = l_cnt as u32;
        self.queue
            .write_buffer(&self.lights_sbuf, 0, bytemuck::cast_slice(&gpu_lights));

        // 3. Pack all dynamic voxel bricks & 2.5D pixel cards into `s_voxel_pool`
        let mut pool_bytes: Vec<u8> = Vec::new();
        self.brick_frame_offsets.clear();
        for brick in &bundle.bricks {
            let expected = brick.voxel_len();
            let mut offsets = Vec::with_capacity(brick.frames.len());
            for frame in &brick.frames {
                let off = pool_bytes.len() as u32;
                offsets.push(off);
                if frame.voxels.len() >= expected {
                    pool_bytes.extend_from_slice(&frame.voxels[..expected]);
                } else {
                    pool_bytes.extend_from_slice(&frame.voxels);
                    pool_bytes.resize(off as usize + expected, 0);
                }
            }
            self.brick_frame_offsets.push(offsets);
        }

        self.card_frame_offsets.clear();
        for card in &bundle.cards {
            let expected = (card.width as usize) * (card.height as usize);
            let mut offsets = Vec::with_capacity(card.frames.len());
            for frame in &card.frames {
                let off = pool_bytes.len() as u32;
                offsets.push(off);
                if frame.len() >= expected {
                    pool_bytes.extend_from_slice(&frame[..expected]);
                } else {
                    pool_bytes.extend_from_slice(frame);
                    pool_bytes.resize(off as usize + expected, 0);
                }
            }
            let facing_code = match card.facing {
                CardFacing::CameraBillboardYaw => 0u32,
                CardFacing::FixedPlane => 1u32,
                CardFacing::HangingBanner => 2u32,
            };
            self.card_frame_offsets.push(CardPoolMeta {
                width: card.width as u32,
                height: card.height as u32,
                pivot_uv: card.pivot_uv,
                facing_code,
                frame_offsets: offsets,
            });
        }

        let packed_words = pack_u8_slice_to_u32_words(&pool_bytes);
        self.voxel_pool_sbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-voxel-pool-sbuf"),
            contents: bytemuck::cast_slice(&packed_words),
            usage: wgpu::BufferUsages::STORAGE,
        });

        self.scene_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-scene-bg"),
            layout: &self.scene_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.cam_ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.palette_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.voxel_pool_sbuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.lights_sbuf.as_entire_binding(),
                },
            ],
        });

        // 4. Unpack sparse chunks into fast coordinate hashmap and run cross-chunk Greedy Meshing
        let mut unpacked_map: HashMap<[i32; 3], Vec<u8>> =
            HashMap::with_capacity(bundle.chunks.len());
        for ch in &bundle.chunks {
            if ch.occupancy_mask != 0 {
                unpacked_map.insert(ch.coord, ch.unpack_dense());
            }
        }

        self.chunk_meshes.clear();
        for ch in &bundle.chunks {
            let meshed = greedy_mesh_chunk(ch, &bundle.palette, |wx, wy, wz| {
                let cx = wx.div_euclid(CHUNK_SIDE as i32);
                let cy = wy.div_euclid(CHUNK_SIDE as i32);
                let cz = wz.div_euclid(CHUNK_SIDE as i32);
                let Some(dense) = unpacked_map.get(&[cx, cy, cz]) else {
                    return 0;
                };
                let lx = wx.rem_euclid(CHUNK_SIDE as i32) as usize;
                let ly = wy.rem_euclid(CHUNK_SIDE as i32) as usize;
                let lz = wz.rem_euclid(CHUNK_SIDE as i32) as usize;
                dense[(lz * CHUNK_SIDE + ly) * CHUNK_SIDE + lx]
            });

            if let Some(m) = meshed {
                let vbuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-chunk-vbuf"),
                    contents: bytemuck::cast_slice(&m.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let ibuf = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-chunk-ibuf"),
                    contents: bytemuck::cast_slice(&m.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                self.chunk_meshes.push(GpuChunkMesh {
                    aabb_min: m.aabb_min,
                    aabb_max: m.aabb_max,
                    vertex_buf: vbuf,
                    index_buf: ibuf,
                    index_count: m.indices.len() as u32,
                });
            }
        }
    }

    fn ensure_gbuffer(&mut self, virtual_w: u32, virtual_h: u32) {
        let vw = virtual_w.max(16);
        let vh = virtual_h.max(16);
        if let Some(t) = &self.targets {
            if t.width == vw && t.height == vh {
                return;
            }
        }

        let make_color = |label: &str, filterable: bool| -> (wgpu::Texture, wgpu::TextureView) {
            let mut usage =
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            if filterable {
                usage |= wgpu::TextureUsages::COPY_SRC;
            }
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: vw,
                    height: vh,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            (tex, view)
        };

        let (_, albedo_view) = make_color("voxlet-gbuf-albedo", false);
        let (_, normal_ao_view) = make_color("voxlet-gbuf-normal-ao", false);
        let (_, id_mat_view) = make_color("voxlet-gbuf-id-mat", false);
        let (composite_tex, composite_view) = make_color("voxlet-composite-lowres", true);

        let depth_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-gbuf-depth"),
            size: wgpu::Extent3d {
                width: vw,
                height: vh,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let gbuf_read_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-gbuf-read-bg"),
            layout: &self.gbuf_read_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&normal_ao_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&id_mat_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&depth_view),
                },
            ],
        });

        let blit_bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-blit-bg"),
            layout: &self.blit_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&composite_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.nearest_sampler),
                },
            ],
        });

        self.targets = Some(PixelGbufferTargets {
            width: vw,
            height: vh,
            albedo_view,
            normal_ao_view,
            id_mat_view,
            depth_view,
            _composite_tex: composite_tex,
            composite_view,
            gbuf_read_bind_group,
            blit_bind_group,
        });
    }

    fn build_camera_uniform(
        &self,
        bundle: &VoxletWorldBundle,
        snap: &SimFrameSnapshot,
        vw: u32,
        vh: u32,
    ) -> (CameraUniformGpu, Vec3, Vec3, f32, f32) {
        let cam: CameraState = snap.camera;
        let (sin_y, cos_y) = cam.yaw_rad.sin_cos();
        let (sin_p, cos_p) = cam.pitch_rad.sin_cos();

        let cam_right = Vec3::new(cos_y, sin_y, 0.0).normalize();
        let cam_forward = Vec3::new(-sin_y * cos_p, cos_y * cos_p, -sin_p).normalize();
        let cam_up = cam_right.cross(cam_forward).normalize();

        let ortho_h = cam.ortho_height_voxels.max(16.0);
        let world_per_pixel = ortho_h / (vh.max(1) as f32);
        let ortho_w = world_per_pixel * (vw as f32);
        let half_w = ortho_w * 0.5;
        let half_h = ortho_h * 0.5;

        // Texel-snap camera target on (cam_right, cam_up) plane to eliminate sub-pixel shimmering!
        let u_proj = cam.target.dot(cam_right);
        let v_proj = cam.target.dot(cam_up);
        let w_proj = cam.target.dot(cam_forward);
        let snapped_u = (u_proj / world_per_pixel).round() * world_per_pixel;
        let snapped_v = (v_proj / world_per_pixel).round() * world_per_pixel;
        let snapped_target =
            cam_right * snapped_u + cam_up * snapped_v + cam_forward * w_proj;

        let depth_half = 700.0f32;
        let depth_span = depth_half * 2.0;
        let cam_origin = snapped_target - cam_forward * depth_half;

        let view = Mat4::look_to_rh(cam_origin, cam_forward, cam_up);
        let proj = Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, 0.0, depth_span);
        let view_proj = proj * view;

        let env = &bundle.environment;
        let (water_bounds, water_params, water_deep, water_shallow, water_foam) =
            if let Some(w) = &env.water {
                (
                    [w.x_min, w.x_max, w.y_min, w.y_max],
                    [w.surface_z, w.flow_velocity[0], w.flow_velocity[1], 1.0],
                    rgba8_to_f32_srgb_approx(w.deep_color_rgba),
                    rgba8_to_f32_srgb_approx(w.shallow_color_rgba),
                    rgba8_to_f32_srgb_approx(w.foam_color_rgba),
                )
            } else {
                ([0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4], [0.0; 4])
            };

        let uni = CameraUniformGpu {
            view_proj: view_proj.to_cols_array_2d(),
            cam_origin: [cam_origin.x, cam_origin.y, cam_origin.z, depth_span],
            cam_right: [cam_right.x, cam_right.y, cam_right.z, half_w],
            cam_up: [cam_up.x, cam_up.y, cam_up.z, half_h],
            cam_forward: [cam_forward.x, cam_forward.y, cam_forward.z, world_per_pixel],
            viewport_time: [
                vw as f32,
                vh as f32,
                snap.time_ms as f32 * 0.001,
                snap.night_blend,
            ],
            wind_params: [
                snap.wind_dir.x,
                snap.wind_dir.y,
                snap.wind_strength,
                self.light_count as f32,
            ],
            silk_day: rgba8_to_f32_srgb_approx(env.silk_bg_day_rgba),
            silk_night: rgba8_to_f32_srgb_approx(env.silk_bg_night_rgba),
            water_bounds,
            water_params,
            water_deep,
            water_shallow,
            water_foam,
        };

        (uni, snapped_target, cam_right, half_w, half_h)
    }

    /// Renders a simulation snapshot onto `output_view` (`output_w × output_h`).
    pub fn render_to_view(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        output_view: &wgpu::TextureView,
        output_w: u32,
        output_h: u32,
    ) -> RenderStats {
        let vw = (output_w / self.pixel_upscale).max(16);
        let vh = (output_h / self.pixel_upscale).max(16);
        self.ensure_gbuffer(vw, vh);

        let (cam_uni, snapped_target, cam_right, half_w, half_h) =
            self.build_camera_uniform(bundle, snapshot, vw, vh);
        self.queue
            .write_buffer(&self.cam_ubuf, 0, bytemuck::bytes_of(&cam_uni));
        let cam_up = Vec3::new(cam_uni.cam_up[0], cam_uni.cam_up[1], cam_uni.cam_up[2]);

        // Build & upload frustum-culled dynamic OBB brick instances
        let mut gpu_bricks = Vec::with_capacity(snapshot.brick_instances.len());
        for inst in &snapshot.brick_instances {
            let world_center = inst.world_from_local.w_axis.truncate();
            let rel = world_center - snapped_target;
            let bound_r = (inst.dims[0].max(inst.dims[1]).max(inst.dims[2]) as f32) * 1.2 + 8.0;
            if rel.dot(cam_right).abs() > half_w + bound_r
                || rel.dot(cam_up).abs() > half_h + bound_r
            {
                continue;
            }
            let Some(frames) = self.brick_frame_offsets.get(inst.brick_index as usize) else {
                continue;
            };
            if frames.is_empty() {
                continue;
            }
            let f_off = frames[(inst.frame_index as usize).min(frames.len() - 1)];
            let w_cols = inst.world_from_local.to_cols_array_2d();
            let inv_cols = inst.local_from_world.to_cols_array_2d();
            let pad = if inst.twist_yaw.abs() > 0.01 {
                (inst.dims[0].max(inst.dims[1]) as f32) * 0.25
            } else {
                0.25
            };
            let rp0 = (inst.remap_pair0[0] as u32)
                | ((inst.remap_pair0[1] as u32) << 8)
                | ((inst.remap_pair0[2] as u32) << 16)
                | ((inst.remap_pair0[3] as u32) << 24);
            let rp1 = (inst.remap_pair1[0] as u32)
                | ((inst.remap_pair1[1] as u32) << 8)
                | ((inst.remap_pair1[2] as u32) << 16)
                | ((inst.remap_pair1[3] as u32) << 24);

            gpu_bricks.push(BrickInstanceGpu {
                w_col0: w_cols[0],
                w_col1: w_cols[1],
                w_col2: w_cols[2],
                w_col3: w_cols[3],
                inv_col0: inv_cols[0],
                inv_col1: inv_cols[1],
                inv_col2: inv_cols[2],
                inv_col3: inv_cols[3],
                dims_offset: [
                    inst.dims[0] as u32,
                    inst.dims[1] as u32,
                    inst.dims[2] as u32,
                    f_off,
                ],
                pivot_outline: [
                    inst.pivot[0],
                    inst.pivot[1],
                    inst.pivot[2],
                    inst.outline_group as f32,
                ],
                deform_params: [inst.twist_yaw, inst.bend, pad, 0.0],
                remap_packed: [rp0, rp1],
            });
        }

        if gpu_bricks.len() > self.brick_inst_cap {
            self.brick_inst_cap = gpu_bricks.len().next_power_of_two();
            self.brick_inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-brick-inst-buf"),
                size: (self.brick_inst_cap * std::mem::size_of::<BrickInstanceGpu>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !gpu_bricks.is_empty() {
            self.queue.write_buffer(
                &self.brick_inst_buf,
                0,
                bytemuck::cast_slice(&gpu_bricks),
            );
        }

        // Build & upload 2.5D pixel card instances
        let mut gpu_cards = Vec::with_capacity(snapshot.card_instances.len());
        for ci in &snapshot.card_instances {
            let Some(meta) = self.card_frame_offsets.get(ci.card_index as usize) else {
                continue;
            };
            if meta.frame_offsets.is_empty() {
                continue;
            }
            let f_off =
                meta.frame_offsets[(ci.frame_index as usize).min(meta.frame_offsets.len() - 1)];
            gpu_cards.push(CardInstanceGpu {
                anchor_yaw: [
                    ci.anchor_world.x,
                    ci.anchor_world.y,
                    ci.anchor_world.z,
                    ci.yaw,
                ],
                size_pivot: [
                    ci.size_voxels.x,
                    ci.size_voxels.y,
                    meta.pivot_uv[0],
                    meta.pivot_uv[1],
                ],
                tex_meta: [
                    meta.width,
                    meta.height,
                    f_off,
                    ((ci.outline_group as u32) << 8) | (meta.facing_code & 255),
                ],
                wind_pitch: [ci.wind_phase, ci.wind_amplitude, ci.pitch, 0.0],
            });
        }

        if gpu_cards.len() > self.card_inst_cap {
            self.card_inst_cap = gpu_cards.len().next_power_of_two();
            self.card_inst_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-card-inst-buf"),
                size: (self.card_inst_cap * std::mem::size_of::<CardInstanceGpu>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !gpu_cards.is_empty() {
            self.queue
                .write_buffer(&self.card_inst_buf, 0, bytemuck::cast_slice(&gpu_cards));
        }

        let targets = self.targets.as_ref().unwrap();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-frame-encoder"),
            });

        let mut visible_chunks = 0usize;

        // Pass 1: Geometry -> Low-Res Pixel G-Buffer
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-gbuffer-pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.albedo_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.normal_ao_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &targets.id_mat_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    }),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            rpass.set_bind_group(0, &self.scene_bg, &[]);

            // 1A. Frustum-culled Sparse World Chunks
            rpass.set_pipeline(&self.chunk_pipeline);
            for cm in &self.chunk_meshes {
                let center = (cm.aabb_min + cm.aabb_max) * 0.5;
                let radius = cm.aabb_max.distance(cm.aabb_min) * 0.5;
                let horiz_dist = (center - snapped_target).dot(cam_right).abs();
                if horiz_dist > half_w + radius + 32.0 {
                    continue;
                }
                visible_chunks += 1;
                rpass.set_vertex_buffer(0, cm.vertex_buf.slice(..));
                rpass.set_index_buffer(cm.index_buf.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(0..cm.index_count, 0, 0..1);
            }

            // 1B. Instanced OBB 3D-DDA Dynamic Voxel Bricks (1 single instanced draw call!)
            if !gpu_bricks.is_empty() {
                rpass.set_pipeline(&self.brick_pipeline);
                rpass.set_vertex_buffer(0, self.cube_vbuf.slice(..));
                rpass.set_vertex_buffer(1, self.brick_inst_buf.slice(..));
                rpass.set_index_buffer(self.cube_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                rpass.draw_indexed(0..36, 0, 0..(gpu_bricks.len() as u32));
            }

            // 1C. Instanced 2.5D Depth-Tested Pixel Cards
            if !gpu_cards.is_empty() {
                rpass.set_pipeline(&self.card_pipeline);
                rpass.set_vertex_buffer(0, self.quad_vbuf.slice(..));
                rpass.set_vertex_buffer(1, self.card_inst_buf.slice(..));
                rpass.set_index_buffer(self.quad_ibuf.slice(..), wgpu::IndexFormat::Uint16);
                rpass.draw_indexed(0..6, 0, 0..(gpu_cards.len() as u32));
            }
        }

        // Pass 2: Bian River Water Reflections + Cel-Palette Lighting + 1px Outlines -> Low-Res Composite
        {
            let mut cpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-composite-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.composite_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            cpass.set_pipeline(&self.composite_pipeline);
            cpass.set_bind_group(0, &self.scene_bg, &[]);
            cpass.set_bind_group(1, &targets.gbuf_read_bind_group, &[]);
            cpass.draw(0..3, 0..1);
        }

        // Pass 3: Nearest-Neighbor Crisp Upscale Blit -> Output Presentation View
        {
            let mut bpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("voxlet-blit-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: output_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            bpass.set_pipeline(&self.blit_pipeline);
            bpass.set_bind_group(0, &targets.blit_bind_group, &[]);
            bpass.draw(0..3, 0..1);
        }

        self.queue.submit(std::iter::once(encoder.finish()));

        RenderStats {
            visible_chunks,
            total_chunks: self.chunk_meshes.len(),
            brick_instances: gpu_bricks.len(),
            card_instances: gpu_cards.len(),
            virtual_width: vw,
            virtual_height: vh,
        }
    }

    /// Renders a deterministic RGBA8 frame buffer on the GPU for `voxlet render-qa` / headless video export.
    pub fn render_rgba8_frame(
        &mut self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        width: u32,
        height: u32,
    ) -> Result<(Vec<u8>, RenderStats), GpuError> {
        let out_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-headless-out-tex"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.surface_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let stats = self.render_to_view(bundle, snapshot, &out_view, width, height);

        let unpadded_bytes_per_row = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;

        let readback_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-headless-readback"),
            size: (padded_bytes_per_row * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("voxlet-readback-encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &out_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback_buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(std::iter::once(encoder.finish()));

        let slice = readback_buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| GpuError::BufferMap(e.to_string()))?
            .map_err(|e| GpuError::BufferMap(e.to_string()))?;

        let mapped = slice.get_mapped_range();
        let mut rgba = Vec::with_capacity((unpadded_bytes_per_row * height) as usize);
        for row in 0..height {
            let start = (row * padded_bytes_per_row) as usize;
            let end = start + (unpadded_bytes_per_row as usize);
            rgba.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        readback_buf.unmap();

        Ok((rgba, stats))
    }
}
