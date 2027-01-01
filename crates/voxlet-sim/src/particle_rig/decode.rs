//! Strict, panic-free binary decoder and validator for `.vxrig` assets.

use std::collections::{BTreeMap, BTreeSet};

use super::*;

const MAGIC: &[u8; 8] = b"VXLRIG01";
const HEADER_LEN: usize = 12;
const MAX_FILE_BYTES: usize = 512 * 1024 * 1024;
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;
const MAX_DIM: u32 = 8192;
const MAX_PIXELS: usize = 16 * 1024 * 1024;
const MAX_CHANNELS: usize = 4096;
const MAX_FIELDS: usize = 4096;
const MAX_OVERLAYS: usize = 4096;
const MAX_SPRINGS: usize = 4096;
const MAX_TERMS_PER_SPRING: usize = 1024;
const TILE_BYTES: usize = 8 * 8 * 4;
const WIND_SOURCE: &str = "$wind";

impl Rig {
    /// Decodes and validates a `.vxrig` binary buffer into an immutable [`Rig`].
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(format!(
                "vxrig size {} exceeds maximum budget of {} bytes",
                bytes.len(),
                MAX_FILE_BYTES
            ));
        }
        if bytes.len() < HEADER_LEN {
            return Err(format!(
                "vxrig buffer too short: {} bytes (minimum {})",
                bytes.len(),
                HEADER_LEN
            ));
        }
        if &bytes[..8] != MAGIC {
            return Err("invalid vxrig magic header".into());
        }

        let json_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
        if json_len == 0 || json_len > MAX_JSON_BYTES {
            return Err(format!(
                "invalid vxrig JSON spec length {json_len} (allowed 1..={MAX_JSON_BYTES})"
            ));
        }
        let payload_start = HEADER_LEN
            .checked_add(json_len)
            .ok_or_else(|| "vxrig header length overflow".to_string())?;
        if payload_start > bytes.len() {
            return Err(format!(
                "vxrig JSON spec truncated: need {payload_start} bytes, have {}",
                bytes.len()
            ));
        }

        let json_str = std::str::from_utf8(&bytes[HEADER_LEN..payload_start])
            .map_err(|e| format!("invalid UTF-8 in vxrig spec: {e}"))?;
        let spec: Spec =
            serde_json::from_str(json_str).map_err(|e| format!("invalid vxrig spec JSON: {e}"))?;
        let payload_slice = &bytes[payload_start..];

        let pixel_count = validate_geometry(&spec)?;
        let outer_grid = validate_grid(spec.size, spec.step, "outer")?;
        let inner_grid = validate_grid([spec.local[2], spec.local[3]], spec.step, "local")?;

        validate_parts(&spec.parts)?;

        let rgba_bytes = pixel_count
            .checked_mul(4)
            .ok_or_else(|| "rgba buffer size overflow".to_string())?;
        let owners_bytes = pixel_count
            .checked_mul(2)
            .ok_or_else(|| "owners buffer size overflow".to_string())?;
        let base_end = rgba_bytes
            .checked_add(owners_bytes)
            .ok_or_else(|| "payload base section overflow".to_string())?;
        if payload_slice.len() < base_end {
            return Err(format!(
                "vxrig payload too short for rgba and owners: need {base_end} bytes, have {}",
                payload_slice.len()
            ));
        }

        let owners_slice = &payload_slice[rgba_bytes..base_end];
        validate_owners(owners_slice, spec.parts.len())?;

        validate_channels(&spec.channels)?;
        validate_fields(
            &spec.fields,
            &spec.channels,
            outer_grid,
            inner_grid,
            base_end,
            payload_slice.len(),
        )?;
        validate_overlays(
            &spec.overlays,
            &spec.channels,
            spec.local,
            base_end,
            payload_slice,
        )?;
        validate_value_map("preset", &spec.presets, &spec.channels)?;
        validate_value_map("viseme", &spec.visemes, &spec.channels)?;
        validate_springs(&spec.springs, &spec.channels)?;

        // Allocate owned buffers only after all structural and bounds checks pass.
        let rgba = payload_slice[..rgba_bytes].to_vec();
        let mut owners = Vec::with_capacity(pixel_count);
        for &chunk in owners_slice.as_chunks::<2>().0 {
            owners.push(u16::from_le_bytes(chunk));
        }
        let payload = payload_slice.to_vec();

        Ok(Self {
            spec,
            rgba,
            owners,
            payload,
        })
    }
}

