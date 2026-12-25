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
use crate::morph::build_surfel_morph_pairs;
use crate::types::{
    PretransformedSurfelGpu, SurfelDrawUniformGpu, SurfelMorphUniformGpu,
};

pub(crate) struct GpuSurfelAsset {
    pub points_buf: Arc<wgpu::Buffer>,
    pub skin_buf: Arc<wgpu::Buffer>,
    pub skin_ext_buf: Arc<wgpu::Buffer>,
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

/// Snapshot of a live Surfel endpoint retained across bundle reload for zero-resampling PBR morph.
pub struct CapturedSurfelEndpoint {
    pub asset: SurfelAsset,
    pub points_buf: Arc<wgpu::Buffer>,
    pub skin_buf: Arc<wgpu::Buffer>,
    pub matrices: Vec<[[f32; 4]; 3]>,
    pub is_skinned: bool,
    pub world_centroid: [f32; 3],
    pub outline_group: u16,
    pub outline_enabled: bool,
}

pub(crate) struct SurfelCrossFormMorphRuntime {
    pub src_points_buf: Arc<wgpu::Buffer>,
    pub src_skin_buf: Arc<wgpu::Buffer>,
    pub src_bounds_min: [f32; 3],
    pub src_bounds_max: [f32; 3],
    pub src_radius_scale: f32,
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
    pub use_compute: bool,
    pub use_ewa: bool,
}

pub(crate) struct SurfelRendererState {
    pub assets: Vec<GpuSurfelAsset>,
    pub skin_mats_buf: wgpu::Buffer,
    pub skin_mats_cap: usize,
    pub draw_ubufs: Vec<wgpu::Buffer>,
    pub pretransformed_buf: Option<wgpu::Buffer>,
    pub pretransformed_cap: usize,
    pub indirect_buf: wgpu::Buffer,
    pub buf_generation: u64,
    cached_draw_bgs: Vec<Option<(usize, u64, Arc<wgpu::BindGroup>)>>,
    cached_compute_bg: Option<(usize, u64, Arc<wgpu::BindGroup>)>,
    cached_pre_bg: Option<(u64, Arc<wgpu::BindGroup>)>,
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
            cached_compute_bg: None,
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
        self.cached_compute_bg = None;
        for s in &bundle.surfels {
            let pts_slice: &[[u32; 4]] = if s.points.is_empty() {
                &[[0u32; 4]]
            } else {
                &s.points
            };
            let points_buf = Arc::new(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-surfel-points"),
                    contents: bytemuck::cast_slice(pts_slice),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));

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

