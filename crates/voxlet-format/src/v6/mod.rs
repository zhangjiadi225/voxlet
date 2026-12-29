//! Capability-gated `.vxc` v6 container (M5 / I2 / J3).
//!
//! Core scenes use zero flags. Required extensions are declared in the header
//! and checked against the extension chunks before playback.
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::chunks::{
    VxcChunkCodec, VxcChunkEntry, VxcChunkKind, VxcCoreArchive, ENTRY_SIZE, HEADER_SIZE,
};
use crate::drivers::{ClipExtensions, DiscreteAppearanceTrack, RigExtensions, RigMaterialEntry};
use crate::surfel::SurfelMorphTable;
use crate::{fnv1a_64, FormatError, VoxletLimits, VoxletWorldBundle, VXC_MAGIC};

pub const VXC_SCHEMA_VERSION_V6: u16 = 6;
pub const CAP_RIG_DRIVERS: u32 = 1 << 0;
pub const CAP_SPARSE_MORPH: u32 = 1 << 1;
pub const CAP_DISCRETE_APPEARANCE: u32 = 1 << 2;
pub const CAP_LIVE_LAYERS: u32 = 1 << 3;
pub const CAP_STAGING: u32 = 1 << 4;
/// Group membership is stored directly on cast actors in the core manifest.
pub const CAP_SYNC_GROUPS: u32 = 1 << 5;
pub const CAP_INTERACTIONS: u32 = 1 << 6;
/// Appends alpha mask bindings to the live-layer table in scenes and packs.
pub const CAP_LAYER_MASKS: u32 = 1 << 7;
pub const KNOWN_CAPABILITIES: u32 = CAP_RIG_DRIVERS
    | CAP_SPARSE_MORPH
    | CAP_DISCRETE_APPEARANCE
    | CAP_LIVE_LAYERS
    | CAP_STAGING
    | CAP_SYNC_GROUPS
    | CAP_INTERACTIONS
    | CAP_LAYER_MASKS;

pub(crate) fn required_capabilities(
    rigs: &[crate::RigTemplate],
    surfels: &[crate::SurfelAsset],
) -> u32 {
    let mut caps = 0;
    for ext in rigs.iter().filter_map(|r| r.extensions.as_ref()) {
        if ext.has_drivers() {
            caps |= CAP_RIG_DRIVERS;
        }
        if ext.has_appearance() {
            caps |= CAP_DISCRETE_APPEARANCE;
        }
        if let Some(live) = &ext.live_layers {
            caps |= CAP_LIVE_LAYERS;
            if live.has_masks() {
                caps |= CAP_LAYER_MASKS;
            }
        }
    }
    if surfels.iter().any(|s| s.morph_table.is_some()) {
        caps |= CAP_SPARSE_MORPH;
    }
    caps
}

#[derive(Serialize, Deserialize)]
struct RigDriversPayload {
    rig_index: u32,
    params: Vec<crate::drivers::RigParamSpec>,
    drivers: Vec<crate::drivers::RigDriverSpec>,
    direction_variants: Vec<crate::drivers::DirectionVariantSpec>,
    clip_param_tracks: BTreeMap<
        String,
        (
            Vec<crate::drivers::ScalarParamTrack>,
            Vec<crate::drivers::ScalarParamTrack>,
        ),
    >,
}

#[derive(Serialize, Deserialize)]
struct SurfelMorphPayload {
    surfel_index: u32,
    table: SurfelMorphTable,
}

#[derive(Serialize, Deserialize)]
struct DiscreteAppearancePayload {
    rig_index: u32,
    materials: Vec<RigMaterialEntry>,
    clip_appearance_tracks: BTreeMap<String, Vec<DiscreteAppearanceTrack>>,
}

/// Encode a `VoxletWorldBundle` as `.vxc` v6 by appending capability-gated
/// chunks onto the validated core chunk directory.
pub fn encode(bundle: &VoxletWorldBundle) -> Result<Vec<u8>, FormatError> {
    encode_with_cache(bundle, None)
}

