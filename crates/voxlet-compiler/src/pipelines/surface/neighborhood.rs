//! Rebuild adjacency from the full-precision rest samples of one patch.
//! The index is temporary. Packed ordinals and camera depth do not define neighbors.
use super::{finite, positive, unit, Material, OrientedPoint, Patch, Shape};
use glam::Vec3;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

/// A chord between samples of a smooth sheet is tangent to their mean normal.
pub(super) fn tangent(edge: Vec3, a: Vec3, b: Vec3, length: f32) -> bool {
    edge.dot(a + b).abs() <= 0.5 * length
}

pub(super) struct Sample<'a> {
    pub id: &'a str,
    pub point: &'a OrientedPoint,
    pub pos: Vec3,
    pub normal: Vec3,
    pub material: Material,
}

/// Only candidate lookup uses the grid. A connection must also pass the
/// orientation, tangent and overlap tests below.
pub(super) struct Grid {
    cells: HashMap<[i64; 3], Vec<usize>>,
    step: f32,
}

impl Grid {
    pub fn new(step: f32) -> Result<Self, String> {
        Ok(Self {
            step: positive(step)?,
            cells: HashMap::new(),
        })
    }

    fn cell(&self, pos: Vec3) -> [i64; 3] {
        // Leave room for offsets even at extreme coordinates.
        (pos / self.step)
            .floor()
            .as_ivec3()
            .to_array()
            .map(i64::from)
    }

    pub fn insert(&mut self, pos: Vec3, index: usize) {
        self.cells.entry(self.cell(pos)).or_default().push(index);
    }

    pub fn nearby(&self, pos: Vec3) -> impl Iterator<Item = usize> + '_ {
        let [x, y, z] = self.cell(pos);
        (-1..=1).flat_map(move |i| {
            (-1..=1).flat_map(move |j| {
                (-1..=1).flat_map(move |k| {
                    self.cells
                        .get(&[x + i, y + j, z + k])
                        .into_iter()
                        .flatten()
                        .copied()
                })
            })
        })
    }
}

pub(super) struct Neighborhood<'a> {
    pub samples: Vec<Sample<'a>>,
    grid: Grid,
    pub distances: Vec<f32>,
    radius: f32,
}

impl<'a> Neighborhood<'a> {
    pub fn new(patch: &'a Patch, seed: &str, radius: f32) -> Result<Self, String> {
        Self::around(patch, seed, Some(radius))
    }

    /// An unbounded selection needs adjacency only. Skip the shortest-path search.
    pub(super) fn around(patch: &'a Patch, seed: &str, limit: Option<f32>) -> Result<Self, String> {
        Self::search(patch, seed, limit, None)
    }

    fn search(
        patch: &'a Patch,
        seed: &str,
        limit: Option<f32>,
        candidates: Option<&mut usize>,
    ) -> Result<Self, String> {
        let radius = positive(limit.unwrap_or(f32::MAX))?;
        patch.validate_strokes()?;
        let (start, visible, _) = patch.point(seed)?;
        if !visible {
            return Err("erased seed point".into());
        }
        let origin = finite(start.pos)?;
        let facing = unit(start.normal)?;
        let Shape::Points { points } = &patch.shape else {
            unreachable!()
        };
        let mut samples = Vec::new();
        let mut step = 0.0f32;
        let mut root = None;
        for (id, p) in points {
            // Include a one-ring halo for smoothing at the edge of the brush.
            let pos = finite(p.pos)?;
            let diameter = 2. * positive(p.radius)?;
            if pos.distance(origin) > radius + diameter {
                continue;
            }
            let normal = unit(p.normal)?;
            if normal.dot(facing) <= 0. {
                continue;
            }
            let (visible, material) = patch.appearance(
                0,
                [0.; 2],
                Some(id),
                p.material.unwrap_or(patch.material),
                |_| {},
            );
            if !visible {
                continue;
            }
            if seed == id {
                root = Some(samples.len());
            }
            step = step.max(diameter);
            samples.push(Sample {
                id,
                point: p,
                pos,
                normal,
                material,
            });
        }
        let mut grid = Grid::new(step)?;
        for (i, p) in samples.iter().enumerate() {
            grid.insert(p.pos, i);
        }
        let mut selected = Self {
            distances: Vec::new(),
            samples,
            grid,
            radius,
        };
        let root = root.ok_or("missing seed point")?;
        if limit.is_some() {
            selected.expand(root, candidates)?;
        }
        Ok(selected)
    }

