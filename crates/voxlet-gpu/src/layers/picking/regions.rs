//! Exact hit regions for an on-demand rectangle of a presented canvas.
use super::{Batch, GpuError, Vec2, VoxletGpuRenderer, VoxletWorldBundle};
use glam::UVec2;

impl VoxletGpuRenderer {
    /// Query a half-open rectangle [left, top, right, bottom] in physical
    /// output pixels. Prefer a cursor neighbourhood for interactive use.
    /// None explicitly requests the full output. Results are normalized to
    /// the whole output, with top-left origin and exclusive right/bottom.
    pub fn live_layer_hit_regions(
        &self,
        bundle: &VoxletWorldBundle,
        frame_id: u64,
        output: [u32; 2],
        bounds: Option<[u32; 4]>,
    ) -> Result<Vec<[f32; 4]>, GpuError> {
        self.live_batch(frame_id, output)?.regions(bundle, bounds)
    }
}

impl Batch {
    fn regions(
        &self,
        bundle: &VoxletWorldBundle,
        bounds: Option<[u32; 4]>,
    ) -> Result<Vec<[f32; 4]>, GpuError> {
        let [w, h] = self.output;
        let [x0, y0, x1, y1] = bounds.unwrap_or([0, 0, w, h]);
        if x0 > x1 || y0 > y1 || x1 > w || y1 > h {
            return Err(GpuError::Inspection("invalid live layer query bounds"));
        }
        if x0 == x1 || y0 == y1 || self.quads.is_empty() {
            return Ok(Vec::new());
        }
        let size = UVec2::from_array(self.size).as_vec2();
        let step = size / UVec2::from_array(self.output).as_vec2();
        let mut layers = Vec::new();
        for (quad, src) in self.quads.iter().zip(&self.sources).rev() {
            let Some(layer) = self.sample(bundle, quad, src, size)? else {
                continue;
            };
            let lo = (layer.start / step)
                .floor()
                .as_uvec2()
                .max(UVec2::new(x0, y0));
            let hi = (layer.end / step).ceil().as_uvec2().min(UVec2::new(x1, y1));
            if lo.cmplt(hi).all() {
                layers.push((layer, lo, hi));
            }
        }
        if layers.is_empty() {
            return Ok(Vec::new());
        }

        // One row of scratch space. Reuse a rectangle only on an adjacent
        // row with exactly the same span. Never bridge even a one-pixel hole.
        let width = (x1 - x0) as usize;
        let mut row = vec![false; width];
        let mut above = vec![usize::MAX; width];
        let mut out: Vec<[f32; 4]> = Vec::new();
        for y in y0..y1 {
            row.fill(false);
            for (layer, lo, hi) in &layers {
                if y < lo.y || y >= hi.y {
                    continue;
                }
                for x in lo.x..hi.x {
                    let pixel = &mut row[(x - x0) as usize];
                    if !*pixel {
                        *pixel = layer.covers(Vec2::new(x as f32, y as f32), step);
                    }
                }
            }
            let top = y as f32 / h as f32;
            let bottom = (y + 1) as f32 / h as f32;
            let mut i = 0;
            while i < width {
                if !row[i] {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < width && row[i] {
                    i += 1;
                }
                let right = (x0 + i as u32) as f32 / w as f32;
                if let Some(rect) = out
                    .get_mut(above[start])
                    .filter(|r| r[2] == right && r[3] == top)
                {
                    rect[3] = bottom;
                } else {
                    above[start] = out.len();
                    out.push([(x0 + start as u32) as f32 / w as f32, top, right, bottom]);
                }
            }
        }
        Ok(out)
    }
}
