//! Partition source particles, retaining patch-local coordinates, point names,
//! stroke order and parent transforms. Packed point ordinals are never selectors.
use super::{
    neighborhood::{tangent, Grid, Neighborhood},
    JointBinding, Material, Node, OrientedPoint, Patch, Region, Shape, SurfaceModel,
};
use crate::media::storage::check_id;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use voxlet_format::VoxletLimits;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceSplit {
    pub patch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<String>,
    /// Exact membership, including disconnected samples, for caller-provided masks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ids: Option<BTreeSet<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Box<super::PointSelection>>,
    /// Parent-local hinge. Defaults to the selection centroid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pivot: Option<[f32; 3]>,
    #[serde(default = "target")]
    pub new_part: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<u16>,
}

fn target() -> String {
    "target".into()
}

impl SurfaceSplit {
    /// Reserved name of the optional new backing on the original part.
    pub fn inferred_patch_id(&self) -> String {
        format!("{}_inferred", self.new_part)
    }
}

impl SurfaceModel {
    pub(crate) fn split(&mut self, part: &str, request: &SurfaceSplit) -> Result<(), String> {
        check_id(&request.new_part).map_err(|e| e.to_string())?;
        let node = self.nodes.get_mut(part).ok_or("missing surface node")?;
        if !node.binding.is_rigid() {
            return Err("splitting a blended parent would change its inherited motion".into());
        }
        let fill_id = request.inferred_patch_id();
        if node.patches.contains_key(&fill_id) {
            return Err(format!("patch already exists: {fill_id}"));
        }
        let patch = node
            .patches
            .get_mut(&request.patch)
            .ok_or("unknown patch")?;
        let seed = match (&request.seed, &request.ids) {
            (Some(id), None) => id,
            (None, Some(ids)) if request.radius.is_none() && request.tolerance.is_none() => {
                ids.first().ok_or("selection has no visible points")?
            }
            _ => {
                return Err(
                    "split expects a seed with optional radius/tolerance, or exact ids".into(),
                )
            }
        };
        let n = Neighborhood::around(patch, seed, request.radius)?;
        let selected = n.selection(seed, request)?;
        let mut inferred = n.fill(&selected);
        let mut ids = BTreeSet::new();
        let mut centroid = Vec3::ZERO;
        let mut normal = Vec3::ZERO;
        for (s, &take) in n.samples.iter().zip(&selected) {
            if take {
                ids.insert(s.id.to_owned());
                centroid += s.pos;
                normal += s.normal;
            }
        }
        let rotation = patch.rotation();
        let center = patch.center;
        let offset = request
            .pivot
            .map(Vec3::from)
            .unwrap_or_else(|| Vec3::from(center) + rotation * (centroid / ids.len() as f32));
        let axis = rotation * normal.normalize();
        let mut child = patch.clone();
        child.retain_points(|id| ids.contains(id));
        patch.retain_points(|id| !ids.contains(id));
        if matches!(&patch.shape, Shape::Points { points } if points.is_empty()) {
            node.patches.remove(&request.patch);
        }
        if !inferred.is_empty() {
            // Consult remaining geometry in this node, including generated patches,
            // before adding a second backing where one is already present.
            node.skip_backed(self.spacing, &child, &mut inferred)?;
            if !inferred.is_empty() {
                node.patches.insert(
                    fill_id,
                    Patch {
                        center,
                        rotation_deg: child.rotation_deg,
                        material: child.material,
                        spacing: child.spacing,
                        strokes: vec![],
                        shape: Shape::Points { points: inferred },
                    },
                );
            }
        }
        child.center = (Vec3::from(center) - offset).to_array();
        self.nodes.insert(
            request.new_part.clone(),
            Node {
                offset: offset.to_array(),
                axis: Some(axis.to_array()),
                binding: JointBinding::Rigid,
                anchors: BTreeMap::new(),
                patches: BTreeMap::from([(request.patch.clone(), child)]),
            },
        );
        Ok(())
    }
}

impl Patch {
    /// Remove the raw sample and its brush references. Return true for the last point.
    pub(crate) fn remove_point(&mut self, id: &str) -> Result<bool, String> {
        self.validate_strokes()?;
        self.point(id)?;
        self.retain_points(|p| p != id);
        Ok(matches!(&self.shape,Shape::Points{points} if points.is_empty()))
    }

