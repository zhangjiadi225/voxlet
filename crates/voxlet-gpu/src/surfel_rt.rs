//! GPU runtime resource manager for hollow 3D Surface Particle Shells (`SurfelAsset`).
//!
//! Manages per-asset GPU buffers (avoiding WebGPU's 128 MiB single-binding cap), progressive
//! prefix-LOD selection with hysteresis, optional Compute pre-transform scratch storage,
//! far-field native `PointList` switching, and dual-endpoint full-PBR Surfel ↔ Surfel morphing.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::Zeroable;
use voxlet_format::{SurfelAsset, SurfelLodLevel, VoxletWorldBundle};
use voxlet_sim::{EvaluatedSurfelInstance, SimFrameSnapshot};
use wgpu::util::DeviceExt;

use crate::camera_uniform::FrustumBasis;
use crate::morph::{pair_surfel_keys, surfel_sort_keys};
use crate::types::{
    PretransformedSurfelGpu, SurfelDrawUniformGpu, SurfelMorphUniformGpu,
};

pub const DEFAULT_MAX_SURFEL_POINTS_PER_FRAME: u32 = 650_000;

mod sampling;
use sampling::Sampling;

fn scratch_limit(limits: &wgpu::Limits) -> usize {
    let bytes = limits
        .max_buffer_size
        .min(u64::from(limits.max_storage_buffer_binding_size));
    (bytes / std::mem::size_of::<PretransformedSurfelGpu>() as u64) as usize
}

fn reserve_scratch(used: &mut usize, count: u32, limit: usize) -> bool {
    if count as usize > limit - *used {
        return false;
    }
    *used += count as usize;
    true
}

use crate::review::{DrawPass, SurfelAllocation};

pub(crate) struct GpuSurfelAsset {
    pub points_buf: wgpu::Buffer,
    pub skin_buf: wgpu::Buffer,
    pub skin_ext_buf: wgpu::Buffer,
    pub point_count: u32,
    pub is_skinned: bool,
    pub has_ext_joints: bool,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub radius_scale: f32,
    pub surface_area: f32,
    pub double_sided: bool,
    pub unlit_shading: bool,
    pub lod_levels: Vec<SurfelLodLevel>,
}

// WebGPU buffers belong to the current JS agent. Retain them across reloads
// on that agent without requiring cross-thread sharing.
#[cfg(target_arch = "wasm32")]
pub(crate) type AssetRef = std::rc::Rc<GpuSurfelAsset>;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type AssetRef = Arc<GpuSurfelAsset>;

/// Snapshot of a live Surfel endpoint retained across bundle reload for zero-resampling PBR morph.
pub struct CapturedSurfelEndpoint {
    pub(crate) asset: AssetRef,
    keys: Vec<(u32, u32)>,
    pub matrices: Vec<[[f32; 4]; 3]>,
    pub is_skinned: bool,
    pub world_centroid: [f32; 3],
    pub outline_group: u16,
    pub outline_enabled: bool,
}

pub(crate) struct SurfelCrossFormMorphRuntime {
    src: AssetRef,
    pub src_lod_mul: f32,
    pub src_is_skinned: bool,
    pub src_centroid: [f32; 3],
    pub src_matrices: Vec<[[f32; 4]; 3]>,

    pub dst_asset_idx: usize,
    pub dst_lod_mul: f32,
    pub dst_is_skinned: bool,
    pub outline_enabled: bool,

    pub pairs_buf: wgpu::Buffer,
    pub pair_count: u32,
    pub morph_ubuf: wgpu::Buffer,
    pub morph_mats_buf: wgpu::Buffer,
    pub morph_mats_cap: usize,

    pub elapsed_ms: f32,
    pub duration_ms: f32,
    pub style: u8,
    pub blend: f32,
    pub arc_strength: f32,
}

