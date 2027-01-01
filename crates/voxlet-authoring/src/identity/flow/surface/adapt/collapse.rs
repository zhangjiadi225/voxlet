//! Deterministic shortest-first edge collapse planning for adaptive surface topology.
//! Selects disjoint `(keep, remove)` pairs that preserve connectivity, seams and outlines.
use super::{Graph, Workspace};
use crate::shape_math::charge_edit_bytes;
use glam::DVec3;
use std::f64::consts::{PI, TAU};
use voxlet_compiler::pipelines::surface::Material;
use voxlet_format::VoxletLimits;

const COLLAPSE_RATIO: f64 = 0.55;
const MAX_KEEP_SPAN_RATIO: f64 = 1.5;
const MIN_COLLAPSE_NORMAL_DOT: f64 = 0.90;
const MIN_SEAM_NORMAL_DOT: f64 = 0.90;
const MIN_KEEP_RADIUS_RATIO: f64 = 0.5;
const MAX_NORMAL_STEP_RATIO: f64 = 0.25;
const OUTLINE_GAP_TOL: f64 = 0.02;
const STRICT_INTERIOR_MARGIN: f64 = 0.15;
const MIN_OPPOSING_DOT: f64 = 0.70;
const TIE_EPS: f64 = 1e-6;
const MIN_TANGENT_LEN_SQ: f64 = 1e-18;

#[derive(Clone, Copy)]
struct VertexInfo {
    pos: DVec3,
    normal: DVec3,
    radius: f64,
    material: Material,
}

#[derive(Clone, Copy)]
struct Candidate {
    dist: f64,
    a: usize,
    b: usize,
}

#[derive(Clone, Copy)]
struct CollapseEval {
    max_gap: f64,
    keep_radius: f64,
    max_keep_span: f64,
}

/// Plan one pass of disjoint `(keep, remove)` collapses for very short supported edges.
/// Keeps the original keeper coordinates and avoids reserved vertices, tears, seams and outlines.
pub(super) fn plan(
    work: &Workspace,
    graph: &Graph,
    spacing: f64,
    budget: &mut usize,
) -> Result<Vec<(String, String)>, String> {
    if !spacing.is_finite() || spacing <= 0.0 {
        return Err("surface adapt spacing must be positive and finite".into());
    }
    let max_len = COLLAPSE_RATIO * spacing;
    if !max_len.is_finite() || max_len <= 0.0 {
        return Err("surface adapt collapse threshold must be positive and finite".into());
    }
    let count = graph.ids.len();
    if graph.neighbors.len() != count
        || graph.weights.len() != count
        || graph.pinned.len() != count
        || graph.core.len() != count
    {
        return Err("inconsistent surface adapt graph".into());
    }

    let mut planner = Planner::new(work, graph, spacing, budget)?;
    let candidates = planner.collect_candidates(max_len)?;
    planner.select_pairs(&candidates)
}

struct Planner<'a> {
    work: &'a Workspace,
    graph: &'a Graph,
    spacing: f64,
    cache: Vec<Option<VertexInfo>>,
    angles: Vec<f64>,
    budget: &'a mut usize,
    memory_left: usize,
}

impl<'a> Planner<'a> {
    fn new(
        work: &'a Workspace,
        graph: &'a Graph,
        spacing: f64,
        budget: &'a mut usize,
    ) -> Result<Self, String> {
        let count = graph.ids.len();
        let limits = VoxletLimits::default();
        if count > limits.max_surfel_points_per_asset {
            return Err("surface adapt exceeds particle budget".into());
        }
        let mut memory_left = limits.max_uncompressed_bytes;
        charge_edit_bytes(
            &mut memory_left,
            count.saturating_mul(std::mem::size_of::<Option<VertexInfo>>()),
        )?;
        Ok(Self {
            work,
            graph,
            spacing,
            cache: vec![None; count],
            angles: Vec::new(),
            budget,
            memory_left,
        })
    }

    fn spend_budget(&mut self) -> Result<(), String> {
        *self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("surface adapt collapse budget exceeded")?;
        Ok(())
    }

