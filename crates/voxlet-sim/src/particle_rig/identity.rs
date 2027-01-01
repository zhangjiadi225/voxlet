//! Particle identity lookup, forward projection, occlusion detection, and live color editing.

use super::*;

const WEIGHT_EPS: f32 = 1e-6;
const OCCLUSION_ALPHA_THRESHOLD: f32 = 0.5;
const OPAQUE_ALPHA_THRESHOLD: f32 = 1.0 - 1e-6;
const NEWTON_MAX_ITERS: usize = 16;
const NEWTON_TOL: f32 = 1e-4;
const JACOBIAN_STEP: f32 = 0.25;
const NEWTON_MAX_STEP: f32 = 64.0;
const VISIBLE_RESIDUAL_LIMIT: f32 = 1.5;

/// Weighted physical contribution of a single source particle to a rendered screen pixel.
///
/// `weight` is the normalized physical contribution in `(0, 1]` after bilinear resampling
/// and attenuation by `(1 - overlay_alpha)` when a semi-transparent overlay is present.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Contribution {
    pub key: ParticleKey,
    pub part: String,
    pub weight: f32,
}

/// Reverse-lookup result for a screen pixel in native canvas coordinates.
///
/// `sources` records the physical contributing source particles sorted by descending
/// `weight` (retaining attenuated underlying weights under semi-transparent overlays, and
/// empty when the pixel is transparent or covered by a fully opaque overlay).
/// `overlay` reports the dominant overlay label when weighted overlay coverage reaches the
/// occlusion threshold; by editing convention, any pixel with `overlay.is_some()` is not
/// pickable for selecting underlying source particles even when `sources` is non-empty.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Hit {
    pub rgba: [u8; 4],
    pub sources: Vec<Contribution>,
    pub overlay: Option<String>,
}

/// Forward-projection result mapping a source particle onto the screen.
///
/// `xy` is the continuous sub-pixel screen position obtained by inverting the warp.
/// `sample_xy` is the nearest integer screen pixel with non-zero rendered alpha and
/// `overlay.is_none()` that receives a positive contribution from the projected key
/// (verified via `Actor::locate`), ensuring candidate screen samples match editable
/// pickability. It is `None` when the particle is transparent, occluded, out of bounds,
/// or has no unoccluded contributing screen pixel in the local neighborhood.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Projection {
    /// Continuous sub-pixel screen coordinates in native canvas space.
    pub xy: [f32; 2],
    /// Nearest unoccluded (`overlay.is_none()`) integer screen pixel where `locate` confirms a
    /// positive contribution from the key.
    pub sample_xy: Option<[u32; 2]>,
    pub part: String,
    pub visible: bool,
    pub occluded_by: Option<String>,
    pub residual: f32,
}