fn validate_geometry(spec: &Spec) -> Result<usize, String> {
    if spec.asset.trim().is_empty() {
        return Err("spec.asset must be non-empty".into());
    }

    let [w, h] = spec.size;
    if w == 0 || h == 0 || w > MAX_DIM || h > MAX_DIM {
        return Err(format!(
            "spec.size [{w}, {h}] out of allowed range 1..={MAX_DIM}"
        ));
    }
    let pixel_count = (w as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| "canvas pixel count overflow".to_string())?;
    if pixel_count > MAX_PIXELS {
        return Err(format!(
            "canvas pixel count {pixel_count} exceeds maximum {MAX_PIXELS}"
        ));
    }

    if !(1..=MAX_DIM).contains(&spec.step) {
        return Err(format!(
            "spec.step {} out of allowed range 1..={MAX_DIM}",
            spec.step
        ));
    }

    let [lx, ly, lw, lh] = spec.local;
    if lw == 0 || lh == 0 {
        return Err(format!(
            "spec.local [{lx}, {ly}, {lw}, {lh}] must have non-zero width and height"
        ));
    }
    let lx_end = lx
        .checked_add(lw)
        .ok_or_else(|| "spec.local x + width overflow".to_string())?;
    let ly_end = ly
        .checked_add(lh)
        .ok_or_else(|| "spec.local y + height overflow".to_string())?;
    if lx_end > w || ly_end > h {
        return Err(format!(
            "spec.local [{lx}, {ly}, {lw}, {lh}] exceeds canvas size [{w}, {h}]"
        ));
    }

    Ok(pixel_count)
}

fn validate_grid(size: [u32; 2], step: u32, label: &str) -> Result<[u32; 2], String> {
    let dims = grid_size(size, step);
    if dims[0] == 0 || dims[1] == 0 {
        return Err(format!("{label} grid dimensions {dims:?} must be non-zero"));
    }
    (dims[0] as usize)
        .checked_mul(dims[1] as usize)
        .ok_or_else(|| format!("{label} grid cell count overflow"))?;
    Ok(dims)
}

fn validate_parts(parts: &[String]) -> Result<(), String> {
    if parts.is_empty() {
        return Err("spec.parts must contain at least reserved empty slot 0".into());
    }
    if !parts[0].is_empty() {
        return Err(format!(
            "spec.parts[0] must be empty string, got '{}'",
            parts[0]
        ));
    }
    let max_parts = (u16::MAX as usize) + 1;
    if parts.len() > max_parts {
        return Err(format!(
            "spec.parts length {} exceeds u16 owner capacity {max_parts}",
            parts.len()
        ));
    }
    let mut seen = BTreeSet::new();
    for (idx, part) in parts.iter().enumerate().skip(1) {
        if part.trim().is_empty() {
            return Err(format!("spec.parts[{idx}] must be non-empty"));
        }
        if !seen.insert(part.as_str()) {
            return Err(format!("duplicate part name '{part}' in spec.parts"));
        }
    }
    Ok(())
}

fn validate_owners(owners_slice: &[u8], parts_len: usize) -> Result<(), String> {
    for (px_idx, &chunk) in owners_slice.as_chunks::<2>().0.iter().enumerate() {
        let owner = u16::from_le_bytes(chunk) as usize;
        if owner >= parts_len {
            return Err(format!(
                "owner index {owner} at pixel {px_idx} out of bounds for {parts_len} parts"
            ));
        }
    }
    Ok(())
}

