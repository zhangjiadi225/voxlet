//! Hollow Surface Particle Shell (`SurfelAsset`) binary data structures & pack/unpack codecs.
//!
//! Unifies static 3D showcase models, 4-bone skinned characters, and GPU particle effects
//! (Shatter / Singularity / Cross-Form Morph) on one compact, progressive-LOD surface representation:
//! - Base surfel stream (`points`): **16 bytes/surfel** (`[u32; 4]`) — quantized position, radius,
//!   RGB8 albedo, metallic, 2-byte octahedral smooth normal, roughness, emissive.
//! - Optional skinning stream (`skin`): **8 bytes/surfel** (`[u32; 2]`) stored in a separate parallel
//!   array to avoid WGSL 16-byte struct-stride inflation (`24 B` actual vs `32 B` padded), plus
//!   optional `u16×4` extended joints for skeletons exceeding 256 active joints.

use serde::{Deserialize, Serialize};

use crate::{decode_octahedral_normal, encode_octahedral_normal, FormatError, VoxletLimits};

/// Progressive prefix LOD entry guaranteeing uniform full-shell coverage for `points[0..count]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SurfelLodLevel {
    /// Prefix length `K` (`1 ..= points.len()`).
    pub count: u32,
    /// Offline-calibrated coverage radius multiplier for this prefix `K`.
    pub radius_multiplier: f32,
}

/// Explicit detail used by surface probes and fixed-camera comparisons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfelDetail {
    Coarse,
    #[default]
    Full,
}

impl SurfelDetail {
    pub fn level(self, levels: &[SurfelLodLevel]) -> Option<&SurfelLodLevel> {
        match self {
            Self::Coarse => levels.first(),
            Self::Full => levels.last(),
        }
    }
}

/// Optional 4-bone skeletal skinning stream aligned 1-to-1 with `SurfelAsset.points`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfelSkinStream {
    /// Maps local joint index (`0..joint_palette.len()`) -> `RigTemplate.bones` index.
    pub joint_palette: Vec<u16>,
    /// Compact 8 B/surfel skin influences when `joint_palette.len() <= 256`:
    /// - `w0`: little-endian `[j0, j1, j2, j3]` local joint indices (`u8`).
    /// - `w1`: little-endian `[w0, w1, w2, w3]` normalized weights summing to `255` (`u8`).
    ///
    /// When `extended_joints` is non-empty (`joint_palette.len() > 256`), `w0` is ignored and
    /// `extended_joints[i]` provides the 4 `u16` local joint indices while `w1` keeps the weights.
    pub influences: Vec<[u32; 2]>,
    /// Optional `u16×4` joint indices used only when `joint_palette.len() > 256`.
    #[serde(default)]
    pub extended_joints: Vec<[u16; 4]>,
    /// Pre-aggregated weighted bind-space centroids per local joint:
    /// `[sum(w_ij * p_i.x), sum(w_ij * p_i.y), sum(w_ij * p_i.z), sum(w_ij)]`.
    /// Allows exact O(J) live skinned world centroid evaluation on CPU without scanning all surfels.
    pub bone_weighted_centroids: Vec<[f32; 4]>,
    /// Conservative bind-space AABB `(min, max)` per local joint for live actor bounds & culling.
    pub bone_local_bounds: Vec<([f32; 3], [f32; 3])>,
}

/// Unpacked CPU representation of a single surface particle (`Surfel`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnpackedSurfel {
    pub pos: [f32; 3],
    pub radius: f32,
    pub rgb: [u8; 3],
    pub metallic: f32,
    pub normal: [f32; 3],
    pub roughness: f32,
    pub emissive: f32,
}

/// Unpacked 4-bone skin influence for a single surfel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnpackedSurfelSkin {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