/// Reuse verified static surfel tiers when assembling a v6 scene.
pub fn encode_with_cache(
    bundle: &VoxletWorldBundle,
    cache: Option<&crate::chunks::SurfelCache>,
) -> Result<Vec<u8>, FormatError> {
    let caps = bundle.required_v6_capabilities();
    let limits = VoxletLimits::default();
    if caps != 0 {
        bundle.validate_limits(&limits)?;
    }
    let core_bytes = match cache {
        Some(c) => c.encode(bundle)?,
        None => crate::chunks::encode(bundle)?,
    };
    if caps == 0 {
        return Ok(core_bytes);
    }
    let core_count = u32::from_le_bytes(core_bytes[8..12].try_into().unwrap()) as usize;
    let core_dir_start = HEADER_SIZE;
    let core_dir_len = core_count * ENTRY_SIZE;
    let core_payload_start = core_dir_start + core_dir_len;

    let mut ext_entries: Vec<(VxcChunkKind, u32, u32, Vec<u8>)> = Vec::new();
    for (ri, rig) in bundle.rigs.iter().enumerate() {
        let Some(ext) = &rig.extensions else {
            continue;
        };
        if ext.has_drivers() {
            let clip_param_tracks = ext
                .clip_extensions
                .iter()
                .filter(|(_, c)| !c.param_tracks.is_empty() || !c.morph_tracks.is_empty())
                .map(|(k, c)| (k.clone(), (c.param_tracks.clone(), c.morph_tracks.clone())))
                .collect();
            let raw = bincode::serialize(&RigDriversPayload {
                rig_index: ri as u32,
                params: ext.params.clone(),
                drivers: ext.drivers.clone(),
                direction_variants: ext.direction_variants.clone(),
                clip_param_tracks,
            })
            .map_err(|e| FormatError::Codec(e.to_string()))?;
            ext_entries.push((VxcChunkKind::RigDrivers, ri as u32, 0, raw));
        }
        if ext.has_appearance() {
            let clip_appearance_tracks = ext
                .clip_extensions
                .iter()
                .filter(|(_, c)| !c.appearance_tracks.is_empty())
                .map(|(k, c)| (k.clone(), c.appearance_tracks.clone()))
                .collect();
            let raw = bincode::serialize(&DiscreteAppearancePayload {
                rig_index: ri as u32,
                materials: ext.materials.clone(),
                clip_appearance_tracks,
            })
            .map_err(|e| FormatError::Codec(e.to_string()))?;
            ext_entries.push((VxcChunkKind::DiscreteAppearance, ri as u32, 0, raw));
        }
    }
    for (si, surfel) in bundle.surfels.iter().enumerate() {
        if let Some(table) = &surfel.morph_table {
            let raw = bincode::serialize(&SurfelMorphPayload {
                surfel_index: si as u32,
                table: table.clone(),
            })
            .map_err(|e| FormatError::Codec(e.to_string()))?;
            ext_entries.push((VxcChunkKind::SurfelMorphTable, si as u32, 0, raw));
        }
    }

    if caps & CAP_LIVE_LAYERS != 0 {
        let raw = crate::live_layers::encode_table(&bundle.rigs)?;
        ext_entries.push((VxcChunkKind::LiveLayers, 0, 0, raw));
    }
    if let Some(stage) = &bundle.environment.staging {
        let raw = bincode::serialize(stage).map_err(|e| FormatError::Codec(e.to_string()))?;
        ext_entries.push((VxcChunkKind::SceneStaging, 0, 0, raw));
    }
    if !bundle.environment.interactions.is_empty() {
        let raw = bincode::serialize(&bundle.environment.interactions)
            .map_err(|e| FormatError::Codec(e.to_string()))?;
        ext_entries.push((VxcChunkKind::SceneInteractions, 0, 0, raw));
    }
    let total_count = core_count + ext_entries.len();
    if total_count > limits.max_chunks {
        return Err(FormatError::LimitExceeded("too many scene chunks".into()));
    }
    let new_dir_len = total_count * ENTRY_SIZE;
    let delta_offset = (ext_entries.len() * ENTRY_SIZE) as u64;

    let mut directory = Vec::with_capacity(new_dir_len);
    // Copy core directory entries with shifted offsets.
    for i in 0..core_count {
        let off = core_dir_start + i * ENTRY_SIZE;
        let mut entry = core_bytes[off..off + ENTRY_SIZE].to_vec();
        let old_payload_off = u64::from_le_bytes(entry[12..20].try_into().unwrap());
        let shifted = old_payload_off + delta_offset;
        entry[12..20].copy_from_slice(&shifted.to_le_bytes());
        directory.extend_from_slice(&entry);
    }

    let mut payload_bytes = core_bytes[core_payload_start..].to_vec();
    let base_payload_offset = (HEADER_SIZE + new_dir_len) as u64;

    for (kind, asset_index, sub_index, raw) in ext_entries {
        let packed = lz4_flex::compress(&raw);
        let (codec, bytes) = if packed.len() < raw.len() {
            (VxcChunkCodec::Lz4, packed.as_slice())
        } else {
            (VxcChunkCodec::Raw, raw.as_slice())
        };
        let entry = VxcChunkEntry {
            kind,
            codec,
            flags: 0,
            asset_index,
            sub_index,
            offset: base_payload_offset + payload_bytes.len() as u64,
            compressed_len: bytes.len() as u32,
            uncompressed_len: raw.len() as u32,
            checksum: fnv1a_64(&raw),
        };
        directory.extend_from_slice(&(entry.kind as u16).to_le_bytes());
        directory.push(entry.codec as u8);
        directory.push(entry.flags);
        directory.extend_from_slice(&entry.asset_index.to_le_bytes());
        directory.extend_from_slice(&entry.sub_index.to_le_bytes());
        directory.extend_from_slice(&entry.offset.to_le_bytes());
        directory.extend_from_slice(&entry.compressed_len.to_le_bytes());
        directory.extend_from_slice(&entry.uncompressed_len.to_le_bytes());
        directory.extend_from_slice(&entry.checksum.to_le_bytes());
        payload_bytes.extend_from_slice(bytes);
    }

    let mut out = Vec::with_capacity(HEADER_SIZE + directory.len() + payload_bytes.len());
    out.extend_from_slice(&VXC_MAGIC);
    out.extend_from_slice(&VXC_SCHEMA_VERSION_V6.to_le_bytes());
    out.extend_from_slice(&(caps as u16).to_le_bytes());
    out.extend_from_slice(&(total_count as u32).to_le_bytes());
    out.extend_from_slice(&fnv1a_64(&directory).to_le_bytes());
    out.extend_from_slice(&directory);
    out.extend_from_slice(&payload_bytes);
    Ok(out)
}

