//! One reusable geometry workspace per renderer. Compute dispatch boundaries
//! synchronize sorted runs and reductions without copying anything to the host.
use super::sampling::Input;
use crate::{
    pipelines,
    surfel_rt::{PoseUpload, SurfelRendererState},
};
use glam::Vec3;
use wgpu::{BindGroup, BindGroupLayout, Buffer, BufferUsages, ComputePipeline, Device};

const GROUP: u32 = 128;

enum Stage {
    Project,
    Reduce,
    Merge,
    Pack,
}

pub(super) struct Plan {
    stride: usize,
    pub words: Vec<u32>,
    dispatches: Vec<(Stage, u32, u32)>,
}

impl Plan {
    pub fn new(device: &Device) -> Self {
        let align = device.limits().min_uniform_buffer_offset_alignment as usize;
        Self {
            stride: 32usize.next_multiple_of(align) / 4,
            words: Vec::new(),
            dispatches: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.words.clear();
        self.dispatches.clear();
    }

    pub fn actor(&mut self, lanes: [u32; 4], glow: bool, cue: u32) {
        let count = lanes[1];
        let groups = count.div_ceil(GROUP);
        let mut step = |width, src| {
            let offset = self.words.len();
            self.words.extend(lanes);
            self.words.extend([u32::from(glow), cue, width, src]);
            self.words.resize(offset + self.stride, 0);
            offset as u32 * 4
        };
        let mut offset = step(0, 0);
        self.dispatches.push((Stage::Project, offset, groups));
        if groups > 1 {
            self.dispatches.push((Stage::Reduce, offset, 1));
            let mut src = 0;
            let mut width = GROUP;
            while width < count {
                offset = step(width, src);
                self.dispatches.push((Stage::Merge, offset, groups));
                src = count - src;
                width *= 2;
            }
            offset = step(0, src);
        }
        self.dispatches.push((Stage::Pack, offset, groups));
    }
}

pub(super) struct Kernels {
    pub clock_layout: BindGroupLayout,
    steps_layout: BindGroupLayout,
    rigid: ComputePipeline,
    project: ComputePipeline,
    reduce: ComputePipeline,
    merge: ComputePipeline,
    pack: ComputePipeline,
    surface_layout: wgpu::PipelineLayout,
    surface: Option<ComputePipeline>,
}

fn pipeline(
    device: &Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    entry: &'static str,
) -> ComputePipeline {
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        module: shader,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    })
}

impl Kernels {
    pub fn new(device: &Device, scene: &BindGroupLayout, surface: &ComputePipeline) -> Self {
        let binding = |binding, ty, dynamic| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: dynamic,
                min_binding_size: None,
            },
            count: None,
        };
        let group_layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("actor-particles"),
                entries,
            })
        };
        let layout = |cam: &BindGroupLayout, inputs: &BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("actor-particles"),
                bind_group_layouts: &[Some(cam), Some(inputs)],
                immediate_size: 0,
            })
        };
        let uniform = wgpu::BufferBindingType::Uniform;
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let write = wgpu::BufferBindingType::Storage { read_only: false };
        let clock_layout = group_layout(&[0, 1, 2].map(|slot| wgpu::BindGroupLayoutEntry {
            visibility: wgpu::ShaderStages::VERTEX,
            ..binding(slot, read, false)
        }));
        let rigid = group_layout(&[
            binding(1, write, false),
            binding(5, read, false),
            binding(6, uniform, false),
        ]);
        let steps_layout = group_layout(&[
            binding(0, uniform, true),
            binding(1, write, false),
            binding(2, write, false),
            binding(3, write, false),
            binding(4, write, false),
            binding(7, write, false),
        ]);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("actor-particles-prepare"),
            source: wgpu::ShaderSource::Wgsl(pipelines::ACTOR_PREPARE_WGSL_SOURCE.into()),
        });
        let steps = layout(scene, &steps_layout);
        Self {
            clock_layout,
            steps_layout,
            rigid: pipeline(device, &layout(scene, &rigid), &shader, "rigid"),
            project: pipeline(device, &steps, &shader, "project_sort"),
            reduce: pipeline(device, &steps, &shader, "reduce_bounds"),
            merge: pipeline(device, &steps, &shader, "merge_runs"),
            pack: pipeline(device, &steps, &shader, "pack"),
            surface_layout: layout(
                &surface.get_bind_group_layout(0),
                &surface.get_bind_group_layout(1),
            ),
            surface: None,
        }
    }

    fn surface(&mut self, device: &Device) -> &ComputePipeline {
        self.surface.get_or_insert_with(|| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("actor-particles-surface"),
                source: wgpu::ShaderSource::Wgsl(pipelines::surfel_wgsl()),
            });
            pipeline(device, &self.surface_layout, &shader, "cs_actor_surface")
        })
    }

    pub fn run(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &BindGroup,
        camera: &BindGroup,
        scratch: &Scratch,
        plan: &Plan,
    ) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("actor-particles-prepare"),
            timestamp_writes: None,
        });
        for part in &scratch.parts {
            match &part.key {
                Key::Surface(..) => {
                    pass.set_pipeline(self.surface.as_ref().unwrap());
                    pass.set_bind_group(0, camera, &[]);
                }
                Key::Rigid(_) => {
                    pass.set_pipeline(&self.rigid);
                    pass.set_bind_group(0, scene, &[]);
                }
            }
            pass.set_bind_group(1, &part.group, &[]);
            pass.dispatch_workgroups(part.groups, 1, 1);
        }
        pass.set_bind_group(0, scene, &[]);
        for (stage, offset, groups) in &plan.dispatches {
            pass.set_pipeline(match stage {
                Stage::Project => &self.project,
                Stage::Reduce => &self.reduce,
                Stage::Merge => &self.merge,
                Stage::Pack => &self.pack,
            });
            pass.set_bind_group(1, &scratch.step_group, &[*offset]);
            pass.dispatch_workgroups(*groups, 1, 1);
        }
    }
}

