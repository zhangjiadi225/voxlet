//! GPU runtime resource manager for hollow 3D Surface Particle Shells (`SurfelAsset`).
//!
//! Manages per-asset GPU buffers (avoiding WebGPU's 128 MiB single-binding cap), progressive
//! prefix-LOD selection with hysteresis, optional Compute pre-transform scratch storage,
//! far-field native `PointList` switching, and dual-endpoint full-PBR Surfel ↔ Surfel morphing.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::Zeroable;
use voxlet_format::surfel::SurfelDetail;
use voxlet_format::{
    SurfelAsset, SurfelLodLevel, SurfelMorphTable, SurfelPoints, VoxletWorldBundle,
};
use voxlet_sim::{EvaluatedSurfelInstance, SimFrameSnapshot};
use wgpu::util::DeviceExt;

use crate::camera_uniform::FrustumBasis;
use crate::morph::{pair_surfel_keys, surfel_sort_keys};
use crate::types::{PretransformedSurfelGpu, SurfelDrawUniformGpu, SurfelMorphUniformGpu};

pub const DEFAULT_MAX_SURFEL_POINTS_PER_FRAME: u32 = 650_000;

mod patch;
mod pose;
pub use patch::SurfaceUpload;
use pose::PoseUpload;
mod sampling;
pub(crate) use sampling::Sampling;