    /// Collapse `remove` into surviving `keep` after validating a supported same-material edge.
    /// Rejects unresolved selections and stroke-referenced removals without altering other records.
    pub fn collapse_edge(&mut self, keep: &str, remove: &str) -> Result<(), String> {
        if keep == remove {
            return Err("collapse endpoints must be distinct".into());
        }
        self.supported_edge(keep, remove)?;
        for stroke in &self.strokes {
            match &stroke.region {
                Region::Point { id } => {
                    if id.as_str() == remove {
                        return Err(format!("cannot collapse stroke-referenced point {remove}"));
                    }
                }
                Region::Points { ids } => {
                    if ids.contains(remove) {
                        return Err(format!("cannot collapse stroke-referenced point {remove}"));
                    }
                }
                Region::Selection { .. } => {
                    return Err("unresolved selection in source stroke".into());
                }
                Region::Band { .. } => {
                    return Err("raw points require named point addresses".into());
                }
            }
        }
        let Shape::Points { points } = &mut self.shape else {
            unreachable!()
        };
        points.remove(remove);
        Ok(())
    }

    fn retain_points(&mut self, keep: impl Fn(&str) -> bool) {
        let Shape::Points { points } = &mut self.shape else {
            unreachable!()
        };
        points.retain(|id, _| keep(id));
        self.strokes.retain_mut(|s| match &mut s.region {
            Region::Point { id } => keep(id),
            Region::Points { ids } => {
                ids.retain(|id| keep(id));
                !ids.is_empty()
            }
            Region::Selection { .. } | Region::Band { .. } => {
                unreachable!("validated point strokes")
            }
        });
    }
}

impl Neighborhood<'_> {
    fn selection(&self, seed: &str, request: &SurfaceSplit) -> Result<Vec<bool>, String> {
        if let Some(ids) = &request.ids {
            let selected: Vec<_> = self.samples.iter().map(|s| ids.contains(s.id)).collect();
            if selected.iter().filter(|&&s| s).count() != ids.len() {
                return Err("split ids must all be visible points on the same facing side".into());
            }
            return Ok(selected);
        }
        let root = self
            .samples
            .iter()
            .position(|s| s.id == seed)
            .ok_or("missing seed point")?;
        let tolerance =
            request
                .tolerance
                .unwrap_or(if request.radius.is_some() { 442 } else { 32 });
        if tolerance > 442 {
            return Err("expected RGB tolerance in 0..442".into());
        }
        let limit = u32::from(tolerance).pow(2);
        let rgb = self.samples[root].material.rgb;
        let mut selected = vec![false; self.samples.len()];
        let mut stack = vec![root];
        selected[root] = true;
        while let Some(i) = stack.pop() {
            for (j, _) in self.neighbors(i) {
                if !selected[j]
                    && (request.radius.is_none() || self.distances[j].is_finite())
                    && rgb
                        .into_iter()
                        .zip(self.samples[j].material.rgb)
                        .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
                        .sum::<u32>()
                        <= limit
                {
                    selected[j] = true;
                    stack.push(j);
                }
            }
        }
        Ok(selected)
    }

    /// Each ring takes its material from earlier rings. Selections without
    /// any visible boundary stay empty.
    fn complete(&self, values: &mut [Option<[f32; 6]>]) {
        let mut pending = vec![false; values.len()];
        let mut ring = Vec::new();
        for (i, v) in values.iter().enumerate() {
            if v.is_none() && self.neighbors(i).any(|(j, _)| values[j].is_some()) {
                pending[i] = true;
                ring.push(i);
            }
        }

        let mut next = Vec::new();
        let mut updates = Vec::new();
        while !ring.is_empty() {
            for &i in &ring {
                let mut sum = [0.; 6];
                let mut weight = 0.;
                for (j, _) in self.neighbors(i) {
                    if let Some(channels) = values[j] {
                        for (s, v) in sum.iter_mut().zip(channels) {
                            *s += v;
                        }
                        weight += 1.;
                    } else if !pending[j] {
                        pending[j] = true;
                        next.push(j);
                    }
                }
                updates.push(sum.map(|v| v / weight));
            }
            for (index, value) in ring.drain(..).zip(updates.drain(..)) {
                values[index] = Some(value);
            }
            std::mem::swap(&mut ring, &mut next);
        }
    }

    fn fill(&self, selected: &[bool]) -> BTreeMap<String, OrientedPoint> {
        let mut values: Vec<_> = self
            .samples
            .iter()
            .zip(selected)
            .map(|(s, &take)| {
                let Material {
                    rgb,
                    metallic,
                    roughness,
                    emissive,
                } = s.material;
                let [r, g, b] = rgb.map(f32::from);
                (!take).then_some([r, g, b, metallic, roughness, emissive])
            })
            .collect();
        self.complete(&mut values);
        let mut inferred = BTreeMap::new();
        for ((s, &take), value) in self.samples.iter().zip(selected).zip(values) {
            if !take {
                continue;
            }
            let Some([r, g, b, metallic, roughness, emissive]) = value else {
                continue;
            };
            let mut point = s.point.clone();
            point.pos = (s.pos - s.normal * point.radius).to_array();
            point.material = Some(Material {
                rgb: [r, g, b].map(|v| v.round() as u8),
                metallic,
                roughness,
                emissive,
            });
            inferred.insert(s.id.to_owned(), point);
        }
        inferred
    }
}