    pub fn neighbors(&self, i: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        let a = &self.samples[i];
        self.grid.nearby(a.pos).filter_map(move |j| {
            let b = &self.samples[j];
            link_length(a, b).map(|d| (j, d))
        })
    }

    fn expand(&mut self, root: usize, mut candidates: Option<&mut usize>) -> Result<(), String> {
        // Positive finite f32 values have the same ordering as their bits.
        let mut queue = BinaryHeap::from([Reverse((0u32, root))]);
        let mut distances = vec![f32::INFINITY; self.samples.len()];
        distances[root] = 0.;
        while let Some(Reverse((bits, i))) = queue.pop() {
            let at = f32::from_bits(bits);
            if at > distances[i] {
                continue;
            }
            let a = &self.samples[i];
            for j in self.grid.nearby(a.pos) {
                // A coarse cell can contain many incompatible samples. Bound
                // the search even if none of them survives the tangent test.
                if let Some(left) = candidates.as_deref_mut() {
                    *left = left.checked_sub(1).ok_or(
                        "surface neighborhood budget exceeded; reduce radius or specify points",
                    )?;
                }
                let Some(length) = link_length(a, &self.samples[j]) else {
                    continue;
                };
                let next = at + length;
                if next < self.radius && next < distances[j] {
                    distances[j] = next;
                    queue.push(Reverse((next.to_bits(), j)));
                }
            }
        }
        self.distances = distances;
        Ok(())
    }

    pub fn affected(&self) -> impl Iterator<Item = (usize, f32)> + '_ {
        self.distances.iter().enumerate().filter_map(|(i, &d)| {
            let x = 1. - d / self.radius;
            d.is_finite().then_some((i, x * x * (3. - 2. * x)))
        })
    }
}

#[derive(Debug, serde::Serialize)]
pub struct Neighbor {
    pub distance: f32,
    pub pos: [f32; 3],
}

// Reject zero-length chords, missing support, sharp folds and jumps
// through a sheet. A smooth chord is tangent to the mean normal.
fn surface_link_length(
    a_pos: Vec3,
    a_normal: Vec3,
    a_radius: f32,
    b_pos: Vec3,
    b_normal: Vec3,
    b_radius: f32,
) -> Option<f32> {
    let edge = b_pos - a_pos;
    let d = edge.length();
    (d.is_finite()
        && d > 0.
        && d <= 2. * a_radius.min(b_radius)
        && a_normal.dot(b_normal) >= std::f32::consts::FRAC_1_SQRT_2
        && tangent(edge, a_normal, b_normal, d))
    .then_some(d)
}

fn link_length(a: &Sample<'_>, b: &Sample<'_>) -> Option<f32> {
    surface_link_length(
        a.pos,
        a.normal,
        a.point.radius,
        b.pos,
        b.normal,
        b.point.radius,
    )
}

impl OrientedPoint {
    /// Check whether two already visible samples satisfy the smooth tangent
    /// surface-link geometry predicate. Checks point geometry only; callers
    /// must already confirm visibility and any material rules separately.
    pub fn supports_surface_link(&self, other: &Self) -> Result<bool, String> {
        let a_pos = finite(self.pos)?;
        let a_normal = unit(self.normal)?;
        let a_radius = positive(self.radius)?;
        let b_pos = finite(other.pos)?;
        let b_normal = unit(other.normal)?;
        let b_radius = positive(other.radius)?;
        Ok(surface_link_length(a_pos, a_normal, a_radius, b_pos, b_normal, b_radius).is_some())
    }
}