impl Actor {
    /// Locate the contributing source particles and dominant overlay for a screen pixel.
    pub fn locate(&self, xy: [u32; 2]) -> Result<Hit, String> {
        let rgba = self.sample(xy)?;
        if rgba[3] == 0 {
            return Ok(Hit {
                rgba,
                sources: Vec::new(),
                overlay: None,
            });
        }

        let size = self.rig.size();
        let w = size[0] as usize;
        let d_outer = self.outer_at([xy[0] as f32, xy[1] as f32]);
        if !d_outer[0].is_finite() || !d_outer[1].is_finite() {
            return Ok(Hit {
                rgba,
                sources: Vec::new(),
                overlay: None,
            });
        }

        // Screen coordinates -> intermediate surface coordinates.
        let q_pos = [
            xy[0] as f64 + d_outer[0] as f64,
            xy[1] as f64 + d_outer[1] as f64,
        ];
        let (outer_taps, outer_len) = bilinear_taps(q_pos, size);

        let mut total_alpha = 0.0f32;
        let mut overlay_alpha_acc = 0.0f32;
        let mut label_weights: Vec<(u16, f32)> = Vec::new();
        let mut source_weights: Vec<((u32, u32), f32)> = Vec::new();

        for &(qx, qy, w_outer) in &outer_taps[..outer_len] {
            let d_inner = self.inner_at([qx as f32, qy as f32]);
            if !d_inner[0].is_finite() || !d_inner[1].is_finite() {
                continue;
            }

            // Intermediate surface coordinates -> original source coordinates.
            let s_pos = [qx as f64 + d_inner[0] as f64, qy as f64 + d_inner[1] as f64];
            let (inner_taps, inner_len) = bilinear_taps(s_pos, size);

            let mut q_alpha_255 = 0.0f32;
            for &(sx, sy, w_inner) in &inner_taps[..inner_len] {
                let src_idx = ((sy as usize) * w + (sx as usize)) * 4;
                let src_a = self.rgba.get(src_idx + 3).copied().unwrap_or(0) as f32;
                q_alpha_255 += w_inner * src_a;
            }
            if q_alpha_255.round_ties_even() <= 0.0 {
                continue;
            }

            let q_alpha = q_alpha_255 / 255.0;
            let q_weight = w_outer * q_alpha;
            total_alpha += q_weight;

            let (ink_a, label_id) = self.ink_and_label_at(qx, qy);
            let ink_contrib = q_weight * ink_a;
            overlay_alpha_acc += ink_contrib;
            if label_id != 0 && ink_contrib > 0.0 {
                add_label_weight(&mut label_weights, label_id, ink_contrib);
            }

            // Overlay alpha attenuates underlying source contribution; opaque synthetic hides all sources.
            let src_pass = (1.0 - ink_a).max(0.0);
            if src_pass <= WEIGHT_EPS {
                continue;
            }

            for &(sx, sy, w_inner) in &inner_taps[..inner_len] {
                let src_idx = ((sy as usize) * w + (sx as usize)) * 4;
                let src_a = self.rgba.get(src_idx + 3).copied().unwrap_or(0) as f32 / 255.0;
                let contrib = w_outer * src_pass * w_inner * src_a;
                if contrib > 0.0 {
                    add_source_weight(&mut source_weights, (sx, sy), contrib);
                }
            }
        }

        if total_alpha <= 0.0 {
            return Ok(Hit {
                rgba,
                sources: Vec::new(),
                overlay: None,
            });
        }

        let asset = self.rig.asset();
        let mut sources: Vec<Contribution> = source_weights
            .into_iter()
            .filter_map(|((sx, sy), raw_w)| {
                let weight = raw_w / total_alpha;
                if weight <= WEIGHT_EPS {
                    return None;
                }
                Some(Contribution {
                    key: ParticleKey {
                        asset: asset.to_string(),
                        element: Element::Pixel { x: sx, y: sy },
                    },
                    part: self.part_at(sx, sy),
                    weight,
                })
            })
            .collect();

        sources.sort_by(|a, b| {
            b.weight
                .total_cmp(&a.weight)
                .then_with(|| match (&a.key.element, &b.key.element) {
                    (Element::Pixel { x: ax, y: ay }, Element::Pixel { x: bx, y: by }) => {
                        ay.cmp(by).then_with(|| ax.cmp(bx))
                    }
                    _ => std::cmp::Ordering::Equal,
                })
        });

        let overlay = if overlay_alpha_acc / total_alpha + WEIGHT_EPS >= OCCLUSION_ALPHA_THRESHOLD {
            pick_dominant_label(&label_weights).and_then(|id| self.overlay_name(id))
        } else {
            None
        };

        Ok(Hit {
            rgba,
            sources,
            overlay,
        })
    }

