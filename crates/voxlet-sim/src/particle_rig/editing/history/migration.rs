//! Ownership- and layout-checked migration validation for [`History`] across recompiled rigs.

use std::collections::{BTreeMap, BTreeSet};

use super::super::{check_key, Scope};
use super::History;
use crate::particle_rig::{Element, ParticleKey, Rig};

const ASSET_DIGEST_LEN: usize = 64;

impl History {
    /// Validates migrating this history (baseline, commits, redo) and optional `selection`
    /// from `old` to `new` using the same 64-char ASCII hex `asset`, canvas size, `channels`,
    /// and ordered `springs`. Ownership is matched by part name on non-transparent pixels.
    pub fn validate_migration(
        &self,
        old: &Rig,
        new: &Rig,
        selection: Option<&ParticleKey>,
    ) -> Result<(), String> {
        self.validate(old)
            .map_err(|err| format!("history invalid for old rig: {err}"))?;
        let selection_xy = selection
            .map(|key| check_key(old, key))
            .transpose()
            .map_err(|err| format!("selection invalid for old rig: {err}"))?;

        validate_rig_compatibility(old, new)?;

        self.validate(new)
            .map_err(|err| format!("history invalid for new rig: {err}"))?;
        if let Some(key) = selection {
            check_key(new, key).map_err(|err| format!("selection invalid for new rig: {err}"))?;
        }

        let [width, height] = old.size();
        let w = width as usize;
        let check_anchor = |x: u32, y: u32| {
            let idx = (y as usize) * w + (x as usize);
            let (old_part, new_part) = (part_at(old, idx), part_at(new, idx));
            if old_part != new_part {
                Err(conflict(x, y, old_part, new_part))
            } else {
                Ok(old_part)
            }
        };

        if let Some([x, y]) = selection_xy {
            check_anchor(x, y).map_err(|err| format!("selection {err}"))?;
        }

        let mut part_scopes: BTreeSet<&str> = BTreeSet::new();
        let mut brushes: BTreeMap<(u32, u32), (&str, f32)> = BTreeMap::new();
        for layer in self.base.iter().chain(&self.commits).flatten() {
            let Element::Pixel { x, y } = layer.key.element else {
                continue;
            };
            let part = check_anchor(x, y)?;
            match layer.color.as_ref().map(|c| c.scope) {
                Some(Scope::Part) => {
                    part_scopes.insert(part);
                }
                Some(Scope::Brush) => {
                    brushes
                        .entry((y, x))
                        .and_modify(|(_, max_r)| *max_r = max_r.max(layer.radius))
                        .or_insert((part, layer.radius));
                }
                None | Some(Scope::Point) => {}
            }
        }

        if !part_scopes.is_empty() {
            check_region(old, new, [0, 0, width - 1, height - 1], None, |p| {
                !p.is_empty() && part_scopes.contains(p)
            })?;
        }

        let max_dim = width.max(height) as f32;
        for (&(cy, cx), &(part, radius)) in &brushes {
            if part_scopes.contains(part) {
                continue;
            }
            let r_ceil = radius.ceil().min(max_dim) as u32;
            let bounds = [
                cx.saturating_sub(r_ceil),
                cy.saturating_sub(r_ceil),
                cx.saturating_add(r_ceil).min(width - 1),
                cy.saturating_add(r_ceil).min(height - 1),
            ];
            check_region(old, new, bounds, Some((cx, cy, radius)), |p| p == part)?;
        }

        Ok(())
    }
}

fn validate_rig_compatibility(old: &Rig, new: &Rig) -> Result<(), String> {
    let (old_asset, new_asset) = (old.asset(), new.asset());
    if old_asset != new_asset {
        return Err(format!(
            "rig asset mismatch: old '{old_asset}', new '{new_asset}'"
        ));
    }
    if old_asset.len() != ASSET_DIGEST_LEN || !old_asset.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "rig asset '{old_asset}' must be a 64-character ASCII hex digest"
        ));
    }
    let (os, ns) = (old.size(), new.size());
    if os != ns {
        return Err(format!(
            "rig size mismatch: old {}x{}, new {}x{}",
            os[0], os[1], ns[0], ns[1]
        ));
    }
    if old.channels() != new.channels() {
        return Err("rig channels layout is incompatible for migration".to_string());
    }
    if old.spec.springs != new.spec.springs {
        return Err("rig springs layout is incompatible for migration".to_string());
    }
    Ok(())
}

fn check_region(
    old: &Rig,
    new: &Rig,
    [min_x, min_y, max_x, max_y]: [u32; 4],
    circle: Option<(u32, u32, f32)>,
    affected: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let w = old.size()[0] as usize;
    let circle = circle.map(|(cx, cy, r)| (cx as f32, cy as f32, r * r));

    for y in min_y..=max_y {
        let row_circle = circle.map(|(cx, cy, r_sq)| {
            let dy = y as f32 - cy;
            (cx, r_sq, dy * dy)
        });
        if row_circle.is_some_and(|(_, r_sq, dy_sq)| dy_sq >= r_sq) {
            continue;
        }
        let row = (y as usize) * w;
        for x in min_x..=max_x {
            if row_circle.is_some_and(|(cx, r_sq, dy_sq)| {
                let dx = x as f32 - cx;
                dx * dx + dy_sq >= r_sq
            }) {
                continue;
            }
            let idx = row + (x as usize);
            let (old_part, new_part) = (part_at(old, idx), part_at(new, idx));
            if old_part != new_part && (affected(old_part) || affected(new_part)) {
                return Err(conflict(x, y, old_part, new_part));
            }
        }
    }
    Ok(())
}

fn part_at(rig: &Rig, idx: usize) -> &str {
    if rig.rgba[idx * 4 + 3] == 0 {
        ""
    } else {
        rig.parts()[usize::from(rig.owners[idx])].as_str()
    }
}

fn conflict(x: u32, y: u32, old_part: &str, new_part: &str) -> String {
    fn label(p: &str) -> &str {
        if p.is_empty() {
            "<none>"
        } else {
            p
        }
    }
    format!(
        "ownership conflict at pixel ({x}, {y}): old part '{}' changed to '{}'",
        label(old_part),
        label(new_part)
    )
}