impl Patch {
    /// Visit each inferred undirected link of visible rest samples once.
    /// No seed-facing filter: a selection may span both sides of a closed object.
    /// The caller budgets grid candidates, including rejected ones in crowded cells.
    pub fn visit_surface_links(
        &self,
        candidates_left: &mut usize,
        mut visit: impl FnMut(&str, &str) -> Result<(), String>,
    ) -> Result<(), String> {
        self.validate_strokes()?;
        let Shape::Points { points } = &self.shape else {
            return Err("links require named source samples".into());
        };
        let mut samples = Vec::new();
        let mut step = 0.0_f32;
        for (id, p) in points {
            let (visible, material) = self.appearance(
                0,
                [0.; 2],
                Some(id),
                p.material.unwrap_or(self.material),
                |_| {},
            );
            if !visible {
                continue;
            }
            step = step.max(2. * positive(p.radius)?);
            samples.push(Sample {
                id,
                point: p,
                pos: finite(p.pos)?,
                normal: unit(p.normal)?,
                material,
            });
        }
        if samples.len() < 2 {
            return Ok(());
        }
        let mut grid = Grid::new(step)?;
        for (i, a) in samples.iter().enumerate() {
            for j in grid.nearby(a.pos) {
                *candidates_left = candidates_left
                    .checked_sub(1)
                    .ok_or("surface adjacency budget exceeded; supply explicit pairs")?;
                let b = &samples[j];
                if link_length(a, b).is_some() {
                    visit(b.id, a.id)?;
                }
            }
            grid.insert(a.pos, i);
        }
        Ok(())
    }

    /// Visit names reached by the same shortest paths as the brush. A caller
    /// can share the candidate budget across several disjoint selections.
    pub fn visit_neighborhood(
        &self,
        seed: &str,
        radius: f32,
        candidates_left: &mut usize,
        mut visit: impl FnMut(&str),
    ) -> Result<(), String> {
        let n = Neighborhood::search(self, seed, Some(radius), Some(candidates_left))?;
        for (i, _) in n.affected() {
            visit(n.samples[i].id);
        }
        Ok(())
    }

    /// Shortest paths over inferred connections. No claim of closure or signed volume.
    pub fn neighborhood(
        &self,
        seed: &str,
        radius: f32,
    ) -> Result<BTreeMap<String, Neighbor>, String> {
        let n = Neighborhood::new(self, seed, radius)?;
        Ok(n.affected()
            .map(|(i, _)| {
                (
                    n.samples[i].id.to_owned(),
                    Neighbor {
                        distance: n.distances[i],
                        pos: n.samples[i].point.pos,
                    },
                )
            })
            .collect())
    }

    fn edge_sample<'a>(&'a self, id: &'a str) -> Result<Sample<'a>, String> {
        let (point, visible, material) = self.point(id)?;
        if !visible {
            return Err(format!("erased source point {id}"));
        }
        point.material.unwrap_or(self.material).validate()?;
        material.validate()?;
        positive(point.radius)?;
        Ok(Sample {
            id,
            point,
            pos: finite(point.pos)?,
            normal: unit(point.normal)?,
            material,
        })
    }