/// Extract `(version, caps, core_buf, ext_entries)` after validating header,
/// directory checksum, capability bits, and byte budgets.
#[allow(clippy::type_complexity)]
fn split_v6(
    bytes: &[u8],
    limits: &VoxletLimits,
) -> Result<(u32, Vec<u8>, Vec<(u16, u8, u32, u32, u64, u32, u32, u64)>), FormatError> {
    if bytes.len() < HEADER_SIZE || bytes[0..4] != VXC_MAGIC {
        return Err(FormatError::InvalidMagic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != VXC_SCHEMA_VERSION_V6 {
        return Err(FormatError::UnsupportedVersion(version));
    }
    let caps = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
    if caps == 0 || (caps & !KNOWN_CAPABILITIES) != 0 {
        return Err(FormatError::Codec(format!(
            "unsupported scene capability bits: {caps:#x}"
        )));
    }
    // Inventory readers do not decode the table that owns the mask column.
    if caps & CAP_LAYER_MASKS != 0 && caps & CAP_LIVE_LAYERS == 0 {
        return Err(FormatError::Codec(
            "layer masks require the live layers capability".into(),
        ));
    }
    let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if count > limits.max_chunks {
        return Err(FormatError::LimitExceeded("too many scene chunks".into()));
    }
    let dir_checksum = u64::from_le_bytes(bytes[12..20].try_into().unwrap());
    let dir_len = count
        .checked_mul(ENTRY_SIZE)
        .ok_or_else(|| FormatError::LimitExceeded("scene directory overflow".into()))?;
    let dir_bytes = bytes
        .get(HEADER_SIZE..HEADER_SIZE + dir_len)
        .ok_or_else(|| FormatError::Codec("truncated scene directory".into()))?;
    let actual_dir_checksum = fnv1a_64(dir_bytes);
    if actual_dir_checksum != dir_checksum {
        return Err(FormatError::ChecksumMismatch {
            expected: dir_checksum,
            actual: actual_dir_checksum,
        });
    }

    let mut base_entries_raw = Vec::new();
    let mut ext_entries = Vec::<(u16, u8, u32, u32, u64, u32, u32, u64)>::new();
    let mut remaining = limits.max_uncompressed_bytes;
    let payload_start = (HEADER_SIZE + dir_len) as u64;

    let mut entries = std::collections::BTreeSet::new();
    let mut ranges = Vec::with_capacity(count);
    for i in 0..count {
        let e = &dir_bytes[i * ENTRY_SIZE..(i + 1) * ENTRY_SIZE];
        let kind = u16::from_le_bytes([e[0], e[1]]);
        let codec = e[2];
        let flags = e[3];
        if flags != 0 {
            return Err(FormatError::Codec("unsupported scene chunk flags".into()));
        }
        let asset_idx = u32::from_le_bytes(e[4..8].try_into().unwrap());
        let sub_idx = u32::from_le_bytes(e[8..12].try_into().unwrap());
        let offset = u64::from_le_bytes(e[12..20].try_into().unwrap());
        let comp_len = u32::from_le_bytes(e[20..24].try_into().unwrap());
        let uncomp_len = u32::from_le_bytes(e[24..28].try_into().unwrap());
        let checksum = u64::from_le_bytes(e[28..36].try_into().unwrap());
        if offset < payload_start
            || offset
                .checked_add(comp_len as u64)
                .is_none_or(|end| end > bytes.len() as u64)
        {
            return Err(FormatError::Codec("scene chunk outside payload".into()));
        }
        if !entries.insert((kind, asset_idx, sub_idx))
            || (kind >= 7 && sub_idx != 0)
            || (kind >= VxcChunkKind::LiveLayers as u16 && asset_idx != 0)
        {
            return Err(FormatError::Codec(
                "duplicate or invalid scene directory index".into(),
            ));
        }
        ranges.push((offset, offset + u64::from(comp_len)));
        remaining = remaining
            .checked_sub(uncomp_len as usize)
            .ok_or_else(|| FormatError::LimitExceeded("scene uncompressed byte budget".into()))?;
        if kind <= 6 {
            base_entries_raw.push(e.to_vec());
        } else if matches!(kind, 7..=12) {
            ext_entries.push((
                kind, codec, asset_idx, sub_idx, offset, comp_len, uncomp_len, checksum,
            ));
        } else {
            return Err(FormatError::Codec(format!(
                "unknown scene chunk kind {kind}"
            )));
        }
    }

    if entries.contains(&(VxcChunkKind::SceneInteractions as u16, 0, 0))
        != (caps & CAP_INTERACTIONS != 0)
    {
        return Err(FormatError::Codec(
            "missing or unexpected SceneInteractions chunk".into(),
        ));
    }
    if entries.contains(&(VxcChunkKind::SceneStaging as u16, 0, 0)) != (caps & CAP_STAGING != 0) {
        return Err(FormatError::Codec(
            "missing or unexpected SceneStaging chunk".into(),
        ));
    }
    if entries.contains(&(VxcChunkKind::LiveLayers as u16, 0, 0)) != (caps & CAP_LIVE_LAYERS != 0) {
        return Err(FormatError::Codec(
            "missing or unexpected LiveLayers chunk".into(),
        ));
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|p| p[0].1 > p[1].0) {
        return Err(FormatError::Codec("overlapping scene chunks".into()));
    }
    // Reconstruct a temporary valid core slice to reuse the audited core decoder.
    let core_count = base_entries_raw.len();
    let core_dir_len = core_count * ENTRY_SIZE;
    let shift = (ext_entries.len() * ENTRY_SIZE) as u64;
    let mut core_dir = Vec::with_capacity(core_dir_len);
    for mut e in base_entries_raw {
        let off = u64::from_le_bytes(e[12..20].try_into().unwrap());
        let new_off = off
            .checked_sub(shift)
            .ok_or_else(|| FormatError::Codec("scene base offset underflow".into()))?;
        e[12..20].copy_from_slice(&new_off.to_le_bytes());
        core_dir.extend_from_slice(&e);
    }
    let mut core_buf =
        Vec::with_capacity(HEADER_SIZE + core_dir.len() + bytes.len() - HEADER_SIZE - dir_len);
    core_buf.extend_from_slice(&VXC_MAGIC);
    core_buf.extend_from_slice(&VXC_SCHEMA_VERSION_V6.to_le_bytes());
    core_buf.extend_from_slice(&0u16.to_le_bytes());
    core_buf.extend_from_slice(&(core_count as u32).to_le_bytes());
    core_buf.extend_from_slice(&fnv1a_64(&core_dir).to_le_bytes());
    core_buf.extend_from_slice(&core_dir);
    core_buf.extend_from_slice(&bytes[HEADER_SIZE + dir_len..]);
    Ok((caps, core_buf, ext_entries))
}

pub(crate) fn decode_extension<'a, T: Deserialize<'a>>(raw: &'a [u8]) -> Result<T, FormatError> {
    use bincode::Options;
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .with_limit(raw.len() as u64)
        .reject_trailing_bytes()
        .deserialize(raw)
        .map_err(|e| FormatError::Codec(e.to_string()))
}

#[allow(clippy::type_complexity)]
fn apply_v6_extensions(
    bytes: &[u8],
    caps: u32,
    ext_entries: Vec<(u16, u8, u32, u32, u64, u32, u32, u64)>,
    bundle: &mut VoxletWorldBundle,
    limits: &VoxletLimits,
) -> Result<(), FormatError> {
    let mut saw_drivers = false;
    let mut saw_morph = false;
    let mut saw_appearance = false;

    for (kind, codec, asset_idx, _sub_idx, offset, comp_len, uncomp_len, checksum) in ext_entries {
        let slice = &bytes[offset as usize..offset as usize + comp_len as usize];
        let raw = match codec {
            0 => {
                if comp_len != uncomp_len {
                    return Err(FormatError::Codec("scene raw chunk length mismatch".into()));
                }
                slice.to_vec()
            }
            1 => {
                let mut buf = vec![0u8; uncomp_len as usize];
                let len = lz4_flex::block::decompress_into(slice, &mut buf)
                    .map_err(|e| FormatError::Decompress(e.to_string()))?;
                if len != buf.len() {
                    return Err(FormatError::Codec("scene LZ4 length mismatch".into()));
                }
                buf
            }
            _ => return Err(FormatError::Codec("unknown scene chunk codec".into())),
        };
        let actual_cs = fnv1a_64(&raw);
        if actual_cs != checksum {
            return Err(FormatError::ChecksumMismatch {
                expected: checksum,
                actual: actual_cs,
            });
        }
        match kind {
            7 => {
                if (caps & CAP_RIG_DRIVERS) == 0 {
                    return Err(FormatError::Codec(
                        "RigDrivers chunk without capability flag".into(),
                    ));
                }
                saw_drivers = true;
                let payload: RigDriversPayload = decode_extension(&raw)?;
                if payload.rig_index != asset_idx {
                    return Err(FormatError::Codec(
                        "RigDrivers directory index mismatch".into(),
                    ));
                }
                let rig = bundle
                    .rigs
                    .get_mut(payload.rig_index as usize)
                    .ok_or_else(|| {
                        FormatError::Codec("RigDrivers rig_index out of range".into())
                    })?;
                let ext = rig.extensions.get_or_insert_with(RigExtensions::default);
                ext.params = payload.params;
                ext.drivers = payload.drivers;
                ext.direction_variants = payload.direction_variants;
                for (clip_id, (param_tracks, morph_tracks)) in payload.clip_param_tracks {
                    let cext = ext
                        .clip_extensions
                        .entry(clip_id)
                        .or_insert_with(ClipExtensions::default);
                    cext.param_tracks = param_tracks;
                    cext.morph_tracks = morph_tracks;
                }
            }
            8 => {
                if (caps & CAP_SPARSE_MORPH) == 0 {
                    return Err(FormatError::Codec(
                        "SurfelMorphTable chunk without capability flag".into(),
                    ));
                }
                saw_morph = true;
                let payload: SurfelMorphPayload = decode_extension(&raw)?;
                if payload.surfel_index != asset_idx {
                    return Err(FormatError::Codec(
                        "SurfelMorph directory index mismatch".into(),
                    ));
                }
                let surfel = bundle
                    .surfels
                    .get_mut(payload.surfel_index as usize)
                    .ok_or_else(|| {
                        FormatError::Codec("SurfelMorphTable surfel_index out of range".into())
                    })?;
                payload.table.validate(surfel.point_count(), limits)?;
                surfel.morph_table = Some(payload.table);
            }
            9 => {
                if (caps & CAP_DISCRETE_APPEARANCE) == 0 {
                    return Err(FormatError::Codec(
                        "DiscreteAppearance chunk without capability flag".into(),
                    ));
                }
                saw_appearance = true;
                let payload: DiscreteAppearancePayload = decode_extension(&raw)?;
                if payload.rig_index != asset_idx {
                    return Err(FormatError::Codec(
                        "DiscreteAppearance directory index mismatch".into(),
                    ));
                }
                let rig = bundle
                    .rigs
                    .get_mut(payload.rig_index as usize)
                    .ok_or_else(|| {
                        FormatError::Codec("DiscreteAppearance rig_index out of range".into())
                    })?;
                let ext = rig.extensions.get_or_insert_with(RigExtensions::default);
                ext.materials = payload.materials;
                for (clip_id, ap_tracks) in payload.clip_appearance_tracks {
                    let cext = ext
                        .clip_extensions
                        .entry(clip_id)
                        .or_insert_with(ClipExtensions::default);
                    cext.appearance_tracks = ap_tracks;
                }
            }
            10 => crate::live_layers::apply_table(&mut bundle.rigs, &raw, caps)?,
            11 => bundle.environment.staging = Some(decode_extension(&raw)?),
            12 => bundle.environment.interactions = decode_extension(&raw)?,
            _ => unreachable!(),
        }
    }

    if bundle.required_v6_capabilities() != caps
        || ((caps & CAP_RIG_DRIVERS) != 0 && !saw_drivers)
        || ((caps & CAP_SPARSE_MORPH) != 0 && !saw_morph)
        || ((caps & CAP_DISCRETE_APPEARANCE) != 0 && !saw_appearance)
    {
        return Err(FormatError::Codec(
            "missing required scene capability chunk".into(),
        ));
    }
    bundle.validate_limits(limits)
}

// Core-only archives can borrow the input directly. The chunk reader checks
// magic, version, flags, directory integrity and all allocation limits.
fn core_only(bytes: &[u8]) -> bool {
    bytes.get(6..8) == Some(&[0, 0][..])
}

pub fn clip_ids(bytes: &[u8], limits: &VoxletLimits) -> Result<Vec<String>, FormatError> {
    if core_only(bytes) {
        return VxcCoreArchive::open(bytes, limits)?.clip_ids();
    }
    let (_, base, _) = split_v6(bytes, limits)?;
    VxcCoreArchive::open(&base, limits)?.clip_ids()
}

// A synced actor lives in the manifest, so clearing the header bit must not
// allow the core-only fast path to accept an undeclared capability.
fn check_core_manifest(bundle: &VoxletWorldBundle) -> Result<(), FormatError> {
    if bundle
        .actors
        .iter()
        .any(|actor| actor.behavior.sync_group().is_some())
    {
        return Err(FormatError::Codec(
            "missing scene sync-group capability".into(),
        ));
    }
    Ok(())
}

pub fn decode_reusable(
    bytes: &[u8],
    limits: &VoxletLimits,
) -> Result<(VoxletWorldBundle, crate::chunks::SurfelCache), FormatError> {
    if core_only(bytes) {
        let decoded = VxcCoreArchive::open(bytes, limits)?.decode_reusable()?;
        check_core_manifest(&decoded.0)?;
        return Ok(decoded);
    }
    let (caps, base, extensions) = split_v6(bytes, limits)?;
    let (mut bundle, cache) = VxcCoreArchive::open(&base, limits)?.decode_reusable()?;
    apply_v6_extensions(bytes, caps, extensions, &mut bundle, limits)?;
    Ok((bundle, cache))
}

/// Strictly decode a `.vxc` v6 container, rejecting unknown capability bits,
/// missing required chunks, corrupt indices, duplicate entries, or budget overflows.
pub fn decode(bytes: &[u8], limits: &VoxletLimits) -> Result<VoxletWorldBundle, FormatError> {
    if core_only(bytes) {
        let bundle = VxcCoreArchive::open(bytes, limits)?.decode_full()?;
        check_core_manifest(&bundle)?;
        return Ok(bundle);
    }
    let (caps, core_buf, ext_entries) = split_v6(bytes, limits)?;
    let mut bundle = VxcCoreArchive::open(&core_buf, limits)?.decode_full()?;
    apply_v6_extensions(bytes, caps, ext_entries, &mut bundle, limits)?;
    Ok(bundle)
}
