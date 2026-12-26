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
            selected.expand(root);
        }
        Ok(selected)
    }

    pub fn neighbors(&self, i: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        let a = &self.samples[i];
        self.grid.nearby(a.pos).filter_map(move |j| {
            let b = &self.samples[j];
            let edge = b.pos - a.pos;
            let d = edge.length();
            // Reject zero-length chords, missing support, sharp folds and jumps
            // through a sheet. A smooth chord is tangent to the mean normal.
            if d <= 0.
                || d > 2. * a.point.radius.min(b.point.radius)
                || a.normal.dot(b.normal) < std::f32::consts::FRAC_1_SQRT_2
                || !tangent(edge, a.normal, b.normal, d)
            {
                return None;
            }
            Some((j, d))
        })
    }

    fn expand(&mut self, root: usize) {
        // Positive finite f32 values have the same ordering as their bits.
        let mut queue = BinaryHeap::from([Reverse((0u32, root))]);
        let mut distances = vec![f32::INFINITY; self.samples.len()];
        distances[root] = 0.;
        while let Some(Reverse((bits, i))) = queue.pop() {
            let at = f32::from_bits(bits);
            if at > distances[i] {
                continue;
            }
            for (j, length) in self.neighbors(i) {
                let next = at + length;
                if next < self.radius && next < distances[j] {
                    distances[j] = next;
                    queue.push(Reverse((next.to_bits(), j)));
                }
            }
        }
        self.distances = distances;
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

impl Patch {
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
}