    /// Forward-project a source particle through inner and outer warps onto screen coordinates.
    pub fn project(&self, key: &ParticleKey) -> Result<Projection, String> {
        let (x, y) = self.resolve_pixel_key(key)?;
        let size = self.rig.size();
        let part = self.part_at(x, y);
        let src_idx = ((y as usize) * (size[0] as usize) + (x as usize)) * 4;
        let src_alpha = self.rgba.get(src_idx + 3).copied().unwrap_or(0);

        let s_target = [x as f32, y as f32];

        // Stage 1: invert inner warp from original source coordinates to intermediate surface coordinates.
        let (q_est, _) = invert_displacement(s_target, s_target, |q| self.inner_at(q));

        // Stage 2: invert outer warp from intermediate surface coordinates to screen coordinates.
        let (mut p, _) = invert_displacement(q_est, q_est, |cand| self.outer_at(cand));

        let eval_end_to_end = |cand: [f32; 2]| -> ([f32; 2], f32) {
            let d_out = self.outer_at(cand);
            let q = [cand[0] + d_out[0], cand[1] + d_out[1]];
            let d_in = self.inner_at(q);
            let s = [q[0] + d_in[0], q[1] + d_in[1]];
            let res = (s[0] - s_target[0]).hypot(s[1] - s_target[1]);
            (q, res)
        };

        let (mut q_actual, mut residual) = eval_end_to_end(p);

        // Refine directly on the composed warp when staged inversion leaves residual error.
        if residual > NEWTON_TOL {
            let (p_refined, _) = invert_displacement(s_target, p, |cand| {
                let d_out = self.outer_at(cand);
                let q = [cand[0] + d_out[0], cand[1] + d_out[1]];
                let d_in = self.inner_at(q);
                [d_out[0] + d_in[0], d_out[1] + d_in[1]]
            });
            let (q_refined, res_refined) = eval_end_to_end(p_refined);
            if res_refined < residual {
                p = p_refined;
                q_actual = q_refined;
                residual = res_refined;
            }
        }

        if src_alpha == 0 {
            return Ok(Projection {
                xy: p,
                sample_xy: None,
                part,
                visible: false,
                occluded_by: None,
                residual,
            });
        }

        // Overlays live on the intermediate surface, so occlusion is evaluated at q_actual.
        let (ink_a, occluded_by) = self.occlusion_at_intermediate(q_actual);
        let in_screen = in_canvas_bounds(p, size);
        let in_intermediate = in_canvas_bounds(q_actual, size);
        let base_visible = in_screen
            && in_intermediate
            && residual.is_finite()
            && residual <= VISIBLE_RESIDUAL_LIMIT
            && occluded_by.is_none()
            && ink_a < OPAQUE_ALPHA_THRESHOLD;

        let sample_xy = if base_visible {
            self.find_sample_xy(p, key)
        } else {
            None
        };
        let visible = base_visible && sample_xy.is_some();

        Ok(Projection {
            xy: p,
            sample_xy,
            part,
            visible,
            occluded_by,
            residual,
        })
    }

    /// Edit RGB color of a single source pixel on this actor without altering alpha.
    pub fn paint(&mut self, key: &ParticleKey, rgb: [u8; 3]) -> Result<(), String> {
        let (x, y) = self.resolve_pixel_key(key)?;
        let [w, _] = self.rig.size();
        let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
        if idx + 3 >= self.rgba.len() {
            return Err(format!("pixel ({x}, {y}) out of actor RGBA buffer bounds"));
        }
        self.rgba[idx] = rgb[0];
        self.rgba[idx + 1] = rgb[1];
        self.rgba[idx + 2] = rgb[2];
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    fn find_sample_xy(&self, p: [f32; 2], key: &ParticleKey) -> Option<[u32; 2]> {
        let size = self.rig.size();
        if !in_canvas_bounds(p, size) {
            return None;
        }
        let w = size[0] as i64;
        let h = size[1] as i64;
        let rx = p[0].round() as i64;
        let ry = p[1].round() as i64;

        let probe = |cx: i64, cy: i64| -> Option<f32> {
            if cx < 0 || cx >= w || cy < 0 || cy >= h {
                return None;
            }
            let hit = self.locate([cx as u32, cy as u32]).ok()?;
            if hit.rgba[3] == 0 || hit.overlay.is_some() {
                return None;
            }
            hit.sources.iter().find(|c| c.key == *key).map(|c| c.weight)
        };

        if probe(rx, ry).is_some() {
            return Some([rx as u32, ry as u32]);
        }

        let px = p[0] as f64;
        let py = p[1] as f64;
        let mut best: Option<(f64, f32, u32, u32)> = None;

        for dy in -1i64..=1 {
            for dx in -1i64..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let cx = rx + dx;
                let cy = ry + dy;
                let Some(weight) = probe(cx, cy) else {
                    continue;
                };
                let dist2 = (cx as f64 - px).powi(2) + (cy as f64 - py).powi(2);
                let x = cx as u32;
                let y = cy as u32;
                let is_better = match best {
                    None => true,
                    Some((best_dist2, best_weight, best_y, best_x)) => dist2
                        .total_cmp(&best_dist2)
                        .then_with(|| best_weight.total_cmp(&weight))
                        .then_with(|| y.cmp(&best_y))
                        .then_with(|| x.cmp(&best_x))
                        .is_lt(),
                };
                if is_better {
                    best = Some((dist2, weight, y, x));
                }
            }
        }

        best.map(|(_, _, y, x)| [x, y])
    }