pub(crate) struct PreparedSurfelDraw {
    pub draw_bg: Option<Arc<wgpu::BindGroup>>,
    pub compute_bg: Option<Arc<wgpu::BindGroup>>,
    pub pre_bg: Option<Arc<wgpu::BindGroup>>,
    pub active_count: u32,
    pub vertex_count: u32,
    pub use_point_list: bool,
    pub use_ewa: bool,
}

pub(crate) struct SurfelRendererState {
    pub assets: Vec<AssetRef>,
    pub skin_mats_buf: wgpu::Buffer,
    pub skin_mats_cap: usize,
    pub draw_ubufs: Vec<wgpu::Buffer>,
    pub pretransformed_buf: Option<wgpu::Buffer>,
    pub pretransformed_cap: usize,
    pub indirect_buf: wgpu::Buffer,
    pub buf_generation: u64,
    cached_draw_bgs: Vec<Option<(usize, u64, Arc<wgpu::BindGroup>)>>,
    cached_compute_bgs: Vec<Option<(usize, u64, Arc<wgpu::BindGroup>)>>,
    pub max_points_per_frame: u32,
    cached_pre_bg: Option<Arc<wgpu::BindGroup>>,
    pub prev_lod_counts: HashMap<(u32, u32), u32>,
    pub surfel_morph: Option<SurfelCrossFormMorphRuntime>,
}

impl SurfelRendererState {
    pub fn new(device: &wgpu::Device) -> Self {
        let skin_mats_cap = 256usize; // 256 affine 3x4 bone matrices (12 KiB)
        let skin_mats_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-surfel-skin-mats"),
            size: (skin_mats_cap * 3 * std::mem::size_of::<[f32; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let indirect_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-surfel-indirect"),
            contents: bytemuck::cast_slice(&[4u32, 0u32, 0u32, 0u32]),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_DST,
        });
        Self {
            assets: Vec::new(),
            skin_mats_buf,
            skin_mats_cap,
            draw_ubufs: Vec::new(),
            pretransformed_buf: None,
            pretransformed_cap: 0,
            indirect_buf,
            buf_generation: 1,
            cached_draw_bgs: Vec::new(),
            cached_compute_bgs: Vec::new(),
            max_points_per_frame: DEFAULT_MAX_SURFEL_POINTS_PER_FRAME,
            cached_pre_bg: None,
            prev_lod_counts: HashMap::new(),
            surfel_morph: None,
        }
    }

    pub fn upload_surfels(&mut self, device: &wgpu::Device, bundle: &VoxletWorldBundle) {
        self.assets.clear();
        self.prev_lod_counts.clear();
        self.buf_generation = self.buf_generation.wrapping_add(1);
        self.cached_draw_bgs.clear();
        self.cached_compute_bgs.clear();
        for s in &bundle.surfels {
            let pts_slice: &[[u32; 4]] = if s.points.is_empty() {
                &[[0u32; 4]]
            } else {
                &s.points
            };
            let points_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("voxlet-surfel-points"),
                contents: bytemuck::cast_slice(pts_slice),
                usage: wgpu::BufferUsages::STORAGE,
            });

            let (skin_slice, has_ext, ext_words): (&[[u32; 2]], bool, Vec<[u32; 2]>) =
                if let Some(sk) = &s.skin {
                    let inf: &[[u32; 2]] = if sk.influences.is_empty() {
                        &[[0u32; 2]]
                    } else {
                        &sk.influences
                    };
                    if !sk.extended_joints.is_empty() {
                        let packed: Vec<[u32; 2]> = sk
                            .extended_joints
                            .iter()
                            .map(|j| {
                                [
                                    (j[0] as u32) | ((j[1] as u32) << 16),
                                    (j[2] as u32) | ((j[3] as u32) << 16),
                                ]
                            })
                            .collect();
                        (inf, true, packed)
                    } else {
                        (inf, false, vec![[0u32; 2]])
                    }
                } else {
                    (&[[0u32; 2]], false, vec![[0u32; 2]])
                };