fn validate_channels(channels: &BTreeMap<String, [f32; 2]>) -> Result<(), String> {
    if channels.len() > MAX_CHANNELS {
        return Err(format!(
            "spec.channels count {} exceeds maximum {MAX_CHANNELS}",
            channels.len()
        ));
    }
    for (name, &[lo, hi]) in channels {
        if name.trim().is_empty() {
            return Err("channel name must be non-empty".into());
        }
        if name == WIND_SOURCE || name.starts_with('$') {
            return Err(format!("channel name '{name}' uses reserved '$' prefix"));
        }
        if !lo.is_finite() || !hi.is_finite() {
            return Err(format!(
                "channel '{name}' range [{lo}, {hi}] must be finite"
            ));
        }
        if lo >= hi {
            return Err(format!(
                "channel '{name}' range [{lo}, {hi}] must satisfy min < max"
            ));
        }
        if !(lo..=hi).contains(&0.0) {
            return Err(format!(
                "channel '{name}' range [{lo}, {hi}] must include rest value 0.0"
            ));
        }
    }
    Ok(())
}

fn validate_axes(
    axes: &[Axis],
    channels: &BTreeMap<String, [f32; 2]>,
    context: &str,
) -> Result<usize, String> {
    if !(1..=3).contains(&axes.len()) {
        return Err(format!(
            "{context} must declare 1..=3 axes, got {}",
            axes.len()
        ));
    }
    let mut seen = BTreeSet::new();
    let mut sample_count = 1usize;
    for (axis_idx, axis) in axes.iter().enumerate() {
        let Some(&[lo, hi]) = channels.get(&axis.channel) else {
            return Err(format!(
                "{context} axis {axis_idx} references unknown channel '{}'",
                axis.channel
            ));
        };
        if !seen.insert(axis.channel.as_str()) {
            return Err(format!(
                "{context} has duplicate axis channel '{}'",
                axis.channel
            ));
        }
        if axis.knots.len() < 2 {
            return Err(format!(
                "{context} axis {axis_idx} ('{}') must have at least 2 knots",
                axis.channel
            ));
        }
        let mut has_zero = false;
        for (k_idx, &k) in axis.knots.iter().enumerate() {
            if !k.is_finite() {
                return Err(format!(
                    "{context} axis {axis_idx} ('{}') knot {k_idx} is not finite",
                    axis.channel
                ));
            }
            if k_idx > 0 && axis.knots[k_idx - 1] >= k {
                return Err(format!(
                    "{context} axis {axis_idx} ('{}') knots must be strictly increasing",
                    axis.channel
                ));
            }
            if k == 0.0 {
                has_zero = true;
            }
        }
        if !has_zero {
            return Err(format!(
                "{context} axis {axis_idx} ('{}') knots must include 0.0",
                axis.channel
            ));
        }
        let first = axis.knots[0];
        let last = axis.knots[axis.knots.len() - 1];
        if first != lo || last != hi {
            return Err(format!(
                "{context} axis {axis_idx} ('{}') knots [{first}, {last}] must span channel range [{lo}, {hi}]",
                axis.channel
            ));
        }
        sample_count = sample_count
            .checked_mul(axis.knots.len())
            .ok_or_else(|| format!("{context} sample count overflow"))?;
    }
    Ok(sample_count)
}