    fn resolve_pixel_key(&self, key: &ParticleKey) -> Result<(u32, u32), String> {
        let (x, y) = match &key.element {
            Element::Pixel { x, y } => (*x, *y),
            Element::Surface { patch, point_id } => {
                return Err(format!(
                    "unsupported element kind 'surface' (patch='{patch}', point_id='{point_id}') for 2D particle rig"
                ));
            }
        };
        if key.asset != self.rig.asset() {
            return Err(format!(
                "asset mismatch: expected '{}', got '{}'",
                self.rig.asset(),
                key.asset
            ));
        }
        let [w, h] = self.rig.size();
        if x >= w || y >= h {
            return Err(format!("pixel ({x}, {y}) out of bounds for canvas {w}x{h}"));
        }
        Ok((x, y))
    }

    fn part_at(&self, x: u32, y: u32) -> String {
        let [w, _] = self.rig.size();
        let idx = (y as usize) * (w as usize) + (x as usize);
        let owner = self.rig.owners.get(idx).copied().unwrap_or(0) as usize;
        self.rig.parts().get(owner).cloned().unwrap_or_default()
    }

    fn overlay_name(&self, label_id: u16) -> Option<String> {
        if label_id == 0 {
            return None;
        }
        self.rig
            .spec
            .overlays
            .get((label_id - 1) as usize)
            .map(|o| o.label.clone())
    }

    fn ink_and_label_at(&self, x: u32, y: u32) -> (f32, u16) {
        let [lx, ly, lw, lh] = self.rig.local();
        if x < lx || x >= lx.saturating_add(lw) || y < ly || y >= ly.saturating_add(lh) {
            return (0.0, 0);
        }
        let li = ((y - ly) as usize) * (lw as usize) + ((x - lx) as usize);
        let ink_a = self.ink.get(li).map_or(0.0, |v| v[3].clamp(0.0, 1.0));
        let local_len = (lw as usize).saturating_mul(lh as usize);
        let label = if self.labels.len() == local_len {
            self.labels.get(li).copied().unwrap_or(0)
        } else {
            let [w, _] = self.rig.size();
            let gi = (y as usize) * (w as usize) + (x as usize);
            self.labels.get(gi).copied().unwrap_or(0)
        };
        (ink_a, label)
    }