impl Node {
    fn skip_backed(
        &self,
        spacing: f32,
        source: &Patch,
        inferred: &mut BTreeMap<String, OrientedPoint>,
    ) -> Result<(), String> {
        let remaining = self.sample(
            spacing,
            [0.5; 2],
            VoxletLimits::default().max_surfel_points_per_asset,
        )?;
        let step = remaining
            .points
            .iter()
            .map(|p| p.radius)
            .chain(inferred.values().map(|p| p.radius))
            .fold(0., f32::max);
        let mut grid = Grid::new(2. * step)?;
        for (i, p) in remaining.points.iter().enumerate() {
            grid.insert(Vec3::from(p.pos), i);
        }
        let rotation = source.rotation();
        let center = Vec3::from(source.center);
        inferred.retain(|_, point| {
            let pos = center + rotation * Vec3::from(point.pos);
            let normal = rotation * Vec3::from(point.normal).normalize();
            !grid.nearby(pos).any(|i| {
                let p = &remaining.points[i];
                let delta = Vec3::from(p.pos) - pos;
                let z = delta.dot(normal);
                // A neighboring disc on a curved sheet can project inside the
                // footprint. Test the chord from the original point before
                // treating a slightly recessed neighbor as a separate layer.
                let chord = delta - normal * point.radius;
                let facing = Vec3::from(p.normal);
                z.abs() < point.radius
                    && (delta - normal * z).length() <= p.radius
                    && normal.dot(facing) >= std::f32::consts::FRAC_1_SQRT_2
                    && !tangent(chord, normal, facing, chord.length())
            })
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Effect, Stroke};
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

    #[test]
    fn collapse_edge_allows_one_ulp_adjacent_redundant_point() {
        let next = f32::from_bits(1.0_f32.to_bits() + 1);
        let mut patch = Patch {
            center: [0.0; 3],
            rotation_deg: [0.0; 3],
            material: mat([100, 100, 100]),
            shape: Shape::Points {
                points: BTreeMap::from([
                    (
                        "a".to_owned(),
                        pt([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None),
                    ),
                    (
                        "b".to_owned(),
                        pt([next, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None),
                    ),
                ]),
            },
            strokes: vec![],
            spacing: None,
        };

        // Subdivision still rejects coincident f32 midpoints.
        assert!(patch.edge_midpoint("a", "b").is_err());

        // Collapse succeeds for the same 1-ULP redundant neighbor.
        patch
            .collapse_edge("a", "b")
            .expect("collapse 1-ULP redundant point");
        let Shape::Points { points } = &patch.shape else {
            panic!("expected point patch");
        };
        assert!(points.contains_key("a"));
        assert!(!points.contains_key("b"));
    }

    #[test]
    fn collapse_edge_still_rejects_stroke_referenced_or_different_material() {
        let other = mat([10, 20, 30]);
        let mut diff_mat = Patch {
            center: [0.0; 3],
            rotation_deg: [0.0; 3],
            material: mat([100, 100, 100]),
            shape: Shape::Points {
                points: BTreeMap::from([
                    (
                        "a".to_owned(),
                        pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None),
                    ),
                    (
                        "b".to_owned(),
                        pt([0.2, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, Some(other)),
                    ),
                ]),
            },
            strokes: vec![],
            spacing: None,
        };
        assert!(diff_mat.collapse_edge("a", "b").is_err());

        let mut stroked = Patch {
            center: [0.0; 3],
            rotation_deg: [0.0; 3],
            material: mat([100, 100, 100]),
            shape: Shape::Points {
                points: BTreeMap::from([
                    (
                        "a".to_owned(),
                        pt([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None),
                    ),
                    (
                        "b".to_owned(),
                        pt([0.2, 0.0, 0.0], [0.0, 0.0, 1.0], 0.5, None),
                    ),
                ]),
            },
            strokes: vec![Stroke {
                id: "paint_b".into(),
                region: Region::Point { id: "b".into() },
                effect: Effect::Paint { material: other },
            }],
            spacing: None,
        };
        assert!(stroked.collapse_edge("a", "b").is_err());
    }
}