fn scratch_limit(limits: &wgpu::Limits) -> usize {
    let bytes = limits
        .max_buffer_size
        .min(limits.max_storage_buffer_binding_size);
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
    // Only editable points have COPY_DST and a full mirror for patching.
    source: Option<SurfelAsset>,
    // Playback shares the simulation's immutable point words (copy on write).
    // Skin, morph and draw metadata are independent of this buffer.
    playback: Option<(String, SurfelPoints)>,
    pub points_buf: wgpu::Buffer,
    pub skin_buf: wgpu::Buffer,
    /// `None` for legacy assets without sparse morph targets (binds shared 4B dummy buffer).
    pub morph_data_buf: Option<wgpu::Buffer>,
    pub morph_target_count: u32,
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

/// Packs sparse morph targets into a CSR-like `Vec<u32>` matching `surfel.wgsl`:
/// - Header: `point_count * 2` words: `[delta_start_word, delta_count]` per point.
/// - Records: 8 words per delta `[target_idx, dx_bits, dy_bits, dz_bits, dnx_bits, dny_bits, dnz_bits, dr_bits]`.
pub(crate) fn pack_morph_table(point_count: usize, table: &SurfelMorphTable) -> Vec<u32> {
    // Build the index in-place, without a heap allocation for every affected point.
    let header_words = point_count * 2;
    let mut out = vec![0u32; header_words];
    for target in &table.targets {
        for delta in &target.deltas {
            if let Some(count) = out.get_mut(delta.point_index as usize * 2 + 1) {
                *count += 1;
            }
        }
    }
    let mut cursor = header_words as u32;
    for header in out.as_chunks_mut::<2>().0 {
        header[0] = cursor;
        cursor += header[1] * 8;
        header[1] = 0;
    }
    out.resize(cursor as usize, 0);
    for (ti, target) in table.targets.iter().enumerate() {
        for delta in &target.deltas {
            let h = delta.point_index as usize * 2;
            if h >= header_words {
                continue;
            }
            let p = (out[h] + out[h + 1] * 8) as usize;
            out[h + 1] += 1;
            out[p] = ti as u32;
            out[p + 1..p + 4].copy_from_slice(&delta.pos_delta.map(f32::to_bits));
            out[p + 4..p + 7].copy_from_slice(&delta.normal_delta.map(f32::to_bits));
            out[p + 7] = delta.radius_delta.to_bits();
        }
    }
    out
}

#[derive(Clone, Default)]
pub(super) struct ViewLodHistory {
    frame_id: u64,
    roster_revision: u64,
    version: u64,
    bias: f32,
    counts: HashMap<(u32, u32), u32>,
}

fn material_fields(
    ov: Option<voxlet_sim::skeleton::EvaluatedMaterialOverride>,
) -> ([f32; 4], [f32; 4]) {
    ov.map_or(([0.; 4], [0.; 4]), |m| {
        let [r, g, b] = m.rgb.map(|c| c as f32 / 255.);
        ([r, g, b, 1.], [m.metallic, m.roughness, m.emissive, 0.])
    })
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
    pub morph_weights: Vec<f32>,
    pub actor_index: u32,
    pub view_id: String,
    pub material_override: Option<voxlet_sim::skeleton::EvaluatedMaterialOverride>,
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
    src_weights: Vec<f32>,
    src_material: Option<voxlet_sim::skeleton::EvaluatedMaterialOverride>,
    dst_actor_index: u32,
    dst_view_id: String,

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
    draw_ubufs: Vec<(wgpu::Buffer, PoseUpload)>,
    skin_upload: PoseUpload,
    weight_upload: PoseUpload,
    pub pretransformed_buf: Option<wgpu::Buffer>,
    pub pretransformed_cap: usize,
    low_usage_frames: u8,
    pub indirect_buf: wgpu::Buffer,
    pub buf_generation: u64,
    cached_draw_bgs: Vec<Option<(usize, u64, Arc<wgpu::BindGroup>)>>,
    cached_compute_bgs: Vec<Option<(usize, u64, Arc<wgpu::BindGroup>)>>,
    pub max_points_per_frame: u32,
    fixed_detail: Option<SurfelDetail>,
    cached_pre_bg: Option<Arc<wgpu::BindGroup>>,
    pub(super) view_lods: HashMap<String, ViewLodHistory>,
    has_view_drivers: bool,
    pub dummy_u32_buf: wgpu::Buffer,
    pub morph_weights_buf: wgpu::Buffer,
    pub morph_weights_cap: usize,
    stage: crate::staging::StageBuffers,
    pub surfel_morph: Option<SurfelCrossFormMorphRuntime>,
}

impl SurfelRendererState {
    pub(crate) fn release_scratch(&mut self) {
        self.low_usage_frames = 0;
        self.pretransformed_buf = None;
        self.pretransformed_cap = 0;
        self.cached_compute_bgs.clear();
        self.cached_pre_bg = None;
    }

    // Give camera motion and brief LOD changes time to settle before resizing.
    fn trim_scratch(&mut self, used: usize) {
        if self.pretransformed_cap > 4096 && used <= self.pretransformed_cap / 4 {
            self.low_usage_frames += 1;
            if self.low_usage_frames >= 120 {
                self.release_scratch();
            }
        } else {
            self.low_usage_frames = 0;
        }
    }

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
        let dummy_u32_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-surfel-dummy-u32"),
            contents: bytemuck::cast_slice(&[0u32]),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let morph_weights_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("voxlet-surfel-morph-weights"),
            contents: bytemuck::cast_slice(&[0.0f32]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        Self {
            assets: Vec::new(),
            skin_mats_buf,
            skin_mats_cap,
            draw_ubufs: Vec::new(),
            skin_upload: PoseUpload::default(),
            weight_upload: PoseUpload::default(),
            pretransformed_buf: None,
            pretransformed_cap: 0,
            low_usage_frames: 0,
            indirect_buf,
            buf_generation: 1,
            cached_draw_bgs: Vec::new(),
            cached_compute_bgs: Vec::new(),
            max_points_per_frame: DEFAULT_MAX_SURFEL_POINTS_PER_FRAME,
            fixed_detail: None,
            cached_pre_bg: None,
            view_lods: HashMap::new(),
            has_view_drivers: false,
            dummy_u32_buf,
            morph_weights_buf,
            morph_weights_cap: 1,
            stage: Default::default(),
            surfel_morph: None,
        }
    }

    pub fn upload_surfels(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bundle: &VoxletWorldBundle,
        editable: bool,
    ) -> SurfaceUpload {
        self.stage = crate::staging::StageBuffers::new(bundle.environment.staging.as_ref());
        // A new staging prefix can shift the same weights to another offset.
        self.weight_upload = PoseUpload::default();
        let mut previous = HashMap::new();
        let mut shared = HashMap::new();
        if editable {
            for asset in self.assets.drain(..) {
                if let Some(source) = &asset.source {
                    previous.insert(source.id.clone(), asset);
                }
            }
        } else if !self.assets.is_empty() {
            // A matching id only selects a candidate. Compare all packed words
            // before retaining its buffer. Drop unrelated handles before allocating.
            let next: HashMap<_, _> = bundle
                .surfels
                .iter()
                .enumerate()
                .map(|(i, s)| (&s.id, (i, &s.points)))
                .collect();
            for asset in self.assets.drain(..) {
                if let Some((id, points)) = &asset.playback {
                    if let Some(&(i, candidate)) = next.get(id) {
                        if points == candidate {
                            shared.insert(i, asset.points_buf.clone());
                        }
                    }
                }
            }
        }
        let mut stats = SurfaceUpload::default();
        self.view_lods.clear();
        self.has_view_drivers = bundle.rigs.iter().any(|rig| {
            rig.extensions.as_ref().is_some_and(|ext| {
                ext.drivers
                    .iter()
                    .any(|d| d.scope == voxlet_format::RigDriverScope::ViewRelative)
            })
        });
        self.buf_generation = self.buf_generation.wrapping_add(1);
        self.cached_draw_bgs.clear();
        self.cached_compute_bgs.clear();
        for (index, s) in bundle.surfels.iter().enumerate() {
            if let Some(mut asset) = previous.remove(&s.id) {
                if stats.retain(&mut asset, s, queue) {
                    self.assets.push(asset);
                    continue;
                }
            }
            let points_buf = if let Some(buffer) = shared.remove(&index) {
                buffer
            } else {
                stats.allocated += 1;
                stats.point_bytes += s.points.len() * 16;
                let pts_slice: &[[u32; 4]] = if s.points.is_empty() {
                    &[[0u32; 4]]
                } else {
                    &s.points
                };
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-surfel-points"),
                    contents: bytemuck::cast_slice(pts_slice),
                    usage: wgpu::BufferUsages::STORAGE
                        | if editable {
                            wgpu::BufferUsages::COPY_DST
                        } else {
                            wgpu::BufferUsages::empty()
                        },
                })
            };

            let mut packed_skin = Vec::new();
            let mut has_ext = false;
            // Append wide joint indices after the regular skin influences. Both rendering
            // and transition shaders can then address a skin with a single binding.
            let skin_slice = if let Some(skin) = &s.skin {
                if !skin.extended_joints.is_empty() {
                    has_ext = true;
                    packed_skin.reserve(skin.influences.len() + skin.extended_joints.len());
                    packed_skin.extend_from_slice(&skin.influences);
                    packed_skin.extend(skin.extended_joints.iter().map(|j| {
                        [
                            u32::from(j[0]) | (u32::from(j[1]) << 16),
                            u32::from(j[2]) | (u32::from(j[3]) << 16),
                        ]
                    }));
                    packed_skin.as_slice()
                } else {
                    skin.influences.as_slice()
                }
            } else {
                &[]
            };
            let skin_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("voxlet-surfel-skin"),
                contents: if skin_slice.is_empty() {
                    &[0u8; 8]
                } else {
                    bytemuck::cast_slice(skin_slice)
                },
                usage: wgpu::BufferUsages::STORAGE,
            });

            let (morph_data_buf, morph_target_count) = if let Some(table) = &s.morph_table {
                let packed = pack_morph_table(s.points.len(), table);
                let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("voxlet-surfel-morph-data"),
                    contents: bytemuck::cast_slice(&packed),
                    usage: wgpu::BufferUsages::STORAGE,
                });
                (Some(buf), table.targets.len() as u32)
            } else {
                (None, 0)
            };

            self.assets.push(AssetRef::new(GpuSurfelAsset {
                source: editable.then(|| s.clone()),
                playback: (!editable).then(|| (s.id.clone(), s.points.clone())),
                points_buf,
                skin_buf,
                morph_data_buf,
                morph_target_count,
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
        stats
    }

    /// Captures the primary Surfel endpoint (delegates to `capture_endpoint_for`).
    pub fn capture_primary_endpoint(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        target: u32,
    ) -> Option<CapturedSurfelEndpoint> {
        let [first] = snapshot.surfel_instances.as_slice() else {
            return None;
        };
        self.capture_endpoint_for(bundle, snapshot, first.actor_index, None, target)
    }

    /// Captures the exact `(actor_index, surface_id)` Surfel endpoint, preserving active sparse
    /// morph weights for cross-form transitions without falling back to unrelated instances (J2).
    pub fn capture_endpoint_for(
        &self,
        bundle: &VoxletWorldBundle,
        snapshot: &SimFrameSnapshot,
        actor_index: u32,
        surface_id: Option<&str>,
        target: u32,
    ) -> Option<CapturedSurfelEndpoint> {
        let inst = snapshot.surfel_instances.iter().find(|i| {
            i.actor_index == actor_index
                && surface_id.is_none_or(|sid| {
                    bundle
                        .surfels
                        .get(i.surfel_index as usize)
                        .is_some_and(|a| a.id == sid)
                })
        })?;
        let idx = inst.surfel_index as usize;
        let gpu_asset = self.assets.get(idx)?;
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
        let w_off = inst.morph_weight_offset as usize;
        let w_cnt = inst.morph_weight_count as usize;
        let morph_weights = snapshot
            .surfel_morph_weights
            .get(w_off..w_off.checked_add(w_cnt)?)?
            .to_vec();
        Some(CapturedSurfelEndpoint {
            asset: AssetRef::clone(gpu_asset),
            keys,
            matrices: mats,
            morph_weights,
            actor_index,
            view_id: snapshot.view_id.clone(),
            material_override: inst.material_override,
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
        dst_inst: &EvaluatedSurfelInstance,
        duration_ms: f32,
        style: u8,
        target: u32,
    ) -> bool {
        let dst_idx = dst_inst.surfel_index as usize;
        if self.assets.get(dst_idx).is_none() {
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
        let mats_cap =
            (src.matrices.len() + dst_inst.matrix_count as usize + 8).next_power_of_two();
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
            src_weights: src.morph_weights,
            src_material: src.material_override,
            dst_actor_index: dst_inst.actor_index,
            dst_view_id: dst_snap.view_id.clone(),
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
        if sm.dst_view_id != snapshot.view_id {
            return None;
        }
        let dst_inst = snapshot.surfel_instances.iter().find(|draw| {
            draw.actor_index == sm.dst_actor_index && draw.surfel_index as usize == sm.dst_asset_idx
        })?;
        let w_off = dst_inst.morph_weight_offset as usize;
        let dst_weights = snapshot
            .surfel_morph_weights
            .get(w_off..w_off.checked_add(dst_inst.morph_weight_count as usize)?)?;

        let dst_off = dst_inst.matrix_offset as usize;
        let dst_cnt = (dst_inst.matrix_count as usize).max(1);
        let dst_mats = snapshot
            .surfel_skin_matrices
            .get(dst_off..dst_off.saturating_add(dst_cnt))
            .unwrap_or(&[]);

        let weight_rows = sm.src_weights.len().div_ceil(4) + dst_weights.len().div_ceil(4);
        let total_mats = sm.src_matrices.len() + dst_mats.len().max(1) + weight_rows.div_ceil(3);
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
        let mut append_weights = |asset: &GpuSurfelAsset, weights: &[f32]| {
            let offset = combined_rows.len() as u32;
            combined_rows.extend(weights.chunks(4).map(|chunk| {
                let mut row = [0.; 4];
                row[..chunk.len()].copy_from_slice(chunk);
                row
            }));
            [
                offset,
                (weights.len() as u32).min(asset.morph_target_count),
                if asset.has_ext_joints {
                    asset.point_count
                } else {
                    0
                },
                0,
            ]
        };
        let src_info = append_weights(&sm.src, &sm.src_weights);
        let dst_info = append_weights(dst_gpu, dst_weights);
        queue.write_buffer(&sm.morph_mats_buf, 0, bytemuck::cast_slice(&combined_rows));

        let flags = (if sm.src_is_skinned { 1u32 } else { 0 })
            | (if sm.dst_is_skinned { 2u32 } else { 0 })
            | (if sm.outline_enabled { 4u32 } else { 0 });
        let (src_rgb, src_pbr) = material_fields(sm.src_material);
        let (dst_rgb, dst_pbr) = material_fields(dst_inst.material_override);
        let uniform = SurfelMorphUniformGpu {
            src_info,
            dst_info,
            src_rgb,
            src_pbr,
            dst_rgb,
            dst_pbr,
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
            src_centroid_pad: [
                sm.src_centroid[0],
                sm.src_centroid[1],
                sm.src_centroid[2],
                0.0,
            ],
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
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: sm
                        .src
                        .morph_data_buf
                        .as_ref()
                        .unwrap_or(&self.dummy_u32_buf)
                        .as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: dst_gpu
                        .morph_data_buf
                        .as_ref()
                        .unwrap_or(&self.dummy_u32_buf)
                        .as_entire_binding(),
                },
            ],
        });
        Some((bg, count))
    }

    pub fn set_fixed_detail(&mut self, detail: Option<SurfelDetail>) {
        if self.fixed_detail != detail {
            self.fixed_detail = detail;
            self.view_lods.clear();
        }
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
        let raw_desired = ((world_area / (step_world * step_world * 0.866))
            * lod_bias.clamp(0.25, 2.0))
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
        hidden: &[bool],
        frustum: &FrustumBasis,
        world_per_pixel: f32,
        observing: bool,
    ) -> (Vec<SurfelAllocation>, usize) {
        let mut visible = Vec::with_capacity(snapshot.surfel_instances.len());
        let mut inspection_history;
        let history = if observing {
            // Independent reads must agree even when requested in reverse order.
            inspection_history = ViewLodHistory::default();
            &mut inspection_history
        } else {
            // Retain only the current and immediately preceding frame across views.
            self.view_lods
                .retain(|_, h| snapshot.frame_id.wrapping_sub(h.frame_id) <= 1);
            self.view_lods.entry(snapshot.view_id.clone()).or_default()
        };
        if history.roster_revision != snapshot.roster_revision
            || history.version != snapshot.camera_version
            || history.bias != snapshot.surfel_lod_bias
        {
            history.counts.clear();
        }
        history.frame_id = snapshot.frame_id;
        history.roster_revision = snapshot.roster_revision;
        history.version = snapshot.camera_version;
        history.bias = snapshot.surfel_lod_bias;
        let mut desired_total = 0u64;
        for (index, inst) in snapshot.surfel_instances.iter().enumerate() {
            if hidden.get(index) == Some(&true) {
                continue;
            }
            // Hidden tracks should not consume the visible actors' LOD budget.
            if snapshot
                .staging
                .as_ref()
                .and_then(|s| s.surfaces.get(&(inst.actor_index, inst.binding_index)))
                .is_some_and(|(_, key)| key.progress <= 0.)
            {
                continue;
            }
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
            let (count, radius_mul) = if let Some(detail) = self.fixed_detail {
                detail
                    .level(&asset.lod_levels)
                    .map_or((asset.point_count, 1.), |level| {
                        (level.count, level.radius_multiplier.max(1.))
                    })
            } else {
                Self::select_instance_lod(
                    &mut history.counts,
                    asset,
                    inst,
                    world_per_pixel,
                    snapshot.surfel_lod_bias,
                    snapshot.shatter_amount,
                )
            };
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
                // Match a review bundle containing only the requested tier. Other
                // tiers must not change which points are selected under the cap.
                let levels = match self.fixed_detail.and_then(|d| d.level(&asset.lod_levels)) {
                    Some(level) => std::slice::from_ref(level),
                    None => asset.lod_levels.as_slice(),
                };
                let plan = Sampling::new(levels, asset.point_count, cap);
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
        hidden: &[bool],
        frustum: &FrustumBasis,
        pass: DrawPass<'_>,
    ) -> (Vec<PreparedSurfelDraw>, usize) {
        if snapshot.surfel_instances.is_empty() || self.assets.is_empty() {
            self.trim_scratch(0);
            return (Vec::new(), 0);
        }

        let world_per_pixel = frustum.uniform.cam_forward[3].max(1e-4);
        let intact = snapshot.shatter_amount <= 0.001;
        // Atomic compaction changes the order of overlapping EWA contributions.
        // Use fixed output lanes for the shared compute draw on every view of
        // a driven scene (including the unnamed Web canvas) and during readback.
        let ordered = self.has_view_drivers
            || !snapshot.view_id.is_empty()
            || matches!(
                pass,
                DrawPass::OrderedReadback | DrawPass::Capture(_) | DrawPass::Reference { .. }
            );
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
                let (draws, scratch) = self.plan_draws(
                    &device.limits(),
                    snapshot,
                    hidden,
                    frustum,
                    world_per_pixel,
                    matches!(pass, DrawPass::Observation { .. }),
                );
                if let DrawPass::Capture(out) = pass {
                    out.extend_from_slice(&draws);
                }
                (draws, scratch)
            }
        };
        self.trim_scratch(scratch);
        if visible.is_empty() {
            return (Vec::new(), 0);
        }

        // The immutable points stay resident. Diff just the pose after hierarchy evaluation.
        let mat_count = snapshot.surfel_skin_matrices.len().max(1);
        if mat_count > self.skin_mats_cap {
            self.skin_mats_cap = mat_count.next_power_of_two();
            self.skin_upload = PoseUpload::default();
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
        self.skin_upload.write(
            queue,
            &self.skin_mats_buf,
            0,
            bytemuck::cast_slice(&snapshot.surfel_skin_matrices),
        );
        let prefix = self.stage.prefix.len();
        let weight_count = prefix + snapshot.surfel_morph_weights.len();
        if weight_count > self.morph_weights_cap {
            self.stage.pending = prefix > 0;
            self.weight_upload = PoseUpload::default();
            self.morph_weights_cap = weight_count.next_power_of_two();
            self.morph_weights_buf = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-surfel-morph-weights"),
                size: (self.morph_weights_cap * std::mem::size_of::<f32>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.buf_generation = self.buf_generation.wrapping_add(1);
            self.cached_draw_bgs.clear();
            self.cached_compute_bgs.clear();
        }
        if self.stage.pending {
            queue.write_buffer(
                &self.morph_weights_buf,
                0,
                bytemuck::cast_slice(&self.stage.prefix),
            );
            self.stage.pending = false;
        }
        self.weight_upload.write(
            queue,
            &self.morph_weights_buf,
            prefix,
            bytemuck::cast_slice(&snapshot.surfel_morph_weights),
        );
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
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("voxlet-surfel-draw-ubuf"),
                size: std::mem::size_of::<SurfelDrawUniformGpu>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.draw_ubufs.push((buffer, PoseUpload::default()));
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
            // A neutral expression needs no per-particle morph lookups.
            // Keep its slot so later weights never move when it wakes up.
            let start = inst.morph_weight_offset as usize;
            let count = inst.morph_weight_count.min(asset.morph_target_count);
            let use_morph = asset.morph_data_buf.is_some()
                && snapshot
                    .surfel_morph_weights
                    .get(start..start + count as usize)
                    .is_some_and(|weights| weights.iter().any(|&w| w != 0.));
            let has_mat_override = inst.material_override.is_some();
            let flags = (if inst.is_skinned && asset.is_skinned { 1u32 } else { 0 })
                | (if asset.has_ext_joints { 2u32 } else { 0 })
                | (if inst.outline_enabled { 4u32 } else { 0 })
                | 8u32 // 4-vertex tangent quad for both EWA and circular disc shatter
                | (if asset.double_sided { 16u32 } else { 0 })
                | (if asset.unlit_shading { 32u32 } else { 0 })
                | (if use_ewa { 64u32 } else { 0 })
                | (if use_morph { 128u32 } else { 0 })
                | (if has_mat_override { 256u32 } else { 0 });
            let slot = if ordered && v.compute {
                let start = output_offset;
                output_offset += active_count;
                start
            } else {
                u32::MAX
            };
            let vertex_count = 4u32;

            let (mat_rgb, mat_pbr) = material_fields(inst.material_override);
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
                // Only the shatter/implode branch reads these bounds. Keeping
                // them neutral otherwise avoids a uniform write per moving part.
                centroid_extent: if intact {
                    [0.; 4]
                } else {
                    inst.world_centroid.extend(inst.bounds_radius).to_array()
                },
                meta_counts: [
                    inst.matrix_offset,
                    inst.matrix_count,
                    inst.outline_group as u32,
                    flags,
                ],
                weight_ramp: inst.weight_ramp.to_array(),
                sample_params: [active_count, base, end, slot],
                morph_params: [
                    prefix as u32 + inst.morph_weight_offset,
                    count,
                    asset.point_count,
                    0,
                ],
                material_override_rgb: mat_rgb,
                material_override_pbr: mat_pbr,
                staging: self
                    .stage
                    .uniform(snapshot, inst.actor_index, inst.binding_index),
            };
            let (buffer, params) = &mut self.draw_ubufs[i];
            params.write(
                queue,
                buffer,
                0,
                bytemuck::cast_slice(std::slice::from_ref(&uniform)),
            );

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
                            resource: buffer.as_entire_binding(),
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
                    entries.extend([
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: asset
                                .morph_data_buf
                                .as_ref()
                                .unwrap_or(&self.dummy_u32_buf)
                                .as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: self.morph_weights_buf.as_entire_binding(),
                        },
                    ]);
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
        let size = std::mem::size_of::<PretransformedSurfelGpu>() as u64;
        for (buffer, storage) in [(size * 20, size * 13 + 1), (size * 13, size * 20)] {
            let limit = scratch_limit(&wgpu::Limits {
                max_buffer_size: buffer,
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

    #[test]
    fn morph_csr_packing_matches_shader_offsets() {
        let table = SurfelMorphTable {
            targets: vec![voxlet_format::SurfelMorphTarget {
                name: "blink".into(),
                max_displacement: 0.5,
                deltas: vec![voxlet_format::SurfelMorphDelta {
                    point_index: 1,
                    pos_delta: [0.25, 0.0, -0.5],
                    normal_delta: [0.0, 1.0, 0.0],
                    radius_delta: 0.1,
                }],
            }],
            max_influences_per_point: 4,
        };
        let packed = pack_morph_table(3, &table);
        assert_eq!(packed.len(), 14);
        assert_eq!((packed[0], packed[1]), (6, 0));
        assert_eq!((packed[2], packed[3]), (6, 1));
        assert_eq!((packed[4], packed[5]), (14, 0));
        assert_eq!(packed[6], 0);
        assert_eq!(f32::from_bits(packed[7]), 0.25);
        assert_eq!(f32::from_bits(packed[9]), -0.5);
        assert_eq!(f32::from_bits(packed[13]), 0.1);
    }
}