    fn vertex_info(&mut self, idx: usize) -> Result<VertexInfo, String> {
        if let Some(info) = self.cache[idx] {
            return Ok(info);
        }
        let id = &self.graph.ids[idx];
        let (point, visible, material) = self.work.patch.point(id)?;
        if !visible {
            return Err("erased point in surface adapt graph".into());
        }
        let pos = dvec3(point.pos)?;
        let normal = dvec3(point.normal)?
            .try_normalize()
            .ok_or_else(|| format!("{id}: invalid surface normal"))?;
        let radius = f64::from(point.radius);
        if !radius.is_finite() || radius <= 0.0 {
            return Err(format!("{id}: expected positive finite point radius"));
        }
        let info = VertexInfo {
            pos,
            normal,
            radius,
            material,
        };
        self.cache[idx] = Some(info);
        Ok(info)
    }

    fn is_active_unpinned(&self, idx: usize) -> Result<bool, String> {
        let w = self.graph.weights[idx];
        if !w.is_finite() || w < 0.0 {
            return Err("non-finite surface adapt weight".into());
        }
        Ok(w > 0.0 && !self.graph.pinned[idx] && !self.work.pinned.contains(&self.graph.ids[idx]))
    }

    fn collect_candidates(&mut self, max_len: f64) -> Result<Vec<Candidate>, String> {
        let count = self.graph.ids.len();
        let points = self.work.points();
        let mut candidates = Vec::new();

        for i in 0..count {
            if !self.is_active_unpinned(i)? {
                continue;
            }
            let id_i = &self.graph.ids[i];
            // Births inherit ownership later during migration and are absent from `seeds`,
            // so exclude them from collapse pairs.
            if self.work.is_birth(id_i) {
                continue;
            }
            let pt_i = points
                .get(id_i)
                .ok_or_else(|| format!("unknown source point {id_i}"))?;
            let pos_i = dvec3(pt_i.pos)?;
            let seed_i = self.work.seeds.contains(id_i);
            let reserved_i = self.work.reserved.contains(id_i);

            for &j in &self.graph.neighbors[i] {
                if j >= count {
                    return Err("surface adapt graph neighbor out of bounds".into());
                }
                if j <= i {
                    continue;
                }
                self.spend_budget()?;
                if !self.is_active_unpinned(j)? {
                    continue;
                }
                let id_j = &self.graph.ids[j];
                if self.work.is_birth(id_j) {
                    continue;
                }
                if seed_i != self.work.seeds.contains(id_j) {
                    continue;
                }
                if reserved_i && self.work.reserved.contains(id_j) {
                    continue;
                }
                let pt_j = points
                    .get(id_j)
                    .ok_or_else(|| format!("unknown source point {id_j}"))?;
                let pos_j = dvec3(pt_j.pos)?;
                let dist = pos_i.distance(pos_j);
                if !dist.is_finite() {
                    return Err("non-finite edge length in surface adapt collapse".into());
                }
                if dist >= max_len {
                    continue;
                }

                // Resolve effective materials only after cheap distance and membership filters pass.
                let info_i = self.vertex_info(i)?;
                let info_j = self.vertex_info(j)?;
                if info_i.material != info_j.material {
                    continue;
                }

                charge_edit_bytes(&mut self.memory_left, std::mem::size_of::<Candidate>())?;
                candidates.push(Candidate { dist, a: i, b: j });
            }
        }

        candidates.sort_by(|lhs, rhs| {
            lhs.dist
                .to_bits()
                .cmp(&rhs.dist.to_bits())
                .then_with(|| self.graph.ids[lhs.a].cmp(&self.graph.ids[rhs.a]))
                .then_with(|| self.graph.ids[lhs.b].cmp(&self.graph.ids[rhs.b]))
        });
        Ok(candidates)
    }