fn validate_fields(
    fields: &[Field],
    channels: &BTreeMap<String, [f32; 2]>,
    outer_grid: [u32; 2],
    inner_grid: [u32; 2],
    base_end: usize,
    payload_len: usize,
) -> Result<(), String> {
    if fields.len() > MAX_FIELDS {
        return Err(format!(
            "spec.fields count {} exceeds maximum {MAX_FIELDS}",
            fields.len()
        ));
    }
    let payload_budget = payload_len - base_end;
    let mut total_field_bytes = 0usize;
    for (idx, field) in fields.iter().enumerate() {
        let context = format!("field {idx}");
        let sample_count = validate_axes(&field.axes, channels, &context)?;

        let grid = if field.local { inner_grid } else { outer_grid };
        let [ix, iy, nx, ny] = field.rect;
        if nx == 0 || ny == 0 {
            return Err(format!(
                "{context} rect [{ix}, {iy}, {nx}, {ny}] must have non-zero size"
            ));
        }
        let ix_end = ix
            .checked_add(nx)
            .ok_or_else(|| format!("{context} rect x + width overflow"))?;
        let iy_end = iy
            .checked_add(ny)
            .ok_or_else(|| format!("{context} rect y + height overflow"))?;
        if ix_end > grid[0] || iy_end > grid[1] {
            return Err(format!(
                "{context} rect [{ix}, {iy}, {nx}, {ny}] exceeds grid {grid:?}"
            ));
        }

        if field.offset < base_end {
            return Err(format!(
                "{context} offset {} overlaps rgba/owners region (ends at {base_end})",
                field.offset
            ));
        }
        let cells = (nx as usize)
            .checked_mul(ny as usize)
            .ok_or_else(|| format!("{context} grid cell count overflow"))?;
        // Each sample stores (dx, dy) as two i16 LE values (4 bytes per grid cell).
        let byte_len = sample_count
            .checked_mul(cells)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| format!("{context} payload byte size overflow"))?;
        let end = field
            .offset
            .checked_add(byte_len)
            .ok_or_else(|| format!("{context} payload offset overflow"))?;
        if end > payload_len {
            return Err(format!(
                "{context} payload range {}..{end} exceeds payload length {payload_len}",
                field.offset
            ));
        }
        total_field_bytes = total_field_bytes
            .checked_add(byte_len)
            .ok_or_else(|| "total field payload byte size overflow".to_string())?;
        if total_field_bytes > payload_budget {
            return Err(format!(
                "total field payload bytes {total_field_bytes} exceeds payload budget {payload_budget}"
            ));
        }
    }
    Ok(())
}

