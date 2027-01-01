//! Bidirectional mapping between 2D [`ParticleKey`] coordinates and full-canvas
//! LiveLayer [`GridAddress::Part`] identifiers.

use super::*;
use voxlet_format::grid::GridAddress;

impl Rig {
    /// Maps a 2D pixel [`ParticleKey`] on this rig to a full-canvas LiveLayer
    /// [`GridAddress::Part`] (`id = y * width + x`).
    ///
    /// The caller must explicitly supply the target binding `rig_id` and drawing
    /// `frame` for a confirmed same-source, same-canvas LiveLayer binding. These
    /// binding identifiers are distinct from [`Rig::asset`] and are never assumed
    /// to be equal. This method does not verify external world provenance or
    /// establish automatic bindings.
    ///
    /// Rejects non-empty-check failures on `rig_id`, asset mismatches,
    /// [`Element::Surface`] keys (no 3D projection is fabricated), out-of-bounds
    /// coordinates, transparent pixels (`alpha == 0`), and unowned pixels.
    pub fn grid_address(
        &self,
        key: &ParticleKey,
        rig_id: &str,
        frame: u16,
    ) -> Result<GridAddress, String> {
        if rig_id.is_empty() {
            return Err("rig_id must not be empty".into());
        }
        if key.asset != self.asset() {
            return Err(format!(
                "particle key asset '{}' does not match rig asset '{}'",
                key.asset,
                self.asset()
            ));
        }
        match &key.element {
            Element::Pixel { x, y } => {
                let (id, part) = self.owned_pixel_part(*x, *y)?;
                Ok(GridAddress::Part {
                    rig_id: rig_id.to_string(),
                    part: part.to_string(),
                    frame,
                    id,
                })
            }
            Element::Surface { .. } => {
                Err("surface particle keys cannot be mapped to 2D canvas grid addresses".into())
            }
        }
    }

    /// Maps a full-canvas LiveLayer [`GridAddress::Part`] (`id = y * width + x`)
    /// back to a 2D pixel [`ParticleKey`] on this rig.
    ///
    /// The caller must explicitly supply the expected binding `rig_id` and
    /// drawing `frame` for a confirmed same-source, same-canvas LiveLayer
    /// binding. These binding identifiers are distinct from [`Rig::asset`] and
    /// are never assumed to be equal. This method does not verify external world
    /// provenance or establish automatic bindings.
    ///
    /// Rejects [`GridAddress::Asset`], binding (`rig_id` / `frame`) mismatches,
    /// out-of-bounds canvas IDs, transparent pixels (`alpha == 0`), unowned
    /// pixels, and part ownership mismatches.
    pub fn from_grid_address(
        &self,
        address: &GridAddress,
        rig_id: &str,
        frame: u16,
    ) -> Result<ParticleKey, String> {
        if rig_id.is_empty() {
            return Err("rig_id must not be empty".into());
        }
        let GridAddress::Part {
            rig_id: addr_rig_id,
            part,
            frame: addr_frame,
            id,
        } = address
        else {
            return Err("asset grid addresses are not supported for rig particle mapping".into());
        };
        if addr_rig_id != rig_id {
            return Err(format!(
                "grid address rig_id '{addr_rig_id}' does not match expected binding '{rig_id}'"
            ));
        }
        if *addr_frame != frame {
            return Err(format!(
                "grid address frame {addr_frame} does not match expected drawing frame {frame}"
            ));
        }
        if part.is_empty() {
            return Err("grid address part must not be empty".into());
        }
        let [width, height] = self.size();
        let total = width
            .checked_mul(height)
            .ok_or_else(|| format!("canvas size {width}x{height} overflows u32"))?;
        if width == 0 || *id >= total {
            return Err(format!(
                "grid address id {id} is out of canvas bounds ({width}x{height})"
            ));
        }
        let x = *id % width;
        let y = *id / width;
        let (_, actual_part) = self.owned_pixel_part(x, y)?;
        if actual_part != part {
            return Err(format!(
                "pixel ({x}, {y}) belongs to part '{actual_part}', not '{part}'"
            ));
        }
        Ok(ParticleKey {
            asset: self.asset().to_string(),
            element: Element::Pixel { x, y },
        })
    }

    /// Validates that `(x, y)` lies on the canvas, is non-transparent, and has a
    /// valid non-empty owning part, returning `(id, part_name)`.
    fn owned_pixel_part(&self, x: u32, y: u32) -> Result<(u32, &str), String> {
        let [width, height] = self.size();
        if x >= width || y >= height {
            return Err(format!(
                "pixel ({x}, {y}) is out of canvas bounds ({width}x{height})"
            ));
        }
        let id = y
            .checked_mul(width)
            .and_then(|row| row.checked_add(x))
            .ok_or_else(|| format!("pixel ({x}, {y}) overflows u32 canvas id"))?;
        let index = usize::try_from(id).map_err(|_| format!("canvas id {id} overflows usize"))?;
        let alpha = index
            .checked_mul(4)
            .and_then(|offset| offset.checked_add(3))
            .and_then(|alpha_offset| self.source().get(alpha_offset).copied())
            .ok_or_else(|| format!("pixel ({x}, {y}) is outside source RGBA buffer"))?;
        if alpha == 0 {
            return Err(format!("pixel ({x}, {y}) is transparent"));
        }
        let owner = self
            .owners
            .get(index)
            .copied()
            .ok_or_else(|| format!("pixel ({x}, {y}) is outside owners buffer"))?;
        if owner == 0 {
            return Err(format!("pixel ({x}, {y}) has no owning part"));
        }
        let part = self
            .parts()
            .get(usize::from(owner))
            .map(String::as_str)
            .filter(|name| !name.is_empty())
            .ok_or_else(|| format!("pixel ({x}, {y}) references invalid owner {owner}"))?;
        Ok((id, part))
    }
}
