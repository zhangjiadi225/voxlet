use super::*;

impl Actor {
    /// Validate and apply an absolute set of control values.
    ///
    /// Omitted channels reset to `0.0`. Unknown channels, non-finite values, or
    /// out-of-range values are rejected before mutating any actor state.
    pub fn pose(&mut self, controls: &Values) -> Result<(), String> {
        let channels = &self.rig.spec.channels;
        for (name, &value) in controls {
            let Some(&[min, max]) = channels.get(name) else {
                return Err(format!("unknown control channel `{name}`"));
            };
            if !value.is_finite() {
                return Err(format!("non-finite value for control channel `{name}`"));
            }
            if !(min..=max).contains(&value) {
                return Err(format!(
                    "control channel `{name}` value {value} out of range [{min}, {max}]"
                ));
            }
        }

        // Write dense absolute controls in place; re-evaluate only when values change.
        let mut changed = false;
        for (name, slot) in &mut self.controls {
            let raw = controls.get(name).copied().unwrap_or(0.0);
            let next = if raw == 0.0 { 0.0 } else { raw };
            if *slot != next {
                *slot = next;
                changed = true;
            }
        }
        if changed {
            evaluate(self);
        }
        Ok(())
    }
}

/// Rebuild outer/inner displacement grids and ink overlays from dense `actor.controls`.
pub(super) fn evaluate(actor: &mut Actor) {
    let spec = &actor.rig.spec;
    let outer_w = grid_size(spec.size, spec.step)[0] as usize;
    let inner_w = grid_size([spec.local[2], spec.local[3]], spec.step)[0] as usize;

    // Always evaluate relative to rest pose so displacements never accumulate.
    actor.outer.fill([0.0, 0.0]);
    actor.inner.fill([0.0, 0.0]);

    let payload = &actor.rig.payload;
    for field in &spec.fields {
        let [ix, iy, nx, ny] = field.rect.map(|v| v as usize);
        let (grid, grid_w) = if field.local {
            (&mut actor.inner, inner_w)
        } else {
            (&mut actor.outer, outer_w)
        };
        let row_bytes = nx * 4;
        let sample_bytes = ny * row_bytes;

        for (sample_idx, weight) in weights::corners(&field.axes, &actor.controls) {
            let start = field.offset + sample_idx * sample_bytes;
            let sample = &payload[start..start + sample_bytes];
            let scale = weight * (1.0 / 256.0);
            for (row_idx, src_row) in sample.chunks_exact(row_bytes).enumerate() {
                let dst_start = (iy + row_idx) * grid_w + ix;
                for (dst, src) in grid[dst_start..dst_start + nx]
                    .iter_mut()
                    .zip(src_row.as_chunks::<4>().0.iter())
                {
                    dst[0] += f32::from(i16::from_le_bytes([src[0], src[1]])) * scale;
                    dst[1] += f32::from(i16::from_le_bytes([src[2], src[3]])) * scale;
                }
            }
        }
    }

    ink::compose(actor);
}