    fn occlusion_at_intermediate(&self, q: [f32; 2]) -> (f32, Option<String>) {
        if !q[0].is_finite() || !q[1].is_finite() {
            return (0.0, None);
        }
        let size = self.rig.size();
        let (taps, len) = bilinear_taps([q[0] as f64, q[1] as f64], size);
        let mut total_w = 0.0f32;
        let mut ink_a_acc = 0.0f32;
        let mut label_weights: Vec<(u16, f32)> = Vec::new();

        for &(qx, qy, w) in &taps[..len] {
            total_w += w;
            let (ink_a, label_id) = self.ink_and_label_at(qx, qy);
            let contrib = w * ink_a;
            ink_a_acc += contrib;
            if label_id != 0 && contrib > 0.0 {
                add_label_weight(&mut label_weights, label_id, contrib);
            }
        }

        if total_w <= 0.0 {
            return (0.0, None);
        }

        let ink_a = (ink_a_acc / total_w).clamp(0.0, 1.0);
        let occluded_by = if ink_a + WEIGHT_EPS >= OCCLUSION_ALPHA_THRESHOLD {
            pick_dominant_label(&label_weights).and_then(|id| self.overlay_name(id))
        } else {
            None
        };
        (ink_a, occluded_by)
    }
}

fn in_canvas_bounds(p: [f32; 2], size: [u32; 2]) -> bool {
    if size[0] == 0 || size[1] == 0 || !p[0].is_finite() || !p[1].is_finite() {
        return false;
    }
    p[0] >= -0.5 && p[0] <= (size[0] as f32 - 0.5) && p[1] >= -0.5 && p[1] <= (size[1] as f32 - 0.5)
}

fn bilinear_taps(pos: [f64; 2], size: [u32; 2]) -> ([(u32, u32, f32); 4], usize) {
    let mut out = [(0u32, 0u32, 0.0f32); 4];
    if size[0] == 0 || size[1] == 0 || !pos[0].is_finite() || !pos[1].is_finite() {
        return (out, 0);
    }
    let x0 = pos[0].floor() as i64;
    let y0 = pos[1].floor() as i64;
    let fx = (pos[0] - x0 as f64) as f32;
    let fy = (pos[1] - y0 as f64) as f32;
    let omx = 1.0 - fx;
    let omy = 1.0 - fy;
    let w = size[0] as i64;
    let h = size[1] as i64;

    let candidates = [
        (x0, y0, omx * omy),
        (x0 + 1, y0, fx * omy),
        (x0, y0 + 1, omx * fy),
        (x0 + 1, y0 + 1, fx * fy),
    ];

    let mut count = 0usize;
    for (ix, iy, weight) in candidates {
        if weight > 0.0 && ix >= 0 && ix < w && iy >= 0 && iy < h {
            out[count] = (ix as u32, iy as u32, weight);
            count += 1;
        }
    }
    (out, count)
}

fn add_source_weight(acc: &mut Vec<((u32, u32), f32)>, coord: (u32, u32), weight: f32) {
    if let Some((_, existing)) = acc.iter_mut().find(|(c, _)| *c == coord) {
        *existing += weight;
    } else {
        acc.push((coord, weight));
    }
}

fn add_label_weight(acc: &mut Vec<(u16, f32)>, label_id: u16, weight: f32) {
    if let Some((_, existing)) = acc.iter_mut().find(|(id, _)| *id == label_id) {
        *existing += weight;
    } else {
        acc.push((label_id, weight));
    }
}

fn pick_dominant_label(weights: &[(u16, f32)]) -> Option<u16> {
    weights
        .iter()
        .copied()
        .max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)))
        .map(|(id, _)| id)
}