            let skin_buf = Arc::new(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-surfel-skin"),
                    contents: bytemuck::cast_slice(skin_slice),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));
            let skin_ext_buf = Arc::new(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-surfel-skin-ext"),
                    contents: bytemuck::cast_slice(&ext_words),
                    usage: wgpu::BufferUsages::STORAGE,
                },
            ));

            self.assets.push(GpuSurfelAsset {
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
            });
        }
    }

    /// Captures the primary Surfel endpoint (Arc GPU buffers + live matrices) before loading a new bundle.
    pub fn capture_primary_endpoint(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
    ) -> Option<CapturedSurfelEndpoint> {
        let inst = snapshot.surfel_instances.first()?;
        let idx = inst.surfel_index as usize;
        let gpu_asset = self.assets.get(idx)?;
        if gpu_asset.has_ext_joints {
            return None;
        }
        let asset = bundle.surfels.get(idx)?.clone();
        let m_off = inst.matrix_offset as usize;
        let m_cnt = (inst.matrix_count as usize).max(1);
        let mats = snapshot
            .surfel_skin_matrices
            .get(m_off..m_off.saturating_add(m_cnt))?
            .to_vec();
        Some(CapturedSurfelEndpoint {
            asset,
            points_buf: Arc::clone(&gpu_asset.points_buf),
            skin_buf: Arc::clone(&gpu_asset.skin_buf),
            matrices: mats,
            is_skinned: inst.is_skinned,
            world_centroid: inst.world_centroid.to_array(),
            outline_group: inst.outline_group,
            outline_enabled: inst.outline_enabled,
        })
    }

    /// Starts a zero-resampling dual-endpoint full-PBR Surfel ↔ Surfel cross-form morph using 8 B index pairs.
    pub fn begin_surfel_morph(
        &mut self,
        device: &wgpu::Device,
        src: CapturedSurfelEndpoint,
        dst_bundle: &VoxletWorldBundle,
        dst_snap: &SimFrameSnapshot,
        duration_ms: f32,
        style: u8,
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

        let src_n = src.asset.points.len();
        let dst_n = dst_asset.points.len();
        if src_n == 0 || dst_n == 0 {
            self.surfel_morph = None;
            return false;
        }
        let (_, src_lod_mul) = src.asset.select_lod(src_n as u32);
        let (_, dst_lod_mul) = dst_asset.select_lod(dst_n as u32);
        let pairs = build_surfel_morph_pairs(&src.asset, src_n, dst_asset, dst_n);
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
            src_points_buf: src.points_buf,
            src_skin_buf: src.skin_buf,
            src_bounds_min: src.asset.bounds_min,
            src_bounds_max: src.asset.bounds_max,
            src_radius_scale: src.asset.radius_scale,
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
                sm.src_bounds_min[0],
                sm.src_bounds_min[1],
                sm.src_bounds_min[2],
                sm.src_radius_scale,
            ],
            src_bounds_max_lodmul: [
                sm.src_bounds_max[0],
                sm.src_bounds_max[1],
                sm.src_bounds_max[2],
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
                    resource: sm.src_points_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: sm.src_skin_buf.as_entire_binding(),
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
        Some((bg, sm.pair_count))
    }

    fn select_instance_lod(
        prev_lod_counts: &mut HashMap<(u32, u32), u32>,
        asset: &GpuSurfelAsset,
        inst: &EvaluatedSurfelInstance,
        world_per_pixel: f32,
        lod_bias: f32,
        shatter_amount: f32,
        shatter_mode: u8,
    ) -> (u32, f32, bool) {
        let total = asset.point_count;
        if total == 0 {
            return (0, 1.0, false);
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

        // Estimate average screen-space surfel radius in virtual pixels.
        let avg_local_r = (asset.surface_area / (k.max(1) as f32 * std::f32::consts::PI)).sqrt();
        let avg_px_r = (avg_local_r * r_mul * inst.uniform_scale) / world_per_pixel.max(1e-4);
        let deep_singularity = shatter_mode == 1 && shatter_amount > 0.88;
        let use_point_list = deep_singularity || (avg_px_r < 0.52 && k >= 4096);
        (k, r_mul, use_point_list)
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
    ) -> (Vec<PreparedSurfelDraw>, usize) {
        if snapshot.surfel_instances.is_empty() || self.assets.is_empty() {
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
            self.cached_compute_bg = None;
        }
        if !snapshot.surfel_skin_matrices.is_empty() {
            let mut flat_rows: Vec<[f32; 4]> =
                Vec::with_capacity(snapshot.surfel_skin_matrices.len() * 3);
            for m in &snapshot.surfel_skin_matrices {
                flat_rows.extend_from_slice(m);
            }
            queue.write_buffer(&self.skin_mats_buf, 0, bytemuck::cast_slice(&flat_rows));
        }

        let world_per_pixel = frustum.uniform.cam_forward[3].max(1e-4);
        let mut draws = Vec::with_capacity(snapshot.surfel_instances.len());
        let mut total_active_surfels = 0usize;

        while self.draw_ubufs.len() < snapshot.surfel_instances.len() {
            self.draw_ubufs.push(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-surfel-draw-ubuf"),
                    contents: bytemuck::bytes_of(&SurfelDrawUniformGpu::zeroed()),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                },
            ));
        }
        if self.cached_draw_bgs.len() < snapshot.surfel_instances.len() {
            self.cached_draw_bgs
                .resize_with(snapshot.surfel_instances.len(), || None);
        }

        for (i, inst) in snapshot.surfel_instances.iter().enumerate() {
            let rel = inst.bounds_center - frustum.snapped_target;
            let cull_r = inst.bounds_radius + if snapshot.shatter_amount > 0.001 {
                inst.bounds_radius * 1.8
            } else {
                8.0
            };
            if rel.dot(frustum.cam_right).abs() > frustum.half_w + cull_r
                || rel.dot(frustum.cam_up).abs() > frustum.half_h + cull_r
            {
                continue;
            }
            let asset_idx = inst.surfel_index as usize;
            let Some(asset) = self.assets.get(asset_idx) else {
                continue;
            };
            let (active_count, lod_mul, use_point_list) = Self::select_instance_lod(
                &mut self.prev_lod_counts,
                asset,
                inst,
                world_per_pixel,
                snapshot.surfel_lod_bias,
                snapshot.shatter_amount,
                snapshot.shatter_mode,
            );
            if active_count == 0 {
                continue;
            }
            total_active_surfels += active_count as usize;

            let use_ewa = snapshot.shatter_amount <= 0.001 && !use_point_list;
            let flags = (if inst.is_skinned && asset.is_skinned { 1u32 } else { 0 })
                | (if asset.has_ext_joints { 2u32 } else { 0 })
                | (if inst.outline_enabled { 4u32 } else { 0 })
                | 8u32 // 4-vertex tangent quad for both EWA and circular disc shatter
                | (if asset.double_sided { 16u32 } else { 0 })
                | (if asset.unlit_shading { 32u32 } else { 0 });
            let vertex_count = 4u32;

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
                active_params: [
                    active_count as f32,
                    if use_ewa { 0.58 } else { 0.72 },
                    world_per_pixel,
                    inst.uniform_scale,
                ],
            };
            queue.write_buffer(&self.draw_ubufs[i], 0, bytemuck::bytes_of(&uniform));

            let use_compute = (snapshot.surfel_use_compute || (use_ewa && active_count >= 16_384))
                && snapshot.surfel_instances.len() == 1
                && !use_point_list;

            let (draw_bg, compute_bg, pre_bg) = if use_compute {
                let need = active_count as usize;
                if self.pretransformed_buf.is_none() || need > self.pretransformed_cap {
                    self.pretransformed_cap = need.next_power_of_two().max(4096);
                    self.pretransformed_buf = Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("voxlet-surfel-pretransformed"),
                        size: (self.pretransformed_cap
                            * std::mem::size_of::<PretransformedSurfelGpu>())
                            as u64,
                        usage: wgpu::BufferUsages::STORAGE,
                        mapped_at_creation: false,
                    }));
                    self.buf_generation = self.buf_generation.wrapping_add(1);
                    self.cached_compute_bg = None;
                    self.cached_pre_bg = None;
                }
                // Reset indirect draw args (`instance_count = 0`) before GPU compaction.
                queue.write_buffer(
                    &self.indirect_buf,
                    0,
                    bytemuck::cast_slice(&[vertex_count, 0u32, 0u32, 0u32]),
                );

                let gen = self.buf_generation;
                let cbg = match &self.cached_compute_bg {
                    Some((cached_asset, cached_gen, bg))
                        if *cached_asset == asset_idx && *cached_gen == gen =>
                    {
                        Arc::clone(bg)
                    }
                    _ => {
                        let pbuf = self.pretransformed_buf.as_ref().unwrap();
                        let bg = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("voxlet-surfel-compute-bg"),
                            layout: surfel_compute_bgl,
                            entries: &[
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
                                wgpu::BindGroupEntry {
                                    binding: 5,
                                    resource: pbuf.as_entire_binding(),
                                },
                                wgpu::BindGroupEntry {
                                    binding: 6,
                                    resource: self.indirect_buf.as_entire_binding(),
                                },
                            ],
                        }));
                        self.cached_compute_bg = Some((asset_idx, gen, Arc::clone(&bg)));
                        bg
                    }
                };
                let pbg = match &self.cached_pre_bg {
                    Some((cached_gen, bg)) if *cached_gen == gen => Arc::clone(bg),
                    _ => {
                        let pbuf = self.pretransformed_buf.as_ref().unwrap();
                        let bg = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("voxlet-surfel-pre-bg"),
                            layout: surfel_pre_bgl,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: pbuf.as_entire_binding(),
                            }],
                        }));
                        self.cached_pre_bg = Some((gen, Arc::clone(&bg)));
                        bg
                    }
                };
                (None, Some(cbg), Some(pbg))
            } else {
                let gen = self.buf_generation;
                let dbg = match &self.cached_draw_bgs[i] {
                    Some((cached_asset, cached_gen, bg))
                        if *cached_asset == asset_idx && *cached_gen == gen =>
                    {
                        Arc::clone(bg)
                    }
                    _ => {
                        let bg = Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("voxlet-surfel-draw-bg"),
                            layout: surfel_draw_bgl,
                            entries: &[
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
                            ],
                        }));
                        self.cached_draw_bgs[i] = Some((asset_idx, gen, Arc::clone(&bg)));
                        bg
                    }
                };
                (Some(dbg), None, None)
            };

            draws.push(PreparedSurfelDraw {
                draw_bg,
                compute_bg,
                pre_bg,
                active_count,
                vertex_count,
                use_point_list,
                use_compute,
                use_ewa,
            });
        }

        (draws, total_active_surfels)
    }
}