fn validate_overlays(
    overlays: &[Overlay],
    channels: &BTreeMap<String, [f32; 2]>,
    local: [u32; 4],
    base_end: usize,
    payload: &[u8],
) -> Result<(), String> {
    if overlays.len() > MAX_OVERLAYS || overlays.len() > u16::MAX as usize {
        return Err(format!(
            "spec.overlays count {} exceeds maximum {MAX_OVERLAYS}",
            overlays.len()
        ));
    }
    let [lx, ly, lw, lh] = local;
    let lx_end = lx + lw;
    let ly_end = ly + lh;

    let payload_budget = payload.len() - base_end;
    let mut total_overlay_bytes = 0usize;

    for (idx, overlay) in overlays.iter().enumerate() {
        let context = format!("overlay {idx}");
        if overlay.label.trim().is_empty() {
            return Err(format!("{context} label must be non-empty"));
        }
        let sample_count = validate_axes(&overlay.axes, channels, &context)?;

        let [ox, oy, ow, oh] = overlay.rect;
        if ow == 0 || oh == 0 {
            return Err(format!(
                "{context} rect [{ox}, {oy}, {ow}, {oh}] must have non-zero size"
            ));
        }
        let ox_end = ox
            .checked_add(ow)
            .ok_or_else(|| format!("{context} rect x + width overflow"))?;
        let oy_end = oy
            .checked_add(oh)
            .ok_or_else(|| format!("{context} rect y + height overflow"))?;
        if ox < lx || oy < ly || ox_end > lx_end || oy_end > ly_end {
            return Err(format!(
                "{context} rect [{ox}, {oy}, {ow}, {oh}] must lie within local region {local:?}"
            ));
        }

        if !(1..=u32::MAX as usize).contains(&overlay.tile_count) {
            return Err(format!(
                "{context} tile_count {} must be in 1..={}",
                overlay.tile_count,
                u32::MAX
            ));
        }
        if overlay.offset < base_end {
            return Err(format!(
                "{context} table offset {} overlaps rgba/owners region (ends at {base_end})",
                overlay.offset
            ));
        }
        if overlay.tiles < base_end {
            return Err(format!(
                "{context} tiles offset {} overlaps rgba/owners region (ends at {base_end})",
                overlay.tiles
            ));
        }

        let tiles_x = (ow as usize).div_ceil(8);
        let tiles_y = (oh as usize).div_ceil(8);
        let table_entries = sample_count
            .checked_mul(tiles_y)
            .and_then(|n| n.checked_mul(tiles_x))
            .ok_or_else(|| format!("{context} tile table entry count overflow"))?;
        let table_bytes = table_entries
            .checked_mul(4)
            .ok_or_else(|| format!("{context} tile table byte size overflow"))?;
        let table_end = overlay
            .offset
            .checked_add(table_bytes)
            .ok_or_else(|| format!("{context} tile table offset overflow"))?;
        if table_end > payload.len() {
            return Err(format!(
                "{context} tile table {}..{table_end} exceeds payload length {}",
                overlay.offset,
                payload.len()
            ));
        }

        let tiles_bytes = overlay
            .tile_count
            .checked_mul(TILE_BYTES)
            .ok_or_else(|| format!("{context} tiles byte size overflow"))?;
        let tiles_end = overlay
            .tiles
            .checked_add(tiles_bytes)
            .ok_or_else(|| format!("{context} tiles offset overflow"))?;
        if tiles_end > payload.len() {
            return Err(format!(
                "{context} tiles {}..{tiles_end} exceeds payload length {}",
                overlay.tiles,
                payload.len()
            ));
        }
        total_overlay_bytes = total_overlay_bytes
            .checked_add(table_bytes)
            .and_then(|n| n.checked_add(tiles_bytes))
            .ok_or_else(|| "total overlay payload byte size overflow".to_string())?;
        if total_overlay_bytes > payload_budget {
            return Err(format!(
                "total overlay payload bytes {total_overlay_bytes} exceeds payload budget {payload_budget}"
            ));
        }

        // Tile 0 is reserved as the transparent pass-through tile and must be all zeros.
        let tile0 = &payload[overlay.tiles..overlay.tiles + TILE_BYTES];
        if tile0.iter().any(|&b| b != 0) {
            return Err(format!("{context} tile 0 must be fully zero"));
        }

        // Every tile table index must address a valid tile in 0..tile_count.
        let table_slice = &payload[overlay.offset..table_end];
        for (entry_idx, &chunk) in table_slice.as_chunks::<4>().0.iter().enumerate() {
            let tile_id = u32::from_le_bytes(chunk) as usize;
            if tile_id >= overlay.tile_count {
                return Err(format!(
                    "{context} tile table entry {entry_idx} index {tile_id} out of range (tile_count={})",
                    overlay.tile_count
                ));
            }
        }
    }
    Ok(())
}

fn validate_value_map(
    kind: &str,
    entries: &BTreeMap<String, Values>,
    channels: &BTreeMap<String, [f32; 2]>,
) -> Result<(), String> {
    for (name, values) in entries {
        if name.trim().is_empty() {
            return Err(format!("{kind} name must be non-empty"));
        }
        for (ch, &val) in values {
            let Some(&[lo, hi]) = channels.get(ch) else {
                return Err(format!("{kind} '{name}' references unknown channel '{ch}'"));
            };
            if !val.is_finite() {
                return Err(format!(
                    "{kind} '{name}' channel '{ch}' value is not finite"
                ));
            }
            if !(lo..=hi).contains(&val) {
                return Err(format!(
                    "{kind} '{name}' channel '{ch}' value {val} outside [{lo}, {hi}]"
                ));
            }
        }
    }
    Ok(())
}