    fn select_pairs(&mut self, candidates: &[Candidate]) -> Result<Vec<(String, String)>, String> {
        let count = self.graph.ids.len();
        charge_edit_bytes(
            &mut self.memory_left,
            count.saturating_mul(std::mem::size_of::<bool>()),
        )?;
        let mut used = vec![false; count];
        let mut planned = Vec::new();

        for &cand in candidates {
            if used[cand.a] || used[cand.b] {
                continue;
            }
            let eval_ab = self.evaluate(cand.a, cand.b)?;
            let eval_ba = self.evaluate(cand.b, cand.a)?;
            let Some((keep, remove)) = self.choose_direction(cand.a, cand.b, eval_ab, eval_ba)
            else {
                continue;
            };

            used[keep] = true;
            used[remove] = true;
            let keep_id = &self.graph.ids[keep];
            let remove_id = &self.graph.ids[remove];
            let pair_bytes = std::mem::size_of::<(String, String)>()
                .saturating_add(keep_id.len())
                .saturating_add(remove_id.len());
            charge_edit_bytes(&mut self.memory_left, pair_bytes)?;
            planned.push((keep_id.clone(), remove_id.clone()));
        }

        Ok(planned)
    }

    /// Evaluate whether `remove` can safely collapse into stationary `keep`.
    fn evaluate(&mut self, keep: usize, remove: usize) -> Result<Option<CollapseEval>, String> {
        if self.work.reserved.contains(&self.graph.ids[remove]) {
            return Ok(None);
        }
        let rem_len = self.graph.neighbors[remove].len();
        let keep_len = self.graph.neighbors[keep].len();
        if rem_len < 2 || rem_len > keep_len {
            return Ok(None);
        }
        if !self.is_dominated(keep, remove)? {
            return Ok(None);
        }

        let info_keep = self.vertex_info(keep)?;
        let info_rem = self.vertex_info(remove)?;
        if info_keep.material != info_rem.material {
            return Ok(None);
        }
        if info_keep.normal.dot(info_rem.normal) < MIN_COLLAPSE_NORMAL_DOT {
            return Ok(None);
        }
        if info_keep.radius < info_rem.radius * MIN_KEEP_RADIUS_RATIO {
            return Ok(None);
        }

        let edge = info_keep.pos - info_rem.pos;
        let edge_len = edge.length();
        if !edge_len.is_finite() || edge_len <= 0.0 {
            return Ok(None);
        }
        if edge.dot(info_rem.normal).abs() > MAX_NORMAL_STEP_RATIO * edge_len {
            return Ok(None);
        }

        // Build an orthonormal tangent basis on `remove` to test outline encirclement.
        let t1 = info_rem.normal.any_orthonormal_vector();
        let t2 = info_rem.normal.cross(t1);
        let (ku, kv) = (edge.dot(t1), edge.dot(t2));
        let k_len_sq = ku * ku + kv * kv;
        if !k_len_sq.is_finite() || k_len_sq <= MIN_TANGENT_LEN_SQ {
            return Ok(None);
        }
        let k_inv = k_len_sq.sqrt().recip();
        let (tku, tkv) = (ku * k_inv, kv * k_inv);

        if rem_len > self.angles.capacity() {
            let grow = rem_len.saturating_sub(self.angles.capacity());
            charge_edit_bytes(
                &mut self.memory_left,
                grow.saturating_mul(std::mem::size_of::<f64>()),
            )?;
            self.angles.reserve(grow);
        }
        self.angles.clear();

        let max_keep_span_limit = MAX_KEEP_SPAN_RATIO * self.spacing;
        let mut max_keep_span = 0.0_f64;
        let mut min_other_dot = f64::INFINITY;

        for &n in &self.graph.neighbors[remove] {
            if n >= self.graph.ids.len() {
                return Err("surface adapt graph neighbor out of bounds".into());
            }
            self.spend_budget()?;
            let info_n = self.vertex_info(n)?;

            // Protect material boundaries and normal creases from erosion.
            if info_n.material != info_rem.material {
                return Ok(None);
            }
            if info_rem.normal.dot(info_n.normal) < MIN_SEAM_NORMAL_DOT {
                return Ok(None);
            }

            if n != keep {
                let d_kn = info_keep.pos.distance(info_n.pos);
                if !d_kn.is_finite() || d_kn > max_keep_span_limit {
                    return Ok(None);
                }
                max_keep_span = max_keep_span.max(d_kn);
            }

            let dp = info_n.pos - info_rem.pos;
            let (u, v) = (dp.dot(t1), dp.dot(t2));
            let t_len_sq = u * u + v * v;
            if !t_len_sq.is_finite() || t_len_sq <= MIN_TANGENT_LEN_SQ {
                return Ok(None);
            }
            self.angles.push(v.atan2(u));
            if n != keep {
                let inv = t_len_sq.sqrt().recip();
                let dot = tku * (u * inv) + tkv * (v * inv);
                min_other_dot = min_other_dot.min(dot);
            }
        }

        let max_gap = max_angular_gap(&mut self.angles);
        if max_gap > PI + OUTLINE_GAP_TOL {
            return Ok(None);
        }
        // Straight boundaries and 1D strips only collapse when another neighbor opposes `keep`.
        if max_gap >= PI - STRICT_INTERIOR_MARGIN && min_other_dot > -MIN_OPPOSING_DOT {
            return Ok(None);
        }

        Ok(Some(CollapseEval {
            max_gap,
            keep_radius: info_keep.radius,
            max_keep_span,
        }))
    }