#[derive(PartialEq)]
enum Key {
    Surface(usize, u64),
    Rigid(Buffer),
}

pub(super) struct Part {
    key: Key,
    params: PoseUpload,
    buffer: Buffer,
    group: BindGroup,
    groups: u32,
}

pub(super) struct Scratch {
    dims: [usize; 3],
    pub points: Buffer,
    #[cfg(test)]
    pub centers: Buffer,
    pub records: Buffer,
    pub clocks: Buffer,
    pub clock_group: BindGroup,
    pub clock_pose: PoseUpload,
    pub steps: Buffer,
    step_group: BindGroup,
    pub steps_pose: PoseUpload,
    pub parts: Vec<Part>,
    pub basis: (Vec3, Vec3, Vec3),
    pose_revision: u64,
}

fn entry(binding: u32, buffer: &Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

fn buffer(device: &Device, size: usize, usage: BufferUsages) -> Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("actor-particle-buffer"),
        size: size as u64,
        usage,
        mapped_at_creation: false,
    })
}

impl Scratch {
    pub fn fits(&self, dims: [usize; 3]) -> bool {
        self.dims.iter().zip(dims).all(|(&cap, n)| cap >= n)
    }

    pub fn new(device: &Device, kernels: &Kernels, dims: [usize; 3]) -> Self {
        let [count, cues, words] = dims.map(usize::next_power_of_two);
        let storage = BufferUsages::STORAGE;
        let keys = buffer(device, count * 2 * 8, storage);
        let bounds = buffer(device, count.div_ceil(GROUP as usize) * 32, storage);
        // Keep the source once and draw in sorted order by reference. The
        // three point-sized buffers together occupy 64 bytes per lane.
        #[cfg(test)]
        let storage = storage | BufferUsages::COPY_SRC;
        let points = buffer(device, count * 32, storage);
        let centers = buffer(device, cues * 16, storage);
        let records = buffer(device, count * 16, storage | BufferUsages::VERTEX);
        let clocks = buffer(device, cues * 8, storage | BufferUsages::COPY_DST);
        let clock_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("actor-clocks"),
            layout: &kernels.clock_layout,
            entries: &[entry(0, &clocks), entry(1, &points), entry(2, &centers)],
        });
        let steps = buffer(
            device,
            words * 4,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        );
        let step_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("actor-geometry"),
            layout: &kernels.steps_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &steps,
                        offset: 0,
                        size: wgpu::BufferSize::new(32),
                    }),
                },
                entry(1, &points),
                entry(2, &keys),
                entry(3, &bounds),
                entry(4, &records),
                entry(7, &centers),
            ],
        });
        Self {
            dims: [count, cues, words],
            points,
            #[cfg(test)]
            centers,
            records,
            clocks,
            clock_group,
            steps,
            step_group,
            clock_pose: PoseUpload::default(),
            steps_pose: PoseUpload::default(),
            parts: Vec::new(),
            basis: Default::default(),
            pose_revision: 0,
        }
    }

    pub fn bind_inputs(
        &mut self,
        device: &Device,
        queue: &wgpu::Queue,
        kernels: &mut Kernels,
        inputs: &[Input],
        surfaces: &SurfelRendererState,
    ) -> bool {
        let mut changed = inputs.len() != self.parts.len();
        self.parts.truncate(inputs.len());
        for (i, input) in inputs.iter().enumerate() {
            let (key, words, count): (_, &[u32], _) = match input {
                Input::Surface(index, params) => {
                    changed |= self.pose_revision != surfaces.pose_revision;
                    (
                        Key::Surface(*index, surfaces.buf_generation),
                        bytemuck::cast_slice(std::slice::from_ref(params)),
                        params.sample_params[0],
                    )
                }
                Input::Rigid(source, params) => (
                    Key::Rigid(source.clone()),
                    bytemuck::cast_slice(std::slice::from_ref(params)),
                    params.range[1],
                ),
            };
            if self.parts.get(i).is_none_or(|part| part.key != key) {
                let uniform = buffer(
                    device,
                    size_of_val(words),
                    BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                );
                let group = match &key {
                    Key::Surface(index, _) => {
                        device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("actor-surface"),
                            layout: &kernels.surface(device).get_bind_group_layout(1),
                            entries: &surfaces.assets[*index].bindings(
                                &uniform,
                                &surfaces.skin_mats_buf,
                                &surfaces.morph_weights_buf,
                                &surfaces.dummy_u32_buf,
                                Some((&self.points, &surfaces.indirect_buf)),
                            ),
                        })
                    }
                    Key::Rigid(source) => device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("actor-rigid"),
                        layout: &kernels.rigid.get_bind_group_layout(1),
                        entries: &[entry(1, &self.points), entry(5, source), entry(6, &uniform)],
                    }),
                };
                let part = Part {
                    key,
                    params: PoseUpload::default(),
                    buffer: uniform,
                    group,
                    groups: 0,
                };
                if i == self.parts.len() {
                    self.parts.push(part);
                } else {
                    self.parts[i] = part;
                }
            }
            let part = &mut self.parts[i];
            changed |= part.params.write(queue, &part.buffer, 0, words);
            part.groups = count.div_ceil(GROUP);
        }
        self.pose_revision = surfaces.pose_revision;
        changed
    }
}