/// Bounded damped Newton-Raphson solver with central-difference numerical Jacobian
/// for inverting `M(u) = u + disp(u) = target`.
fn invert_displacement<F>(target: [f32; 2], initial: [f32; 2], disp: F) -> ([f32; 2], f32)
where
    F: Fn([f32; 2]) -> [f32; 2],
{
    let eval = |u: [f32; 2]| -> Option<[f32; 2]> {
        let d = disp(u);
        if d[0].is_finite() && d[1].is_finite() {
            Some([u[0] + d[0], u[1] + d[1]])
        } else {
            None
        }
    };

    let residual_of = |u: [f32; 2]| -> Option<([f32; 2], f32)> {
        let m = eval(u)?;
        let r = [m[0] - target[0], m[1] - target[1]];
        Some((r, r[0].hypot(r[1])))
    };

    let mut u = initial;
    let Some((mut r, mut err)) = residual_of(u) else {
        return (u, f32::INFINITY);
    };
    let mut best_u = u;
    let mut best_err = err;
    if best_err <= NEWTON_TOL {
        return (best_u, best_err);
    }

    // Try one fixed-point initialization step and adopt it if closer.
    let fp = [u[0] - r[0], u[1] - r[1]];
    if let Some((fp_r, fp_err)) = residual_of(fp) {
        if fp_err < err {
            u = fp;
            r = fp_r;
            err = fp_err;
            best_u = u;
            best_err = err;
            if best_err <= NEWTON_TOL {
                return (best_u, best_err);
            }
        }
    }

    let h = JACOBIAN_STEP;
    let inv_2h = 0.5 / h;

    for _ in 0..NEWTON_MAX_ITERS {
        if err <= NEWTON_TOL {
            break;
        }

        let (mut dx, mut dy) = match (
            eval([u[0] + h, u[1]]),
            eval([u[0] - h, u[1]]),
            eval([u[0], u[1] + h]),
            eval([u[0], u[1] - h]),
        ) {
            (Some(mx_p), Some(mx_m), Some(my_p), Some(my_m)) => {
                let j00 = (mx_p[0] - mx_m[0]) * inv_2h;
                let j10 = (mx_p[1] - mx_m[1]) * inv_2h;
                let j01 = (my_p[0] - my_m[0]) * inv_2h;
                let j11 = (my_p[1] - my_m[1]) * inv_2h;
                let det = j00 * j11 - j01 * j10;
                if det.abs() > 1e-6 && det.is_finite() {
                    (
                        -(j11 * r[0] - j01 * r[1]) / det,
                        -(-j10 * r[0] + j00 * r[1]) / det,
                    )
                } else {
                    (-r[0], -r[1])
                }
            }
            _ => (-r[0], -r[1]),
        };

        if !dx.is_finite() || !dy.is_finite() {
            break;
        }
        let step_len = dx.hypot(dy);
        if step_len > NEWTON_MAX_STEP {
            let scale = NEWTON_MAX_STEP / step_len;
            dx *= scale;
            dy *= scale;
        }

        let mut improved = false;
        for alpha in [1.0f32, 0.5, 0.25, 0.125] {
            let cand = [u[0] + alpha * dx, u[1] + alpha * dy];
            if let Some((cand_r, cand_err)) = residual_of(cand) {
                if cand_err < err {
                    u = cand;
                    r = cand_r;
                    err = cand_err;
                    if err < best_err {
                        best_u = u;
                        best_err = err;
                    }
                    improved = true;
                    break;
                }
            }
        }
        if !improved {
            break;
        }
    }

    (best_u, best_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newton_inverts_nonlinear_displacement() {
        let disp = |u: [f32; 2]| -> [f32; 2] {
            [
                3.5 + 0.12 * u[0] + 0.8 * (u[1] * 0.05).sin(),
                -2.0 + 0.08 * u[1] - 0.6 * (u[0] * 0.04).cos(),
            ]
        };
        let target = [42.25, 19.75];
        let (sol, res) = invert_displacement(target, target, disp);
        assert!(res < 1e-4, "expected tight residual, got {res}");
        let d = disp(sol);
        assert!((sol[0] + d[0] - target[0]).abs() < 1e-4);
        assert!((sol[1] + d[1] - target[1]).abs() < 1e-4);
    }

    #[test]
    fn bilinear_taps_preserve_exact_integer_and_clip_bounds() {
        let (taps, len) = bilinear_taps([3.0, 4.0], [8, 8]);
        assert_eq!(len, 1);
        assert_eq!(taps[0], (3, 4, 1.0));

        let (edge_taps, edge_len) = bilinear_taps([-0.25, 2.5], [8, 8]);
        assert_eq!(edge_len, 2);
        assert_eq!(edge_taps[0], (0, 2, 0.375));
        assert_eq!(edge_taps[1], (0, 3, 0.375));
    }
}