fn validate_springs(
    springs: &[Spring],
    channels: &BTreeMap<String, [f32; 2]>,
) -> Result<(), String> {
    if springs.len() > MAX_SPRINGS {
        return Err(format!(
            "spec.springs count {} exceeds maximum {MAX_SPRINGS}",
            springs.len()
        ));
    }

    let mut spring_channels = BTreeSet::new();
    for (idx, spring) in springs.iter().enumerate() {
        if !channels.contains_key(&spring.channel) {
            return Err(format!(
                "spring {idx} references unknown channel '{}'",
                spring.channel
            ));
        }
        if !spring_channels.insert(spring.channel.as_str()) {
            return Err(format!("duplicate spring for channel '{}'", spring.channel));
        }
        if !spring.omega.is_finite()
            || spring.omega <= 0.0
            || !(spring.omega * spring.omega).is_finite()
        {
            return Err(format!(
                "spring {idx} ('{}') omega {} must be finite and > 0",
                spring.channel, spring.omega
            ));
        }
        if !spring.zeta.is_finite()
            || spring.zeta < 0.0
            || !(2.0 * spring.zeta * spring.omega).is_finite()
        {
            return Err(format!(
                "spring {idx} ('{}') zeta {} must be finite and >= 0",
                spring.channel, spring.zeta
            ));
        }
        if spring.terms.len() > MAX_TERMS_PER_SPRING {
            return Err(format!(
                "spring {idx} ('{}') term count {} exceeds maximum {MAX_TERMS_PER_SPRING}",
                spring.channel,
                spring.terms.len()
            ));
        }
    }

    for (idx, spring) in springs.iter().enumerate() {
        for (term_idx, term) in spring.terms.iter().enumerate() {
            if !term.gain.is_finite() {
                return Err(format!(
                    "spring {idx} ('{}') term {term_idx} gain is not finite",
                    spring.channel
                ));
            }
            if term.order > 2 {
                return Err(format!(
                    "spring {idx} ('{}') term {term_idx} order {} must be 0, 1, or 2",
                    spring.channel, term.order
                ));
            }
            if term.source == WIND_SOURCE {
                continue;
            }
            if !channels.contains_key(&term.source) {
                return Err(format!(
                    "spring {idx} ('{}') term {term_idx} references unknown source '{}'",
                    spring.channel, term.source
                ));
            }
            if spring_channels.contains(term.source.as_str()) && term.order == 2 {
                return Err(format!(
                    "spring {idx} ('{}') term {term_idx} cannot use acceleration (order 2) on spring channel '{}'",
                    spring.channel, term.source
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack_vxrig(spec: &serde_json::Value, payload: &[u8]) -> Vec<u8> {
        let json = serde_json::to_vec(spec).expect("serialize spec");
        let mut out = Vec::with_capacity(HEADER_LEN + json.len() + payload.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(json.len() as u32).to_le_bytes());
        out.extend_from_slice(&json);
        out.extend_from_slice(payload);
        out
    }

    fn minimal_payload(w: u32, h: u32, owner: u16) -> Vec<u8> {
        let px = (w as usize) * (h as usize);
        let mut payload = vec![0u8; px * 6];
        for i in 0..px {
            payload[i * 4 + 3] = 255;
            let o = owner.to_le_bytes();
            payload[px * 4 + i * 2] = o[0];
            payload[px * 4 + i * 2 + 1] = o[1];
        }
        payload
    }

    fn base_spec(w: u32, h: u32, local: [u32; 4], step: u32) -> serde_json::Value {
        serde_json::json!({
            "asset": "0123456789abcdef",
            "size": [w, h],
            "local": local,
            "step": step,
            "parts": ["", "body"],
            "channels": {
                "ch0": [-1.0, 1.0],
                "spr0": [-1.0, 1.0]
            },
            "fields": [],
            "overlays": [],
            "presets": {},
            "visemes": {},
            "springs": []
        })
    }

    #[test]
    fn decode_empty_optional_sections() {
        let spec = base_spec(16, 16, [2, 2, 8, 8], 3);
        let payload = minimal_payload(16, 16, 1);
        let bytes = pack_vxrig(&spec, &payload);
        let rig = Rig::decode(&bytes).expect("minimal rig should decode");
        assert_eq!(rig.size(), [16, 16]);
        assert_eq!(rig.local(), [2, 2, 8, 8]);
        assert_eq!(rig.step(), 3);
        assert_eq!(rig.parts(), &["", "body"]);
        assert_eq!(rig.source().len(), 16 * 16 * 4);
    }

    #[test]
    fn decode_field_overlay_and_spring_valid() {
        let mut spec = base_spec(16, 16, [0, 0, 8, 8], 2);
        let mut payload = minimal_payload(16, 16, 1);
        let field_offset = payload.len();
        // 3 knots * 2x2 grid cells * 4 bytes = 48 bytes.
        payload.extend_from_slice(&[0u8; 3 * 2 * 2 * 4]);

        let ov_table_offset = payload.len();
        // 3 knots * 1x1 tile * 4 bytes: tile indices [0, 1, 0].
        payload.extend_from_slice(&0u32.to_le_bytes());
        payload.extend_from_slice(&1u32.to_le_bytes());
        payload.extend_from_slice(&0u32.to_le_bytes());

        let ov_tiles_offset = payload.len();
        // Tile 0 (all zeros) + Tile 1 (opaque white).
        payload.extend_from_slice(&[0u8; TILE_BYTES]);
        payload.extend_from_slice(&[255u8; TILE_BYTES]);

        spec["fields"] = serde_json::json!([{
            "local": true,
            "rect": [0, 0, 2, 2],
            "axes": [{ "channel": "ch0", "knots": [-1.0, 0.0, 1.0] }],
            "offset": field_offset
        }]);
        spec["overlays"] = serde_json::json!([{
            "label": "ov0",
            "rect": [0, 0, 8, 8],
            "axes": [{ "channel": "ch0", "knots": [-1.0, 0.0, 1.0] }],
            "offset": ov_table_offset,
            "tiles": ov_tiles_offset,
            "tile_count": 2
        }]);
        spec["presets"] = serde_json::json!({ "p0": { "ch0": 0.5 } });
        spec["visemes"] = serde_json::json!({ "v0": { "ch0": -0.25 } });
        spec["springs"] = serde_json::json!([{
            "channel": "spr0",
            "omega": 8.0,
            "zeta": 0.35,
            "terms": [
                { "source": "$wind", "order": 0, "absolute": false, "gain": 1.0 },
                { "source": "ch0", "order": 2, "absolute": false, "gain": -0.02 }
            ]
        }]);

        let bytes = pack_vxrig(&spec, &payload);
        Rig::decode(&bytes).expect("valid full rig should decode");
    }

    #[test]
    fn reject_invalid_magic_and_truncated_header() {
        assert!(Rig::decode(b"VXLRIG01").is_err());
        assert!(Rig::decode(b"BADMAGIC\x02\x00\x00\x00{}").is_err());
    }

    #[test]
    fn reject_bad_owner_and_parts() {
        let spec = base_spec(4, 4, [0, 0, 4, 4], 2);
        let payload = minimal_payload(4, 4, 2);
        let bytes = pack_vxrig(&spec, &payload);
        assert!(Rig::decode(&bytes).is_err());

        let mut bad_parts = base_spec(4, 4, [0, 0, 4, 4], 2);
        bad_parts["parts"] = serde_json::json!(["nonempty", "body"]);
        let ok_payload = minimal_payload(4, 4, 1);
        assert!(Rig::decode(&pack_vxrig(&bad_parts, &ok_payload)).is_err());
    }

    #[test]
    fn reject_overlay_oob_and_bad_tile_table() {
        let mut spec = base_spec(16, 16, [4, 4, 8, 8], 2);
        let mut payload = minimal_payload(16, 16, 1);
        let table_off = payload.len();
        payload.extend_from_slice(&0u32.to_le_bytes());
        payload.extend_from_slice(&5u32.to_le_bytes()); // OOB tile id
        let tiles_off = payload.len();
        payload.extend_from_slice(&[0u8; TILE_BYTES]);

        spec["channels"] = serde_json::json!({ "ch0": [0.0, 1.0] });
        spec["overlays"] = serde_json::json!([{
            "label": "ov0",
            "rect": [4, 4, 8, 8],
            "axes": [{ "channel": "ch0", "knots": [0.0, 1.0] }],
            "offset": table_off,
            "tiles": tiles_off,
            "tile_count": 1
        }]);
        assert!(Rig::decode(&pack_vxrig(&spec, &payload)).is_err());

        // Fix tile id, but move overlay outside local.
        payload[table_off + 4..table_off + 8].copy_from_slice(&0u32.to_le_bytes());
        spec["overlays"][0]["rect"] = serde_json::json!([0, 4, 8, 8]);
        assert!(Rig::decode(&pack_vxrig(&spec, &payload)).is_err());
    }

    #[test]
    fn reject_spring_accel_on_spring_channel_and_bad_preset() {
        let mut spec = base_spec(4, 4, [0, 0, 4, 4], 2);
        let payload = minimal_payload(4, 4, 1);
        spec["springs"] = serde_json::json!([{
            "channel": "spr0",
            "omega": 6.0,
            "zeta": 0.3,
            "terms": [
                { "source": "spr0", "order": 2, "absolute": false, "gain": 0.1 }
            ]
        }]);
        assert!(Rig::decode(&pack_vxrig(&spec, &payload)).is_err());

        spec["springs"] = serde_json::json!([]);
        spec["presets"] = serde_json::json!({ "p0": { "ch0": 2.0 } });
        assert!(Rig::decode(&pack_vxrig(&spec, &payload)).is_err());
    }

    #[test]
    fn reject_duplicate_part_names_and_aliased_offset_amplification() {
        let mut dup_parts = base_spec(4, 4, [0, 0, 4, 4], 2);
        dup_parts["parts"] = serde_json::json!(["", "body", "body"]);
        let ok_payload = minimal_payload(4, 4, 1);
        assert!(Rig::decode(&pack_vxrig(&dup_parts, &ok_payload)).is_err());

        // Two fields aliasing the same offset exceed the remaining payload budget.
        let mut field_spec = base_spec(8, 8, [0, 0, 8, 8], 2);
        let mut field_payload = minimal_payload(8, 8, 1);
        let field_off = field_payload.len();
        field_payload.extend_from_slice(&[0u8; 2 * 2 * 2 * 4]);
        field_spec["channels"] = serde_json::json!({ "ch0": [0.0, 1.0] });
        field_spec["fields"] = serde_json::json!([
            {
                "local": true,
                "rect": [0, 0, 2, 2],
                "axes": [{ "channel": "ch0", "knots": [0.0, 1.0] }],
                "offset": field_off
            },
            {
                "local": true,
                "rect": [0, 0, 2, 2],
                "axes": [{ "channel": "ch0", "knots": [0.0, 1.0] }],
                "offset": field_off
            }
        ]);
        assert!(Rig::decode(&pack_vxrig(&field_spec, &field_payload)).is_err());

        // Two overlays aliasing the same table and tiles exceed the remaining payload budget.
        let mut ov_spec = base_spec(8, 8, [0, 0, 8, 8], 2);
        let mut ov_payload = minimal_payload(8, 8, 1);
        let table_off = ov_payload.len();
        ov_payload.extend_from_slice(&0u32.to_le_bytes());
        ov_payload.extend_from_slice(&0u32.to_le_bytes());
        let tiles_off = ov_payload.len();
        ov_payload.extend_from_slice(&[0u8; TILE_BYTES]);
        ov_spec["channels"] = serde_json::json!({ "ch0": [0.0, 1.0] });
        ov_spec["overlays"] = serde_json::json!([
            {
                "label": "ov0",
                "rect": [0, 0, 8, 8],
                "axes": [{ "channel": "ch0", "knots": [0.0, 1.0] }],
                "offset": table_off,
                "tiles": tiles_off,
                "tile_count": 1
            },
            {
                "label": "ov1",
                "rect": [0, 0, 8, 8],
                "axes": [{ "channel": "ch0", "knots": [0.0, 1.0] }],
                "offset": table_off,
                "tiles": tiles_off,
                "tile_count": 1
            }
        ]);
        assert!(Rig::decode(&pack_vxrig(&ov_spec, &ov_payload)).is_err());
    }
}