            let skin_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("voxlet-surfel-skin"),
                contents: bytemuck::cast_slice(skin_slice),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let skin_ext_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("voxlet-surfel-skin-ext"),
                contents: bytemuck::cast_slice(&ext_words),
                usage: wgpu::BufferUsages::STORAGE,
            });

            self.assets.push(AssetRef::new(GpuSurfelAsset {
                points_buf,
                skin_buf,
                skin_ext_buf,
                point_count: s.points.len() as u32,
                is_skinned: s.is_skinned(),
                has_ext_joints: has_ext,
                bounds_min: s.bounds_min,
                bounds_max: s.bounds_max,
                radius_scale: s.radius_scale,
                surface_area: s.surface_area,
                double_sided: s.double_sided,
                unlit_shading: s.unlit_shading,
                lod_levels: s.lod_levels.clone(),
            }));
        }
    }

    /// Captures the primary Surfel endpoint (shared GPU buffers + live matrices) before loading a new bundle.
    pub fn capture_primary_endpoint(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        target: u32,
    ) -> Option<CapturedSurfelEndpoint> {
        let inst = snapshot.surfel_instances.first()?;
        let idx = inst.surfel_index as usize;
        let gpu_asset = self.assets.get(idx)?;
        if gpu_asset.has_ext_joints {
            return None;
        }
        let asset = bundle.surfels.get(idx)?;
        let plan = Sampling::new(&asset.lod_levels, gpu_asset.point_count, target);
        let keys = surfel_sort_keys(
            asset.points.get(..gpu_asset.point_count as usize)?,
            (0..plan.count).map(|i| plan.point(i)),
        );
        let m_off = inst.matrix_offset as usize;
        let m_cnt = (inst.matrix_count as usize).max(1);
        let mats = snapshot
            .surfel_skin_matrices
            .get(m_off..m_off.saturating_add(m_cnt))?
            .to_vec();
        Some(CapturedSurfelEndpoint {
            asset: AssetRef::clone(gpu_asset),
            keys,
            matrices: mats,
            is_skinned: inst.is_skinned,
            world_centroid: inst.world_centroid.to_array(),
            outline_group: inst.outline_group,
            outline_enabled: inst.outline_enabled,
        })
    }

    /// Starts a zero-resampling dual-endpoint full-PBR Surfel ↔ Surfel cross-form morph using 8 B index pairs.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_surfel_morph(
        &mut self,
        device: &wgpu::Device,
        src: CapturedSurfelEndpoint,
        dst_bundle: &VoxletWorldBundle,
        dst_snap: &SimFrameSnapshot,
        duration_ms: f32,
        style: u8,
        target: u32,
    ) -> bool {
        let Some(dst_inst) = dst_snap.surfel_instances.first() else {
            self.surfel_morph = None;
            return false;
        };
        let dst_idx = dst_inst.surfel_index as usize;
        let Some(dst_gpu) = self.assets.get(dst_idx) else {
            self.surfel_morph = None;
            return false;
        };
        if dst_gpu.has_ext_joints {
            self.surfel_morph = None;
            return false;
        }
        let Some(dst_asset) = dst_bundle.surfels.get(dst_idx) else {
            self.surfel_morph = None;
            return false;
        };

        let source = Sampling::new(
            &src.asset.lod_levels,
            src.asset.point_count,
            target.min(src.keys.len() as u32),
        );
        let destination = Sampling::new(
            &dst_asset.lod_levels,
            dst_asset.point_count() as u32,
            target,
        );
        let src_lod_mul = source.radius;
        let dst_lod_mul = destination.radius;
        // The viewport can shrink between capture and morph. Resample the
        // retained keys in their current order, keeping the original GPU IDs.
        let mut src_keys = src.keys;
        if source.count < src_keys.len() as u32 {
            let mut reduced = source;
            if let Some([_, end]) = &mut reduced.interval {
                *end = (*end).min(src_keys.len() as u32);
            }
            for i in 0..reduced.count {
                src_keys[i as usize] = src_keys[reduced.point(i) as usize];
            }
            src_keys.truncate(reduced.count as usize);
        }
        let dst_keys = surfel_sort_keys(
            &dst_asset.points,
            (0..destination.count).map(|i| destination.point(i)),
        );
        let pairs = pair_surfel_keys(src_keys, dst_keys);
        if pairs.is_empty() {
            self.surfel_morph = None;
            return false;
        }

        let pairs_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-surfel-morph-pairs"),
            contents: bytemuck::cast_slice(&pairs),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let morph_ubuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-surfel-morph-ubuf"),
            contents: bytemuck::bytes_of(&SurfelMorphUniformGpu::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mats_cap = (src.matrices.len() + dst_inst.matrix_count as usize + 8).next_power_of_two();
        let morph_mats_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("voxlet-surfel-morph-mats"),
            size: (mats_cap * 3 * std::mem::size_of::<[f32; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        self.surfel_morph = Some(SurfelCrossFormMorphRuntime {
            src: src.asset,
            src_lod_mul,
            src_is_skinned: src.is_skinned,
            src_centroid: src.world_centroid,
            src_matrices: src.matrices,
            dst_asset_idx: dst_idx,
            dst_lod_mul,
            dst_is_skinned: dst_inst.is_skinned,
            outline_enabled: dst_inst.outline_enabled || src.outline_enabled,
            pairs_buf,
            pair_count: pairs.len() as u32,
            morph_ubuf,
            morph_mats_buf,
            morph_mats_cap: mats_cap,
            elapsed_ms: 0.0,
            duration_ms: duration_ms.clamp(40.0, 5000.0),
            style,
            blend: 0.0,
            arc_strength: 0.65,
        });
        true
    }

    pub fn advance_surfel_morph(
        &mut self,
        dt_ms: f32,
        curve_p1: [f32; 2],
        curve_p2: [f32; 2],
        arc_strength: f32,
    ) -> bool {
        let Some(sm) = self.surfel_morph.as_mut() else {
            return false;
        };
        sm.elapsed_ms += dt_ms.max(0.0);
        if sm.elapsed_ms >= sm.duration_ms {
            self.surfel_morph = None;
            return false;
        }
        let u = (sm.elapsed_ms / sm.duration_ms.max(40.0)).clamp(0.0, 1.0);
        sm.blend = voxlet_sim::math::eval_cubic_bezier(
            curve_p1[0],
            curve_p1[1],
            curve_p2[0],
            curve_p2[1],
            u,
        );
        sm.arc_strength = arc_strength.clamp(0.0, 1.5);
        true
    }

    pub fn prepare_surfel_morph_bind_group(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surfel_morph_bgl: &wgpu::BindGroupLayout,
        snapshot: &SimFrameSnapshot,
        world_per_pixel: f32,
    ) -> Option<(wgpu::BindGroup, u32)> {
        let sm = self.surfel_morph.as_mut()?;
        let count = sm.pair_count.min(self.max_points_per_frame);
        if count == 0 {
            return None;
        }
        let dst_gpu = self.assets.get(sm.dst_asset_idx)?;
        let dst_inst = snapshot.surfel_instances.first()?;

        let dst_off = dst_inst.matrix_offset as usize;
        let dst_cnt = (dst_inst.matrix_count as usize).max(1);
        let dst_mats = snapshot
            .surfel_skin_matrices
            .get(dst_off..dst_off.saturating_add(dst_cnt))
            .unwrap_or(&[]);

        let total_mats = sm.src_matrices.len() + dst_mats.len().max(1);
        if total_mats > sm.morph_mats_cap {
            sm.morph_mats_cap = total_mats.next_power_of_two();
            sm.morph_mats_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-surfel-morph-mats"),
                size: (sm.morph_mats_cap * 3 * std::mem::size_of::<[f32; 4]>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        let mut combined_rows: Vec<[f32; 4]> = Vec::with_capacity(total_mats * 3);
        for m in &sm.src_matrices {
            combined_rows.extend_from_slice(m);
        }
        if dst_mats.is_empty() {
            combined_rows.extend_from_slice(&[
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ]);
        } else {
            for m in dst_mats {
                combined_rows.extend_from_slice(m);
            }
        }
        queue.write_buffer(&sm.morph_mats_buf, 0, bytemuck::cast_slice(&combined_rows));

        let flags = (if sm.src_is_skinned { 1u32 } else { 0 })
            | (if sm.dst_is_skinned { 2u32 } else { 0 })
            | (if sm.outline_enabled { 4u32 } else { 0 });
        let uniform = SurfelMorphUniformGpu {
            src_bounds_min_rscale: [
                sm.src.bounds_min[0],
                sm.src.bounds_min[1],
                sm.src.bounds_min[2],
                sm.src.radius_scale,
            ],
            src_bounds_max_lodmul: [
                sm.src.bounds_max[0],
                sm.src.bounds_max[1],
                sm.src.bounds_max[2],
                sm.src_lod_mul,
            ],
            dst_bounds_min_rscale: [
                dst_gpu.bounds_min[0],
                dst_gpu.bounds_min[1],
                dst_gpu.bounds_min[2],
                dst_gpu.radius_scale,
            ],
            dst_bounds_max_lodmul: [
                dst_gpu.bounds_max[0],
                dst_gpu.bounds_max[1],
                dst_gpu.bounds_max[2],
                sm.dst_lod_mul,
            ],
            src_centroid_pad: [sm.src_centroid[0], sm.src_centroid[1], sm.src_centroid[2], 0.0],
            dst_centroid_pad: [
                dst_inst.world_centroid.x,
                dst_inst.world_centroid.y,
                dst_inst.world_centroid.z,
                0.0,
            ],
            matrix_meta: [
                0,
                sm.src_matrices.len().max(1) as u32,
                sm.src_matrices.len() as u32,
                dst_mats.len().max(1) as u32,
            ],
            morph_meta: [
                flags,
                dst_inst.outline_group as u32,
                sm.style as u32,
                sm.pair_count,
            ],
            morph_params: [sm.blend, sm.arc_strength, 0.72, world_per_pixel],
        };
        queue.write_buffer(&sm.morph_ubuf, 0, bytemuck::bytes_of(&uniform));

        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-surfel-morph-bg"),
            layout: surfel_morph_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: sm.morph_ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: sm.src.points_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: sm.src.skin_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: dst_gpu.points_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: dst_gpu.skin_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: sm.morph_mats_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: sm.pairs_buf.as_entire_binding(),
                },
            ],
        });
        Some((bg, count))
    }

    fn select_instance_lod(
        prev_lod_counts: &mut HashMap<(u32, u32), u32>,
        asset: &GpuSurfelAsset,
        inst: &EvaluatedSurfelInstance,
        world_per_pixel: f32,
        lod_bias: f32,
        shatter_amount: f32,
    ) -> (u32, f32) {
        let total = asset.point_count;
        if total == 0 {
            return (0, 1.0);
        }
        // Compute projected surface-area budget (target ~1.38 virtual pixel spacing, biased by lod_bias).
        let world_area = asset.surface_area * inst.uniform_scale * inst.uniform_scale;
        let step_world = (world_per_pixel * 1.38).max(1e-3);
        let raw_desired =
            ((world_area / (step_world * step_world * 0.866)) * lod_bias.clamp(0.25, 2.0))
                .round()
                .clamp(1.0, total as f32) as u32;

        // Keep LOD stable during active shatter/implode effects and apply 12% hysteresis on camera zoom.
        let key = (inst.actor_index, inst.surfel_index);
        let desired = if shatter_amount > 0.001 {
            prev_lod_counts.get(&key).copied().unwrap_or(raw_desired)
        } else if let Some(&prev) = prev_lod_counts.get(&key) {
            let diff = raw_desired.abs_diff(prev) as f32;
            if diff < (prev as f32) * 0.12 {
                prev
            } else {
                raw_desired
            }
        } else {
            raw_desired
        };

        // Pick calibrated discrete LOD tier from asset table (never cuts mid-tier across Morton slices).
        let (k, r_mul) = SurfelAsset::select_lod_from_table(&asset.lod_levels, total, desired);
        prev_lod_counts.insert(key, k);

        (k, r_mul)
    }

    fn plan_draws(
        &mut self,
        limits: &wgpu::Limits,
        snapshot: &SimFrameSnapshot,
        frustum: &FrustumBasis,
        world_per_pixel: f32,
    ) -> (Vec<SurfelAllocation>, usize) {
        let mut visible = Vec::with_capacity(snapshot.surfel_instances.len());
        let mut desired_total = 0u64;
        for (index, inst) in snapshot.surfel_instances.iter().enumerate() {
            let rel = inst.bounds_center - frustum.snapped_target;
            let cull_r = if snapshot.shatter_amount > 0.001 {
                inst.bounds_radius * 2.8
            } else {
                inst.bounds_radius + 8.0
            };
            if rel.dot(frustum.cam_right).abs() > frustum.half_w + cull_r
                || rel.dot(frustum.cam_up).abs() > frustum.half_h + cull_r
            {
                continue;
            }
            let Some(asset) = self.assets.get(inst.surfel_index as usize) else {
                continue;
            };
            let (count, radius_mul) = Self::select_instance_lod(
                &mut self.prev_lod_counts,
                asset,
                inst,
                world_per_pixel,
                snapshot.surfel_lod_bias,
                snapshot.shatter_amount,
            );
            desired_total += u64::from(count);
            visible.push(SurfelAllocation {
                index,
                desired: count,
                count,
                sample_interval: None,
                radius_mul,
                point_list: false,
                compute: false,
            });
        }
        if desired_total == 0 || self.max_points_per_frame == 0 {
            return (Vec::new(), 0);
        }

        // Plan all dispatches before creating bindings. Growing scratch mid-frame would
        // leave earlier dispatches pointing at a different output buffer.
        let limit = scratch_limit(limits);
        let mut scratch = 0usize;
        let budget = u64::from(self.max_points_per_frame);
        let intact = snapshot.shatter_amount <= 0.001;
        let mut remainder = 0;
        for v in &mut visible {
            let inst = &snapshot.surfel_instances[v.index];
            let asset = &self.assets[inst.surfel_index as usize];
            if desired_total > budget {
                let scaled = u64::from(v.count) * budget + remainder;
                let cap = (scaled / desired_total) as u32;
                remainder = scaled % desired_total;
                let plan = Sampling::new(&asset.lod_levels, asset.point_count, cap);
                v.count = plan.count;
                v.radius_mul = plan.radius;
                v.sample_interval = plan.interval;
            }
            let avg_r =
                (asset.surface_area / (v.count.max(1) as f32 * std::f32::consts::PI)).sqrt();
            let avg_px_r = avg_r * v.radius_mul * inst.uniform_scale / world_per_pixel;
            v.point_list = (snapshot.shatter_mode == 1 && snapshot.shatter_amount > 0.88)
                || (avg_px_r < 0.52 && v.count >= 4096);
            v.compute = !v.point_list
                && (snapshot.surfel_use_compute || (intact && v.count >= 16_384))
                && v.count.div_ceil(128) <= limits.max_compute_workgroups_per_dimension
                && reserve_scratch(&mut scratch, v.count, limit);
        }

        (visible, scratch)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_draws(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surfel_draw_bgl: &wgpu::BindGroupLayout,
        surfel_compute_bgl: &wgpu::BindGroupLayout,
        surfel_pre_bgl: &wgpu::BindGroupLayout,
        snapshot: &SimFrameSnapshot,
        frustum: &FrustumBasis,
        pass: DrawPass<'_>,
    ) -> (Vec<PreparedSurfelDraw>, usize) {
        if snapshot.surfel_instances.is_empty() || self.assets.is_empty() {
            return (Vec::new(), 0);
        }

        let world_per_pixel = frustum.uniform.cam_forward[3].max(1e-4);
        let intact = snapshot.shatter_amount <= 0.001;
        // A review fixes record order across the two passes. Real-time
        // playback still compacts visible records with workgroup atomics.
        let ordered = !matches!(pass, DrawPass::Playback);
        let (visible, scratch) = match pass {
            DrawPass::Reference { plan, .. } => {
                let scratch = plan
                    .iter()
                    .filter(|d| d.compute)
                    .map(|d| d.count as usize)
                    .sum();
                (plan, scratch)
            }
            pass => {
                let (draws, scratch) =
                    self.plan_draws(&device.limits(), snapshot, frustum, world_per_pixel);
                if let DrawPass::Capture(out) = pass {
                    out.extend_from_slice(&draws);
                }
                (draws, scratch)
            }
        };
        if visible.is_empty() {
            return (Vec::new(), 0);
        }

        // Upload all skinning affine matrices once for this frame.
        let mat_count = snapshot.surfel_skin_matrices.len().max(1);
        if mat_count > self.skin_mats_cap {
            self.skin_mats_cap = mat_count.next_power_of_two();
            self.skin_mats_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-surfel-skin-mats"),
                size: (self.skin_mats_cap * 3 * std::mem::size_of::<[f32; 4]>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.buf_generation = self.buf_generation.wrapping_add(1);
            self.cached_draw_bgs.clear();
            self.cached_compute_bgs.clear();
        }
        if !snapshot.surfel_skin_matrices.is_empty() {
            queue.write_buffer(
                &self.skin_mats_buf,
                0,
                bytemuck::cast_slice(&snapshot.surfel_skin_matrices),
            );
        }
        if scratch > self.pretransformed_cap {
            self.pretransformed_cap = scratch
                .next_power_of_two()
                .max(4096)
                .min(scratch_limit(&device.limits()));
            self.pretransformed_buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-surfel-pretransformed"),
                size: (self.pretransformed_cap * std::mem::size_of::<PretransformedSurfelGpu>())
                    as u64,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }));
            self.buf_generation = self.buf_generation.wrapping_add(1);
            self.cached_compute_bgs.clear();
            self.cached_pre_bg = None;
        }
        if scratch != 0 {
            let instances = if ordered { scratch as u32 } else { 0 };
            queue.write_buffer(
                &self.indirect_buf,
                0,
                bytemuck::cast_slice(&[4u32, instances, 0, 0]),
            );
        }
        let mut draws = Vec::with_capacity(visible.len());
        let mut total_active_surfels = 0usize;
        // The single shared draw belongs to the first compute dispatch in the plan.
        let mut shared_draw = (scratch != 0).then(|| {
            let bg = self.cached_pre_bg.get_or_insert_with(|| {
                Arc::new(
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("voxlet-surfel-pre-bg"),
                        layout: surfel_pre_bgl,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self
                                .pretransformed_buf
                                .as_ref()
                                .unwrap()
                                .as_entire_binding(),
                        }],
                    }),
                )
            });
            Arc::clone(bg)
        });

        while self.draw_ubufs.len() < visible.len() {
            self.draw_ubufs
                .push(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("voxlet-surfel-draw-ubuf"),
                    size: std::mem::size_of::<SurfelDrawUniformGpu>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        for cache in [&mut self.cached_draw_bgs, &mut self.cached_compute_bgs] {
            if cache.len() < visible.len() {
                cache.resize_with(visible.len(), || None);
            }
        }
        let mut output_offset = 0;
        for (i, v) in visible.into_iter().enumerate() {
            let inst = &snapshot.surfel_instances[v.index];
            let asset_idx = inst.surfel_index as usize;
            let asset = &self.assets[asset_idx];
            let (active_count, lod_mul, use_point_list) = (v.count, v.radius_mul, v.point_list);
            if active_count == 0 {
                continue;
            }
            total_active_surfels += active_count as usize;

            let use_ewa = intact && !use_point_list;
            let flags = (if inst.is_skinned && asset.is_skinned { 1u32 } else { 0 })
                | (if asset.has_ext_joints { 2u32 } else { 0 })
                | (if inst.outline_enabled { 4u32 } else { 0 })
                | 8u32 // 4-vertex tangent quad for both EWA and circular disc shatter
                | (if asset.double_sided { 16u32 } else { 0 })
                | (if asset.unlit_shading { 32u32 } else { 0 })
                | (if use_ewa { 64u32 } else { 0 });
            let slot = if ordered && v.compute {
                let start = output_offset;
                output_offset += active_count;
                start
            } else {
                u32::MAX
            };
            let vertex_count = 4u32;

            let [base, end] = v.sample_interval.unwrap_or([active_count, active_count]);
            let uniform = SurfelDrawUniformGpu {
                bounds_min_rscale: [
                    asset.bounds_min[0],
                    asset.bounds_min[1],
                    asset.bounds_min[2],
                    asset.radius_scale,
                ],
                bounds_max_lodmul: [
                    asset.bounds_max[0],
                    asset.bounds_max[1],
                    asset.bounds_max[2],
                    lod_mul,
                ],
                centroid_extent: [
                    inst.world_centroid.x,
                    inst.world_centroid.y,
                    inst.world_centroid.z,
                    inst.bounds_radius,
                ],
                meta_counts: [
                    inst.matrix_offset,
                    inst.matrix_count,
                    inst.outline_group as u32,
                    flags,
                ],
                weight_ramp: inst.weight_ramp.to_array(),
                sample_params: [active_count, base, end, slot],
            };
            queue.write_buffer(&self.draw_ubufs[i], 0, bytemuck::bytes_of(&uniform));

            let (cached, layout, label) = if v.compute {
                (
                    &mut self.cached_compute_bgs[i],
                    surfel_compute_bgl,
                    "voxlet-surfel-compute-bg",
                )
            } else {
                (
                    &mut self.cached_draw_bgs[i],
                    surfel_draw_bgl,
                    "voxlet-surfel-draw-bg",
                )
            };
            let generation = self.buf_generation;
            let bg = match cached {
                Some((idx, gen, bg)) if *idx == asset_idx && *gen == generation => Arc::clone(bg),
                _ => {
                    // Direct and compute paths have identical inputs. Only compute writes
                    // the shared output records and atomic draw arguments.
                    let mut entries = vec![
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.draw_ubufs[i].as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: asset.points_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: asset.skin_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: asset.skin_ext_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: self.skin_mats_buf.as_entire_binding(),
                        },
                    ];
                    if v.compute {
                        entries.extend([
                            wgpu::BindGroupEntry {
                                binding: 5,
                                resource: self
                                    .pretransformed_buf
                                    .as_ref()
                                    .unwrap()
                                    .as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 6,
                                resource: self.indirect_buf.as_entire_binding(),
                            },
                        ]);
                    }
                    let bg = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some(label),
                        layout,
                        entries: &entries,
                    }));
                    *cached = Some((asset_idx, generation, Arc::clone(&bg)));
                    bg
                }
            };
            let (draw_bg, compute_bg, pre_bg) = if v.compute {
                (None, Some(bg), shared_draw.take())
            } else {
                (Some(bg), None, None)
            };

            draws.push(PreparedSurfelDraw {
                draw_bg,
                compute_bg,
                pre_bg,
                active_count,
                vertex_count,
                use_point_list,
                use_ewa,
            });
        }

        (draws, total_active_surfels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scratch_falls_back_per_instance_at_either_storage_limit() {
        let size = std::mem::size_of::<PretransformedSurfelGpu>() as u32;
        for (buffer, storage) in [(size * 20, size * 13 + 1), (size * 13, size * 20)] {
            let limit = scratch_limit(&wgpu::Limits {
                max_buffer_size: buffer as u64,
                max_storage_buffer_binding_size: storage,
                ..Default::default()
            });
            assert_eq!(limit, 13);
            let mut used = 0;
            assert!(reserve_scratch(&mut used, 8, limit));
            assert!(!reserve_scratch(&mut used, 6, limit));
            assert!(reserve_scratch(&mut used, 5, limit));
            assert_eq!(used, limit);
        }
    }
}