/// One sparse local-space offset entry in a morph target (I2).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SurfelMorphDelta {
    pub point_index: u32,
    pub pos_delta: [f32; 3],
    pub normal_delta: [f32; 3],
    pub radius_delta: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfelMorphTarget {
    pub name: String,
    pub max_displacement: f32,
    pub deltas: Vec<SurfelMorphDelta>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfelMorphTable {
    pub targets: Vec<SurfelMorphTarget>,
    pub max_influences_per_point: u8,
}

impl SurfelMorphTable {
    pub fn validate(&self, point_count: usize, limits: &VoxletLimits) -> Result<(), FormatError> {
        if self.targets.len() > limits.max_morph_targets {
            return Err(FormatError::LimitExceeded(format!(
                "morph targets count {} exceeds limit {}",
                self.targets.len(),
                limits.max_morph_targets
            )));
        }
        let max_per_pt =
            (self.max_influences_per_point as usize).min(limits.max_morph_deltas_per_surfel);
        let mut total_deltas = 0usize;
        let mut per_point_counts = std::collections::HashMap::<u32, usize>::new();
        let mut seen_names = std::collections::HashSet::<&str>::new();
        for target in &self.targets {
            if target.name.trim().is_empty() || !seen_names.insert(target.name.as_str()) {
                return Err(FormatError::Codec(format!(
                    "empty or duplicate morph target name '{}'",
                    target.name
                )));
            }
            if !target.max_displacement.is_finite() || target.max_displacement < 0.0 {
                return Err(FormatError::Codec("invalid morph max_displacement".into()));
            }
            let mut previous = None;
            for d in &target.deltas {
                if d.point_index as usize >= point_count {
                    return Err(FormatError::Codec(format!(
                        "morph target '{}' references out-of-range point index {}",
                        target.name, d.point_index
                    )));
                }
                if previous.is_some_and(|last| last >= d.point_index) {
                    return Err(FormatError::Codec(format!(
                        "morph target '{}' contains duplicate or unordered point index {}",
                        target.name, d.point_index
                    )));
                }
                if !d.pos_delta.iter().all(|v| v.is_finite())
                    || !d.normal_delta.iter().all(|v| v.is_finite())
                    || !d.radius_delta.is_finite()
                {
                    return Err(FormatError::Codec("non-finite morph delta".into()));
                }
                previous = Some(d.point_index);
                let displacement =
                    d.pos_delta.iter().map(|v| v * v).sum::<f32>().sqrt() + d.radius_delta.abs();
                if displacement > target.max_displacement + f32::EPSILON {
                    return Err(FormatError::Codec(
                        "morph exceeds declared displacement bound".into(),
                    ));
                }
                let cnt = per_point_counts.entry(d.point_index).or_insert(0);
                *cnt += 1;
                if *cnt > max_per_pt {
                    return Err(FormatError::LimitExceeded(format!(
                        "point {} exceeds max morph influences {}",
                        d.point_index, max_per_pt
                    )));
                }
            }
            total_deltas = total_deltas
                .checked_add(target.deltas.len())
                .filter(|&n| n <= limits.max_morph_total_deltas)
                .ok_or_else(|| {
                    FormatError::LimitExceeded("total morph deltas exceed budget".into())
                })?;
        }
        Ok(())
    }
}

/// A packed point stream is shared across scene, simulation and editable GPU
/// snapshots. A write detaches only this surface, once per shared snapshot.
/// The serialized field is still the original vector of 16-byte records.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SurfelPoints(std::sync::Arc<Vec<[u32; 4]>>);

impl From<Vec<[u32; 4]>> for SurfelPoints {
    fn from(words: Vec<[u32; 4]>) -> Self {
        Self(std::sync::Arc::new(words))
    }
}

impl std::ops::Deref for SurfelPoints {
    type Target = Vec<[u32; 4]>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SurfelPoints {
    fn deref_mut(&mut self) -> &mut Self::Target {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

impl<'a> IntoIterator for &'a SurfelPoints {
    type Item = &'a [u32; 4];
    type IntoIter = std::slice::Iter<'a, [u32; 4]>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut SurfelPoints {
    type Item = &'a mut [u32; 4];
    type IntoIter = std::slice::IterMut<'a, [u32; 4]>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// Hollow 3D Surface Particle Shell asset stored in progressive prefix-LOD order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfelAsset {
    pub id: String,
    /// Quantization minimum corner in asset bind space.
    pub bounds_min: [f32; 3],
    /// Quantization maximum corner in asset bind space.
    pub bounds_max: [f32; 3],
    /// Maximum representable surfel radius (`radius = (q_u16 / 65535.0) * radius_scale`).
    pub radius_scale: f32,
    /// Total baked exterior surface area in asset space (used for screen-space LOD budget).
    pub surface_area: f32,
    /// Compact **16 B/surfel** base records in progressive prefix-LOD order:
    /// - `w0`: `(pos_x_u16) | (pos_y_u16 << 16)`
    /// - `w1`: `(pos_z_u16) | (radius_u16 << 16)`
    /// - `w2`: `le_bytes([r, g, b, metallic_u8])`
    /// - `w3`: `le_bytes([oct_nx, oct_ny, roughness_u8, emissive_u8])`
    pub points: SurfelPoints,
    /// Optional 4-bone skeletal skinning stream (`8 B/surfel` compact or `12 B/surfel` >256 joints).
    pub skin: Option<SurfelSkinStream>,
    /// Offline-calibrated progressive prefix LOD table sorted ascending by `count`.
    pub lod_levels: Vec<SurfelLodLevel>,
    /// When true, renders studio PBR with 1px silhouette outline (`MaterialKind::SparsePbrOutlined = 9`);
    /// when false, renders pure studio PBR (`MaterialKind::SparsePbrSurface = 8`).
    pub outline_enabled: bool,
    /// When true, the source mesh contains open double-sided sheets (e.g. hair curls, ribbons, skirts)
    /// so back-facing surfels are preserved and flipped rather than vertex-culled.
    #[serde(default)]
    pub double_sided: bool,
    /// When true, the majority of the mesh uses unlit / anime MToon materials (`KHR_materials_unlit`)
    /// and should use luminous soft-toon shading rather than harsh metallic studio PBR shadows.
    #[serde(default)]
    pub unlit_shading: bool,
    /// Optional sparse local-space morph targets (encoded explicitly in `.vxc` v6 / `.vxpack` v6).
    /// Skipped in legacy `bincode` v4/v5 headers to preserve bit-for-bit wire compatibility.
    #[serde(skip)]
    pub morph_table: Option<SurfelMorphTable>,
}

/// Binds a `SurfelAsset` to a `RigTemplate` (either 1 rigid bone or N skinned bones).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SurfelRigBinding {
    pub rig_id: String,
    pub surfel_id: String,
    /// Optional bone ID for rigid (unskinned) attachment (defaults to bone 0 / `"root"`).
    pub root_bone_id: Option<String>,
    /// Column-major 4×4 inverse bind matrices in Voxlet scaled rig space, 1-to-1 with
    /// `SurfelAsset.skin.joint_palette` (empty for static/rigid single-bone bindings).
    pub inverse_bind_matrices: Vec<[f32; 16]>,
}

impl SurfelAsset {
    #[inline]
    pub fn point_count(&self) -> usize {
        self.points.len()
    }

    #[inline]
    pub fn is_skinned(&self) -> bool {
        self.skin
            .as_ref()
            .is_some_and(|s| !s.joint_palette.is_empty() && !s.influences.is_empty())
    }

    /// Unified CPU local-space evaluation: applies sparse morph target offsets
    /// BEFORE skeletal skinning so CPU tracing, picking, GPU direct draw, and
    /// compute pre-transform all agree strictly (I3/J1).
    pub fn eval_local_morphed(
        &self,
        point_index: usize,
        weights: &[f32],
    ) -> Option<([f32; 3], [f32; 3], f32)> {
        let pt = self.unpack_point(*self.points.get(point_index)?);
        let mut pos = pt.pos;
        let mut nrm = pt.normal;
        let mut radius = pt.radius;
        if let Some(table) = &self.morph_table {
            if !weights.is_empty() {
                for (ti, target) in table.targets.iter().enumerate() {
                    let w = weights.get(ti).copied().unwrap_or(0.0).clamp(0.0, 1.0);
                    if w <= 1e-6 {
                        continue;
                    }
                    if let Ok(index) = target
                        .deltas
                        .binary_search_by_key(&point_index, |d| d.point_index as usize)
                    {
                        let d = &target.deltas[index];
                        pos[0] += w * d.pos_delta[0];
                        pos[1] += w * d.pos_delta[1];
                        pos[2] += w * d.pos_delta[2];
                        nrm[0] += w * d.normal_delta[0];
                        nrm[1] += w * d.normal_delta[1];
                        nrm[2] += w * d.normal_delta[2];
                        radius += w * d.radius_delta;
                    }
                }
                let len = (nrm[0] * nrm[0] + nrm[1] * nrm[1] + nrm[2] * nrm[2]).sqrt();
                if len > 1e-5 {
                    nrm = [nrm[0] / len, nrm[1] / len, nrm[2] / len];
                } else {
                    nrm = pt.normal;
                }
                radius = radius.max(1e-4);
            }
        }
        Some((pos, nrm, radius))
    }

    /// Conservatively expand local bounds to enclose active morph offsets.
    pub fn expanded_bounds_for_weights(&self, weights: &[f32]) -> ([f32; 3], [f32; 3]) {
        let mut pad = 0.0f32;
        if let Some(table) = &self.morph_table {
            for (ti, target) in table.targets.iter().enumerate() {
                let w = weights.get(ti).copied().unwrap_or(0.0).clamp(0.0, 1.0);
                pad += w * target.max_displacement.max(0.0);
            }
        }
        (
            [
                self.bounds_min[0] - pad,
                self.bounds_min[1] - pad,
                self.bounds_min[2] - pad,
            ],
            [
                self.bounds_max[0] + pad,
                self.bounds_max[1] + pad,
                self.bounds_max[2] + pad,
            ],
        )
    }

    /// Estimated resident GPU VRAM footprint in bytes (excluding per-frame bone matrices).
    pub fn estimated_vram_bytes(&self) -> usize {
        let base = self.points.len().saturating_mul(16);
        let skin = self
            .skin
            .as_ref()
            .map(|s| {
                s.influences
                    .len()
                    .saturating_mul(8)
                    .saturating_add(s.extended_joints.len().saturating_mul(8))
            })
            .unwrap_or(0);
        base.saturating_add(skin)
    }

    /// Packs a single surfel into 16 bytes (`[u32; 4]`) using `bounds_min..bounds_max` and `radius_scale`.
    #[inline]
    pub fn pack_point(
        bounds_min: [f32; 3],
        bounds_max: [f32; 3],
        radius_scale: f32,
        pt: &UnpackedSurfel,
    ) -> [u32; 4] {
        let q_axis = |v: f32, lo: f32, hi: f32| -> u32 {
            let span = (hi - lo).max(1e-5);
            let norm = ((v - lo) / span).clamp(0.0, 1.0);
            (norm * 65535.0).round() as u32
        };
        let qx = q_axis(pt.pos[0], bounds_min[0], bounds_max[0]);
        let qy = q_axis(pt.pos[1], bounds_min[1], bounds_max[1]);
        let qz = q_axis(pt.pos[2], bounds_min[2], bounds_max[2]);
        let r_scale = radius_scale.max(1e-5);
        let qr = ((pt.radius / r_scale).clamp(0.0, 1.0) * 65535.0).round() as u32;

        let metallic_u8 = (pt.metallic.clamp(0.0, 1.0) * 255.0).round() as u8;
        let oct = encode_octahedral_normal(pt.normal);
        let rough_u8 = (pt.roughness.clamp(0.0, 1.0) * 255.0).round() as u8;
        let emissive_u8 = (pt.emissive.clamp(0.0, 1.0) * 255.0).round() as u8;

        [
            (qx & 0xFFFF) | ((qy & 0xFFFF) << 16),
            (qz & 0xFFFF) | ((qr & 0xFFFF) << 16),
            u32::from_le_bytes([pt.rgb[0], pt.rgb[1], pt.rgb[2], metallic_u8]),
            u32::from_le_bytes([oct[0], oct[1], rough_u8, emissive_u8]),
        ]
    }

    /// Unpacks a 16-byte record back into CPU coordinates and PBR attributes.
    #[inline]
    pub fn unpack_point(&self, word: [u32; 4]) -> UnpackedSurfel {
        let qx = (word[0] & 0xFFFF) as f32 / 65535.0;
        let qy = ((word[0] >> 16) & 0xFFFF) as f32 / 65535.0;
        let qz = (word[1] & 0xFFFF) as f32 / 65535.0;
        let qr = ((word[1] >> 16) & 0xFFFF) as f32 / 65535.0;

        let span_x = self.bounds_max[0] - self.bounds_min[0];
        let span_y = self.bounds_max[1] - self.bounds_min[1];
        let span_z = self.bounds_max[2] - self.bounds_min[2];

        let w2 = word[2].to_le_bytes();
        let w3 = word[3].to_le_bytes();

        UnpackedSurfel {
            pos: [
                self.bounds_min[0] + qx * span_x,
                self.bounds_min[1] + qy * span_y,
                self.bounds_min[2] + qz * span_z,
            ],
            radius: qr * self.radius_scale,
            rgb: [w2[0], w2[1], w2[2]],
            metallic: w2[3] as f32 / 255.0,
            normal: decode_octahedral_normal([w3[0], w3[1]]),
            roughness: w3[2] as f32 / 255.0,
            emissive: w3[3] as f32 / 255.0,
        }
    }

    /// Quantizes 4 non-negative skinning weights to `u8` summing strictly to `255`
    /// using the largest-remainder method.
    pub fn quantize_weights_u8(weights: [f32; 4]) -> [u8; 4] {
        let clamped = [
            weights[0].max(0.0),
            weights[1].max(0.0),
            weights[2].max(0.0),
            weights[3].max(0.0),
        ];
        let sum = clamped[0] + clamped[1] + clamped[2] + clamped[3];
        if sum <= 1e-6 {
            return [255, 0, 0, 0];
        }
        let inv = 255.0 / sum;
        let mut floors = [0u8; 4];
        let mut rems = [(0.0f32, 0usize); 4];
        let mut acc = 0u32;
        for i in 0..4 {
            let scaled = clamped[i] * inv;
            let f = scaled.floor().clamp(0.0, 255.0) as u8;
            floors[i] = f;
            acc += f as u32;
            rems[i] = (scaled - f as f32, i);
        }
        rems.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut deficit = 255u32.saturating_sub(acc);
        for &(_, idx) in &rems {
            if deficit == 0 {
                break;
            }
            if floors[idx] < 255 {
                floors[idx] += 1;
                deficit -= 1;
            }
        }
        floors
    }

    /// Packs 4 local joint indices (`u8`) and normalized weights into 8 bytes (`[u32; 2]`).
    #[inline]
    pub fn pack_skin_influence(joints: [u8; 4], weights: [f32; 4]) -> [u32; 2] {
        let qw = Self::quantize_weights_u8(weights);
        [u32::from_le_bytes(joints), u32::from_le_bytes(qw)]
    }

    /// Unpacks the 4-bone skin influence for surfel `idx`.
    #[inline]
    pub fn unpack_skin_influence(&self, idx: usize) -> Option<UnpackedSurfelSkin> {
        let skin = self.skin.as_ref()?;
        let pair = *skin.influences.get(idx)?;
        let joints = if let Some(ext) = skin.extended_joints.get(idx) {
            *ext
        } else {
            let jb = pair[0].to_le_bytes();
            [jb[0] as u16, jb[1] as u16, jb[2] as u16, jb[3] as u16]
        };
        let wb = pair[1].to_le_bytes();
        Some(UnpackedSurfelSkin {
            joints,
            weights: [
                wb[0] as f32 / 255.0,
                wb[1] as f32 / 255.0,
                wb[2] as f32 / 255.0,
                wb[3] as f32 / 255.0,
            ],
        })
    }

    /// Selects a calibrated progressive prefix LOD tier `(count, radius_multiplier)` for `desired_count`.
    /// Snaps conservatively to the smallest offline-calibrated tier `>= desired_count` so runtime
    /// never cuts mid-tier across a Morton-sorted slice.
    pub fn select_lod_from_table(
        lod_levels: &[SurfelLodLevel],
        total: u32,
        desired_count: u32,
    ) -> (u32, f32) {
        if total == 0 {
            return (0, 1.0);
        }
        if lod_levels.is_empty() {
            let k = desired_count.clamp(1, total);
            let r_mul = ((total as f32) / (k as f32)).sqrt().clamp(1.0, 6.0);
            return (k, r_mul);
        }
        let target = desired_count.clamp(1, total);
        for tier in lod_levels {
            let cnt = tier.count.clamp(1, total);
            if cnt >= target {
                return (cnt, tier.radius_multiplier.max(1.0));
            }
        }
        let last = *lod_levels.last().unwrap();
        (last.count.clamp(1, total), last.radius_multiplier.max(1.0))
    }

    /// Selects a calibrated progressive prefix LOD tier `(count, radius_multiplier)` for `desired_count`.
    pub fn select_lod(&self, desired_count: u32) -> (u32, f32) {
        Self::select_lod_from_table(&self.lod_levels, self.points.len() as u32, desired_count)
    }

    /// Validates structural integrity and sandbox guardrails at decode/upload boundaries.
    pub fn validate(&self, limits: &VoxletLimits) -> Result<(), FormatError> {
        if self.points.len() > limits.max_surfel_points_per_asset {
            return Err(FormatError::LimitExceeded(format!(
                "surfel '{}' point count {} exceeds limit {}",
                self.id,
                self.points.len(),
                limits.max_surfel_points_per_asset
            )));
        }
        if !self.radius_scale.is_finite()
            || self.radius_scale < 0.0
            || !self.surface_area.is_finite()
            || self.surface_area < 0.0
        {
            return Err(FormatError::Codec(format!(
                "surfel '{}' has non-finite or negative scale/area",
                self.id
            )));
        }
        for k in 0..3 {
            if !self.bounds_min[k].is_finite()
                || !self.bounds_max[k].is_finite()
                || self.bounds_max[k] < self.bounds_min[k]
            {
                return Err(FormatError::Codec(format!(
                    "surfel '{}' has invalid quantization bounds on axis {k}",
                    self.id
                )));
            }
        }
        if let Some(skin) = &self.skin {
            if skin.influences.len() != self.points.len() {
                return Err(FormatError::Codec(format!(
                    "surfel '{}' skin influences len {} != points len {}",
                    self.id,
                    skin.influences.len(),
                    self.points.len()
                )));
            }
            let j_count = skin.joint_palette.len();
            if j_count > 256 && skin.extended_joints.len() != self.points.len() {
                return Err(FormatError::Codec(format!(
                    "surfel '{}' has {j_count} joints (>256) without matching extended_joints stream",
                    self.id
                )));
            }
            if !skin.extended_joints.is_empty() && skin.extended_joints.len() != self.points.len() {
                return Err(FormatError::Codec(format!(
                    "surfel '{}' extended_joints len {} != points len {}",
                    self.id,
                    skin.extended_joints.len(),
                    self.points.len()
                )));
            }
            if !skin.bone_weighted_centroids.is_empty()
                && skin.bone_weighted_centroids.len() != j_count
            {
                return Err(FormatError::Codec(format!(
                    "surfel '{}' bone_weighted_centroids len {} != joint_palette len {}",
                    self.id,
                    skin.bone_weighted_centroids.len(),
                    j_count
                )));
            }
            if !skin.bone_local_bounds.is_empty() && skin.bone_local_bounds.len() != j_count {
                return Err(FormatError::Codec(format!(
                    "surfel '{}' bone_local_bounds len {} != joint_palette len {}",
                    self.id,
                    skin.bone_local_bounds.len(),
                    j_count
                )));
            }
            if j_count > 0 {
                if !skin.extended_joints.is_empty() {
                    for ext in &skin.extended_joints {
                        for &ji in ext {
                            if (ji as usize) >= j_count {
                                return Err(FormatError::Codec(format!(
                                    "surfel '{}' extended joint index {} out of range ({})",
                                    self.id, ji, j_count
                                )));
                            }
                        }
                    }
                } else {
                    for pair in &skin.influences {
                        for ji in pair[0].to_le_bytes() {
                            if (ji as usize) >= j_count {
                                return Err(FormatError::Codec(format!(
                                    "surfel '{}' joint index {} out of range ({})",
                                    self.id, ji, j_count
                                )));
                            }
                        }
                    }
                }
            }
        }
        let mut prev_count = 0u32;
        for lod in &self.lod_levels {
            if lod.count == 0
                || lod.count as usize > self.points.len()
                || lod.count < prev_count
                || !lod.radius_multiplier.is_finite()
                || lod.radius_multiplier <= 0.0
            {
                return Err(FormatError::Codec(format!(
                    "surfel '{}' has invalid LOD level {:?}",
                    self.id, lod
                )));
            }
            prev_count = lod.count;
        }
        Ok(())
    }
}

#[inline]
fn zigzag_u16(d: u16) -> u16 {
    let s = d as i16;
    ((s << 1) ^ (s >> 15)) as u16
}

#[inline]
fn unzigzag_u16(z: u16) -> u16 {
    (z >> 1) ^ (0u16.wrapping_sub(z & 1))
}

#[inline]
pub(crate) fn zigzag_u8(d: u8) -> u8 {
    let s = d as i8;
    ((s << 1) ^ (s >> 7)) as u8
}

#[inline]
pub(crate) fn unzigzag_u8(z: u8) -> u8 {
    (z >> 1) ^ (0u8.wrapping_sub(z & 1))
}

// Bincode uses the same length and contents for a byte slice as for a Vec<u8>.
// Write a whole plane at once instead of visiting every byte twice.
fn write_planes<S: serde::Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_bytes(bytes)
}

#[derive(Serialize, Deserialize)]
pub(crate) struct WireSurfelSkin {
    joint_palette: Vec<u16>,
    /// 8 contiguous SoA ZigZag-delta byte planes (`j0..j3`, `w0..w3`), length `8 * point_count`.
    #[serde(serialize_with = "write_planes")]
    influence_planes: Vec<u8>,
    /// Optional 8 contiguous SoA ZigZag-delta byte planes (`ej0..ej3` hi then lo) when >256 joints.
    #[serde(serialize_with = "write_planes")]
    extended_joint_planes: Vec<u8>,
    bone_weighted_centroids: Vec<[f32; 4]>,
    bone_local_bounds: Vec<([f32; 3], [f32; 3])>,
}

/// Lossless SoA byte-plane + ZigZag-delta wire representation of `SurfelAsset`.
/// Reconstructs the exact GPU-aligned `[u32; 4]` and `[u32; 2]` arrays bit-for-bit on decode
/// while unlocking 4×–8× higher LZ4 compression on Morton-ordered LOD tiers.
#[derive(Serialize, Deserialize)]
pub(crate) struct WireSurfelAsset {
    id: String,
    bounds_min: [f32; 3],
    bounds_max: [f32; 3],
    radius_scale: f32,
    surface_area: f32,
    point_count: u32,
    /// 16 contiguous SoA ZigZag-delta byte planes (`qx/qy/qz/qr` hi, `qx/qy/qz/qr` lo,
    /// `r, g, b, metallic, oct_nx, oct_ny, roughness, emissive`), length `16 * point_count`.
    #[serde(serialize_with = "write_planes")]
    point_planes: Vec<u8>,
    skin: Option<WireSurfelSkin>,
    lod_levels: Vec<SurfelLodLevel>,
    /// Bit-packed 1-byte surface flags (wire-compatible with v4 `outline_enabled: bool`):
    /// - bit 0 (`0x01`): `outline_enabled`
    /// - bit 1 (`0x02`): `double_sided`
    /// - bit 2 (`0x04`): `unlit_shading`
    surface_flags: u8,
}

impl WireSurfelAsset {
    pub(crate) fn from_asset(asset: &SurfelAsset) -> Self {
        let n = asset.points.len();
        let mut point_planes = vec![0u8; n * 16];

        let mut prev_u16 = [0u16; 4];
        let mut prev_u8 = [0u8; 8];
        for (i, &w) in asset.points.iter().enumerate() {
            let cur_u16 = [
                (w[0] & 0xFFFF) as u16,
                ((w[0] >> 16) & 0xFFFF) as u16,
                (w[1] & 0xFFFF) as u16,
                ((w[1] >> 16) & 0xFFFF) as u16,
            ];
            for k in 0..4 {
                let zz = zigzag_u16(cur_u16[k].wrapping_sub(prev_u16[k]));
                prev_u16[k] = cur_u16[k];
                point_planes[k * n + i] = (zz >> 8) as u8;
                point_planes[(4 + k) * n + i] = (zz & 0xFF) as u8;
            }
            let b2 = w[2].to_le_bytes();
            let b3 = w[3].to_le_bytes();
            let cur_u8 = [b2[0], b2[1], b2[2], b2[3], b3[0], b3[1], b3[2], b3[3]];
            for k in 0..8 {
                let zz = zigzag_u8(cur_u8[k].wrapping_sub(prev_u8[k]));
                prev_u8[k] = cur_u8[k];
                point_planes[(8 + k) * n + i] = zz;
            }
        }

        let skin = asset.skin.as_ref().map(|sk| {
            let sn = sk.influences.len();
            let mut influence_planes = vec![0u8; sn * 8];
            let mut prev_s = [0u8; 8];
            for (i, &pair) in sk.influences.iter().enumerate() {
                let jb = pair[0].to_le_bytes();
                let wb = pair[1].to_le_bytes();
                let cur = [jb[0], jb[1], jb[2], jb[3], wb[0], wb[1], wb[2], wb[3]];
                for k in 0..8 {
                    let zz = zigzag_u8(cur[k].wrapping_sub(prev_s[k]));
                    prev_s[k] = cur[k];
                    influence_planes[k * sn + i] = zz;
                }
            }

            let en = sk.extended_joints.len();
            let mut extended_joint_planes = vec![0u8; en * 8];
            let mut prev_e = [0u16; 4];
            for (i, &ej) in sk.extended_joints.iter().enumerate() {
                for k in 0..4 {
                    let zz = zigzag_u16(ej[k].wrapping_sub(prev_e[k]));
                    prev_e[k] = ej[k];
                    extended_joint_planes[k * en + i] = (zz >> 8) as u8;
                    extended_joint_planes[(4 + k) * en + i] = (zz & 0xFF) as u8;
                }
            }

            WireSurfelSkin {
                joint_palette: sk.joint_palette.clone(),
                influence_planes,
                extended_joint_planes,
                bone_weighted_centroids: sk.bone_weighted_centroids.clone(),
                bone_local_bounds: sk.bone_local_bounds.clone(),
            }
        });

        let surface_flags = (u8::from(asset.outline_enabled))
            | (u8::from(asset.double_sided) << 1)
            | (u8::from(asset.unlit_shading) << 2);
        Self {
            id: asset.id.clone(),
            bounds_min: asset.bounds_min,
            bounds_max: asset.bounds_max,
            radius_scale: asset.radius_scale,
            surface_area: asset.surface_area,
            point_count: n as u32,
            point_planes,
            skin,
            lod_levels: asset.lod_levels.clone(),
            surface_flags,
        }
    }

    pub(crate) fn into_asset(self) -> Result<SurfelAsset, FormatError> {
        let n = self.point_count as usize;
        if self.point_planes.len() != n.saturating_mul(16) {
            return Err(FormatError::Codec(format!(
                "surfel '{}' point_planes len {} != 16 * {}",
                self.id,
                self.point_planes.len(),
                n
            )));
        }
        let mut points = Vec::with_capacity(n);
        let mut prev_u16 = [0u16; 4];
        let mut prev_u8 = [0u8; 8];
        for i in 0..n {
            for k in 0..4 {
                let hi = self.point_planes[k * n + i] as u16;
                let lo = self.point_planes[(4 + k) * n + i] as u16;
                let d = unzigzag_u16((hi << 8) | lo);
                prev_u16[k] = prev_u16[k].wrapping_add(d);
            }
            for k in 0..8 {
                let d = unzigzag_u8(self.point_planes[(8 + k) * n + i]);
                prev_u8[k] = prev_u8[k].wrapping_add(d);
            }
            let w0 = (prev_u16[0] as u32) | ((prev_u16[1] as u32) << 16);
            let w1 = (prev_u16[2] as u32) | ((prev_u16[3] as u32) << 16);
            let w2 = u32::from_le_bytes([prev_u8[0], prev_u8[1], prev_u8[2], prev_u8[3]]);
            let w3 = u32::from_le_bytes([prev_u8[4], prev_u8[5], prev_u8[6], prev_u8[7]]);
            points.push([w0, w1, w2, w3]);
        }

        let skin = match self.skin {
            Some(wsk) => {
                if wsk.influence_planes.len() % 8 != 0 {
                    return Err(FormatError::Codec(format!(
                        "surfel '{}' influence_planes len {} not multiple of 8",
                        self.id,
                        wsk.influence_planes.len()
                    )));
                }
                let sn = wsk.influence_planes.len() / 8;
                let mut influences = Vec::with_capacity(sn);
                let mut prev_s = [0u8; 8];
                for i in 0..sn {
                    for k in 0..8 {
                        let d = unzigzag_u8(wsk.influence_planes[k * sn + i]);
                        prev_s[k] = prev_s[k].wrapping_add(d);
                    }
                    let jw = u32::from_le_bytes([prev_s[0], prev_s[1], prev_s[2], prev_s[3]]);
                    let ww = u32::from_le_bytes([prev_s[4], prev_s[5], prev_s[6], prev_s[7]]);
                    influences.push([jw, ww]);
                }

                if wsk.extended_joint_planes.len() % 8 != 0 {
                    return Err(FormatError::Codec(format!(
                        "surfel '{}' extended_joint_planes len {} not multiple of 8",
                        self.id,
                        wsk.extended_joint_planes.len()
                    )));
                }
                let en = wsk.extended_joint_planes.len() / 8;
                let mut extended_joints = Vec::with_capacity(en);
                let mut prev_e = [0u16; 4];
                for i in 0..en {
                    for k in 0..4 {
                        let hi = wsk.extended_joint_planes[k * en + i] as u16;
                        let lo = wsk.extended_joint_planes[(4 + k) * en + i] as u16;
                        let d = unzigzag_u16((hi << 8) | lo);
                        prev_e[k] = prev_e[k].wrapping_add(d);
                    }
                    extended_joints.push(prev_e);
                }

                Some(SurfelSkinStream {
                    joint_palette: wsk.joint_palette,
                    influences,
                    extended_joints,
                    bone_weighted_centroids: wsk.bone_weighted_centroids,
                    bone_local_bounds: wsk.bone_local_bounds,
                })
            }
            None => None,
        };

        Ok(SurfelAsset {
            id: self.id,
            bounds_min: self.bounds_min,
            bounds_max: self.bounds_max,
            radius_scale: self.radius_scale,
            surface_area: self.surface_area,
            points: points.into(),
            skin,
            lod_levels: self.lod_levels,
            outline_enabled: (self.surface_flags & 1) != 0,
            double_sided: (self.surface_flags & 2) != 0,
            unlit_shading: (self.surface_flags & 4) != 0,
            morph_table: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfel_pack_unpack_roundtrips_within_quantization_tolerance() {
        let bmin = [-160.0, -160.0, 0.0];
        let bmax = [160.0, 160.0, 320.0];
        let r_scale = 8.0;
        let orig = UnpackedSurfel {
            pos: [42.25, -88.5, 199.75],
            radius: 1.35,
            rgb: [210, 48, 32],
            metallic: 0.75,
            normal: [0.3, -0.4, 0.8660254],
            roughness: 0.22,
            emissive: 0.4,
        };
        let packed = SurfelAsset::pack_point(bmin, bmax, r_scale, &orig);
        assert_eq!(std::mem::size_of_val(&packed), 16);

        let asset = SurfelAsset {
            id: "unit".into(),
            bounds_min: bmin,
            bounds_max: bmax,
            radius_scale: r_scale,
            surface_area: 100.0,
            points: vec![packed].into(),
            skin: None,
            lod_levels: vec![SurfelLodLevel {
                count: 1,
                radius_multiplier: 1.0,
            }],
            outline_enabled: false,
            double_sided: false,
            unlit_shading: false,
            morph_table: None,
        };
        let dec = asset.unpack_point(packed);
        for k in 0..3 {
            assert!((dec.pos[k] - orig.pos[k]).abs() < 0.01);
            assert!((dec.normal[k] - orig.normal[k]).abs() < 0.03);
        }
        assert!((dec.radius - orig.radius).abs() < 0.001);
        assert_eq!(dec.rgb, orig.rgb);
        assert!((dec.metallic - orig.metallic).abs() < 0.01);
        assert!((dec.roughness - orig.roughness).abs() < 0.01);
        assert!((dec.emissive - orig.emissive).abs() < 0.01);
    }

    #[test]
    fn skin_weights_quantize_strictly_to_255() {
        for sample in [
            [0.3333, 0.3333, 0.3334, 0.0],
            [0.123, 0.456, 0.211, 0.210],
            [0.0, 0.0, 0.0, 0.0],
            [10.0, 20.0, 30.0, 40.0],
        ] {
            let q = SurfelAsset::quantize_weights_u8(sample);
            let sum: u32 = q.iter().map(|&v| v as u32).sum();
            assert_eq!(sum, 255);
        }
    }

    #[test]
    fn wire_surfel_soa_delta_codec_roundtrips_bit_identically() {
        let bmin = [-100.0, -100.0, 0.0];
        let bmax = [100.0, 100.0, 200.0];
        let mut pts = Vec::new();
        let mut infs = Vec::new();
        for i in 0..256u32 {
            let p = SurfelAsset::pack_point(
                bmin,
                bmax,
                4.0,
                &UnpackedSurfel {
                    pos: [-50.0 + (i as f32) * 0.4, (i % 17) as f32, (i / 17) as f32],
                    radius: 0.9 + ((i & 3) as f32) * 0.05,
                    rgb: [220, 220, (215 + (i % 5)) as u8],
                    metallic: 0.1,
                    normal: [0.0, -1.0, 0.0],
                    roughness: 0.4,
                    emissive: 0.0,
                },
            );
            pts.push(p);
            infs.push(SurfelAsset::pack_skin_influence(
                [(i / 64) as u8, 0, 0, 0],
                [0.8, 0.2, 0.0, 0.0],
            ));
        }
        let orig = SurfelAsset {
            id: "bit_exact".into(),
            bounds_min: bmin,
            bounds_max: bmax,
            radius_scale: 4.0,
            surface_area: 512.0,
            points: pts.into(),
            skin: Some(SurfelSkinStream {
                joint_palette: vec![0, 1, 2, 3],
                influences: infs,
                extended_joints: Vec::new(),
                bone_weighted_centroids: vec![[0.0; 4]; 4],
                bone_local_bounds: vec![([0.0; 3], [1.0; 3]); 4],
            }),
            lod_levels: vec![
                SurfelLodLevel {
                    count: 64,
                    radius_multiplier: 1.8,
                },
                SurfelLodLevel {
                    count: 256,
                    radius_multiplier: 1.0,
                },
            ],
            outline_enabled: true,
            double_sided: true,
            unlit_shading: true,
            morph_table: None,
        };
        let wire = WireSurfelAsset::from_asset(&orig);
        let raw_aos = bincode::serialize(&orig).unwrap();
        let raw_soa = bincode::serialize(&wire).unwrap();
        // The legacy Vec<u8> serializer must produce identical bytes on re-encode.
        let skin = wire.skin.as_ref().unwrap();
        let legacy = (
            &wire.id,
            wire.bounds_min,
            wire.bounds_max,
            wire.radius_scale,
            wire.surface_area,
            wire.point_count,
            &wire.point_planes,
            Some((
                &skin.joint_palette,
                &skin.influence_planes,
                &skin.extended_joint_planes,
                &skin.bone_weighted_centroids,
                &skin.bone_local_bounds,
            )),
            &wire.lod_levels,
            wire.surface_flags,
        );
        assert_eq!(raw_soa, bincode::serialize(&legacy).unwrap());
        let lz4_aos = lz4_flex::compress_prepend_size(&raw_aos);
        let lz4_soa = lz4_flex::compress_prepend_size(&raw_soa);
        assert!(
            lz4_soa.len() < lz4_aos.len(),
            "SoA delta LZ4 ({}) should compress smaller than AoS LZ4 ({})",
            lz4_soa.len(),
            lz4_aos.len()
        );
        let decoded = wire.into_asset().expect("decode wire surfel");
        assert_eq!(decoded, orig);
    }
}