    /// Check that every neighbor of `remove` other than `keep` is also linked to `keep`.
    fn is_dominated(&mut self, keep: usize, remove: usize) -> Result<bool, String> {
        let rem_adj = &self.graph.neighbors[remove];
        let keep_adj = &self.graph.neighbors[keep];
        let mut ki = 0usize;
        for &n in rem_adj {
            if n == keep {
                continue;
            }
            while ki < keep_adj.len() && keep_adj[ki] < n {
                self.spend_budget()?;
                ki += 1;
            }
            self.spend_budget()?;
            if ki >= keep_adj.len() || keep_adj[ki] != n {
                return Ok(false);
            }
            ki += 1;
        }
        Ok(true)
    }

    fn choose_direction(
        &self,
        a: usize,
        b: usize,
        eval_ab: Option<CollapseEval>,
        eval_ba: Option<CollapseEval>,
    ) -> Option<(usize, usize)> {
        match (eval_ab, eval_ba) {
            (None, None) => None,
            (Some(_), None) => Some((a, b)),
            (None, Some(_)) => Some((b, a)),
            (Some(ab), Some(ba)) => {
                // Only prioritize removing the more interior vertex when at least one
                // endpoint is near an outline; when both are strictly interior, radius
                // coverage and neighbor span better preserve even lattice sampling.
                if ab.max_gap.max(ba.max_gap) >= PI - STRICT_INTERIOR_MARGIN
                    && (ab.max_gap - ba.max_gap).abs() > TIE_EPS
                {
                    return Some(if ab.max_gap < ba.max_gap {
                        (a, b)
                    } else {
                        (b, a)
                    });
                }
                // Otherwise prefer keeping larger radius coverage, then tighter neighbor span.
                if (ab.keep_radius - ba.keep_radius).abs() > TIE_EPS {
                    return Some(if ab.keep_radius > ba.keep_radius {
                        (a, b)
                    } else {
                        (b, a)
                    });
                }
                if (ab.max_keep_span - ba.max_keep_span).abs() > TIE_EPS {
                    return Some(if ab.max_keep_span < ba.max_keep_span {
                        (a, b)
                    } else {
                        (b, a)
                    });
                }
                Some(if self.graph.ids[a] <= self.graph.ids[b] {
                    (a, b)
                } else {
                    (b, a)
                })
            }
        }
    }
}

fn max_angular_gap(angles: &mut [f64]) -> f64 {
    angles.sort_by(f64::total_cmp);
    let mut max_gap = 0.0_f64;
    for pair in angles.windows(2) {
        max_gap = max_gap.max(pair[1] - pair[0]);
    }
    let wrap_gap = TAU - (angles[angles.len() - 1] - angles[0]);
    max_gap.max(wrap_gap)
}

fn dvec3(v: [f32; 3]) -> Result<DVec3, String> {
    if !v.iter().all(|c| c.is_finite()) {
        return Err("expected finite surface point vector".into());
    }
    Ok(DVec3::from(v.map(f64::from)))
}