    /// Validate that two visible source points form a supported same-material
    /// smooth tangent edge.
    pub(super) fn supported_edge<'a>(
        &'a self,
        a: &'a str,
        b: &'a str,
    ) -> Result<(Sample<'a>, Sample<'a>), String> {
        let sa = self.edge_sample(a)?;
        let sb = self.edge_sample(b)?;
        if sa.material != sb.material {
            return Err("edge endpoints have different materials".into());
        }
        let length = link_length(&sa, &sb)
            .ok_or("edge is unsupported or incompatible with a smooth tangent link")?;
        if !length.is_finite() {
            return Err("edge length is not finite".into());
        }
        Ok((sa, sb))
    }

    /// Compute the rest midpoint of one supported source edge without scanning
    /// the whole patch or mutating it.
    pub fn edge_midpoint(&self, a: &str, b: &str) -> Result<OrientedPoint, String> {
        let (sa, sb) = self.supported_edge(a, b)?;
        let pos = [0, 1, 2]
            .map(|i| ((f64::from(sa.point.pos[i]) + f64::from(sb.point.pos[i])) * 0.5) as f32);
        finite(pos)?;
        if pos == sa.point.pos || pos == sb.point.pos {
            return Err("edge midpoint coincides with endpoint".into());
        }
        let normal = ((sa.normal + sb.normal) * 0.5)
            .try_normalize()
            .ok_or("degenerate edge normal")?;
        Ok(OrientedPoint {
            pos,
            normal: normal.to_array(),
            radius: sa.point.radius.min(sb.point.radius),
            material: Some(sa.material),
        })
    }

    /// Compute the rest center of a witnessed coverage gap between two parent
    /// samples without scanning the whole patch or mutating it.
    pub fn gap_midpoint(
        &self,
        parents: [&str; 2],
        witnesses: [&str; 2],
    ) -> Result<Option<OrientedPoint>, String> {
        let p0 = self.edge_sample(parents[0])?;
        let p1 = self.edge_sample(parents[1])?;
        let w0 = self.edge_sample(witnesses[0])?;
        let w1 = self.edge_sample(witnesses[1])?;
        if p0.id == p1.id
            || w0.id == w1.id
            || p0.id == w0.id
            || p0.id == w1.id
            || p1.id == w0.id
            || p1.id == w1.id
        {
            return Ok(None);
        }
        if p0.material != p1.material || p0.material != w0.material || p0.material != w1.material {
            return Ok(None);
        }
        if link_length(&p0, &w0).is_none()
            || link_length(&p0, &w1).is_none()
            || link_length(&p1, &w0).is_none()
            || link_length(&p1, &w1).is_none()
        {
            return Ok(None);
        }
        let parent_edge = p1.pos - p0.pos;
        let parent_dist = parent_edge.length();
        let witness_edge = w1.pos - w0.pos;
        let witness_dist = witness_edge.length();
        if !parent_dist.is_finite()
            || !witness_dist.is_finite()
            || parent_dist <= p0.point.radius + p1.point.radius
            || witness_dist <= 0.
            || p0.normal.dot(p1.normal) < std::f32::consts::FRAC_1_SQRT_2
            || w0.normal.dot(w1.normal) < std::f32::consts::FRAC_1_SQRT_2
            || !tangent(parent_edge, p0.normal, p1.normal, parent_dist)
            || !tangent(witness_edge, w0.normal, w1.normal, witness_dist)
        {
            return Ok(None);
        }
        let Some(axis) = parent_edge.try_normalize() else {
            return Ok(None);
        };
        let pos = [0, 1, 2]
            .map(|i| ((f64::from(p0.point.pos[i]) + f64::from(p1.point.pos[i])) * 0.5) as f32);
        let center_pos = finite(pos)?;
        if [p0.point.pos, p1.point.pos, w0.point.pos, w1.point.pos].contains(&pos) {
            return Ok(None);
        }
        let half_sep = parent_dist * 0.5;
        let witness_range = (0.75 * half_sep)..=(1.25 * half_sep);
        let mut dirs = [Vec3::ZERO; 2];
        for (slot, w) in dirs.iter_mut().zip([&w0, &w1]) {
            let offset = w.pos - center_pos;
            let dist = offset.length();
            let Some(dir) = offset.try_normalize() else {
                return Ok(None);
            };
            if !witness_range.contains(&dist) || dir.dot(axis).abs() > 0.45 {
                return Ok(None);
            }
            *slot = dir;
        }
        if dirs[0].dot(dirs[1]) >= -0.7 {
            return Ok(None);
        }
        let Some(normal) = ((p0.normal + p1.normal) * 0.5).try_normalize() else {
            return Ok(None);
        };
        let point = OrientedPoint {
            pos,
            normal: normal.to_array(),
            radius: p0
                .point
                .radius
                .min(p1.point.radius)
                .min(w0.point.radius)
                .min(w1.point.radius),
            material: Some(p0.material),
        };
        let center = Sample {
            id: "",
            point: &point,
            pos: center_pos,
            normal,
            material: p0.material,
        };
        if [&p0, &p1, &w0, &w1]
            .into_iter()
            .any(|sample| link_length(sample, &center).is_none())
        {
            return Ok(None);
        }
        Ok(Some(point))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Effect, Region, Stroke};
    use super::*;

    fn mat(rgb: [u8; 3]) -> Material {
        Material {
            rgb,
            metallic: 0.0,
            roughness: 0.65,
            emissive: 0.0,
        }
    }

    fn pt(
        pos: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        material: Option<Material>,
    ) -> OrientedPoint {
        OrientedPoint {
            pos,
            normal,
            radius,
            material,
        }
    }

    fn patch_with(points: Vec<(&str, OrientedPoint)>, strokes: Vec<Stroke>) -> Patch {
        Patch {
            center: [0.0; 3],
            rotation_deg: [0.0; 3],
            material: mat([100, 100, 100]),
            shape: Shape::Points {
                points: points
                    .into_iter()
                    .map(|(id, p)| (id.to_owned(), p))
                    .collect(),
            },
            strokes,
            spacing: None,
        }
    }

    #[test]
    fn edge_midpoint_resolves_material_radius_normal_and_f64_average() {
        let painted = mat([200, 80, 40]);
        let patch = patch_with(
            vec![
                ("a", pt([0.0, 0.0, 0.0], [0.0, 0.0, 2.0], 0.5, None)),
                (
                    "b",
                    pt([0.4, 0.0, 0.0], [0.2, 0.0, 1.0], 0.3, Some(painted)),
                ),
            ],
            vec![Stroke {
                id: "paint_a".into(),
                region: Region::Point { id: "a".into() },
                effect: Effect::Paint { material: painted },
            }],
        );
        let mid = patch.edge_midpoint("a", "b").expect("valid edge midpoint");
        assert_eq!(mid.pos, [0.2, 0.0, 0.0]);
        assert_eq!(mid.radius, 0.3);
        assert_eq!(mid.material, Some(painted));
        let expected_n = (Vec3::Z + Vec3::new(0.2, 0.0, 1.0).normalize()).normalize();
        assert!((Vec3::from(mid.normal) - expected_n).length() < 1e-6);
    }

    #[test]
    fn edge_midpoint_rejects_erased_invalid_unequal_and_incompatible_links() {
        let base = mat([100, 100, 100]);
        let other = mat([10, 20, 30]);

        // Erased endpoint
        let erased = patch_with(
            vec![
                ("a", pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
                ("b", pt([0.4, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
            ],
            vec![Stroke {
                id: "erase_b".into(),
                region: Region::Point { id: "b".into() },
                effect: Effect::Erase,
            }],
        );
        assert!(erased.edge_midpoint("a", "b").is_err());

        // Non-point patch and unknown point
        let plane = Patch {
            center: [0.0; 3],
            rotation_deg: [0.0; 3],
            material: base,
            shape: Shape::Plane { size: [1.0, 1.0] },
            strokes: vec![],
            spacing: None,
        };
        assert!(plane.edge_midpoint("a", "b").is_err());

        // Unequal effective materials
        let diff_mat = patch_with(
            vec![
                ("a", pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
                ("b", pt([0.4, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, Some(other))),
            ],
            vec![],
        );
        assert!(diff_mat.edge_midpoint("a", "b").is_err());
        assert!(diff_mat.edge_midpoint("a", "missing").is_err());

        // Unsupported distance (> 2 * min_radius), steep normals, and non-tangent jump
        let far = patch_with(
            vec![
                ("a", pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
                ("b", pt([0.7, 0.0, 0.0], [0.0, 0.0, 1.0], 0.3, None)),
            ],
            vec![],
        );
        assert!(far.edge_midpoint("a", "b").is_err());

        let steep = patch_with(
            vec![
                ("a", pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
                ("b", pt([0.2, 0.0, 0.0], [0.0, 0.0, -1.0], 0.5, None)),
            ],
            vec![],
        );
        assert!(steep.edge_midpoint("a", "b").is_err());

        let step = patch_with(
            vec![
                ("a", pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
                ("b", pt([0.0, 0.0, 0.2], [0.0, 0.0, 1.0], 0.5, None)),
            ],
            vec![],
        );
        assert!(step.edge_midpoint("a", "b").is_err());

        // Degenerate normal
        let degen = patch_with(
            vec![
                ("a", pt([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.5, None)),
                ("b", pt([0.2, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
            ],
            vec![],
        );
        assert!(degen.edge_midpoint("a", "b").is_err());
    }

    #[test]
    fn edge_midpoint_rejects_f32_coincident_midpoint() {
        let next = f32::from_bits(1.0_f32.to_bits() + 1);
        let patch = patch_with(
            vec![
                ("a", pt([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
                ("b", pt([next, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None)),
            ],
            vec![],
        );
        assert!(patch.edge_midpoint("a", "b").is_err());
    }

    #[test]
    fn supports_surface_link_checks_geometry_and_thresholds() {
        let base = pt([0.0, 0.0, 0.0], [0.0, 0.0, 2.0], 0.5, None);

        // Supported link at exact 2 * min_radius boundary with unnormalized normals
        let boundary = pt([0.5, 0.0, 0.0], [0.0, 0.0, 3.0], 0.25, None);
        assert_eq!(base.supports_surface_link(&boundary), Ok(true));

        // Exceeds 2 * min_radius threshold
        let too_far = pt([0.501, 0.0, 0.0], [0.0, 0.0, 1.0], 0.25, None);
        assert_eq!(base.supports_surface_link(&too_far), Ok(false));

        // Zero-length chord
        let same = pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None);
        assert_eq!(base.supports_surface_link(&same), Ok(false));

        // Sharp fold (normal dot < FRAC_1_SQRT_2) and non-tangent jump through sheet
        let folded = pt([0.25, 0.0, 0.0], [0.8, 0.0, 0.6], 0.5, None);
        assert_eq!(base.supports_surface_link(&folded), Ok(false));
        let stepped = pt([0.0, 0.0, 0.25], [0.0, 0.0, 1.0], 0.5, None);
        assert_eq!(base.supports_surface_link(&stepped), Ok(false));

        // Invalid geometry returns Err via finite, unit and positive validators
        assert!(base
            .supports_surface_link(&pt([f32::NAN, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None))
            .is_err());
        assert!(base
            .supports_surface_link(&pt([0.25, 0.0, 0.0], [0.0, 0.0, 0.0], 0.5, None))
            .is_err());
        assert!(base
            .supports_surface_link(&pt([0.25, 0.0, 0.0], [0.0, 0.0, 1.0], 0.0, None))
            .is_err());
    }

    #[test]
    fn surface_link_length_rejects_overflowing_finite_coordinates() {
        // Finite coordinates whose length_squared overflows to f32::INFINITY,
        // paired with radii whose 2 * min_radius also overflows to f32::INFINITY.
        let a = pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], f32::MAX, None);
        let b = pt([2.0e19, 0.0, 0.0], [0.0, 0.0, 1.0], f32::MAX, None);
        assert_eq!(a.supports_surface_link(&b), Ok(false));

        // Finite coordinates whose difference itself overflows to f32::INFINITY.
        let neg = pt([-f32::MAX, 0.0, 0.0], [0.0, 0.0, 1.0], f32::MAX, None);
        let pos = pt([f32::MAX, 0.0, 0.0], [0.0, 0.0, 1.0], f32::MAX, None);
        assert_eq!(neg.supports_surface_link(&pos), Ok(false));
    }
}
